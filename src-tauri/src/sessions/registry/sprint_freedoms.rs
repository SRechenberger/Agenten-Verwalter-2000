//! Freiheiten im Sprint in der Registry (ADR 084, Abschnitt „Freiheiten im Sprint“, V-F): wer zu
//! `sprint_masters` gehört, was ein Kind-Master ohne den Nutzer darf (F1, F2), wer einander ohne Kasten
//! schreibt (F3), wohin eine Rückfrage hochreicht samt den Werkzeugen der Master (F4), was beim Nutzer bleibt
//! (F5) und „Sprint fertig“ (F6). Alles gilt nur, solange der Sprint läuft (`freedoms::is_running`).
//!
//! Sperren wie überall in der Registry: Datenbank und Session-Sperren nacheinander, nie zwei
//! Session-Sperren zugleich.
use std::collections::HashSet;
use std::sync::Arc;

use serde_json::json;
use tauri::{AppHandle, Manager};

use super::session_tools::{Delivery, Route, route_message, session_ref};
use super::{Outbox, PendingRequest, Session, SessionRegistry, SessionState, update};
use crate::agents::event::{Question, QuestionAnswer};
use crate::db::session_inbox;
use crate::db::sprints as sprint_rows;
use crate::error::CommandError;
use crate::implementation::model::{
    ImplementationView, PhaseView, StationKind, StationView, station_label,
};
use crate::session_tools::tools::ToolReply;
use crate::sessions::model::{QuestionRelay, RelayHop};
use crate::sprints::freedoms::{self, MAX_RELAY_NOTE_CHARS, ProjectFacts};
use crate::sprints::{self, model::Sprint};

/// „Durch dich“ bleibt beim Nutzer (F5).
pub const RELEASE_STAYS_WITH_USER: &str = "Im laufenden Sprint gibt keine Session eine Station „durch \
     dich“ frei; sie bleibt beim Nutzer.";
const NOT_HELD: &str = "Diese Rückfrage liegt nicht bei dir; beantworten oder weiterreichen kann sie nur \
     der Master, bei dem sie gerade liegt.";
const NOTE_TOO_LONG: &str = "note ist zu lang: höchstens 500 Zeichen.";
const TO_USER: &str =
    "Weitergereicht an den Nutzer: Er sieht die Frage mit der ganzen Kette und deiner Notiz.";
const SPRINT_MASTER_UNREACHABLE: &str = "Der Sprint-Master ist nicht erreichbar, die Frage liegt beim \
     Nutzer: Er sieht sie mit der ganzen Kette und deiner Notiz.";

/// Nach dem Weiterreichen: die fragende Session und, wenn ein Master folgt, er und die Nachricht an ihn.
type Forwarded = (Arc<Session>, Option<(String, String)>);

impl SessionRegistry {
    /// Der Sprint, wenn er läuft (gestartet, nicht fertig, nicht abgebrochen).
    fn running_sprint(&self, sprint_id: &str) -> Option<Sprint> {
        self.sprint(sprint_id)
            .ok()
            .flatten()
            .filter(freedoms::is_running)
    }

    /// `sprint_masters` (V-F): der Sprint-Master und die Master der Kind-Vorhaben aller gestarteten
    /// Sprint-Stationen. Leer, solange der Sprint nicht läuft.
    pub fn sprint_masters(&self, sprint_id: &str) -> HashSet<String> {
        let Some(sprint) = self.running_sprint(sprint_id) else {
            return HashSet::new();
        };
        let mut masters: HashSet<String> = self
            .database
            .with(|connection| sprint_rows::child_masters(connection, sprint_id))
            .unwrap_or_default()
            .into_iter()
            .collect();
        masters.extend(sprint.master_session_id);
        masters
    }

    /// Der laufende Sprint, zu dessen `sprint_masters` die Session gehört; `None` sonst.
    pub fn running_sprint_of_master(&self, session_id: &str) -> Option<String> {
        let sprint_id = self.sprint_of_session(session_id)?;
        self.sprint_masters(&sprint_id)
            .contains(session_id)
            .then_some(sprint_id)
    }

    /// F1, F2: Ist die Session der Master eines Kind-Vorhabens in einem laufenden Sprint? Dann startet ihre
    /// Umsetzung ohne ▶, und ihre Plan-Änderungen wirken ohne „Übernehmen“. Der Sprint-Master nicht: Den
    /// Plan des Sprints startet und ändert der Nutzer (E6).
    pub fn frees_own_plan(&self, session_id: &str) -> bool {
        self.running_sprint_of_master(session_id)
            .and_then(|sprint_id: String| self.running_sprint(&sprint_id))
            .is_some_and(|sprint: Sprint| sprint.master_session_id.as_deref() != Some(session_id))
    }

