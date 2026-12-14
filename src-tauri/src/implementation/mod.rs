//! Umsetzung eines Plans: Phasen, Stationen, Werkzeuge für den Agenten (ADR 048).
pub mod changes;
pub mod command;
pub mod command_run;
pub mod edit;
pub mod master;
pub mod message;
pub mod model;
pub mod plan;
pub mod project_station;
pub mod provider;
pub mod report;
pub mod schedule;
pub mod slots;
pub mod start;
pub mod tools;
pub mod wake;
pub mod worktree;

#[cfg(test)]
mod folder_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager};

use crate::agent_types::{self, Resolved, StationValues, UnknownAgent, model::AgentType};
use crate::agents::event::{Effort, ModelId};
use crate::db::implementations::{
    ChangeRow, CommandRow, ImplementationRow, MessageRow, PhaseRow, ProjectStationRow, StationRow,
    StoredImplementation,
};
use crate::endpoints::model::EndpointChoice;
use crate::error::CommandError;
use crate::sessions::model::{PauseReason, SessionStatus};
use crate::sessions::registry::SessionRegistry;
use master::Decider;
use model::{
    BriefChange, BriefChangeKind, ChangeSummary, ChangeView, Handoff, ImplementationChangedEvent,
    ImplementationRemovedEvent, ImplementationView, MAX_BRIEF_CHARS, MAX_PROMPT_CHARS,
    MAX_RETURN_CHARS, MAX_SKILL_CHARS, MAX_STATION_RESULT_CHARS, OnError, PendingCancel,
    PendingChange, PhaseInput, PhaseView, PredecessorsMay, StationInput, StationKind,
    StationOptions, StationPause, StationPauseReason, StationReport, StationSettings, StationState,
    StationView, StationWorktree, StoredReport, check_length, station_label,
};

pub const IMPLEMENTATION_CHANGED_EVENT: &str = "implementation://changed";
/// Nach dem Löschen einer Umsetzung (ADR 066), mit `ImplementationRemovedEvent`.
pub const IMPLEMENTATION_REMOVED_EVENT: &str = "implementation://removed";
/// Meldung, Annahme, Start und Neustart einer Station einer abgebrochenen Umsetzung (ADR 066).
pub const IS_CANCELLED: &str = "Die Umsetzung ist abgebrochen.";
/// Abbrechen und Anfrage zum Abbrechen einer schon abgeschlossenen Umsetzung (ADR 066).
pub const ALREADY_FINISHED: &str = "Umsetzung ist schon abgeschlossen.";

/// So lange wartet eine Station nach der Annahme ihres Vorgängers, bevor sie startet.
pub const START_DELAY: Duration = Duration::from_secs(10);

/// Stufe der eingehängten Station nach einem Review mit Befund.
const FIX_STAGE: &str = "Fix-Runde";
/// Stufe der Station, deren Modell und Skill die Fix-Runde übernimmt.
const BUILD_STAGE: &str = "Umsetzung";
/// Stufe der Station, deren Modell und Skill die Fix-Runde übernimmt, wenn die Phase keine
/// Umsetzung hat (die Abschluss-Phase nach dem Gesamt-Review).
const CLOSING_STAGE: &str = "Abschluss";
/// Modell und Skill der Fix-Runde, wenn die Phase weder Umsetzung noch Abschluss hat: nie die
/// Review-Stufe der meldenden Station.
const FALLBACK_FIX_MODEL: ModelId = ModelId::Sonnet;
const FALLBACK_FIX_SKILL: &str = "implement";
/// Höchstens so viele Fix-Runden je Phase; danach entscheidet der Benutzer.
const MAX_FIX_ROUNDS: usize = 2;
const FIX_BRIEF: &str = "Behebe die Befunde der vorigen Review-Station (siehe Vorgänger).";
const FIX_LIMIT_HINT: &str = "Zwei Fix-Runden sind durch; frag den Benutzer (🔴).";
const NOT_IN_IMPLEMENTATION: &str = "Diese Station gehört nicht zur Umsetzung.";
/// Die Antwort auf die Meldung einer Station (ADR 070).
pub const REPORTED_ANSWER: &str = "Gemeldet. Dein Master entscheidet, sobald dein Zug beendet ist.";
const ALREADY_DECIDED: &str = "Über diese Meldung ist inzwischen entschieden.";
/// Session vorhanden oder angenommen: Ihre Einstellungen gelten nicht mehr.
pub const STATION_BEGUN: &str = "Die Station hat schon begonnen: Typ, Modell, Denkaufwand, Zusatztext \
     und Skill sind festgeschrieben.";
/// Der Auftrag samt Änderungen ist mit dem Start festgeschrieben (ADR 061).
pub const BRIEF_BEGUN: &str =
    "brief: Die Station hat schon begonnen; ihr Auftrag ist festgeschrieben.";
const STATION_FINISHED: &str = "Die Station ist fertig: „Automatisch starten“, „Bei Fehler“ und \
     „Vorgänger dürfen“ sind nur lesbar.";
const OPTIONS_BEGUN: &str = "Die Station hat inzwischen begonnen oder ist fertig: „Automatisch \
     starten“ und „Vorgänger dürfen“ sind festgeschrieben.";
const UNKNOWN_BRIEF_CHANGE: &str = "Diese Änderung am Auftrag gibt es nicht.";
/// Die erste Nachricht nach einem Neustart wegen „Bei Fehler“ (ADR 061): dieselbe Session setzt fort.
pub const RESTART_MESSAGE: &str = "Der vorige Lauf dieser Station endete mit einem Fehler; der \
     Verwalter startet sie neu („Bei Fehler“). Setze die Arbeit fort und melde die Station mit dem \
     Werkzeug implementation_complete_station (Ergebnis und Notiz an deinen Master).";
const STATION_OF_USER: &str = "Diese Station erledigst du selbst.";
const AUTO_RESUME_FINISHED: &str =
    "Die Station ist fertig: „Automatisch fortsetzen“ ist nur lesbar.";

/// Countdowns und Startsperren der Stationen, dazu das Tor der globalen Warteschlange (`slots`,
/// ADR 068); liegt in der `SessionRegistry` (eigene Sperre, nie zusammen mit einer anderen gehalten).
#[derive(Default)]
pub struct Countdowns {
    next_token: u64,
    /// Station → (Marke, Ende in ms).
    running: HashMap<String, (u64, f64)>,
    /// Stationen, deren Session gerade angelegt oder neu gestartet wird.
    starting: HashSet<String>,
    /// Zahl der freigegebenen Ansprüche: Ändert sie sich zwischen dem Zählen der Sessions und dem
    /// Beanspruchen, ist die Zählung veraltet (`slots::Countdowns::pass`).
    releases: u64,
    /// Ereignisse, die den Master schon geweckt haben (`wake::decide`, ADR 070).
    pub(crate) woken: HashSet<String>,
    // Ab hier das Tor (ADR 068).
    /// Sessions, die gerade über das Tor starten (Zustellung, Fortsetzen, erste Nachricht).
    claims: HashSet<String>,
    /// Master unter „Außerhalb der Warteschlange“, die gerade über das Tor starten: Sie zählen nicht als
    /// belegt, sind aber beansprucht und starten nicht zweimal.
    outside_claims: HashSet<String>,
    /// Startende Station → ihre schon gebundene Session; die Session zählt dann nicht doppelt.
    bound: HashMap<String, String>,
    /// Umsetzungen, deren bereite Stationen in diesem Lauf der App warten dürfen.
    armed: HashSet<String>,
    /// Station → Umsetzung: Countdown per „Abbrechen“ angehalten; wartet erst nach dem nächsten
    /// Ereignis ihrer Umsetzung (`arm`) wieder.
    held: HashMap<String, String>,
    /// Sessions, deren Start aus der Warteschlange scheiterte: Der nächste Durchgang überspringt sie.
    skipped: HashSet<String>,
    /// Seit wann ein Wartender wartet (Schlüssel wie `slots::Waiter::key`), in ms.
    waiting_since: HashMap<String, f64>,
    /// Die Warteschlange des letzten Durchgangs.
    queue: slots::AgentQueue,
    /// Anbieter der beanspruchten Plätze (Station oder Session), gemerkt beim Beanspruchen: Eine Station
    /// hat vor ihrer Session keine eigene, die das Tor fragen könnte (`slots::ProviderGate`).
    slot_providers: HashMap<String, String>,
    /// Halt bei knappem Kontingent, gesetzt von `run_pass` vor jedem Durchgang (Taiga-Story 130).
    quota_hold: Option<crate::usage::QuotaHold>,
}

impl Countdowns {
    /// Ersetzt einen laufenden Countdown der Station und gibt die neue Marke zurück.
    pub fn begin(&mut self, station_id: &str, ends_at: f64) -> u64 {
        self.next_token += 1;
        self.running
            .insert(station_id.to_owned(), (self.next_token, ends_at));
        self.next_token
    }

    /// `true`, wenn der Countdown mit dieser Marke noch läuft; er ist danach beendet.
    pub fn take(&mut self, station_id: &str, token: u64) -> bool {
        if self
            .running
            .get(station_id)
            .is_some_and(|&(running_token, _): &(u64, f64)| running_token == token)
        {
            self.running.remove(station_id);
            return true;
        }
        false
    }

    pub fn cancel(&mut self, station_id: &str) -> bool {
        self.running.remove(station_id).is_some()
    }

    pub fn ends(&self) -> HashMap<String, f64> {
        self.running
            .iter()
            .map(|(station_id, &(_, ends_at)): (&String, &(u64, f64))| {
                (station_id.clone(), ends_at)
            })
            .collect()
    }

    /// Die Station startet gerade (`claim_start`), ihre Session ist noch nicht gebunden: Alle Sperren nach
    /// Zustand lesen `session_id` und hielten sie sonst für unbegonnen.
    pub fn is_starting(&self, station_id: &str) -> bool {
        self.starting.contains(station_id)
    }

    pub fn claim_start(&mut self, station_id: &str) -> bool {
        self.starting.insert(station_id.to_owned())
    }

    /// Wie `take`, und die Station gilt im selben Schritt als startend (`claim_start`): Dazwischen
    /// zählte sie sonst nicht als belegter Platz (ADR 068). `false`: Der Countdown galt nicht mehr
    /// oder die Station startet schon; dann ist nichts beansprucht.
    pub fn take_for_start(&mut self, station_id: &str, token: u64) -> bool {
        self.take(station_id, token) && self.claim_start(station_id)
    }

    pub fn release_start(&mut self, station_id: &str) {
        self.starting.remove(station_id);
        self.bound.remove(station_id);
        self.releases += 1;
    }

    pub fn releases(&self) -> u64 {
        self.releases
    }
}

/// Eine Station, wie Meldungen an den Agenten sie nennen: `<Kennung> · <Stufe>` (`station_label`).
#[derive(Debug, Clone)]
pub struct StationRef {
    /// Die Kennung der Station (ADR 061, Nachtrag 2026-11-22), nicht mehr der Lane-Schlüssel.
    pub phase_key: String,
    pub stage: String,
}

/// Was nach der Annahme einer Station kommt.
#[derive(Debug, Default)]
pub struct CompleteOutcome {
    /// Stationen, die danach starten (Countdown) oder bereitstehen.
    pub next: Vec<StationRef>,
    /// Nichts startet von selbst: Halt, Automatik aus oder eine Station des Benutzers ist dran.
    pub waits_for_user: bool,
    /// Bereite Stationen, die in der globalen Warteschlange auf einen freien Platz warten (ADR 068).
    pub queued: u32,
    pub is_finished: bool,
    pub hint: Option<String>,
    /// Nachfolger, deren Auftrag die Übergabenotiz geändert hat (Plan-Kennung, Art; ADR 061).
    pub handed: Vec<(String, BriefChangeKind)>,
    /// Eine Übergabenotiz kam mit, aber kein Nachfolger wartet.
    pub handoff_unused: bool,
    /// Stationen „durch dich“, die jetzt an der Reihe sind (`id`, Lane und Stufe; #136).
    pub for_user: Vec<(String, StationRef)>,
    /// Bereite Befehls-Stationen im Vorhaben eines laufenden Sprints, die der Master mit `release` annimmt
    /// (`id`, Lane und Stufe; Taiga 436).
    pub commands_for_release: Vec<(String, StationRef)>,
}

impl CompleteOutcome {
    /// Der Satz, den der Master als Antwort auf `accept` liest.
    pub fn text(&self) -> String {
        let mut text = String::from("Angenommen: Die Station ist fertig.");
        if self.is_finished {
            text.push_str(" Die Umsetzung ist fertig.");
        } else if self.next.is_empty() && self.queued > 0 {
            text.push_str(&format!(
                " Wartend auf einen freien Platz: {} Station(en); sie rücken selbst nach.",
                self.queued
            ));
        } else if self.waits_for_user || self.next.is_empty() {
            text.push_str(" Die Umsetzung wartet auf den Benutzer.");
        } else {
            let names: Vec<String> = self
                .next
                .iter()
                .map(|next: &StationRef| station_label(&next.phase_key, &next.stage))
                .collect();
            text.push_str(&format!(" Als Nächstes startet: {}.", names.join(", ")));
        }
        if !self.for_user.is_empty() {
            let names: Vec<String> = self
                .for_user
                .iter()
                .map(|(id, station): &(String, StationRef)| {
                    format!(
                        "{} (id {id})",
                        station_label(&station.phase_key, &station.stage)
                    )
                })
                .collect();
            text.push_str(&format!(
                " An der Reihe „durch dich“: {}; freigeben mit `release`.",
                names.join(", ")
            ));
        }
        if !self.commands_for_release.is_empty() {
            let names: Vec<String> = self
                .commands_for_release
                .iter()
                .map(|(id, station): &(String, StationRef)| {
                    format!(
                        "{} (id {id})",
                        station_label(&station.phase_key, &station.stage)
                    )
                })
                .collect();
            text.push_str(&format!(
                " An der Reihe als Befehl: {}; im Sprint freigeben mit `release`.",
                names.join(", ")
            ));
        }
        for (kind, label) in [
            (BriefChangeKind::Append, "Übergabenotiz ergänzt bei"),
            (BriefChangeKind::Replace, "Auftrag ersetzt bei"),
        ] {
            let ids: Vec<&str> = self
                .handed
                .iter()
                .filter(|(_, handed_kind): &&(String, BriefChangeKind)| *handed_kind == kind)
                .map(|(plan_id, _): &(String, BriefChangeKind)| plan_id.as_str())
                .collect();
            if !ids.is_empty() {
                text.push_str(&format!(" {label}: {}.", ids.join(", ")));
            }
        }
        if self.handoff_unused {
            text.push_str(" Kein Nachfolger wartet: Die Übergabenotiz ist nirgends angekommen.");
        }
        if let Some(hint) = &self.hint {
            text.push(' ');
            text.push_str(hint);
        }
        text
    }
}

