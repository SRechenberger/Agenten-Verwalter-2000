//! Handstationen im Sprint (ADR 084, Nachtrag 2026-12-09, Taiga 436): Der Master einer Umsetzung gibt im
//! laufenden Sprint eine Station „durch dich“ oder eine Befehls-Station frei. Die Freigabe liegt nur im
//! Speicher, wie die Rückfrage aus F4: je nach Einstellung des Sprints beim Sprint-Master, der sie mit
//! `sprint_confirm_station` bestätigt oder weitergibt, oder beim Nutzer. Nach einem Neustart der App liegt die
//! Station beim Nutzer.
//!
//! Sperren: Die Tabelle der Freigaben wird nie über `tell_in_thread`, `complete_station` oder `start_now`
//! gehalten; sie ist die innerste Sperre.
use std::collections::HashMap;
use std::sync::{Arc, MutexGuard, PoisonError};

use serde_json::json;
use tauri::AppHandle;

use super::{NOTE_TOO_LONG, tell_in_thread};
use crate::dashboard::model::FlowFacts;
use crate::implementation::StationRef;
use crate::implementation::master;
use crate::implementation::model::{
    ImplementationView, PhaseView, StationKind, StationState, StationView, effective_brief,
    station_label,
};
use crate::session_tools::tools::ToolReply;
use crate::sessions::model::{ReleaseForwardedBy, ReleaseHolder, ReleaseRelay};
use crate::sessions::registry::{Session, SessionRegistry};
use crate::sprints::freedoms::{
    self, CONFIRM_NEEDS_SETTING, FORWARDED_TO_USER, MAX_RELAY_NOTE_CHARS, RELEASE_AT_SPRINT_MASTER,
    RELEASE_AT_USER_BY_SETTING, RELEASE_SPRINT_MASTER_UNREACHABLE, ReleaseFacts, ReleaseKind,
    UNKNOWN_ANSWER,
};
use crate::sprints::model::{HandStations, Sprint};

/// Das Ergebnis, das die Station nach der Bestätigung trägt.
const CONFIRMED_RESULT: &str = "vom Sprint-Master bestätigt";

/// Eine offene Freigabe; der Schlüssel in `release_relays` ist die `id` der Station (die Freigabe-ID).
#[derive(Debug, Clone)]
pub(in crate::sessions::registry) struct OpenRelease {
    sprint_id: String,
    implementation_id: String,
    relay: ReleaseRelay,
    /// Die Session des Sprint-Masters, solange die Freigabe bei ihm liegt.
    holder_session: Option<String>,
}

/// Was `release` dem Freigebenden antwortet und wem der Verwalter etwas zustellt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePlan {
    pub reply: String,
    /// Der Sprint-Master und die Nachricht an ihn.
    pub message: Option<(String, String)>,
}

/// Was `sprint_confirm_station` tun lässt, nachdem die Freigabe geprüft und geschlossen ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmed {
    /// Eine Station „durch dich“ ist erledigt wie mit „Erledigt“ des Nutzers.
    Complete {
        implementation_id: String,
        station_id: String,
        label: String,
    },
    /// Eine Befehls-Station startet wie mit ▶.
    Start {
        implementation_id: String,
        station_id: String,
        label: String,
    },
    /// Die Station liegt beim Nutzer.
    Forwarded { implementation_id: String },
}

impl SessionRegistry {
    fn lock_releases(&self) -> MutexGuard<'_, HashMap<String, OpenRelease>> {
        self.release_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Der laufende Sprint, zu dem die Umsetzung gehört: ihr eigener (Plan) oder der ihres Vorhabens.
    fn running_sprint_of(&self, view: &ImplementationView) -> Option<Sprint> {
        let sprint_id: String = match (&view.sprint_id, &view.project_id) {
            (Some(sprint_id), _) => sprint_id.clone(),
            (None, Some(project_id)) => self
                .database
                .with(|connection| crate::db::sprints::of_project(connection, project_id))
                .ok()
                .flatten()?,
            (None, None) => return None,
        };
        self.running_sprint(&sprint_id)
    }