    /// F2: Wirkt `implementation_edit` dieser Session an dieser Umsetzung sofort? Nur an der eigenen
    /// Umsetzung eines Kind-Masters im laufenden Sprint; am Plan eines Sprints bleibt es Vorschlag (E6, F5).
    pub fn applies_edit_at_once(&self, session_id: &str, view: &ImplementationView) -> bool {
        view.sprint_id.is_none()
            && view.master_session_id.as_deref() == Some(session_id)
            && self.frees_own_plan(session_id)
    }

    /// F3: Gehören beide Sessions zu `sprint_masters` desselben laufenden Sprints?
    pub(super) fn in_same_running_sprint(&self, sender: &str, recipient: &str) -> bool {
        self.running_sprint_of_master(sender)
            .is_some_and(|sprint_id: String| self.sprint_masters(&sprint_id).contains(recipient))
    }

    /// F5: Gehört die Session zu einem laufenden Sprint? Dann gibt sie keine Station „durch dich“ frei.
    pub fn refuses_release_in_sprint(&self, session_id: &str) -> bool {
        self.sprint_of_session(session_id)
            .and_then(|sprint_id: String| self.running_sprint(&sprint_id))
            .is_some()
    }

    /// F5 (S4): Gehört die Umsetzung zu einem Vorhaben eines laufenden Sprints? Dann startet keine ihrer
    /// Befehls-Stationen von selbst, nur mit ▶ des Nutzers.
    pub fn holds_commands(&self, view: &ImplementationView) -> bool {
        view.project_id.as_deref().is_some_and(|project_id: &str| {
            self.database
                .with(|connection| sprint_rows::project_in_running_sprint(connection, project_id))
                .unwrap_or(false)
        })
    }

    /// Nimmt die Session eine Nachricht an? Nicht bei Fehler, abgebrochen oder nicht gestartet
    /// (`route_message`); dann hielte ein Master die Frage, ohne von ihr zu wissen.
    // ponytail: Stand beim Hochreichen; fällt der Master danach aus, hält er die Frage, bis der Nutzer antwortet.
    fn accepts_messages(&self, session: &Session) -> bool {
        let has_waiting = self
            .database
            .with(|connection| session_inbox::oldest(connection, &session.id))
            .is_ok_and(|row| row.is_some());
        let status = session.lock().status;
        !matches!(
            route_message(&Delivery {
                status,
                rests: false,
                has_waiting,
                claimed: true,
                timer_armed: false,
                from_master: false,
            }),
            Route::Undeliverable(_)
        )
    }

    /// F4: Reicht die offene Frage `request_id` der Session im laufenden Sprint an einen Master hoch, merkt
    /// sie die Kette an der Session und stellt ihm die Frage als Nachricht zu. `false`: Sie bleibt beim
    /// Nutzer wie heute.
    pub(super) fn relay_question(
        &self,
        app: &AppHandle,
        session: &Arc<Session>,
        request_id: &str,
    ) -> bool {
        let Some((holder, message)) = self.begin_relay(session, request_id) else {
            return false;
        };
        let _ = update(
            app,
            session,
            |_state: &mut SessionState, outbox: &mut Outbox| {
                outbox.summary_dirty = true;
                Ok(())
            },
        );
        tell_in_thread(app, holder, message);
        true
    }

    /// Der Teil von `relay_question` ohne Oberfläche: der erste Master der Kette (`freedoms::first_holder`),
    /// die Kette an der Session und die Nachricht an ihn.
    pub(super) fn begin_relay(
        &self,
        session: &Arc<Session>,
        request_id: &str,
    ) -> Option<(String, String)> {
        let sprint_id = self.sprint_of_session(&session.id)?;
        let sprint = self.running_sprint(&sprint_id)?;
        let sprint_master = sprint.master_session_id.clone()?;
        let (kind, questions, station_of) = {
            let state = session.lock();
            let request: &PendingRequest = pending_of(&state, request_id)?;
            (
                request.question_kind,
                request.questions.clone(),
                state.station_of.clone(),
            )
        };
        let station_master: Option<String> = station_of
            .as_deref()
            .and_then(|implementation_id: &str| self.master_of_station_in(implementation_id))
            .map(|master| master.id);
        let holder_id = freedoms::first_holder(
            kind,
            &session.id,
            station_master.as_deref(),
            &self.sprint_masters(&sprint_id),
            &sprint_master,
        )?;
        let holder = self.get(&holder_id).ok()?;
        if !self.accepts_messages(&holder) {
            session.log_line(unreachable_line(&holder));
            return None;
        }
        let asker = self.asker_label(session, station_of.as_deref());
        let message = freedoms::question_message(
            &sprint.title,
            &asker,
            request_id,
            &questions,
            &[],
            freedoms::next_holder(&holder_id, &sprint_master).is_none(),
        );
        let relay = QuestionRelay {
            question_id: request_id.to_owned(),
            sprint: sprint.title,
            asker,
            hops: Vec::new(),
            holder: Some(session_ref(&holder)),
        };
        session.lock().question_relay = Some(relay);
        Some((holder_id, message))
    }