/// Schickt die Umsetzung an die Oberfläche; ohne Fenster geht nichts verloren.
pub fn announce(app: &AppHandle, view: &ImplementationView) {
    let _ = app.emit(
        IMPLEMENTATION_CHANGED_EVENT,
        ImplementationChangedEvent {
            implementation: view.clone(),
        },
    );
}

/// Meldet der Oberfläche, dass die Umsetzung gelöscht ist.
pub fn announce_removed(app: &AppHandle, id: &str, project_id: Option<&str>) {
    let _ = app.emit(
        IMPLEMENTATION_REMOVED_EVENT,
        ImplementationRemovedEvent {
            id: id.to_owned(),
            project_id: project_id.map(str::to_owned),
        },
    );
}

/// „Erledigt“ des Benutzers für eine Station „durch dich“: nimmt sie ohne Meldung an, mit denselben
/// Schritten wie `accept_station` (Weiterplanen, Ende der Umsetzung weckt den Master). Läuft im
/// Tauri-Befehl, ohne dass eine Sperre gehalten wird: die Registry nimmt Datenbank-, Vorhaben- und
/// Session-Sperren selbst, nacheinander.
pub fn complete_station(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    result: &str,
    fix_needed: bool,
) -> Result<CompleteOutcome, CommandError> {
    complete_station_with_handoff(
        app,
        implementation_id,
        station_id,
        result,
        fix_needed,
        &Handoff::default(),
        Decider::User,
    )
}

/// Die Meldung einer Station an ihren Master (ADR 070, D2): prüft wie die frühere Fertigmeldung (Station
/// der eigenen Session, Umsetzung nicht abgebrochen, Station nicht angenommen, `handoff` gültig für die
/// Nachfolger von jetzt), speichert nur die Meldung samt Notiz und ersetzt eine frühere. Nichts wird
/// geplant und niemand geweckt: Das tut erst das Zugende der Station (`station_session_ended`) und die
/// Annahme.
pub fn report_station(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    report: &StoredReport,
    vars: &BTreeMap<String, String>,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let types = registry.agent_types()?;
    let (followups, _) = plan_completion_with_types(&view, station_id, report.fix_needed, &types)
        .map_err(CommandError::Implementation)?;
    let rows = registry.station_rows(implementation_id)?;
    handoff_changes(&rows, station_id, &followups, &report.handoff(), now_ms())
        .map_err(CommandError::Implementation)?;
    if !registry.store_report_with_vars(station_id, report, vars)? {
        return Err(CommandError::Implementation(
            "Diese Station ist schon angenommen.".to_owned(),
        ));
    }
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// Die Fix-Runde einer Annahme; von Hand als fertig markiert gibt es keine, auch nicht bei einer Meldung
/// mit `fix_needed`.
fn plan_finish(
    view: &ImplementationView,
    station_id: &str,
    fix_needed: bool,
    by_hand: bool,
    types: &[AgentType],
) -> Result<(Vec<StationRow>, Option<String>), String> {
    plan_completion_with_types(view, station_id, fix_needed && !by_hand, types)
}

const MARK_DONE_REFUSED: &str =
    "Als fertig markieren geht nur bei einer Station im Fehler oder in einer Pause ohne Zeitgeber.";

/// Darf der Benutzer die Station von Hand als fertig markieren (ADR 048)? Die eine Regel des Vertrags:
/// Umsetzung nicht abgebrochen; Station des Agenten, nicht angenommen; im Fehler ohne anstehenden Neustart
/// oder mit Startfehler, oder mit pausierter Session ohne scharfen Zeitgeber „Automatisch fortsetzen“ (der
/// zeigt `WaitsForQuota`, bei einer gemeldeten Station in `live`). Die Oberfläche spiegelt sie in
/// `markDone.ts`.
pub fn may_be_marked_done(view: &ImplementationView, station: &StationView) -> bool {
    if view.cancelled_at.is_some()
        || station.by_user
        || station.completed_at.is_some()
        || matches!(station.state, StationState::Done | StationState::Discarded)
    {
        return false;
    }
    let is_timer_armed = station.state == StationState::WaitsForQuota
        || station.live == Some(StationState::WaitsForQuota);
    let is_failed = (station.state == StationState::Error && !station.restarting)
        || station.start_error.is_some();
    is_failed || (station.pause.is_some() && !is_timer_armed)
}

/// Die Angaben eines Abschlusses: `by_hand` ist „Als fertig markieren“ (braucht keine Meldung, keine
/// Fix-Runde, weckt mit „Von Hand fertig“).
pub struct Finish {
    pub result: String,
    fix_needed: bool,
    handoff: Handoff,
    decider: Decider,
    by_hand: bool,
}

impl Finish {
    /// Prüft „Als fertig markieren“ und gibt den Abschluss mit dem getrimmten Ergebnis zurück. Außer bei
    /// einer unbekannten Station lehnt jeder Fall ohne die Regel mit dem Satz des Vertrags ab.
    pub fn marking(
        view: &ImplementationView,
        station_id: &str,
        result: &str,
    ) -> Result<Self, CommandError> {
        let (_, station) = station_in(view, station_id)?;
        if !may_be_marked_done(view, station) {
            return Err(CommandError::Implementation(MARK_DONE_REFUSED.to_owned()));
        }
        let result = result.trim();
        check_length("result", result, 1, MAX_STATION_RESULT_CHARS)
            .map_err(CommandError::Implementation)?;
        Ok(Self {
            result: result.to_owned(),
            fix_needed: false,
            handoff: Handoff::default(),
            decider: Decider::User,
            by_hand: true,
        })
    }

    /// Die Weck-Ereignisse dieses Abschlusses (ADR 070): die Wahl hängt nur an `by_hand` und dem Entscheider,
    /// kein Aufrufer reicht sie als Wert durch.
    pub fn wake_events(&self, station_id: &str, is_finished: bool) -> Vec<wake::WakeEvent> {
        wake::events_after_finish(
            station_id,
            is_finished,
            self.decider == Decider::Master,
            self.by_hand,
        )
    }
}

/// Der Benutzer markiert eine Station im Fehler oder in einer Pause ohne Zeitgeber von Hand als fertig:
/// wie eine Annahme ohne Meldung und ohne Fix-Runde, die Session bleibt, wie sie ist. Weckt den Master
/// einmal mit „Von Hand fertig“.
pub fn mark_station_done(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    result: &str,
) -> Result<CompleteOutcome, CommandError> {
    let view = app
        .state::<SessionRegistry>()
        .implementation_view(implementation_id)?;
    let finish = Finish::marking(&view, station_id, result)?;
    finish_station(app, implementation_id, station_id, &finish)
}

/// Der Master oder der Benutzer nimmt die Meldung an (ADR 070, D3): nur wenn die Station gemeldet und ihr
/// Zug beendet ist, und der Benutzer erst, wenn die Rückgaben des Masters verbraucht sind. Danach laufen die
/// Schritte der früheren Fertigmeldung mit der gespeicherten Meldung (Fix-Runde, Übergabe, Weiterplanen).
pub fn accept_station(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    decider: Decider,
) -> Result<CompleteOutcome, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    if view.cancelled_at.is_some() {
        return Err(CommandError::Implementation(format!(
            "{IS_CANCELLED} Es gibt nichts mehr zu entscheiden."
        )));
    }
    let (_, station) = station_in(&view, station_id)?;
    let rows = registry.station_rows(implementation_id)?;
    let row = stored_row(&rows, station_id)?;
    let report = stored_report(row);
    let has_turn_ended = reporting_session(station)
        .is_none_or(|session_id: &str| registry.station_turn_ended(session_id));
    if row.completed_at.is_some() {
        return Err(CommandError::Implementation(
            "Diese Station ist schon angenommen.".to_owned(),
        ));
    }
    if let Some(refusal) =
        master::accept_refusal(decider, report.is_some(), has_turn_ended, row.returns)
    {
        return Err(CommandError::Implementation(refusal));
    }
    let Some(report) = report else {
        return Err(CommandError::Implementation(
            master::NOT_REPORTED.to_owned(),
        ));
    };
    complete_station_with_handoff(
        app,
        implementation_id,
        station_id,
        &report.result,
        report.fix_needed,
        &report.handoff(),
        decider,
    )
}

/// Die Schritte der früheren Fertigmeldung (ADR 061), jetzt der Weg des Annehmens: Prüfen
/// (`plan_completion_with_types`), Übergabe (`handoff_changes`), Speichern in einer Transaktion,
/// Zeitgeber aus, Aufträge der Nachfolger ändern, Weiterplanen. Eine Station des Agenten braucht dazu
/// ihre Meldung (die Transaktion prüft sie noch einmal); „Erledigt“ einer Station des Benutzers nicht.
/// Hat der Benutzer die letzte Station angenommen, weckt das den Master (`wake::events_after_acceptance`).
/// Lehnt ein Nachfolger die Übergabenotiz ab, ist nichts angenommen.
pub fn complete_station_with_handoff(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    result: &str,
    fix_needed: bool,
    handoff: &Handoff,
    decider: Decider,
) -> Result<CompleteOutcome, CommandError> {
    let finish = Finish {
        result: result.to_owned(),
        fix_needed,
        handoff: handoff.clone(),
        decider,
        by_hand: false,
    };
    finish_station(app, implementation_id, station_id, &finish)
}

/// Braucht der Abschluss die gespeicherte Meldung? Eine Station des Agenten und eine Sprint-Station schon,
/// „Erledigt“ einer Station des Benutzers, eine Befehls-Station und „Als fertig markieren“ (`by_hand`)
/// nicht.
fn needs_report(by_hand: bool, not_agent: bool) -> bool {
    !by_hand && !not_agent
}

/// Die Session, die für die Station meldet und eine Rückgabe bekommt: ihre eigene, bei einer Sprint-Station
/// der Master ihres Kind-Vorhabens (ADR 084).
pub fn reporting_session(station: &StationView) -> Option<&str> {
    station.session_id.as_deref().or_else(|| {
        station
            .project
            .as_ref()
            .and_then(|project: &model::ProjectStation| project.child_master_session_id.as_deref())
    })
}

/// Eine Änderung des Auftrags eines Nachfolgers: (Station, Plan-Kennung, Änderung).
pub type HandoffChange = (String, String, BriefChange);

/// Der Teil des Abschlusses ohne `AppHandle`: Prüfen, Übergabe planen, Station annehmen und die
/// Nachfolger anhängen (eine Transaktion). Gibt die Fix-Runde, den Hinweis und die Änderungen der Aufträge
/// zurück.
pub fn store_finish(
    registry: &SessionRegistry,
    view: &ImplementationView,
    station_id: &str,
    finish: &Finish,
) -> Result<(Option<String>, Vec<HandoffChange>), CommandError> {
    let types = registry.agent_types()?;
    let (followups, hint) =
        plan_finish(view, station_id, finish.fix_needed, finish.by_hand, &types)
            .map_err(CommandError::Implementation)?;
    let rows = registry.station_rows(&view.id)?;
    let changes = handoff_changes(&rows, station_id, &followups, &finish.handoff, now_ms())
        .map_err(CommandError::Implementation)?;
    let needs_report = needs_report(
        finish.by_hand,
        find_station(view, station_id).is_some_and(|(_, station): (_, &StationView)| {
            !matches!(station.kind, StationKind::Agent | StationKind::Project)
        }),
    );
    if !registry.store_station_completion(station_id, &finish.result, &followups, needs_report)? {
        return Err(CommandError::Implementation(ALREADY_DECIDED.to_owned()));
    }
    Ok((hint, changes))
}

/// Der gemeinsame Weg von Annahme, „Erledigt“ und „Als fertig markieren“ (`Finish::by_hand`).
fn finish_station(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    finish: &Finish,
) -> Result<CompleteOutcome, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let (hint, changes) = store_finish(&registry, &view, station_id, finish)?;
    let station = find_station(&view, station_id).map(|(_, station)| station);
    // Eine angenommene Station setzt nicht fort (ADR 064): ihr Zeitgeber endet mit der Annahme.
    if let Some(station) = station
        && let Err(error) = switch_timer(app, station, false)
    {
        eprintln!("Zeitgeber der fertigen Station {station_id} nicht ausgeschaltet: {error}");
    }
    // Die Annahme gibt den Agenten frei, statt ihn bis zum Leerlauf-Reaper zu halten (ADR 074).
    if !finish.by_hand
        && let Some(session_id) = station.and_then(|station| station.session_id.as_deref())
        && let Err(error) = registry.release_agent(app, session_id)
    {
        eprintln!("Agent der angenommenen Station {station_id} nicht beendet: {error}");
    }
    let mut handed: Vec<(String, BriefChangeKind)> = Vec::new();
    for (target_id, plan_id, change) in changes {
        let kind = change.kind;
        // Ein Nachfolger, der seit der Prüfung begonnen hat, behält seinen Auftrag.
        let written =
            registry.edit_brief_changes(implementation_id, &target_id, |row: &StationRow| {
                amended_brief_changes(row, change)
            });
        if written.is_ok() && !handed.contains(&(plan_id.clone(), kind)) {
            handed.push((plan_id, kind));
        }
    }
    let mut outcome = after_completion(app, &registry, implementation_id)?;
    wake_master_after_acceptance(app, &view, station_id, finish, &outcome);
    outcome.hint = hint;
    outcome.handoff_unused = finish.handoff.note.is_some() && handed.is_empty();
    outcome.handed = handed;
    Ok(outcome)
}

fn stored_row<'a>(
    rows: &'a [StationRow],
    station_id: &str,
) -> Result<&'a StationRow, CommandError> {
    rows.iter()
        .find(|row: &&StationRow| row.id == station_id)
        .ok_or_else(|| CommandError::Implementation(NOT_IN_IMPLEMENTATION.to_owned()))
}

/// Die gespeicherte Meldung der Zeile; eine unlesbare zählt als keine.
fn stored_report(row: &StationRow) -> Option<StoredReport> {
    row.report
        .as_deref()
        .and_then(|json: &str| serde_json::from_str::<StoredReport>(json).ok())
}