    /// Eine Befehls-Station in `Ready` in der Umsetzung eines Vorhabens eines laufenden Sprints: Der Master
    /// gibt sie mit `release` frei. Die eine Regel für `begin_release` und den Hinweis nach `accept`.
    fn is_releasable_command(&self, view: &ImplementationView, station: &StationView) -> bool {
        station.kind == StationKind::Command
            && station.state == StationState::Ready
            && self.holds_commands(view)
    }

    /// Die bereiten Befehls-Stationen, die der Master jetzt freigeben kann (`id`, Lane und Stufe), für die
    /// Antwort auf `accept`; leer außerhalb eines laufenden Sprints.
    pub fn commands_for_release(&self, view: &ImplementationView) -> Vec<(String, StationRef)> {
        view.phases
            .iter()
            .flat_map(|phase: &PhaseView| phase.stations.iter())
            .filter(|station: &&StationView| self.is_releasable_command(view, station))
            .map(|station: &StationView| {
                (
                    station.id.clone(),
                    StationRef {
                        phase_key: station.plan_id.clone(),
                        stage: station.stage.clone(),
                    },
                )
            })
            .collect()
    }

    /// Die offene Freigabe der Station für die Karte; `None`, wenn keine offen ist.
    pub fn release_relay_of(&self, station_id: &str) -> Option<ReleaseRelay> {
        self.lock_releases()
            .get(station_id)
            .map(|open: &OpenRelease| open.relay.clone())
    }

    /// Ergänzt die Fakten einer Umsetzung um den Halt der Befehls-Stationen und die offenen Freigaben.
    pub(in crate::sessions::registry) fn add_release_facts(
        &self,
        view: &ImplementationView,
        facts: &mut FlowFacts,
    ) {
        let held = self.holds_commands(view);
        let relays = self.lock_releases();
        for station in &mut facts.stations {
            station.command_held = held
                && station_of(view, &station.id)
                    .is_some_and(|found: &StationView| found.kind == StationKind::Command);
            station.release_relay = relays
                .get(&station.id)
                .map(|open: &OpenRelease| open.relay.clone());
        }
    }

    /// `implementation_review_station` mit `release`, ohne Oberfläche: prüft, ob die Station frei zu geben
    /// ist, setzt die Marke und, in einem laufenden Sprint, merkt die Freigabe (Wohin: Einstellung des
    /// Sprints, `accepts_messages` des Sprint-Masters). Außerhalb eines laufenden Sprints ändert sich nichts.
    pub fn begin_release(
        &self,
        caller_id: &str,
        implementation_id: &str,
        station_id: &str,
    ) -> Result<ReleasePlan, String> {
        let view = self
            .implementation_view(implementation_id)
            .map_err(|error| error.to_string())?;
        let (_, station) = crate::implementation::station_in(&view, station_id)
            .map_err(|error| error.to_string())?;
        let label = station_label(&station.plan_id, &station.stage);
        let sprint = self.running_sprint_of(&view);
        let command_in_sprint = self.is_releasable_command(&view, station);
        if !command_in_sprint
            && let Some(refusal) = master::release_refusal(station.by_user, station.state)
        {
            return Err(refusal.to_owned());
        }
        if !self
            .store_release(station_id)
            .map_err(|error| error.to_string())?
        {
            return Err(master::NOT_FOR_RELEASE.to_owned());
        }
        let Some(sprint) = sprint else {
            return Ok(ReleasePlan {
                reply: format!(
                    "Freigegeben: {label} erledigt der Benutzer; die Freigabe steht an der Station."
                ),
                message: None,
            });
        };
        let setting = sprint.hand_stations;
        let by_sprint_master = sprint.master_session_id.as_deref() == Some(caller_id);
        let sprint_master: Option<Arc<Session>> = sprint
            .master_session_id
            .as_deref()
            .and_then(|id: &str| self.get(id).ok());
        let reachable = by_sprint_master
            || sprint_master
                .as_deref()
                .is_some_and(|master: &Session| self.accepts_messages(master));
        let (holder, forwarded_by) = match (setting, reachable) {
            (_, false) => (ReleaseHolder::User, Some(ReleaseForwardedBy::Unreachable)),
            (HandStations::Confirm, true) => (ReleaseHolder::SprintMaster, None),
            (HandStations::Forward, true) => {
                (ReleaseHolder::User, Some(ReleaseForwardedBy::Setting))
            }
        };
        let caller = self.get(caller_id).map_err(|error| error.to_string())?;
        if !reachable && let Some(master) = &sprint_master {
            caller.log_line(unreachable_release_line(master));
        }
        let holder_session = (holder == ReleaseHolder::SprintMaster)
            .then(|| sprint.master_session_id.clone())
            .flatten();
        self.lock_releases().insert(
            station_id.to_owned(),
            OpenRelease {
                sprint_id: sprint.id.clone(),
                implementation_id: implementation_id.to_owned(),
                relay: ReleaseRelay {
                    holder,
                    forwarded_by,
                    note: None,
                },
                holder_session,
            },
        );
        let reply = if by_sprint_master {
            freedoms::release_reply_to_sprint_master(&label, station_id, setting)
        } else {
            let tail = match (holder, forwarded_by) {
                (ReleaseHolder::SprintMaster, _) => RELEASE_AT_SPRINT_MASTER,
                (ReleaseHolder::User, Some(ReleaseForwardedBy::Unreachable)) => {
                    RELEASE_SPRINT_MASTER_UNREACHABLE
                }
                (ReleaseHolder::User, _) => RELEASE_AT_USER_BY_SETTING,
            };
            format!("Freigegeben: {label}. {tail}")
        };
        let message = match (&sprint_master, by_sprint_master, reachable) {
            (Some(master), false, true) => Some((
                master.id.clone(),
                self.release_message_for(&sprint, &view, station, caller_id),
            )),
            _ => None,
        };
        Ok(ReleasePlan { reply, message })
    }