    /// `verwalter_answer_question` (F4): Der Master, bei dem die Frage liegt, beantwortet sie; die Antwort
    /// geht an die fragende Session wie eine Antwort des Nutzers.
    pub fn tool_answer_question(
        &self,
        app: &AppHandle,
        caller_id: &str,
        question_id: &str,
        answers: Vec<String>,
    ) -> ToolReply {
        let (asker, count) = self.held_question(caller_id, question_id)?;
        if answers.len() != count {
            return Err(format!(
                "answers braucht je Frage genau eine Antwort: {count} statt {}.",
                answers.len()
            ));
        }
        self.answer(
            app,
            &asker.id,
            question_id,
            &QuestionAnswer::Options { answers },
            None,
        )
        .map_err(|error: CommandError| error.to_string())?;
        Ok(json!(format!(
            "Beantwortet: Die Antwort ist bei Session {} angekommen; sie arbeitet weiter.",
            asker.number
        )))
    }

    /// `verwalter_forward_question` (F4): Der Master reicht die Frage weiter, vom Kind-Master an den
    /// Sprint-Master, vom Sprint-Master an den Nutzer (Karte „Frage aus Sprint …“).
    pub fn tool_forward_question(
        &self,
        app: &AppHandle,
        caller_id: &str,
        question_id: &str,
        note: Option<String>,
    ) -> ToolReply {
        let (asker, next) = self.forward_relay(caller_id, question_id, note)?;
        let _ = update(
            app,
            &asker,
            |_state: &mut SessionState, outbox: &mut Outbox| {
                outbox.summary_dirty = true;
                Ok(())
            },
        );
        let Some((holder_id, message)) = next else {
            return Ok(json!(self.reply_at_user(caller_id)));
        };
        tell_in_thread(app, holder_id, message);
        Ok(json!(
            "Weitergereicht an den Sprint-Master: Die Frage liegt jetzt bei ihm, mit deiner Notiz."
        ))
    }