/// Der Master gibt die Meldung zurück oder der Benutzer, wenn die Rückgaben verbraucht sind (ADR 070, D4):
/// löscht die Meldung, zählt `returns` hoch und stellt die Nachricht der Station zu; an eine Station mit Fehler
/// oder Abbruch geht sie über Neustart und Senden. Mit `subject` (der Master) kommt sie als Betreff mit
/// Referenz an (ADR 072). Gibt die Zahl der Rückgaben zurück.
pub fn return_station(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    subject: Option<&str>,
    message: &str,
    decider: Decider,
) -> Result<u32, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let returned = store_return_of(&registry, implementation_id, station_id, message, decider)?;
    let sent = registry.send_to_station(
        app,
        &returned.session_id,
        returned.master_session_id.as_deref(),
        subject,
        &returned.text,
    );
    announce(app, &registry.implementation_view(implementation_id)?);
    sent.map_err(|error: CommandError| {
        CommandError::Implementation(format!(
            "Die Rückgabe zählt, aber die Nachricht kam nicht an: {error}"
        ))
    })?;
    Ok(returned.returns)
}

/// Eine gezählte Rückgabe: an wen sie geht (bei einer Sprint-Station der Kind-Master), von welchem Master,
/// mit welchem Text, die wievielte.
#[derive(Debug)]
pub struct Returned {
    pub session_id: String,
    pub master_session_id: Option<String>,
    pub text: String,
    pub returns: u32,
}

/// Der Teil von `return_station` ohne `AppHandle`: prüft, löscht die Meldung und zählt die Rückgabe.
pub fn store_return_of(
    registry: &SessionRegistry,
    implementation_id: &str,
    station_id: &str,
    message: &str,
    decider: Decider,
) -> Result<Returned, CommandError> {
    let view = registry.implementation_view(implementation_id)?;
    if view.cancelled_at.is_some() {
        return Err(CommandError::Implementation(format!(
            "{IS_CANCELLED} Es gibt nichts mehr zu entscheiden."
        )));
    }
    let (_, station) = station_in(&view, station_id)?;
    let rows = registry.station_rows(implementation_id)?;
    let row = stored_row(&rows, station_id)?;
    if row.completed_at.is_some() {
        return Err(CommandError::Implementation(
            "Diese Station ist schon angenommen.".to_owned(),
        ));
    }
    if let Some(refusal) =
        master::return_refusal(decider, row.report.is_some(), row.returns, message)
    {
        return Err(CommandError::Implementation(refusal));
    }
    check_length("message", message.trim(), 1, MAX_RETURN_CHARS)
        .map_err(CommandError::Implementation)?;
    let Some(session_id) = reporting_session(station).map(str::to_owned) else {
        return Err(CommandError::Implementation(
            master::NOT_REPORTED.to_owned(),
        ));
    };
    if !registry.store_return(station_id, row.returns)? {
        return Err(CommandError::Implementation(ALREADY_DECIDED.to_owned()));
    }
    Ok(Returned {
        session_id,
        master_session_id: view.master_session_id.clone(),
        text: return_text(decider, message),
        returns: row.returns + 1,
    })
}

/// Der Text, den die Station zur Rückgabe liest.
fn return_text(decider: Decider, message: &str) -> String {
    let from = match decider {
        Decider::Master => "Dein Master",
        Decider::User => "Der Benutzer",
    };
    format!(
        "{from} gibt deine Meldung zurück: {} Arbeite weiter und melde die Station danach erneut \
         mit dem Werkzeug implementation_complete_station.",
        message.trim()
    )
}

/// Der Benutzer bestimmt einen neuen Master (ADR 070, D11): dasselbe Vorhaben, keine Station. Der neue Master
/// bekommt eine Nachricht mit der Umsetzung und den offenen Meldungen.
pub fn set_master(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
) -> Result<ImplementationView, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    registry.store_master(implementation_id, view.home(), session_id)?;
    let view = registry.implementation_view(implementation_id)?;
    announce(app, &view);
    let text = wake::new_master_message(&view.name, &open_reports(&view));
    let thread_app = app.clone();
    let session_id = session_id.to_owned();
    let spawned = std::thread::Builder::new()
        .name("implementation-wake".to_owned())
        .spawn(move || {
            thread_app
                .state::<SessionRegistry>()
                .tell_master(&thread_app, &session_id, &text);
        });
    if let Err(error) = spawned {
        eprintln!("Neuer Master der Umsetzung nicht benachrichtigt: {error}");
    }
    Ok(view)
}

/// Die offenen Meldungen (`id`, Kennung, Stufe, Betreff) für die Nachricht an einen neuen Master.
pub fn open_reports(view: &ImplementationView) -> Vec<(String, String, String, String)> {
    view.phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter().map(move |station| (phase, station)))
        .filter(|(_, station): &(&PhaseView, &StationView)| {
            station.completed_at.is_none() && station.report.is_some()
        })
        .map(|(_, station): (&PhaseView, &StationView)| {
            let subject = station
                .report
                .as_ref()
                .map(|report: &StationReport| report.result.clone())
                .unwrap_or_default();
            (
                station.id.clone(),
                station.plan_id.clone(),
                station.stage.clone(),
                subject,
            )
        })
        .collect()
}

/// Die Änderungen am Auftrag, die eine Übergabenotiz bewirkt (ADR 061, Werkzeuge): `note` ergänzt jeden
/// wartenden Nachfolger der meldenden Station (`after` nennt sie, keine Session, nicht fertig), ein
/// Eintrag in `replace` ersetzt den Auftrag dieses einen davor. Hängt die Meldung eine Fix-Runde ein
/// (`followups`), ist sie der einzige Nachfolger. Geprüft wie beim Schreiben (`amended_brief_changes`);
/// der erste abgelehnte Satz ist der Fehler. Gibt (Station, Plan-Kennung, Änderung) in Schreibreihenfolge
/// zurück.
pub fn handoff_changes(
    rows: &[StationRow],
    station_id: &str,
    followups: &[StationRow],
    handoff: &Handoff,
    at: f64,
) -> Result<Vec<(String, String, BriefChange)>, String> {
    if handoff.note.is_none() && handoff.replace.is_empty() {
        return Ok(Vec::new());
    }
    let reporting = rows
        .iter()
        .find(|row: &&StationRow| row.id == station_id)
        .ok_or_else(|| NOT_IN_IMPLEMENTATION.to_owned())?;
    let targets: Vec<&StationRow> = match followups.first() {
        Some(fix_round) => vec![fix_round],
        None => rows
            .iter()
            .filter(|row: &&StationRow| {
                row.session_id.is_none()
                    && row.completed_at.is_none()
                    && row.after.contains(&reporting.plan_id)
            })
            .collect(),
    };
    for (index, (plan_id, _)) in handoff.replace.iter().enumerate() {
        let plan_id = plan_id.trim();
        if !targets
            .iter()
            .any(|target: &&StationRow| target.plan_id == plan_id)
        {
            return Err(format!(
                "handoff.replace[{index}].id: „{plan_id}“ ist kein wartender Nachfolger dieser Station."
            ));
        }
    }
    let mut planned: Vec<(String, String, BriefChange)> = Vec::new();
    for target in targets {
        let replacements = handoff
            .replace
            .iter()
            .filter(|(plan_id, _): &&(String, String)| plan_id.trim() == target.plan_id)
            .map(|(_, text): &(String, String)| (BriefChangeKind::Replace, text));
        let note = handoff
            .note
            .iter()
            .map(|text: &String| (BriefChangeKind::Append, text));
        let mut row = target.clone();
        for (kind, text) in replacements.chain(note) {
            let change = BriefChange {
                id: uuid::Uuid::new_v4().to_string(),
                kind,
                text: text.clone(),
                source_station_id: station_id.to_owned(),
                at,
            };
            row.brief_changes = amended_brief_changes(&row, change.clone())?;
            planned.push((target.id.clone(), target.plan_id.clone(), change));
        }
    }
    Ok(planned)
}

/// Prüft die Meldung (und beim Annehmen noch einmal) und liefert die Stationen, die dahinter einzuhängen sind (Fix-Runde und
/// zweites Review), sowie den Hinweis an den Agenten, wenn die Fix-Runden erschöpft sind. Ohne
/// Agententypen; der Betrieb ruft `plan_completion_with_types`.
pub fn plan_completion(
    view: &ImplementationView,
    station_id: &str,
    fix_needed: bool,
) -> Result<(Vec<StationRow>, Option<String>), String> {
    plan_completion_with_types(view, station_id, fix_needed, &[])
}

/// Wie `plan_completion`; führt ein Typ die Fix-Runde, schlägt er den Rückfall (ADR 060).
pub fn plan_completion_with_types(
    view: &ImplementationView,
    station_id: &str,
    fix_needed: bool,
    types: &[AgentType],
) -> Result<(Vec<StationRow>, Option<String>), String> {
    if view.cancelled_at.is_some() {
        return Err(format!("{IS_CANCELLED} Es gibt nichts mehr zu melden."));
    }
    let (phase, station) =
        find_station(view, station_id).ok_or_else(|| NOT_IN_IMPLEMENTATION.to_owned())?;
    if station.state == StationState::Done {
        return Err("Diese Station ist schon angenommen.".to_owned());
    }
    // Eine Sprint-Station bekommt keine Fix-Runde (ADR 084): Im Sprint gibt es nur Vorhaben und Stationen
    // „durch dich“; der Sprint-Master gibt stattdessen zurück.
    if !fix_needed || station.kind == StationKind::Project {
        return Ok((Vec::new(), None));
    }
    if fix_rounds(phase) < MAX_FIX_ROUNDS {
        let mut rows = fix_stations(phase, station, types);
        chain_followups(view, phase, station, &mut rows);
        return Ok((rows, None));
    }
    Ok((Vec::new(), Some(FIX_LIMIT_HINT.to_owned())))
}

/// Sessions der Stationen mit Fehler, auch wenn ein Halt ihren Neustart gerade verbietet. Eine gemeldete
/// Station zeigt `Reported` statt `Error`, ihre Session kann trotzdem im Fehler enden; den Merker zu
/// löschen schadet bei einer Session ohne Fehler nicht.
pub fn errored_sessions(view: &ImplementationView) -> Vec<String> {
    view.phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.state == StationState::Error || station.report.is_some()
        })
        .filter_map(|station: &StationView| station.session_id.clone())
        .collect()
}

/// „Anhalten nach dieser Session“ greift (ADR 061): Der Halt ist eingelöst und nichts startet mehr,
/// auch kein Neustart nach Fehler. Sonst startete ihn der Haken am Ende dieser Session, nachdem der Halt
/// gelöscht ist.
pub fn consume_halt(
    registry: &SessionRegistry,
    view: &ImplementationView,
    finished_at: Option<f64>,
) -> Result<(), CommandError> {
    registry.forget_fresh_errors(&errored_sessions(view));
    registry.store_implementation_flags(&view.id, false, false, finished_at)
}

/// Stellt nach einer Annahme fest, was kommt: Ende, Halt oder die nächsten Stationen.
fn after_completion(
    app: &AppHandle,
    registry: &SessionRegistry,
    implementation_id: &str,
) -> Result<CompleteOutcome, CommandError> {
    let view = registry.implementation_view(implementation_id)?;
    let mut outcome = CompleteOutcome::default();
    if view.stations_done == view.stations_total {
        registry.store_implementation_flags(
            implementation_id,
            view.auto_start,
            false,
            Some(now_ms()),
        )?;
        outcome.is_finished = true;
        // Steht der Master im Compact, braucht er ihn nicht mehr (ADR 070, Nachtrag).
        registry.end_compact_of_implementation(app, implementation_id);
        // Der Plan eines Sprints ist fertig: „Sprint fertig“ an seinen Master (ADR 084, F6).
        registry.finish_sprint_of(app, &registry.implementation_view(implementation_id)?);
    } else if view.stop_after_current {
        consume_halt(registry, &view, None)?;
        outcome.waits_for_user = true;
    } else if is_automatic(&view) {
        outcome.next = start::schedule_ready(app, implementation_id)?;
        outcome.queued = registry.implementation_view(implementation_id)?.queued;
        outcome.waits_for_user = outcome.next.is_empty() && outcome.queued == 0;
    } else {
        outcome.waits_for_user = true;
    }
    let view = registry.implementation_view(implementation_id)?;
    if !outcome.is_finished {
        outcome.for_user = due_for_user(&view);
        outcome.commands_for_release = registry.commands_for_release(&view);
    }
    announce(app, &view);
    Ok(outcome)
}

/// Verwerfen (Taiga 426): Macht es die Umsetzung fertig, weil keine nicht verworfene Station mehr offen ist,
/// läuft `after_completion` wie nach der letzten Annahme, und der Master bekommt „Fertig“; im Sprint weckt
/// allein „Sprint fertig“. `view` ist die Ansicht vor der Änderung, `discarded` die `id` der verworfenen
/// Stationen. `true`: Die Umsetzung ist fertig.
fn finish_after_discarding(
    app: &AppHandle,
    view: &ImplementationView,
    discarded: &[String],
) -> Result<bool, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let fresh = registry.implementation_view(&view.id)?;
    if discarded.is_empty() || fresh.stations_done != fresh.stations_total {
        return Ok(false);
    }
    let outcome = after_completion(app, &registry, &view.id)?;
    let last = discarded
        .last()
        .and_then(|station_id: &String| find_station(view, station_id));
    if let Some((_, station)) = last {
        let text = wake::discarded_result(station.start_error.as_deref());
        wake_master_finished(app, view, station, text, outcome.is_finished);
    }
    Ok(outcome.is_finished)
}

/// „Fertig“ an den Master, wenn die Umsetzung ohne seine Entscheidung über das Werkzeug fertig wurde
/// (`wake::events_after_own_finish`); `text` ist das Ergebnis der letzten Station.
fn wake_master_finished(
    app: &AppHandle,
    view: &ImplementationView,
    station: &StationView,
    text: String,
    is_finished: bool,
) {
    let events = wake::events_after_own_finish(&station.id, is_finished, view.sprint_id.is_some());
    if events.is_empty() {
        return;
    }
    let facts = wake::WakeFacts {
        implementation: view.name.clone(),
        lane: station.plan_id.clone(),
        stage: station.stage.clone(),
        text,
        note: String::new(),
    };
    spawn_wake(app, &view.id, events, facts);
}

/// Die selbsttätige Annahme einer Befehls- oder Nachricht-Station (`Decider::Master`, kein Werkzeug antwortet)
/// hat die Umsetzung fertig gemacht: Der Master bekommt „Fertig“, außerhalb eines Sprints.
pub(super) fn wake_master_after_own_acceptance(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    outcome: &CompleteOutcome,
) {
    if !outcome.is_finished {
        return;
    }
    let Ok(view) = app
        .state::<SessionRegistry>()
        .implementation_view(implementation_id)
    else {
        return;
    };
    if let Some((_, station)) = find_station(&view, station_id) {
        let text = station.result.clone().unwrap_or_default();
        wake_master_finished(app, &view, station, text, true);
    }
}