    fn release_message_for(
        &self,
        sprint: &Sprint,
        view: &ImplementationView,
        station: &StationView,
        caller_id: &str,
    ) -> String {
        let project: Option<String> = view.project_id.as_deref().and_then(|project_id: &str| {
            self.lock_projects()
                .get(project_id)
                .map(|project| project.name.clone())
        });
        let releaser: String = self.get(caller_id).map_or_else(
            |_| "Der Master".to_owned(),
            |caller: Arc<Session>| self.master_label(&caller, sprint.master_session_id.as_deref()),
        );
        let label = station_label(&station.plan_id, &station.stage);
        let brief = effective_brief(&station.brief, &station.brief_changes);
        let steps: Vec<String> = station
            .resolved
            .clone()
            .or_else(|| station.command.clone())
            .unwrap_or_default();
        freedoms::release_message(&ReleaseFacts {
            sprint: &sprint.title,
            project: project.as_deref(),
            implementation: &view.name,
            station: &label,
            releaser: &releaser,
            kind: if station.kind == StationKind::Command {
                ReleaseKind::Command { steps: &steps }
            } else {
                ReleaseKind::ByYou { brief: &brief }
            },
            release_id: &station.id,
            setting: sprint.hand_stations,
        })
    }

    /// `implementation_review_station` mit `release`: wie `begin_release`, dazu die Meldung an die Oberfläche
    /// und die Nachricht an den Sprint-Master.
    pub fn tool_release_station(
        &self,
        app: &AppHandle,
        caller_id: &str,
        implementation_id: &str,
        station_id: &str,
    ) -> Result<String, String> {
        let plan = self.begin_release(caller_id, implementation_id, station_id)?;
        if let Ok(view) = self.implementation_view(implementation_id) {
            crate::implementation::announce(app, &view);
        }
        if let Some((master_id, message)) = plan.message {
            tell_in_thread(app, master_id, message);
        }
        Ok(plan.reply)
    }