    /// Was der weiterreichende Master hört, wenn die Frage beim Nutzer landet: wie vorgesehen vom
    /// Sprint-Master oder nach dem Ende des Sprints, sonst war der Sprint-Master nicht erreichbar.
    pub(super) fn reply_at_user(&self, caller_id: &str) -> &'static str {
        let as_planned = self
            .sprint_of_session(caller_id)
            .and_then(|sprint_id: String| self.running_sprint(&sprint_id))
            .is_none_or(|sprint: Sprint| sprint.master_session_id.as_deref() == Some(caller_id));
        if as_planned {
            TO_USER
        } else {
            SPRINT_MASTER_UNREACHABLE
        }
    }

    /// Der Teil von `tool_forward_question` ohne Oberfläche: die Kette an der fragenden Session um diesen
    /// Master verlängern, den nächsten bestimmen und, wenn es einen Master gibt, die Nachricht an ihn. Beim
    /// Nutzer zählt die Frage für „Sprint fertig“.
    pub(super) fn forward_relay(
        &self,
        caller_id: &str,
        question_id: &str,
        note: Option<String>,
    ) -> Result<Forwarded, String> {
        let note: Option<String> = note
            .map(|text: String| text.trim().to_owned())
            .filter(|text: &String| !text.is_empty());
        if note
            .as_ref()
            .is_some_and(|text: &String| text.chars().count() > MAX_RELAY_NOTE_CHARS)
        {
            return Err(NOTE_TOO_LONG.to_owned());
        }
        let (asker, _) = self.held_question(caller_id, question_id)?;
        let caller = self.get(caller_id).map_err(|error| error.to_string())?;
        let sprint = self
            .sprint_of_session(&asker.id)
            .and_then(|sprint_id: String| self.running_sprint(&sprint_id));
        let sprint_master: Option<String> = sprint
            .as_ref()
            .and_then(|sprint: &Sprint| sprint.master_session_id.clone());
        // Läuft der Sprint nicht mehr, geht die Frage gleich zum Nutzer.
        let next: Option<Arc<Session>> = sprint_master
            .as_deref()
            .and_then(|master: &str| freedoms::next_holder(caller_id, master))
            .and_then(|id: String| self.get(&id).ok());
        // Nimmt der nächste Master nichts an, liegt die Frage beim Nutzer wie ohne Sprint.
        let next: Option<Arc<Session>> = match next {
            Some(master) if !self.accepts_messages(&master) => {
                asker.log_line(unreachable_line(&master));
                None
            }
            next => next,
        };
        let hop = RelayHop {
            master: session_ref(&caller),
            label: self.master_label(&caller, sprint_master.as_deref()),
            note,
        };
        let (relay, questions) = {
            let mut state = asker.lock();
            let questions: Vec<Question> = pending_of(&state, question_id)
                .map(|request: &PendingRequest| request.questions.clone())
                .unwrap_or_default();
            let Some(relay) = state.question_relay.as_mut() else {
                return Err(NOT_HELD.to_owned());
            };
            relay.hops.push(hop);
            relay.holder = next.as_deref().map(session_ref);
            (relay.clone(), questions)
        };
        let Some(next) = next else {
            if let Some(sprint) = &sprint {
                *self
                    .lock_sprint_user_questions()
                    .entry(sprint.id.clone())
                    .or_insert(0) += 1;
            }
            return Ok((asker, None));
        };
        let notes: Vec<String> = relay
            .hops
            .iter()
            .filter_map(|hop: &RelayHop| hop.note.clone())
            .collect();
        let message = freedoms::question_message(
            &relay.sprint,
            &relay.asker,
            question_id,
            &questions,
            &notes,
            sprint_master
                .as_deref()
                .is_none_or(|master: &str| freedoms::next_holder(&next.id, master).is_none()),
        );
        Ok((asker, Some((next.id.clone(), message))))
    }

    /// Die fragende Session der offenen Rückfrage `question_id` und die Zahl ihrer Fragen, wenn sie beim
    /// Aufrufer liegt.
    pub(super) fn held_question(
        &self,
        caller_id: &str,
        question_id: &str,
    ) -> Result<(Arc<Session>, usize), String> {
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        for session in sessions {
            let state = session.lock();
            let Some(relay) = state.open_relay() else {
                continue;
            };
            if relay.question_id != question_id {
                continue;
            }
            let is_held = relay
                .holder
                .as_ref()
                .is_some_and(|holder| holder.id == caller_id);
            if !is_held {
                return Err(NOT_HELD.to_owned());
            }
            let count = pending_of(&state, question_id)
                .map_or(0, |request: &PendingRequest| request.questions.len());
            drop(state);
            return Ok((session, count));
        }
        Err(format!(
            "Keine offene Rückfrage {question_id}: Sie ist schon beantwortet oder die Session fragt \
             nicht mehr."
        ))
    }

    /// Wer fragt, für Nachricht und Karte: die Station mit Kennung und Stufe, sonst der Master des Vorhabens.
    fn asker_label(&self, session: &Session, station_of: Option<&str>) -> String {
        let station: Option<String> = station_of
            .and_then(|implementation_id: &str| self.implementation_view(implementation_id).ok())
            .and_then(|view: ImplementationView| {
                view.phases
                    .iter()
                    .flat_map(|phase: &PhaseView| phase.stations.iter())
                    .find(|station: &&StationView| {
                        station.session_id.as_deref() == Some(session.id.as_str())
                    })
                    .map(|station: &StationView| station_label(&station.plan_id, &station.stage))
            });
        match station {
            Some(label) => format!("Station {label}"),
            None => self.master_label(session, None),
        }
    }

    /// Die Rolle eines Masters in der Kette: „Sprint-Master“ oder „Master „<Vorhaben>““.
    fn master_label(&self, session: &Session, sprint_master: Option<&str>) -> String {
        if sprint_master == Some(session.id.as_str()) || session.sprint_id().is_some() {
            return "Sprint-Master".to_owned();
        }
        let project: String = session
            .project_id()
            .and_then(|project_id: &str| {
                self.lock_projects()
                    .get(project_id)
                    .map(|project| project.name.clone())
            })
            .unwrap_or_default();
        format!("Master „{project}“")
    }

    fn lock_sprint_user_questions(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, u32>> {
        self.sprint_user_questions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// F6: Nach der Annahme der letzten Sprint-Station ist der Sprint fertig; sein Master bekommt einmal
    /// „Sprint fertig“ mit den Zahlen des Verwalters. `view`: die fertige Umsetzung des Sprints.
    pub fn finish_sprint_of(&self, app: &AppHandle, view: &ImplementationView) {
        let Some((master_id, message)) = self.sprint_finished(view) else {
            return;
        };
        self.emit_sprints_changed(app);
        tell_in_thread(app, master_id, message);
    }

    /// Der Teil von `finish_sprint_of` ohne Oberfläche: `finished_at` des Sprints (nur beim ersten Mal, so
    /// genau ein Weckruf) und die Nachricht an seinen Master. `None` bei einer Umsetzung eines Vorhabens.
    pub(super) fn sprint_finished(&self, view: &ImplementationView) -> Option<(String, String)> {
        let sprint_id = view.sprint_id.as_deref()?;
        let sprint = self.sprint(sprint_id).ok().flatten()?;
        let is_first = self
            .database
            .with(|connection| {
                sprint_rows::mark_finished(connection, sprint_id, &sprints::now_text())
            })
            .unwrap_or(false);
        if !is_first {
            return None;
        }
        let master_id = sprint.master_session_id.clone()?;
        let projects: Vec<ProjectFacts> = view
            .phases
            .iter()
            .flat_map(|phase: &PhaseView| phase.stations.iter())
            .filter(|station: &&StationView| station.kind == StationKind::Project)
            .map(project_facts)
            .collect();
        let user_questions = self
            .lock_sprint_user_questions()
            .remove(sprint_id)
            .unwrap_or(0);
        Some((
            master_id,
            freedoms::sprint_finished_message(&sprint, &projects, user_questions),
        ))
    }
}

impl SessionState {
    /// Die Kette der offenen Rückfrage; `None`, wenn keine hochreicht oder die Frage nicht mehr offen ist.
    pub(super) fn open_relay(&self) -> Option<&QuestionRelay> {
        self.question_relay
            .as_ref()
            .filter(|relay: &&QuestionRelay| pending_of(self, &relay.question_id).is_some())
    }

    /// Liegt die offene Rückfrage `request_id` gerade bei einem Master? Dann zeigt das Dashboard sie dem
    /// Nutzer nicht (F4).
    pub(super) fn is_held_by_master(&self, request_id: &str) -> bool {
        self.open_relay().is_some_and(|relay: &QuestionRelay| {
            relay.question_id == request_id && relay.holder.is_some()
        })
    }

    /// Der Titel der Karte einer hochgereichten Rückfrage beim Nutzer: „Frage aus Sprint „…“: <Frage>“.
    pub(super) fn relay_title(&self, request_id: &str, title: &str) -> Option<String> {
        self.open_relay()
            .filter(|relay: &&QuestionRelay| {
                relay.question_id == request_id && relay.holder.is_none()
            })
            .map(|relay: &QuestionRelay| format!("Frage aus Sprint „{}“: {title}", relay.sprint))
    }
}

fn pending_of<'a>(state: &'a SessionState, request_id: &str) -> Option<&'a PendingRequest> {
    state
        .pending
        .iter()
        .find(|(id, _)| id == request_id)
        .map(|(_, request)| request)
}