/// Master wecken (ADR 070), Ende der Umsetzung: Hat der Benutzer die letzte Station angenommen, geht eine
/// Nachricht an den Master. Im eigenen Thread, denn die Zustellung kann einen Agenten starten. `view` ist
/// die Ansicht vor der Annahme, daher findet sich die Station noch.
fn wake_master_after_acceptance(
    app: &AppHandle,
    view: &ImplementationView,
    station_id: &str,
    finish: &Finish,
    outcome: &CompleteOutcome,
) {
    let mut events = finish.wake_events(station_id, outcome.is_finished);
    // Am Ende des Plans eines Sprints weckt allein „Sprint fertig“ (ADR 084, F6), nicht noch „Umsetzung fertig“.
    if view.sprint_id.is_some() {
        events.retain(|event: &wake::WakeEvent| !matches!(event, wake::WakeEvent::Finished { .. }));
    }
    let Some((_, station)) = find_station(view, station_id) else {
        return;
    };
    if events.is_empty() {
        return;
    }
    let facts = wake::WakeFacts {
        implementation: view.name.clone(),
        lane: station.plan_id.clone(),
        stage: station.stage.clone(),
        text: finish.result.clone(),
        note: String::new(),
    };
    spawn_wake(app, &view.id, events, facts);
}

/// Legt die Weck-Nachrichten im eigenen Thread zu (`implementation-wake`).
fn spawn_wake(
    app: &AppHandle,
    implementation_id: &str,
    events: Vec<wake::WakeEvent>,
    facts: wake::WakeFacts,
) {
    let implementation_id = implementation_id.to_owned();
    let thread_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("implementation-wake".to_owned())
        .spawn(move || {
            let registry = thread_app.state::<SessionRegistry>();
            for event in &events {
                registry.wake_master(&thread_app, &implementation_id, event, &facts);
            }
        });
    if let Err(error) = spawned {
        eprintln!("Master der Umsetzung nicht geweckt: {error}");
    }
}

/// Master wecken, Rückfrage (ADR 061, 070): Die Session einer Station hat eine Frage gestellt. Gilt nur,
/// solange die Station noch fragt; eine schon beantwortete Frage meldet nichts mehr.
pub fn wake_master_of_question(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
    request_id: &str,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let asking = view
        .phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter().map(move |station| (phase, station)))
        .find(|(_, station): &(&PhaseView, &StationView)| {
            station.session_id.as_deref() == Some(session_id)
        })
        .filter(|(_, station): &(&PhaseView, &StationView)| station.state == StationState::Asking);
    let Some((_, station)) = asking else {
        return Ok(());
    };
    registry.wake_master(
        app,
        implementation_id,
        &wake::WakeEvent::Asking {
            station_id: station.id.clone(),
            request_id: request_id.to_owned(),
        },
        &wake::WakeFacts {
            implementation: view.name.clone(),
            lane: station.plan_id.clone(),
            stage: station.stage.clone(),
            text: station.question.clone().unwrap_or_default(),
            note: String::new(),
        },
    );
    Ok(())
}

/// Master wecken, Zugende (ADR 070, D7): Die Session einer Station hat ihren Zug beendet. Nur ein wirklich
/// beendeter Zug weckt (nicht Pause, wartendes Skript oder Subagent, anstehender Neustart nach „Bei Fehler“,
/// nicht nach der Annahme): eine Meldung, eine Antwort ohne Meldung oder ein Fehler, je Zug genau einmal.
/// Mit `at_start` (Weckdurchgang beim App-Start) weckt auch eine pausierte gemeldete Station ohne scharfen
/// Zeitgeber, mit „Unterbrochen“ (`wake::event_on_start`).
fn wake_master_after_turn(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
    at_start: bool,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    if let Some((event, facts)) = turn_end_wake(&registry, implementation_id, session_id, at_start)?
    {
        registry.wake_master(app, implementation_id, &event, &facts);
    }
    Ok(())
}

/// Der Teil von `wake_master_after_turn` ohne `AppHandle`: das Ereignis dieses Zugendes samt Fakten, oder
/// keines.
pub fn turn_end_wake(
    registry: &SessionRegistry,
    implementation_id: &str,
    session_id: &str,
    at_start: bool,
) -> Result<Option<(wake::WakeEvent, wake::WakeFacts)>, CommandError> {
    let view = registry.implementation_view(implementation_id)?;
    let found = view
        .phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter().map(move |station| (phase, station)))
        .find(|(_, station): &(&PhaseView, &StationView)| {
            reporting_session(station) == Some(session_id)
        });
    let (Some((_, station)), Some(turn)) = (found, registry.station_turn(session_id)) else {
        return Ok(None);
    };
    let outcome = match (&station.report, turn.status) {
        (Some(report), _) => wake::Outcome::Reported {
            fix_needed: report.fix_needed,
        },
        (None, SessionStatus::Error) => wake::Outcome::Failed { stopped: false },
        (None, SessionStatus::Cancelled) => wake::Outcome::Failed { stopped: true },
        (None, _) => wake::Outcome::Silent,
    };
    if !project_station::wakes_after_turn(station.kind, outcome) {
        return Ok(None);
    }
    let session = format!(
        "Session #{}, ID {session_id}",
        registry.session_number(session_id)
    );
    let facts = wake::TurnEnd {
        station_id: &station.id,
        session: &session,
        has_ended: turn.has_ended,
        is_restarting: station.restarting,
        is_accepted: station.completed_at.is_some(),
        outcome,
        returns: station.returns,
        turn: project_station::wake_marker(station, turn.marker),
    };
    let event = if at_start {
        wake::event_on_start(
            &facts,
            turn.status == SessionStatus::Paused,
            turn.is_timer_armed,
        )
    } else {
        wake::event_after_turn(&facts)
    };
    let Some(event) = event else {
        return Ok(None);
    };
    let text = match (&station.report, outcome) {
        (Some(report), _) => report.result.clone(),
        (None, wake::Outcome::Silent) => wake::end_of(&registry.last_answer_of(session_id)),
        (None, _) => String::new(),
    };
    let facts = wake::WakeFacts {
        implementation: view.name.clone(),
        lane: station.plan_id.clone(),
        stage: station.stage.clone(),
        text,
        note: station
            .report
            .as_ref()
            .map(|report: &StationReport| report.note.clone())
            .unwrap_or_default(),
    };
    Ok(Some((event, facts)))
}

/// Sessions der gemeldeten, noch nicht angenommenen Stationen laufender Umsetzungen (ADR 070).
pub fn reported_sessions(views: &[ImplementationView]) -> Vec<(String, String)> {
    views
        .iter()
        .filter(|view: &&ImplementationView| {
            view.cancelled_at.is_none() && view.finished_at.is_none()
        })
        .flat_map(|view: &ImplementationView| {
            view.phases
                .iter()
                .flat_map(|phase: &PhaseView| phase.stations.iter())
                .filter(|station: &&StationView| {
                    station.report.is_some() && station.completed_at.is_none()
                })
                .filter_map(|station: &StationView| {
                    reporting_session(station)
                        .map(|session_id: &str| (view.id.clone(), session_id.to_owned()))
                })
        })
        .collect()
}

/// Weckdurchgang beim App-Start: Die Wecker leben nur im Speicher, ein Neustart zwischen Meldung und
/// Zugende ließe die Meldung sonst liegen. Jede gemeldete Station mit beendetem Zug weckt ihren Master
/// mit „Gemeldet“, jede pausierte ohne scharfen Zeitgeber mit „Unterbrochen“ (`wake_master_after_turn`
/// mit `at_start` prüft den Zug und den Schlüssel). Im eigenen Thread: Die Zustellung kann
/// einen Agenten starten.
pub fn wake_reported_on_start(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("implementation-wake-start".to_owned())
        .spawn(move || {
            let Ok(views) = app.state::<SessionRegistry>().implementation_views() else {
                return;
            };
            for (implementation_id, session_id) in reported_sessions(&views) {
                if let Err(error) =
                    wake_master_after_turn(&app, &implementation_id, &session_id, true)
                {
                    eprintln!("Master nach dem App-Start nicht geweckt: {error}");
                }
            }
        });
    if let Err(error) = spawned {
        eprintln!("Weckdurchgang nach dem App-Start nicht gestartet: {error}");
    }
}

/// Neuer Haken (ADR 061, 070): Die Session einer Station endet mit Fehler, Abbruch, Rückfrage oder ohne
/// Meldung. Ihr Platz ist frei (ADR 068), ein Durchgang läuft: Er startet sie nach „Bei Fehler“
/// neu und lässt die globale Warteschlange nachrücken. Eine neue Kontingent-Pause schaltet zuerst den
/// Zeitgeber von „Automatisch fortsetzen“ scharf (ADR 064); einen Platz belegt sie nie (ADR 068,
/// Nachtrag 2026-11-24).
/// Zuletzt weckt das Zugende den Master.
pub fn station_session_ended(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
) -> Result<(), CommandError> {
    if let Err(error) = arm_new_quota_pause(app, implementation_id, session_id) {
        eprintln!("Zeitgeber nach der Kontingent-Pause nicht scharf geschaltet: {error}");
    }
    let registry = app.state::<SessionRegistry>();
    wake_then_schedule(
        || wake_master_after_turn(app, implementation_id, session_id, false),
        || {
            registry
                .implementation_view(implementation_id)
                .and_then(|view: ImplementationView| {
                    if resumes_queue(&view) {
                        start::schedule_ready(app, implementation_id)
                            .map(|_next: Vec<StationRef>| ())
                    } else {
                        start::refill(app);
                        Ok(())
                    }
                })
        },
    )
}

/// Am Zugende einer Station: erst den Master wecken, dann den Durchgang planen (Taiga 424). Die
/// Weck-Nachricht liegt so schon in der Warteschlange, wenn der Durchgang den frei gewordenen Platz
/// vergibt; unter „Vorrang vor allen“ bekommt ihn der Master. Beide laufen auch, wenn der andere
/// scheitert; ein Fehler des Planens geht dem des Weckens vor.
fn wake_then_schedule(
    wake: impl FnOnce() -> Result<(), CommandError>,
    schedule: impl FnOnce() -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    let woken = wake();
    schedule().and(woken)
}