    /// `sprint_confirm_station` ohne Oberfläche: prüft die Freigabe und schließt sie oder gibt sie weiter.
    /// Gibt zurück, was die Station danach tun soll; die Sätze der Ablehnungen stehen in `sprints::freedoms`.
    pub fn confirm_release(
        &self,
        caller_id: &str,
        release_id: &str,
        answer: &str,
        note: Option<String>,
    ) -> Result<Confirmed, String> {
        if !matches!(answer, "confirm" | "forward") {
            return Err(UNKNOWN_ANSWER.to_owned());
        }
        let note: Option<String> = note
            .map(|text: String| text.trim().to_owned())
            .filter(|text: &String| !text.is_empty());
        if note
            .as_ref()
            .is_some_and(|text: &String| text.chars().count() > MAX_RELAY_NOTE_CHARS)
        {
            return Err(NOTE_TOO_LONG.to_owned());
        }
        let none_open = || freedoms::no_open_release(release_id);
        let open: OpenRelease = self
            .lock_releases()
            .get(release_id)
            .cloned()
            .ok_or_else(none_open)?;
        let sprint = self
            .running_sprint(&open.sprint_id)
            .filter(|sprint: &Sprint| sprint.master_session_id.as_deref() == Some(caller_id))
            .ok_or_else(none_open)?;
        if open.holder_session.as_deref() != Some(caller_id) {
            return Err(none_open());
        }
        if answer == "confirm" && sprint.hand_stations != HandStations::Confirm {
            return Err(CONFIRM_NEEDS_SETTING.to_owned());
        }
        let view = self
            .implementation_view(&open.implementation_id)
            .map_err(|_| none_open())?;
        let still_open = station_of(&view, release_id).filter(|station: &&StationView| {
            station.completed_at.is_none() && is_open_hand_station(station)
        });
        let Some(station) = still_open else {
            self.lock_releases().remove(release_id);
            return Err(none_open());
        };
        let label = station_label(&station.plan_id, &station.stage);
        let command = station.kind == StationKind::Command;
        let mut releases = self.lock_releases();
        // Zwei Aufrufe zugleich: Nur der, der die Freigabe aus der Tabelle nimmt oder umstellt, handelt.
        let Some(entry) = releases.get_mut(release_id) else {
            return Err(none_open());
        };
        if answer == "forward" {
            entry.relay = ReleaseRelay {
                holder: ReleaseHolder::User,
                forwarded_by: Some(ReleaseForwardedBy::SprintMaster),
                note,
            };
            entry.holder_session = None;
            return Ok(Confirmed::Forwarded {
                implementation_id: open.implementation_id,
            });
        }
        releases.remove(release_id);
        drop(releases);
        let (implementation_id, station_id) = (open.implementation_id, release_id.to_owned());
        Ok(if command {
            Confirmed::Start {
                implementation_id,
                station_id,
                label,
            }
        } else {
            Confirmed::Complete {
                implementation_id,
                station_id,
                label,
            }
        })
    }

    /// `sprint_confirm_station`: nach `confirm_release` erledigt der Verwalter die Station oder startet ihren
    /// Befehl, ohne dass eine Sperre gehalten wird.
    pub fn tool_confirm_station(
        &self,
        app: &AppHandle,
        caller_id: &str,
        release_id: &str,
        answer: &str,
        note: Option<String>,
    ) -> ToolReply {
        match self.confirm_release(caller_id, release_id, answer, note)? {
            Confirmed::Complete {
                implementation_id,
                station_id,
                label,
            } => {
                crate::implementation::complete_station(
                    app,
                    &implementation_id,
                    &station_id,
                    CONFIRMED_RESULT,
                    false,
                )
                .map_err(|error| error.to_string())?;
                Ok(json!(freedoms::confirmed(&label, false)))
            }
            Confirmed::Start {
                implementation_id,
                station_id,
                label,
            } => {
                crate::implementation::start::start_now(app, &implementation_id, &station_id)
                    .map_err(|error| error.to_string())?;
                Ok(json!(freedoms::confirmed(&label, true)))
            }
            Confirmed::Forwarded { implementation_id } => {
                if let Ok(view) = self.implementation_view(&implementation_id) {
                    crate::implementation::announce(app, &view);
                }
                Ok(json!(FORWARDED_TO_USER))
            }
        }
    }
}

/// Eine Station, die eine offene Freigabe haben kann: „durch dich“ an der Reihe oder eine bereite
/// Befehls-Station.
fn is_open_hand_station(station: &StationView) -> bool {
    (station.by_user && station.state == StationState::WaitsForYou)
        || (station.kind == StationKind::Command && station.state == StationState::Ready)
}

fn station_of<'a>(view: &'a ImplementationView, station_id: &str) -> Option<&'a StationView> {
    view.phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .find(|station: &&StationView| station.id == station_id)
}

/// Die Zeile im Protokoll des freigebenden Masters, wenn der Sprint-Master nichts annimmt.
fn unreachable_release_line(master: &Session) -> String {
    format!(
        "Freigabe im Sprint bleibt beim Nutzer: Session {} nimmt keine Nachrichten an.",
        master.number
    )
}