/// Die Zahlen einer Sprint-Station für „Sprint fertig“.
fn project_facts(station: &StationView) -> ProjectFacts {
    let minutes: Option<u64> =
        station
            .started_at
            .zip(station.completed_at)
            .map(|(started, completed): (f64, f64)| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let minutes = ((completed - started).max(0.0) / 60_000.0).round() as u64;
                minutes
            });
    ProjectFacts {
        station: station_label(&station.plan_id, &station.stage),
        project: station
            .project
            .as_ref()
            .map(|project| project.name.clone())
            .unwrap_or_default(),
        minutes,
        returns: station.returns,
        progress: station
            .project
            .as_ref()
            .and_then(|project| project.progress.as_ref())
            .map(|progress| (progress.done, progress.total)),
    }
}

/// Die Zeile im Protokoll der fragenden Session, wenn ein Master der Kette nichts annimmt.
fn unreachable_line(master: &Session) -> String {
    format!(
        "Rückfrage im Sprint bleibt beim Nutzer: Session {} nimmt keine Nachrichten an.",
        master.number
    )
}

/// Stellt dem Master eine Nachricht des Verwalters zu, im eigenen Thread: Die Zustellung kann seinen Agenten
/// starten.
fn tell_in_thread(app: &AppHandle, session_id: String, text: String) {
    let thread_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("sprint-freedoms".to_owned())
        .spawn(move || {
            thread_app
                .state::<SessionRegistry>()
                .tell_master(&thread_app, &session_id, &text);
        });
    if let Err(error) = spawned {
        eprintln!("Nachricht im Sprint nicht zugestellt: {error}");
    }
}

#[cfg(test)]
pub(super) mod tests;