/// Die Session einer Station pausiert neu am Kontingent: Sperren nacheinander, nie zugleich — erst die
/// Session kurz (Begründung der Pause), dann die Datenbank ohne Session-Sperre (wirksamer Wert, ob die
/// Station offen ist), zuletzt `set_auto_resume` mit eigener Session-Sperre. Eine Nachricht des
/// Benutzers dazwischen räumt die Begründung; dann ist das Scharfschalten ein Fehler, den der Haken
/// nur loggt: Die Warteschlange plant danach trotzdem.
fn arm_new_quota_pause(
    app: &AppHandle,
    implementation_id: &str,
    session_id: &str,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let Some(resets_at) = registry.unarmed_quota_pause(session_id) else {
        return Ok(());
    };
    let view = registry.implementation_view(implementation_id)?;
    if !arms_quota_pause(&view, session_id, resets_at, now_ms()) {
        return Ok(());
    }
    match registry.set_auto_resume(app, session_id, true) {
        Ok(()) | Err(CommandError::AutoResumeUnavailable(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Der Zeitgeber einer Station ging ohne neuen Status aus („Automatisch fortsetzen“ aus, Senden
/// gescheitert, ADR 064): Ihr Platz ist frei (ADR 068), die globale Warteschlange rückt nach. Ruft den
/// Haken `station_session_ended` bewusst nicht, der schaltete sonst wieder scharf.
pub fn station_disarmed(app: &AppHandle, implementation_id: &str) -> Result<(), CommandError> {
    let view = app
        .state::<SessionRegistry>()
        .implementation_view(implementation_id)?;
    if resumes_queue(&view) {
        start::schedule_ready(app, implementation_id)?;
    } else {
        start::refill(app);
    }
    Ok(())
}

/// Schaltet eine neue Kontingent-Pause den Zeitgeber scharf (ADR 064): nur wenn „Automatisch
/// fortsetzen“ wirksam an ist und die Rücksetzzeit bekannt ist und in der Zukunft liegt. Ein Ziel in der
/// Vergangenheit feuerte sofort und liefe gleich wieder ins Kontingent: Schleife.
pub fn continues_after_quota(effective: bool, resets_at_ms: Option<f64>, now_ms: f64) -> bool {
    effective && resets_at_ms.is_some_and(|resets_at: f64| resets_at > now_ms)
}

/// `continues_after_quota` für eine Station: eine angenommene schaltet nie scharf.
pub fn arms_on_new_pause(station: &StationView, resets_at_ms: f64, now_ms: f64) -> bool {
    station.completed_at.is_none()
        && continues_after_quota(station.resumes_automatically, Some(resets_at_ms), now_ms)
}

/// Eine abgebrochene Umsetzung und eine mit offener Anfrage zum Abbrechen schalten keinen Zeitgeber
/// scharf (ADR 066): Der Agent arbeitete sonst nach dem Zurücksetzen des Kontingents weiter.
pub fn may_arm(view: &ImplementationView) -> bool {
    start::is_held(view).is_none()
}

/// `arms_on_new_pause` für die Station der Session, wenn die Umsetzung scharf schalten darf.
pub fn arms_quota_pause(
    view: &ImplementationView,
    session_id: &str,
    resets_at_ms: f64,
    now_ms: f64,
) -> bool {
    may_arm(view)
        && view
            .phases
            .iter()
            .flat_map(|phase: &PhaseView| phase.stations.iter())
            .find(|station: &&StationView| station.session_id.as_deref() == Some(session_id))
            .is_some_and(|station: &StationView| arms_on_new_pause(station, resets_at_ms, now_ms))
}

/// „Automatisch fortsetzen“ der Umsetzung (ADR 064): schreibt den Wert, setzt alle nicht fertigen
/// Stationen auf „wie die Umsetzung“ und schaltet die Zeitgeber ihrer pausierten Sessions ohne
/// Zukunftsprüfung (ein vergangenes Ziel feuert sofort, wie die Karte im Chat).
pub fn set_auto_resume(
    app: &AppHandle,
    implementation_id: &str,
    enabled: bool,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    registry.implementation_view(implementation_id)?;
    registry.store_auto_resume(implementation_id, enabled)?;
    let view = registry.implementation_view(implementation_id)?;
    for station in view
        .phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.completed_at.is_none() && station.state != StationState::Discarded
        })
    {
        switch_timer(
            app,
            station,
            station.resumes_automatically && may_arm(&view),
        )?;
    }
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// „Automatisch fortsetzen“ einer Station (ADR 064), `None` = wie die Umsetzung; bis die Station fertig
/// ist, auch mit Session. Schaltet den Zeitgeber ihrer pausierten Session nach dem wirksamen Wert.
pub fn set_station_auto_resume(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    value: Option<bool>,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let (_, station) = station_in(&view, station_id)?;
    if station.by_user {
        return Err(CommandError::Implementation(STATION_OF_USER.to_owned()));
    }
    if station.completed_at.is_some() || !registry.store_station_auto_resume(station_id, value)? {
        return Err(CommandError::Implementation(
            AUTO_RESUME_FINISHED.to_owned(),
        ));
    }
    let view = registry.implementation_view(implementation_id)?;
    let (_, station) = station_in(&view, station_id)?;
    switch_timer(
        app,
        station,
        station.resumes_automatically && may_arm(&view),
    )?;
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// Die Karte im Chat (`session_set_auto_resume`) einer Station: Nach dem Schalten der Session
/// schreibt sie den Wert der Station, solange die Station nicht fertig ist (ADR 064); eine Session
/// außerhalb einer Umsetzung bleibt wie bisher.
pub fn set_session_auto_resume(
    app: &AppHandle,
    session_id: &str,
    enabled: bool,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    registry.set_auto_resume(app, session_id, enabled)?;
    let Some((implementation_id, station_id)) = registry.station_of_session(session_id)? else {
        return Ok(());
    };
    if registry.store_station_auto_resume(&station_id, Some(enabled))? {
        announce(app, &registry.implementation_view(&implementation_id)?);
    }
    Ok(())
}

/// Schaltet den Zeitgeber der Session einer Station; ohne Session, ohne Kontingent-Pause oder mit
/// verschwundener Session bleibt alles, wie es ist.
fn switch_timer(app: &AppHandle, station: &StationView, enabled: bool) -> Result<(), CommandError> {
    let Some(session_id) = &station.session_id else {
        return Ok(());
    };
    match app
        .state::<SessionRegistry>()
        .set_auto_resume(app, session_id, enabled)
    {
        Ok(()) | Err(CommandError::AutoResumeUnavailable(_) | CommandError::SessionNotFound(_)) => {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// Startet irgendeine Station von selbst: die Automatik der Umsetzung oder „Automatisch starten“ einer
/// Station (ADR 061).
pub fn is_automatic(view: &ImplementationView) -> bool {
    view.auto_start
        || view
            .phases
            .iter()
            .flat_map(|phase: &PhaseView| phase.stations.iter())
            .any(|station: &StationView| station.auto_start == Some(true))
}

/// Hat der Benutzer die Umsetzung begonnen: Eine Station hat begonnen (`changes::station_is_begun`),
/// auch eine ohne Session. Vorher startet nichts von selbst.
pub fn has_begun(view: &ImplementationView) -> bool {
    view.phases.iter().any(changes::is_begun)
}

/// Plant eine Änderung am Plan (Delta, Plan-Änderung, Kanten) neu: Die Umsetzung hat begonnen und die
/// Automatik ist an, kein Halt, nicht beendet.
pub fn replans_after_plan_change(view: &ImplementationView) -> bool {
    has_begun(view) && is_automatic(view) && !view.stop_after_current && view.finished_at.is_none()
}

/// Eine Änderung am Plan scheiterte, nachdem sie Countdowns beendet hatte: Die Stationen stehen auf
/// „bereit“, und ohne dieses Planen bliebe die Umsetzung trotz Automatik stehen, bis ein anderes Ereignis
/// kommt (ADR 061).
pub fn replan_after_failed_change(app: &AppHandle, implementation_id: &str) {
    let Ok(view) = app
        .state::<SessionRegistry>()
        .implementation_view(implementation_id)
    else {
        return;
    };
    if !replans_after_plan_change(&view) {
        // Die Plätze der beendeten Countdowns gehen trotzdem an die Warteschlange (ADR 068).
        start::refill(app);
    } else if let Err(error) = start::schedule_ready(app, implementation_id) {
        eprintln!("Warteschlange nach gescheiterter Änderung nicht neu geplant: {error}");
    }
}

/// Darf ein Ereignis außerhalb der Annahme die bereiten Stationen dieser Umsetzung in die globale
/// Warteschlange nehmen (ADR 068): Automatik, ohne Halt, solange die Umsetzung läuft. Sonst rückt nur
/// die Warteschlange der übrigen nach (`start::refill`).
pub fn resumes_queue(view: &ImplementationView) -> bool {
    is_automatic(view) && !view.stop_after_current && view.finished_at.is_none()
}

/// Ein Schalter der Automatik geht aus (Umsetzung oder Station): Der beendete Countdown gibt seinen
/// Platz frei, und eine Station mit eigenem „an“ rückt nach (ADR 061); ohne sie rückt nur die
/// Warteschlange der übrigen Umsetzungen nach.
pub fn refills_after_switch_off(view: &ImplementationView) -> bool {
    has_begun(view) && resumes_queue(view)
}

/// Was nach dem Umschalten von „Automatisch starten“ der Umsetzung in die Warteschlange geht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchEffect {
    /// Die bereiten Stationen dieser Umsetzung warten (`start::schedule_ready`, schaltet sie scharf).
    Schedule,
    /// Nur die Warteschlange der übrigen rückt nach (`start::refill`).
    Refill,
    /// Nichts: Die Umsetzung hat nicht begonnen, und der Schalter allein startet sie nicht (#51).
    Nothing,
}

/// Der Schalter allein beginnt keine Umsetzung (ADR 061, Nachtrag zu #51): Eingeschaltet plant er nur
/// eine begonnene; sonst startet sie erst „Umsetzung starten“ oder ▶. Einmal scharf, bliebe sie es bis
/// zum Ende der App, deshalb schützt die Regel schon den Aufruf von `start::schedule_ready`.
pub fn after_auto_start_switch(view: &ImplementationView, enabled: bool) -> SwitchEffect {
    match (enabled, has_begun(view)) {
        (true, true) => SwitchEffect::Schedule,
        (true, false) => SwitchEffect::Nothing,
        (false, _) if refills_after_switch_off(view) => SwitchEffect::Schedule,
        (false, _) => SwitchEffect::Refill,
    }
}

/// Stationen „durch dich“, die jetzt an der Reihe sind und der Master freigeben kann (#136): dieselbe
/// Regel wie `release` für sie. Bereite Befehls-Stationen im Sprint nennt `commands_for_release`.
pub fn due_for_user(view: &ImplementationView) -> Vec<(String, StationRef)> {
    view.phases
        .iter()
        .flat_map(|phase: &PhaseView| {
            phase
                .stations
                .iter()
                .map(move |station: &StationView| (phase, station))
        })
        .filter(|(_, station): &(&PhaseView, &StationView)| {
            master::release_refusal(station.by_user, station.state).is_none()
        })
        .map(|(_, station): (&PhaseView, &StationView)| {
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

/// Ein Countdown endete, ohne zu starten (Startfehler, Automatik aus, Halt): Der Platz ist frei, aber
/// keine Session endet, also greift der Haken nicht, und die Warteschlange rückt hier nach (ADR 068).
/// Nur wenn die Station dabei nicht mehr wartet (`due_for_countdown` lässt einen gespeicherten
/// Startfehler aus): Sonst bekäme sie gleich wieder einen Countdown, eine Schleife.
pub fn resumes_queue_after_start_error(view: &ImplementationView, station_id: &str) -> bool {
    !schedule::due_for_countdown(&view.phases)
        .iter()
        .any(|(_, station): &(&PhaseView, &StationView)| station.id == station_id)
}

fn find_station<'a>(
    view: &'a ImplementationView,
    station_id: &str,
) -> Option<(&'a PhaseView, &'a StationView)> {
    view.phases.iter().find_map(|phase: &PhaseView| {
        phase
            .stations
            .iter()
            .find(|station: &&StationView| station.id == station_id)
            .map(|station: &StationView| (phase, station))
    })
}

/// Die Station dieser Umsetzung, die der Master nennt (ADR 070, Nachtrag 2026-11-22): ihre `id` oder ihre
/// Kennung, etwa „C-5“; Leerraum am Rand zählt nicht. Eine Station einer anderen Umsetzung ist unbekannt.
pub fn station_by_reference<'a>(
    view: &'a ImplementationView,
    reference: &str,
) -> Result<(&'a PhaseView, &'a StationView), String> {
    let reference = reference.trim();
    find_station(view, reference)
        .or_else(|| {
            view.phases.iter().find_map(|phase: &PhaseView| {
                phase
                    .stations
                    .iter()
                    .find(|station: &&StationView| station.plan_id == reference)
                    .map(|station: &StationView| (phase, station))
            })
        })
        .ok_or_else(|| {
            format!(
                "station_id: Keine Station dieser Umsetzung heißt „{reference}“. Nenne ihre \
                 Kennung, etwa „C-5“, oder ihre `id` aus dem Lagebericht."
            )
        })
}

/// Phase und Station aus dieser Umsetzung, sonst ein Fehler. Das Steuerrecht prüft nur `id` (ADR 059):
/// Wer eine `stationId` annimmt, ruft das hier, bevor etwas an der Station wirkt.
pub fn station_in<'a>(
    view: &'a ImplementationView,
    station_id: &str,
) -> Result<(&'a PhaseView, &'a StationView), CommandError> {
    find_station(view, station_id)
        .ok_or_else(|| CommandError::Implementation(NOT_IN_IMPLEMENTATION.to_owned()))
}

/// „Einstellungen“ einer Station (ADR 060): ersetzt Typ, Modell, Denkaufwand, Zusatztext und Skill
/// auf einmal, setzt die Marke `edited` und meldet die Ansicht. Wirkt auf keine Session und startet
/// nichts; ein laufender Countdown bleibt, denn der Start liest die Station erst beim Auslösen.
pub fn set_station_agent(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    settings: &StationSettings,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let checked = checked_settings(&view, station_id, settings, &registry.agent_types()?)?;
    if let Some(choice) = &checked.endpoint {
        registry.check_endpoint_offered(choice)?;
    }
    check_settings_length(&registry, &view, station_id, &checked)?;
    registry.store_station_settings(station_id, &checked)?;
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// S1 (Taiga 266): Mit diesen Einstellungen bliebe der Systemprompt der Station beim Start unter
/// 16 000 Zeichen. Zählt wie der Start; `checked` kommt aus `checked_settings`.
pub fn check_settings_length(
    registry: &SessionRegistry,
    view: &ImplementationView,
    station_id: &str,
    checked: &StationSettings,
) -> Result<(), CommandError> {
    let stored = registry.station_rows(&view.id)?;
    let mut rows: Vec<StationRow> = stored.clone();
    rows.retain(|row: &StationRow| row.id == station_id);
    for row in &mut rows {
        row.agent.clone_from(&checked.agent);
        row.prompt.clone_from(&checked.prompt);
    }
    registry
        .check_row_lengths(view.home(), &stored, &rows)
        .map_err(CommandError::Implementation)
}

/// Prüft die Einstellungen für die Station und gibt sie so zurück, wie sie gespeichert werden: Typ
/// und Zusatztext getrimmt, ein leerer Zusatztext ist keiner, der Skill ohne führenden „/“.
pub fn checked_settings(
    view: &ImplementationView,
    station_id: &str,
    settings: &StationSettings,
    types: &[AgentType],
) -> Result<StationSettings, CommandError> {
    let (_, station) = station_in(view, station_id)?;
    if station.session_id.is_some() || station.completed_at.is_some() {
        return Err(CommandError::Implementation(STATION_BEGUN.to_owned()));
    }
    if station.by_user {
        return Err(CommandError::Implementation(STATION_OF_USER.to_owned()));
    }
    let agent = settings.agent.as_deref().map(str::trim);
    if agent.is_some() {
        let values = StationValues {
            stage: &station.stage,
            agent,
            model: None,
            effort: None,
        };
        agent_types::resolve(types, &values)
            .map_err(|unknown: UnknownAgent| CommandError::Implementation(unknown.to_string()))?;
    }
    if settings.endpoint.is_some() && (settings.model.is_some() || settings.effort.is_some()) {
        return Err(CommandError::Implementation(
            "model: Ein Endpunkt-Modell schließt Claude-Modell und Denkaufwand aus.".to_owned(),
        ));
    }
    if let Some(prompt) = &settings.prompt {
        check_length("prompt", prompt, 0, MAX_PROMPT_CHARS)
            .map_err(CommandError::Implementation)?;
    }
    let skill = settings
        .skill
        .as_deref()
        .map(|skill: &str| skill.trim().trim_start_matches('/'));
    if let Some(skill) = skill {
        check_length("skill", skill, 1, MAX_SKILL_CHARS).map_err(CommandError::Implementation)?;
    }
    Ok(StationSettings {
        agent: agent.map(str::to_owned),
        model: settings.model,
        endpoint: settings.endpoint.clone(),
        effort: settings.effort,
        prompt: settings
            .prompt
            .as_deref()
            .map(str::trim)
            .filter(|prompt: &&str| !prompt.is_empty())
            .map(str::to_owned),
        skill: skill.map(str::to_owned),
    })
}

/// „Automatisch starten“, „Bei Fehler“ und „Vorgänger dürfen“ einer Station (ADR 061): setzt alle drei,
/// die Marke `edited` und meldet die Ansicht. Aus: Ein laufender Countdown der Station endet, sein Platz
/// geht an die Warteschlange. An: Hat die Umsetzung begonnen, plant sie neu.
pub fn set_station_options(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    options: &StationOptions,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    checked_options(&view, station_id, options)?;
    // Zwischen Startanspruch und Bindung hat die Station noch keine Session, ist aber begonnen.
    if station_in(&view, station_id)?.1.session_id.is_none() && registry.is_starting(station_id) {
        return Err(CommandError::Implementation(OPTIONS_BEGUN.to_owned()));
    }
    if !registry.store_station_options(station_id, options)? {
        return Err(CommandError::Implementation(OPTIONS_BEGUN.to_owned()));
    }
    let view = registry.implementation_view(implementation_id)?;
    let (_, station) = station_in(&view, station_id)?;
    let reschedules = if station.starts_automatically {
        has_begun(&view) && !view.stop_after_current && view.finished_at.is_none()
    } else {
        let _ = registry.cancel_countdown(station_id);
        refills_after_switch_off(&view)
    };
    if reschedules {
        // Meldet die Ansicht selbst.
        start::schedule_ready(app, implementation_id)?;
        return Ok(());
    }
    // Wer nun neu startet („Bei Fehler“) oder einen frei gewordenen Platz bekommt, braucht den
    // Auslöser, den sonst das Ende einer Session gäbe.
    start::refill(app);
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// Sperren nach Zustand (ADR 061): bis zum Start alles änderbar; danach sind „Automatisch starten“ und
/// „Vorgänger dürfen“ festgeschrieben, „Bei Fehler“ bleibt bis zum Ende änderbar; eine fertige Station
/// ist nur lesbar. Der Satz nennt das Feld.
pub fn checked_options(
    view: &ImplementationView,
    station_id: &str,
    options: &StationOptions,
) -> Result<(), CommandError> {
    let (_, station) = station_in(view, station_id)?;
    if station.by_user {
        return Err(CommandError::Implementation(STATION_OF_USER.to_owned()));
    }
    if station.completed_at.is_some() {
        return Err(CommandError::Implementation(STATION_FINISHED.to_owned()));
    }
    if station.session_id.is_none() {
        return Ok(());
    }
    let locked = [
        (
            "auto_start",
            "Automatisch starten",
            station.auto_start != options.auto_start,
        ),
        (
            "predecessors_may",
            "Vorgänger dürfen",
            station.predecessors_may != options.predecessors_may,
        ),
    ];
    match locked
        .iter()
        .find(|(_, _, is_changed): &&(&str, &str, bool)| *is_changed)
    {
        Some((field, label, _)) => Err(CommandError::Implementation(format!(
            "{field}: Die Station hat schon begonnen; „{label}“ ist festgeschrieben."
        ))),
        None => Ok(()),
    }
}

/// `handoff`-Kern (ADR 061): Die Änderungen am Auftrag der wartenden Station nach einem Hinweis eines
/// Vorgängers. Eine Ergänzung erlauben „nur ergänzen“ und „ergänzen und ändern“, einen Ersatz nur
/// „ergänzen und ändern“; „nicht anfassen“ lehnt beides ab. Der Satz nennt das Feld; der Auftrag
/// bleibt dann, wie er ist.
pub fn amended_brief_changes(
    station: &StationRow,
    change: BriefChange,
) -> Result<Vec<BriefChange>, String> {
    if station.session_id.is_some() || station.completed_at.is_some() {
        return Err(BRIEF_BEGUN.to_owned());
    }
    match (station.predecessors_may, change.kind) {
        (PredecessorsMay::HandsOff, _) => Err(format!(
            "predecessors_may: Die Station „{}“ lässt ihren Auftrag nicht anfassen.",
            station.plan_id
        )),
        (PredecessorsMay::Append, BriefChangeKind::Replace) => Err(format!(
            "predecessors_may: Die Station „{}“ erlaubt nur Ergänzungen, keinen Ersatz des Auftrags.",
            station.plan_id
        )),
        _ => {
            check_length("text", change.text.trim(), 1, MAX_BRIEF_CHARS)?;
            let mut changes = station.brief_changes.clone();
            changes.push(BriefChange {
                text: change.text.trim().to_owned(),
                ..change
            });
            checked_fold(station, changes)
        }
    }
}

/// „Entfernen“ einer Ergänzung bzw. „Zurücksetzen“ eines Ersatzes: dieselbe Wirkung, bis zum Start.
pub fn without_brief_change(
    station: &StationRow,
    change_id: &str,
) -> Result<Vec<BriefChange>, String> {
    if station.session_id.is_some() || station.completed_at.is_some() {
        return Err(BRIEF_BEGUN.to_owned());
    }
    if !station
        .brief_changes
        .iter()
        .any(|change: &BriefChange| change.id == change_id)
    {
        return Err(UNKNOWN_BRIEF_CHANGE.to_owned());
    }
    checked_fold(
        station,
        station
            .brief_changes
            .iter()
            .filter(|change: &&BriefChange| change.id != change_id)
            .cloned()
            .collect(),
    )
}

/// Der Auftrag samt Änderungen bleibt wie der Auftrag selbst bei höchstens 1000 Zeichen (ADR 061).
/// Auch Entfernen kann ihn verlängern: ein zurückgesetzter Ersatz bringt den Text davor zurück.
fn checked_fold(
    station: &StationRow,
    changes: Vec<BriefChange>,
) -> Result<Vec<BriefChange>, String> {
    let length = model::effective_brief(&station.brief, &changes)
        .chars()
        .count();
    if length > MAX_BRIEF_CHARS {
        return Err(format!(
            "brief_changes: Der Auftrag samt Änderungen hätte {length} Zeichen, höchstens {MAX_BRIEF_CHARS}."
        ));
    }
    Ok(changes)
}

/// Ein Vorgänger (`source_station_id`) ergänzt oder ersetzt den Auftrag der Station `station_id`
/// (ADR 061); Prüfung und Schreiben in einem Schritt (`amended_brief_changes`). Die Werkzeug-Seite
/// wählt die Stationen.
pub fn amend_brief(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    source_station_id: &str,
    kind: BriefChangeKind,
    text: &str,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    station_in(&view, source_station_id)?;
    let change = BriefChange {
        id: uuid::Uuid::new_v4().to_string(),
        kind,
        text: text.to_owned(),
        source_station_id: source_station_id.to_owned(),
        at: now_ms(),
    };
    registry.edit_brief_changes(implementation_id, station_id, |station: &StationRow| {
        amended_brief_changes(station, change)
    })?;
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// Entfernt bzw. setzt eine Änderung am Auftrag zurück (Oberfläche).
pub fn remove_brief_change(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    change_id: &str,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    registry.edit_brief_changes(implementation_id, station_id, |station: &StationRow| {
        without_brief_change(station, change_id)
    })?;
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(())
}

/// Fix-Runde nach der meldenden Station, das zweite Review nach der Fix-Runde (ADR 061), beide mit
/// ihrem Vorrang; Kennungen `<Lane>-<n>` mit den nächsten Nummern der Lane (`schedule::next_ids`), etwa
/// „C-6 · Fix-Runde“ und „C-7 · Review“ nach „C-5 · Review“. Wer die meldende Station in `after`
/// führt, wartet danach auf das zweite Review (`complete_station_with_followups`).
fn chain_followups(
    view: &ImplementationView,
    phase: &PhaseView,
    reporting: &StationView,
    rows: &mut [StationRow],
) {
    let used = used_ids(
        view.phases
            .iter()
            .flat_map(|phase: &PhaseView| phase.stations.iter())
            .map(|station: &StationView| station.plan_id.as_str()),
        &view.changes,
    );
    let used: Vec<&str> = used.iter().map(String::as_str).collect();
    let keys: Vec<&str> = rows.iter().map(|_| phase.key.as_str()).collect();
    let mut previous: String = reporting.plan_id.clone();
    for (row, id) in rows.iter_mut().zip(schedule::next_ids(&keys, &used)) {
        row.plan_id = id;
        row.after = vec![previous];
        row.priority = reporting.priority;
        previous = row.plan_id.clone();
    }
}

fn fix_rounds(phase: &PhaseView) -> usize {
    phase
        .stations
        .iter()
        .filter(|station: &&StationView| station.stage == FIX_STAGE)
        .count()
}

/// Was eine eingehängte Station von ihrer Vorlage übernimmt.
#[derive(Default)]
struct Carried {
    model: Option<ModelId>,
    endpoint: Option<EndpointChoice>,
    skill: Option<String>,
    agent: Option<String>,
    effort: Option<Effort>,
    prompt: Option<String>,
    auto_start: Option<bool>,
    on_error: OnError,
    predecessors_may: PredecessorsMay,
    auto_resume: Option<bool>,
    /// ADR 093: Die Fix-Runde schreibt im Worktree der Station, von der sie Modell und Skill übernimmt.
    worktree: Option<StationWorktree>,
    /// ADR 094: ebenso die Ordner der Station.
    folders: Option<Vec<String>>,
}

impl Carried {
    fn of(station: &StationView) -> Carried {
        Carried {
            model: station.model,
            endpoint: station.endpoint.clone(),
            skill: station.skill.clone(),
            agent: station.agent.clone(),
            effort: station.effort,
            prompt: station.prompt.clone(),
            auto_start: station.auto_start,
            on_error: station.on_error,
            predecessors_may: station.predecessors_may,
            auto_resume: station.auto_resume,
            worktree: station.worktree.clone(),
            folders: station.folders.clone(),
        }
    }
}

/// Fix-Runde (Modell, Skill, Typ, Denkaufwand und Zusatztext der letzten Umsetzungs-Station der
/// Phase, sonst der letzten Abschluss-Station, sonst `implement` auf Sonnet, außer ein Typ führt die
/// Fix-Runde) und danach noch einmal die Stufe der meldenden Station mit ihren Werten: Ein
/// kritisches Review bleibt kritisch.
fn fix_stations(
    phase: &PhaseView,
    reporting: &StationView,
    types: &[AgentType],
) -> Vec<StationRow> {
    let last_of = |stage: &str| {
        phase
            .stations
            .iter()
            .rev()
            .find(|station: &&StationView| station.stage == stage)
    };
    let fix_values = StationValues {
        stage: FIX_STAGE,
        agent: None,
        model: None,
        effort: None,
    };
    let is_fix_stage_typed = agent_types::resolve(types, &fix_values)
        .is_ok_and(|resolved: Resolved<'_>| resolved.agent_type.is_some());
    let fix_carried = match last_of(BUILD_STAGE).or_else(|| last_of(CLOSING_STAGE)) {
        Some(source) => Carried::of(source),
        // Der Rückfall gilt nur ohne Typ: Den Rest bestimmt der Typ beim Start.
        None if is_fix_stage_typed => Carried::default(),
        None => Carried {
            model: Some(FALLBACK_FIX_MODEL),
            skill: Some(FALLBACK_FIX_SKILL.to_owned()),
            ..Carried::default()
        },
    };
    let row = |stage: String, brief: String, carried: Carried| StationRow {
        id: uuid::Uuid::new_v4().to_string(),
        phase_id: phase.id.clone(),
        position: 0,
        stage,
        model: carried.model,
        kind: StationKind::Agent,
        skill: carried.skill,
        brief,
        session_id: None,
        started_at: None,
        completed_at: None,
        result: None,
        agent: carried.agent,
        agent_used: None,
        effort: carried.effort,
        prompt: carried.prompt,
        start_error: None,
        edited: false,
        plan_id: String::new(),
        after: Vec::new(),
        priority: 0,
        auto_start: carried.auto_start,
        on_error: carried.on_error,
        predecessors_may: carried.predecessors_may,
        brief_changes: Vec::new(),
        restarts: 0,
        auto_resume: carried.auto_resume,
        reported_at: None,
        report: None,
        returns: 0,
        released_at: None,
        vars: BTreeMap::new(),
        command: None,
        message: None,
        project: None,
        endpoint: carried.endpoint,
        planned: None,
        worktree: carried.worktree,
        worktree_id: None,
        folders: carried.folders,
        discarded_at: None,
    };
    vec![
        row(FIX_STAGE.to_owned(), FIX_BRIEF.to_owned(), fix_carried),
        row(
            reporting.stage.clone(),
            reporting.brief.clone(),
            Carried::of(reporting),
        ),
    ]
}

/// Was eine Station von ihrer Session wissen muss; die Registry liest es kurz unter der
/// Session-Sperre.
#[derive(Debug, Clone)]
pub struct SessionLive {
    pub status: SessionStatus,
    pub number: u32,
    /// Abgeschlossene Abschnitte + laufender.
    pub running_ms: f64,
    /// Text der ersten offenen Rückfrage.
    pub question: Option<String>,
    pub last_activity_at: f64,
    pub unread: bool,
    /// Ein Hintergrund-Befehl läuft nach der abgegebenen Antwort noch (ADR 032).
    pub awaits_script: bool,
    /// Der Status `Error` kam in diesem Lauf der App (nicht aus der Datenbank): Nur dann startet „Bei
    /// Fehler“ die Station neu (ADR 061, Critical Rule 4).
    pub is_fresh_error: bool,
    /// Pausiert am Kontingent mit scharfem Zeitgeber von „Automatisch fortsetzen“ (ADR 064).
    pub waits_for_quota: bool,
    /// Warum die Session pausiert ist (ADR 051); nur im Speicher.
    pub pause_reason: Option<PauseReason>,
}

/// Dringendster Zustand über die Stationen (`StationState::urgency_rank`); ohne Station `Done`.
pub fn urgency_of<'a>(stations: impl Iterator<Item = &'a StationView>) -> StationState {
    stations
        .filter(|station: &&StationView| station.state != StationState::Discarded)
        .flat_map(|station: &StationView| [Some(station.state), station.live])
        .flatten()
        .max_by_key(|state: &StationState| state.urgency_rank())
        .unwrap_or(StationState::Done)
}

/// Baut die Ansicht aus den Zeilen. `live` enthält die Sessions der Stationen, `numbers` die
/// Nummern aller Sessions des Vorhabens (für Plan-Änderungen), `countdowns` das Ende der laufenden
/// Countdowns je Station, `types` die Agententypen für die Auflösung vor dem Start.
pub fn build_view(
    stored: &StoredImplementation,
    live: &HashMap<String, SessionLive>,
    numbers: &HashMap<String, u32>,
    countdowns: &HashMap<String, f64>,
    types: &[AgentType],
) -> ImplementationView {
    let row = &stored.row;
    let mut phases: Vec<PhaseView> = stored
        .phases
        .iter()
        .map(|phase: &PhaseRow| PhaseView {
            id: phase.id.clone(),
            key: phase.key.clone(),
            title: phase.title.clone(),
            description: phase.description.clone(),
            wave: phase.wave,
            mark: phase.mark,
            stations: stored
                .stations
                .iter()
                .filter(|station: &&StationRow| station.phase_id == phase.id)
                .map(|station: &StationRow| {
                    station_view(station, row, live, types, &stored.stations)
                })
                .collect(),
        })
        .collect();
    // In einer abgebrochenen Umsetzung startet nichts mehr; ihre offenen Stationen bleiben wartend.
    if row.cancelled_at.is_none() {
        settle_waiting(&mut phases, countdowns);
    }
    link_view(&mut phases);
    let all_stations: Vec<&StationView> = phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .collect();
    // Eine verworfene Station zählt nirgends mit (Taiga 426).
    let counted: Vec<&StationView> = all_stations
        .iter()
        .copied()
        .filter(|station: &&StationView| station.state != StationState::Discarded)
        .collect();
    let stations_done = count(
        counted
            .iter()
            .copied()
            .filter(|station: &&StationView| is_done(station))
            .count(),
    );
    let current_phase = phases
        .iter()
        .position(|phase: &PhaseView| {
            !phase
                .stations
                .iter()
                .all(|station: &StationView| is_settled(station))
        })
        .unwrap_or(phases.len().saturating_sub(1));
    let urgency = urgency_of(all_stations.iter().copied());
    let mut last_activity_at = row.created_at;
    let mut unread = false;
    for station in &all_stations {
        if let Some(completed_at) = station.completed_at {
            last_activity_at = last_activity_at.max(completed_at);
        }
        if let Some(session) = station
            .session_id
            .as_ref()
            .and_then(|session_id: &String| live.get(session_id))
        {
            last_activity_at = last_activity_at.max(session.last_activity_at);
            unread |= session.unread;
        }
    }
    ImplementationView {
        id: row.id.clone(),
        project_id: row.project_id.clone(),
        sprint_id: row.sprint_id.clone(),
        name: row.name.clone(),
        source: row.source.clone(),
        created_at: row.created_at,
        finished_at: row.finished_at,
        auto_start: row.auto_start,
        stop_after_current: row.stop_after_current,
        stations_total: count(counted.len()),
        stations_done,
        current_phase: count(current_phase + 1),
        urgency,
        last_activity_at,
        unread,
        changes: stored
            .changes
            .iter()
            .map(|change: &ChangeRow| change_view(change, numbers))
            .collect(),
        pending_change: row
            .pending_change
            .as_deref()
            .and_then(|json: &str| serde_json::from_str::<PendingChange>(json).ok()),
        phases,
        // Die Plätze in der globalen Warteschlange trägt die Registry ein (`slots::apply_queue`).
        queued: 0,
        auto_resume: row.auto_resume,
        cancelled_at: row.cancelled_at,
        pending_cancel: row
            .pending_cancel
            .as_deref()
            .and_then(|json: &str| serde_json::from_str::<PendingCancel>(json).ok()),
        master_session_id: row.master_session_id.clone(),
        // Ob die Session ausfällt, liest die Registry (`apply_master_state`); ohne Master gibt es keinen.
        master_missing: row.master_session_id.is_none(),
    }
}

/// Stufe und Nachfolger jeder Station (ADR 061).
fn link_view(phases: &mut [PhaseView]) {
    let levels = schedule::levels(phases);
    let edges: Vec<(String, Vec<String>)> = phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .map(|station: &StationView| (station.id.clone(), station.after.clone()))
        .collect();
    for station in phases
        .iter_mut()
        .flat_map(|phase: &mut PhaseView| phase.stations.iter_mut())
    {
        station.level = levels.get(&station.plan_id).copied().unwrap_or(1);
        station.next = edges
            .iter()
            .filter(|(_, after): &&(String, Vec<String>)| after.contains(&station.plan_id))
            .map(|(id, _): &(String, Vec<String>)| id.clone())
            .collect();
    }
}

/// Die Dauer einer fertigen Sprint-Station ist die Zeit ihres Vorhabens, nicht die der Session des
/// Kind-Masters mit ihren kurzen Zügen; so zählt auch die Auswertung des Sprints (B5).
fn sprint_station_ms(station: &StationRow) -> Option<f64> {
    if station.kind != StationKind::Project {
        return None;
    }
    station
        .started_at
        .zip(station.completed_at)
        .map(|(started, completed): (f64, f64)| (completed - started).max(0.0))
}

fn station_view(
    station: &StationRow,
    implementation: &ImplementationRow,
    live: &HashMap<String, SessionLive>,
    types: &[AgentType],
    rows: &[StationRow],
) -> StationView {
    let session = station
        .session_id
        .as_ref()
        .and_then(|session_id: &String| live.get(session_id));
    let values = StationValues {
        stage: &station.stage,
        agent: station.agent.as_deref(),
        model: station.model,
        effort: station.effort,
    };
    // Vor dem Start die Auflösung; nennt die Station einen unbekannten Typ, nur ihre eigenen Werte
    // (ihr Start scheitert). Nach dem Start gilt der gespeicherte Typ, eine Station des Benutzers
    // läuft nie als Typ.
    let resolved: Option<Resolved<'_>> =
        if station.session_id.is_some() || station.kind != StationKind::Agent {
            None
        } else {
            agent_types::resolve(types, &values)
                .or_else(|_| {
                    agent_types::resolve(
                        &[],
                        &StationValues {
                            agent: None,
                            ..values
                        },
                    )
                })
                .ok()
        };
    // Vor dem Start das Endpunkt-Modell nach V6; es ersetzt Modell und Denkaufwand der Auflösung.
    let (agent_endpoint, agent_endpoint_from) = match &resolved {
        Some(resolved) => agent_types::resolve_endpoint(
            resolved.agent_type,
            station.model,
            station.endpoint.as_ref(),
        ),
        None => (None, None),
    };
    let on_endpoint = agent_endpoint.is_some();
    let session_state = session.map_or(StationState::Pending, |session: &SessionLive| {
        state_of(
            session.status,
            session.awaits_script,
            session.waits_for_quota,
        )
    });
    let report: Option<StationReport> = station
        .report
        .as_deref()
        .and_then(|json: &str| serde_json::from_str::<StoredReport>(json).ok())
        .map(|stored: StoredReport| StationReport {
            result: stored.result,
            note: stored.note,
            fix_needed: stored.fix_needed,
            reported_at: station.reported_at.unwrap_or_default(),
        });
    let returns_left = master::returns_left(station.returns);
    // Gemeldet (ADR 070) wartet auf den Master; sind seine Rückgaben verbraucht, auf den Benutzer. Eine
    // Rückfrage geht vor: Der Benutzer muss sie beantworten.
    let state = if station.discarded_at.is_some() {
        // Verworfen (Taiga 426) gilt vor jeder anderen Regel; Fehler, Ausgabe und Session bleiben in der Ansicht.
        StationState::Discarded
    } else if station.completed_at.is_some() {
        StationState::Done
    } else if let Some(run) = &station.command {
        // Befehls-Station (ADR 073): ohne Session; der Zustand folgt aus dem gespeicherten Lauf.
        match (run.step, &run.error) {
            (Some(_), _) => StationState::Running,
            (None, Some(_)) => StationState::Error,
            (None, None) => StationState::Pending,
        }
    } else if let Some(message) = &station.message {
        // Station „Nachricht“: ohne Session; ein Beginn ohne Fehler und ohne Ende ist ihr kurzer Lauf.
        match (&message.error, station.started_at) {
            (Some(_), _) => StationState::Error,
            (None, Some(_)) => StationState::Running,
            (None, None) => StationState::Pending,
        }
    } else if let Some(project) = &station.project {
        // Sprint-Station (ADR 084): ohne eigene Session; gemeldet hat der Master des Kind-Vorhabens.
        match (&report, &project.child_project_id, station.started_at) {
            (Some(_), _, _) if returns_left == 0 => StationState::WaitsForYou,
            (Some(_), _, _) => StationState::Reported,
            (None, Some(_), _) => StationState::Running,
            (None, None, Some(_)) => StationState::Starting,
            (None, None, None) => StationState::Pending,
        }
    } else if report.is_some() && session_state != StationState::Asking {
        if returns_left == 0 {
            StationState::WaitsForYou
        } else {
            StationState::Reported
        }
    } else {
        session_state
    };
    let live = live_state(station, state, report.is_some(), session)
        .filter(|_| state != StationState::Discarded);
    let pause = session.and_then(|session: &SessionLive| pause_of(session, station, live));
    // Kein Neustart nach Halt oder Ende (auch Abbruch), während eine Anfrage zum Abbrechen liegt
    // (ADR 066), keiner für einen Fehler von vor dem App-Neustart und keiner für eine fertige Station:
    // Ihr Fehler nach der Annahme wird eine Karte `error` (ADR 071).
    let restarting = station.completed_at.is_none()
        && station.discarded_at.is_none()
        && session_state == StationState::Error
        && session.is_some_and(|session: &SessionLive| session.is_fresh_error)
        && station.restarts < station.on_error.max_restarts()
        && !implementation.stop_after_current
        && implementation.finished_at.is_none()
        && implementation.pending_cancel.is_none();
    StationView {
        id: station.id.clone(),
        position: station.position,
        stage: station.stage.clone(),
        model: station.model,
        kind: station.kind,
        by_user: station.kind == StationKind::User,
        skill: station.skill.clone(),
        brief: station.brief.clone(),
        session_id: station.session_id.clone(),
        session_number: session.map(|session: &SessionLive| session.number),
        state,
        starts_at: None,
        started_at: station.started_at,
        completed_at: station.completed_at,
        result: station.result.clone(),
        question: session
            .filter(|_| state == StationState::Asking)
            .and_then(|session: &SessionLive| session.question.clone()),
        running_ms: sprint_station_ms(station)
            .unwrap_or_else(|| session.map_or(0.0, |session: &SessionLive| session.running_ms)),
        agent: station.agent.clone(),
        effort: station.effort,
        prompt: station.prompt.clone(),
        agent_type: match &resolved {
            Some(resolved) => resolved
                .agent_type
                .map(|agent_type: &AgentType| agent_type.name.clone()),
            None => station.agent_used.clone(),
        },
        agent_model: resolved
            .filter(|_| !on_endpoint)
            .and_then(|resolved: Resolved<'_>| resolved.model),
        agent_model_from: resolved
            .filter(|_| !on_endpoint)
            .and_then(|resolved: Resolved<'_>| resolved.model_from),
        agent_effort: resolved
            .filter(|_| !on_endpoint)
            .and_then(|resolved: Resolved<'_>| resolved.effort),
        agent_effort_from: resolved
            .filter(|_| !on_endpoint)
            .and_then(|resolved: Resolved<'_>| resolved.effort_from),
        endpoint: station.endpoint.clone(),
        agent_endpoint,
        agent_endpoint_from,
        // Bei einer Befehls-Station steht hier auch der Grund ihres Fehlers (ADR 073).
        // Eine fertige Station zeigt keinen Startfehler (V152); gespeichert bleibt er.
        start_error: station
            .completed_at
            .is_none()
            .then(|| {
                station.start_error.clone().or_else(|| {
                    station
                        .command
                        .as_ref()
                        .and_then(|run: &CommandRow| run.error.clone())
                        .or_else(|| {
                            station
                                .message
                                .as_ref()
                                .and_then(|message: &MessageRow| message.error.clone())
                        })
                })
            })
            .flatten(),
        plan_id: station.plan_id.clone(),
        after: station.after.clone(),
        next: Vec::new(),
        priority: station.priority,
        level: 1,
        queue_position: None,
        auto_start: station.auto_start,
        starts_automatically: station.auto_start.unwrap_or(implementation.auto_start),
        on_error: station.on_error,
        restarts: station.restarts,
        predecessors_may: station.predecessors_may,
        brief_changes: station.brief_changes.clone(),
        restarting,
        auto_resume: station.auto_resume,
        resumes_automatically: station.auto_resume.unwrap_or(implementation.auto_resume),
        report,
        returns: station.returns,
        returns_left,
        released: station.released_at.is_some(),
        live,
        pause,
        command: station
            .command
            .as_ref()
            .map(|run: &CommandRow| run.steps.clone()),
        cwd: station
            .command
            .as_ref()
            .and_then(|run: &CommandRow| run.cwd.clone()),
        resolved: command::resolved_steps(station, rows),
        output: station
            .command
            .as_ref()
            .and_then(|run: &CommandRow| run.output.clone()),
        step: station
            .command
            .as_ref()
            .and_then(|run: &CommandRow| run.step),
        message: station
            .message
            .as_ref()
            .map(|message: &MessageRow| model::MessageView {
                to: message.to.clone(),
                text: message.text.clone(),
                sent: message.sent.clone(),
            }),
        // Fortschritt und Zustand des Masters trägt die Registry ein (`view_of`).
        project: station.project.as_ref().map(|project: &ProjectStationRow| {
            model::ProjectStation {
                name: project.name.clone(),
                repositories: project.repositories.clone(),
                group: project.group.clone(),
                priority: project.priority,
                child_project_id: project.child_project_id.clone(),
                child_master_session_id: project.child_master_session_id.clone(),
                progress: None,
                master_state: None,
            }
        }),
        // Ordner und Warten trägt die Registry ein (`view_of`).
        worktree: station.worktree.clone(),
        worktree_path: None,
        folders: station.folders.clone(),
        waits_for: None,
        discarded_at: station.discarded_at,
    }
}

/// Zustand der Session einer fertigen oder gemeldeten Station (`StationView::live`). Eine fertige
/// Station zeigt ihn nur, wenn die Session nach der Annahme aktiv war; eine Annahme setzt die
/// Aktivität der Session nicht selbst.
fn live_state(
    station: &StationRow,
    state: StationState,
    has_report: bool,
    session: Option<&SessionLive>,
) -> Option<StationState> {
    let applies = station.completed_at.is_some() || (has_report && state != StationState::Asking);
    let session = session.filter(|session: &&SessionLive| {
        applies
            && station
                .completed_at
                .is_none_or(|completed_at: f64| session.last_activity_at > completed_at)
    })?;
    match session.status {
        SessionStatus::Starting | SessionStatus::New => Some(StationState::Starting),
        SessionStatus::Running => Some(StationState::Running),
        SessionStatus::Completed if session.awaits_script => Some(StationState::WaitsForScript),
        SessionStatus::Completed => None,
        SessionStatus::Waiting => Some(StationState::Asking),
        SessionStatus::Paused if session.waits_for_quota => Some(StationState::WaitsForQuota),
        SessionStatus::Paused => Some(StationState::WaitsForYou),
        SessionStatus::Error | SessionStatus::Cancelled => Some(StationState::Error),
    }
}

/// Grund der Pause (`StationView::pause`); eine fertige Station ohne Aktivität nach der Annahme
/// zeigt keine, wie bei `live`.
fn pause_of(
    session: &SessionLive,
    station: &StationRow,
    live: Option<StationState>,
) -> Option<StationPause> {
    let accepted_idle = station.completed_at.is_some() && live.is_none();
    if session.status != SessionStatus::Paused || accepted_idle {
        return None;
    }
    Some(match session.pause_reason {
        Some(PauseReason::Quota { resets_at, .. }) => StationPause {
            reason: StationPauseReason::Quota,
            resets_at,
        },
        None => StationPause {
            reason: StationPauseReason::Other,
            resets_at: None,
        },
    })
}

/// Fertig heißt gemeldet: eine Antwort ohne Meldung wartet auf den Benutzer — außer ein
/// Hintergrund-Befehl läuft noch, dann wartet die Station auf den Befehl, oder der Zeitgeber von
/// „Automatisch fortsetzen“ ist scharf, dann wartet sie auf das Kontingent (ADR 064).
pub fn state_of(status: SessionStatus, awaits_script: bool, waits_for_quota: bool) -> StationState {
    match status {
        SessionStatus::Completed if awaits_script => StationState::WaitsForScript,
        SessionStatus::Paused if waits_for_quota => StationState::WaitsForQuota,
        SessionStatus::Starting | SessionStatus::New => StationState::Starting,
        SessionStatus::Running => StationState::Running,
        SessionStatus::Waiting => StationState::Asking,
        SessionStatus::Completed | SessionStatus::Paused => StationState::WaitsForYou,
        SessionStatus::Error | SessionStatus::Cancelled => StationState::Error,
    }
}

/// Stationen ohne Session, die an der Reihe sind: eine Station des Benutzers wartet auf ihn, eine des
/// Agenten zählt herunter oder ist bereit (▶), auch mit Startfehler. Nach einem App-Neustart läuft
/// kein Countdown mehr; die Station ist dann bereit.
fn settle_waiting(phases: &mut [PhaseView], countdowns: &HashMap<String, f64>) {
    let startable: Vec<String> = phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.session_id.is_none() && station.state == StationState::Pending
        })
        .filter(|station: &&StationView| schedule::is_due(phases, &station.id))
        .map(|station: &StationView| station.id.clone())
        .collect();
    for station in phases
        .iter_mut()
        .flat_map(|phase: &mut PhaseView| phase.stations.iter_mut())
    {
        if !startable.contains(&station.id) {
            continue;
        }
        if station.by_user {
            station.state = StationState::WaitsForYou;
        } else if let Some(&ends_at) = countdowns.get(&station.id) {
            station.state = StationState::Countdown;
            station.starts_at = Some(ends_at);
        } else {
            station.state = StationState::Ready;
        }
    }
}

fn change_view(change: &ChangeRow, numbers: &HashMap<String, u32>) -> ChangeView {
    let session_id = change.session_id.clone().unwrap_or_default();
    ChangeView {
        id: change.id.clone(),
        at: change.at,
        session_number: numbers.get(&session_id).copied().unwrap_or(0),
        session_id,
        summary: serde_json::from_str::<ChangeSummary>(&change.summary).unwrap_or_default(),
        after_station_id: change.after_station_id.clone(),
        stations_before: change.stations_before,
        stations_after: change.stations_after,
    }
}

pub fn is_done(station: &StationView) -> bool {
    station.state == StationState::Done
}

/// Erledigt für den Plan: fertig oder verworfen.
pub fn is_settled(station: &StationView) -> bool {
    matches!(station.state, StationState::Done | StationState::Discarded)
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed: Duration| elapsed.as_secs_f64() * 1000.0)
}

/// Die Zeilen einer neuen Umsetzung aus geprüften Eingaben (`model::validate`); Kanten nach `link`,
/// der Fehler ist der Satz aus `schedule::check_plan`. `auto_resume` ist der Standardwert aus den
/// Einstellungen (ADR 064).
#[allow(clippy::too_many_arguments)]
pub fn new_rows(
    project_id: &str,
    created_by_session_id: &str,
    name: &str,
    source: &str,
    inputs: &[PhaseInput],
    now_ms: f64,
    auto_resume: bool,
) -> Result<(ImplementationRow, Vec<PhaseRow>, Vec<StationRow>), String> {
    let id = uuid::Uuid::new_v4().to_string();
    let row = ImplementationRow {
        id: id.clone(),
        project_id: Some(project_id.to_owned()),
        sprint_id: None,
        name: name.trim().to_owned(),
        source: source.trim().to_owned(),
        created_by_session_id: Some(created_by_session_id.to_owned()),
        master_session_id: Some(created_by_session_id.to_owned()),
        created_at: now_ms,
        finished_at: None,
        auto_start: true,
        stop_after_current: false,
        pending_change: None,
        auto_resume,
        cancelled_at: None,
        pending_cancel: None,
    };
    let (phases, mut stations) = phase_rows(&id, inputs, 0);
    link(&[], inputs, &mut stations)?;
    let lanes = lane_keys(
        phases
            .iter()
            .map(|phase: &PhaseRow| (phase.id.as_str(), phase.key.as_str())),
    );
    number_stations(&mut stations, &lanes, &[], &[]);
    message::check_recipients(&stations)?;
    Ok((row, phases, stations))
}

/// Eine bleibende Phase für `link`: ihre Welle und je Station (Plan-Kennung, Vorgänger).
pub type KeptPhase = (Option<u32>, Vec<(String, Vec<String>)>);

/// Die Phasen, die eine Plan-Änderung nicht ersetzt (begonnene), für `link`.
pub fn kept_phases(view: &ImplementationView) -> Vec<KeptPhase> {
    view.phases
        .iter()
        .filter(|phase: &&PhaseView| changes::is_begun(phase))
        .map(|phase: &PhaseView| {
            let stations = phase
                .stations
                .iter()
                .map(|station: &StationView| (station.plan_id.clone(), station.after.clone()))
                .collect();
            (phase.wave, stations)
        })
        .collect()
}

/// Regel R1 (ADR 061) und Prüfung: Nennt keine Station aus `inputs` `after`, bekommen die neuen
/// Stationen ihre Kanten aus Position und Welle, hinter den bleibenden Phasen `kept`; sonst gelten
/// ihre Angaben (`phase_rows`), ohne Angabe sind sie Startstationen. Danach wird der ganze Plan
/// geprüft. `stations` sind die Zeilen aus `phase_rows(…, inputs, …)`, in derselben Reihenfolge;
/// bleibende Stationen und ihre Kanten ändern sich nie.
pub fn link(
    kept: &[KeptPhase],
    inputs: &[PhaseInput],
    stations: &mut [StationRow],
) -> Result<(), String> {
    let is_new_schema = inputs
        .iter()
        .flat_map(|input: &PhaseInput| input.stations.iter())
        .any(|station: &StationInput| station.after.is_some());
    if !is_new_schema {
        let mut waves: Vec<(Option<u32>, Vec<String>)> = kept
            .iter()
            .map(|(wave, kept_stations): &KeptPhase| {
                let ids = kept_stations
                    .iter()
                    .map(|(id, _): &(String, Vec<String>)| id.clone())
                    .collect();
                (*wave, ids)
            })
            .collect();
        let mut rows = stations.iter();
        for input in inputs {
            let ids = rows
                .by_ref()
                .take(input.stations.len())
                .map(|row: &StationRow| row.plan_id.clone())
                .collect();
            waves.push((input.wave, ids));
        }
        let derived = schedule::legacy_after(&waves);
        for (station, after) in stations
            .iter_mut()
            .zip(derived.into_iter().skip(kept.len()).flatten())
        {
            station.after = after;
        }
    }
    let mut plan: Vec<(&str, &[String])> = kept
        .iter()
        .flat_map(|(_, kept_stations): &KeptPhase| kept_stations.iter())
        .map(|(id, after): &(String, Vec<String>)| (id.as_str(), after.as_slice()))
        .collect();
    plan.extend(
        stations
            .iter()
            .map(|station: &StationRow| (station.plan_id.as_str(), station.after.as_slice())),
    );
    schedule::check_plan(&plan)
}

/// Phasen und Stationen ab Position `first_position`.
pub fn phase_rows(
    implementation_id: &str,
    inputs: &[PhaseInput],
    first_position: u32,
) -> (Vec<PhaseRow>, Vec<StationRow>) {
    let mut phases: Vec<PhaseRow> = Vec::with_capacity(inputs.len());
    let mut stations: Vec<StationRow> = Vec::new();
    for (offset, input) in (first_position..).zip(inputs) {
        let phase_id = uuid::Uuid::new_v4().to_string();
        for (index, (position, station)) in (0..).zip(&input.stations).enumerate() {
            stations.push(station_row(
                &phase_id,
                position,
                station.plan_id(&input.key, index + 1),
                station,
            ));
        }
        phases.push(PhaseRow {
            id: phase_id,
            implementation_id: implementation_id.to_owned(),
            position: offset,
            key: input.key.trim().to_owned(),
            title: input.title.trim().to_owned(),
            description: input
                .description
                .clone()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            wave: input.wave,
            mark: None,
        });
    }
    (phases, stations)
}

/// Alle Kennungen, die in der Umsetzung je vergeben wurden (ADR 061, Nachträge 2026-11-22 und
/// 2026-11-23): die der Stationen `plan_ids` und die, die übernommene Änderungen entfernt
/// (`implementation_edit`, `summary.removed`) oder ersetzt haben (`implementation_set_phases`,
/// `summary.replaced`), aus `implementation_changes`. Daraus zählt `schedule::next_ids` weiter, ohne
/// Migration.
pub fn used_ids<'a>(
    plan_ids: impl Iterator<Item = &'a str>,
    changes: &[ChangeView],
) -> Vec<String> {
    plan_ids
        .map(str::to_owned)
        .chain(changes.iter().flat_map(|change: &ChangeView| {
            change
                .summary
                .removed
                .iter()
                .chain(&change.summary.replaced)
                .cloned()
        }))
        .collect()
}

/// Lane-Schlüssel je `phase_id`.
pub fn lane_keys<'a>(phases: impl Iterator<Item = (&'a str, &'a str)>) -> HashMap<String, String> {
    phases
        .map(|(id, key): (&str, &str)| (id.to_owned(), key.to_owned()))
        .collect()
}

/// Gibt den neuen Stationen ihre Kennungen `<Lane>-<n>` (`schedule::next_ids`, in Planreihenfolge) und
/// schreibt ihre vorläufigen Kennungen (Alias oder `<Lane>-<Nummer>` der Eingabe) in ihrem `after` um.
/// Erst nach der Prüfung des Plans aufrufen: Dann sind die vorläufigen Kennungen eindeutig. `lanes`
/// ordnet `phase_id` den Lane-Schlüssel zu, `used` sind alle je vergebenen Kennungen. Eine Station,
/// deren vorläufige Kennung in `keep` steht, behält sie (`implementation_set_phases`, ADR 061, Nachtrag
/// 2026-11-23). Gibt je Station (vorläufige Kennung, Kennung) zurück; andere Zeilen zieht
/// `rename_after` nach.
pub fn number_stations(
    stations: &mut [StationRow],
    lanes: &HashMap<String, String>,
    used: &[String],
    keep: &[&str],
) -> Vec<(String, String)> {
    let is_kept = |station: &StationRow| keep.contains(&station.plan_id.as_str());
    let keys: Vec<&str> = stations
        .iter()
        .filter(|station: &&StationRow| !is_kept(station))
        .map(|station: &StationRow| {
            lanes
                .get(&station.phase_id)
                .map_or("", |key: &String| key.as_str())
        })
        .collect();
    let used: Vec<&str> = used.iter().map(String::as_str).collect();
    let mut ids = schedule::next_ids(&keys, &used).into_iter();
    let renames: Vec<(String, String)> = stations
        .iter_mut()
        .map(|station: &mut StationRow| {
            let id = if is_kept(station) {
                station.plan_id.clone()
            } else {
                ids.next().unwrap_or_default()
            };
            (std::mem::replace(&mut station.plan_id, id.clone()), id)
        })
        .collect();
    rename_after(stations, &renames);
    renames
}

/// Ersetzt in `after` jede vorläufige Kennung aus `renames` durch die vergebene.
pub fn rename_after(rows: &mut [StationRow], renames: &[(String, String)]) {
    let renamed: HashMap<&str, &str> = renames
        .iter()
        .map(|(old, new): &(String, String)| (old.as_str(), new.as_str()))
        .collect();
    for row in rows {
        for before in &mut row.after {
            if let Some(&id) = renamed.get(before.as_str()) {
                *before = id.to_owned();
            }
        }
        // Der Empfänger einer Station „Nachricht“ kann den Alias einer neuen Station nennen.
        if let Some(message) = row.message.as_mut()
            && let Some(&id) = renamed.get(message.to.as_str())
        {
            id.clone_into(&mut message.to);
        }
    }
}

/// Die neuen Stationen für die Antwort an den Planer (ADR 061, Nachtrag 2026-11-22): je Station
/// „Alias → Kennung · Stufe“, ohne abweichenden Alias nur „Kennung · Stufe“. `named` sind je Station
/// (vorläufige Kennung, Kennung, Stufe).
pub fn assigned_text<'a>(named: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> String {
    named
        .map(|(alias, id, stage): (&str, &str, &str)| {
            let label = model::station_label(id, stage);
            if alias == id {
                label
            } else {
                format!("{alias} → {label}")
            }
        })
        .collect::<Vec<String>>()
        .join(", ")
}

/// Die Zeile einer neuen Station aus einer geprüften Eingabe.
pub fn station_row(
    phase_id: &str,
    position: u32,
    plan_id: String,
    station: &StationInput,
) -> StationRow {
    StationRow {
        id: uuid::Uuid::new_v4().to_string(),
        phase_id: phase_id.to_owned(),
        position,
        stage: station.stage.trim().to_owned(),
        model: station.model_id(),
        kind: station.kind(),
        skill: station.skill_name(),
        brief: station.brief.clone().unwrap_or_default().trim().to_owned(),
        session_id: None,
        started_at: None,
        completed_at: None,
        result: None,
        agent: station.agent_name(),
        agent_used: None,
        effort: station.effort_level(),
        prompt: station.prompt_text(),
        start_error: None,
        edited: false,
        plan_id,
        after: station.after_ids(),
        priority: station.priority.unwrap_or(0),
        auto_start: station.auto_start,
        on_error: station.on_error.unwrap_or_default(),
        predecessors_may: station.predecessors_may.unwrap_or_default(),
        brief_changes: Vec::new(),
        restarts: 0,
        auto_resume: None,
        reported_at: None,
        report: None,
        returns: 0,
        released_at: None,
        vars: BTreeMap::new(),
        command: station
            .command
            .as_ref()
            .map(|steps: &Vec<String>| CommandRow {
                steps: steps
                    .iter()
                    .map(|step: &String| step.trim().to_owned())
                    .collect(),
                cwd: station
                    .cwd
                    .as_ref()
                    .map(|cwd: &String| cwd.trim().to_owned()),
                ..CommandRow::default()
            }),
        message: message::row_of(station),
        project: project_station::row_of(station),
        endpoint: station.endpoint_choice(),
        planned: None,
        worktree: station.worktree_spec(),
        worktree_id: None,
        folders: station.folders_spec(),
        discarded_at: None,
    }
}
