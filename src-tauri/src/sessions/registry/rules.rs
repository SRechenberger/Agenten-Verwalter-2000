//! Verhalten der Agenten im Registry (ADR 092): die Regeln einer Session für Start und Zustellung, die
//! Sperren und die Befehle. Die Datenbankarbeit liegt in `behavior::store`.
use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};
use tauri::{AppHandle, Emitter};

use super::{PROJECT_CHANGED_EVENT, Session, SessionRegistry, SessionState, project_not_found};
use crate::agents::event::ChatEntry;
use crate::behavior::store::{self, Rules};
use crate::behavior::{
    self, Behavior, BehaviorOverrides, LoadedTopic, SessionBehavior, SessionSystemPrompt,
};
use crate::db::behavior as behavior_rows;
use crate::error::CommandError;
use crate::guide::{self, prompt::PromptPart};
use crate::settings;

/// Die Regeln einer Session aus der Datenbank. Lässt sich eine Ebene nicht lesen, gilt ihr Vorgabewert.
pub(super) fn rules_of(session: &Session) -> Rules {
    session
        .database
        .with(|connection| store::rules(connection, &session.id, session.project_id()))
        .unwrap_or_else(|_| Rules {
            effective: behavior::resolve(&Behavior::DEFAULT, None, None, None),
            agent_type: None,
        })
}

/// Die Regeln, nach denen Hauptprozess und Nebenfrage dieselben Argumente bekommen (ADR 044): Läuft der
/// Agent, die seines Starts; sonst die, die der nächste Start setzt.
pub(super) fn rules_for_args(session: &Session, state: &SessionState) -> Behavior {
    args_rules(state.process.is_some(), state.process_behavior, || {
        prepare_start(session).effective.value
    })
}

/// Die Auswahl von `rules_for_args`: Läuft der Prozess, gelten die Regeln seines Starts.
fn args_rules(
    running: bool,
    started: Option<Behavior>,
    next: impl FnOnce() -> Behavior,
) -> Behavior {
    match started {
        Some(started) if running => started,
        _ => next(),
    }
}

/// Ob `start_turn` den Agenten vor der Nachricht neu startet: ohne Prozess oder bei anderem Aufwand
/// immer, bei neuem Repository, Backend, Browser-Zugriff oder einer geänderten Sperre nur im Ruhezustand.
pub(super) fn needs_restart(
    no_process: bool,
    effort_changed: bool,
    changed_at_start: bool,
    resting: bool,
) -> bool {
    no_process || effort_changed || (changed_at_start && resting)
}

/// Der Hinweis, den ein Zug trägt: keiner nach einem Neustart (der neue Prozess kennt die Regeln aus
/// seinem Systemprompt) und keiner im Compact (Claude Code nähme den Text hinter `/compact` als
/// Anweisung für die Zusammenfassung); sonst der offene.
pub(super) fn turn_hint(
    restarts: bool,
    is_compact: bool,
    pending: Option<String>,
) -> Option<String> {
    if restarts || is_compact {
        None
    } else {
        pending
    }
}

/// Merkt den Teil „Verhalten“ für den Start und liefert die Regeln dazu.
pub(super) fn prepare_start(session: &Session) -> Rules {
    let rules = rules_of(session);
    behavior::set_prompt_part(&session.id, &rules.effective.value, &rules.origin());
    rules
}

pub(super) fn record_start(session: &Session, parts: Vec<PromptPart>, rules: &Behavior) {
    let _ = session
        .database
        .with(|connection| store::record_start(connection, &session.id, parts, rules));
}

pub(super) fn pending_hint(session: &Session, now: &Behavior) -> Option<String> {
    session
        .database
        .with(|connection| store::pending_hint(connection, &session.id, now))
        .ok()
        .flatten()
}

pub(super) fn known_rules(session: &Session) -> Option<Behavior> {
    session
        .database
        .with(|connection| store::known_rules(connection, &session.id))
        .ok()
        .flatten()
}

pub(super) fn record_hint(session: &Session, hint: &str, now: &Behavior) {
    let _ = session
        .database
        .with(|connection| store::record_hint(connection, &session.id, hint, now));
}

impl SessionRegistry {
    /// Setzt die Regeln des Vorhabens; eine leere Eingabe erbt alles.
    pub fn project_set_behavior(
        &self,
        app: &AppHandle,
        project_id: &str,
        overrides: &BehaviorOverrides,
    ) -> Result<(), CommandError> {
        if !self.lock_projects().contains_key(project_id) {
            return Err(project_not_found(project_id));
        }
        self.database
            .with(|connection| behavior_rows::set_project(connection, project_id, overrides))?;
        let _ = app.emit(PROJECT_CHANGED_EVENT, self.project_summary(project_id)?);
        Ok(())
    }

    /// Setzt die Regeln der Session; eine leere Eingabe erbt alles. Der Agent erfährt sie mit der
    /// nächsten Nachricht.
    pub fn session_set_behavior(
        &self,
        session_id: &str,
        overrides: &BehaviorOverrides,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        session
            .database
            .with(|connection| behavior_rows::set_session(connection, &session.id, overrides))
    }

    pub fn session_behavior(&self, session_id: &str) -> Result<SessionBehavior, CommandError> {
        let session = self.get(session_id)?;
        let rules = rules_of(&session);
        let overrides = session
            .database
            .with(|connection| behavior_rows::session(connection, &session.id))?
            .unwrap_or_default();
        let pending_hint = pending_hint(&session, &rules.effective.value);
        Ok(SessionBehavior {
            effective: rules.effective,
            overrides,
            agent_type: rules.agent_type,
            pending_hint,
            known_rules: known_rules(&session),
        })
    }

    /// Die Aufzeichnung des letzten Starts samt den Themen, die der Agent seither geladen hat; `None`,
    /// wenn der Agent noch nie lief.
    pub fn session_system_prompt(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionSystemPrompt>, CommandError> {
        let session = self.get(session_id)?;
        let Some(record) = session
            .database
            .with(|connection| behavior_rows::record(connection, &session.id))?
        else {
            return Ok(None);
        };
        let started_ms = DateTime::parse_from_rfc3339(&record.started_at)
            .map_or(0, |started: DateTime<FixedOffset>| {
                started.timestamp_millis()
            });
        let tool = format!("mcp__verwalter__{}", guide::TOOL);
        let topics_loaded: Vec<LoadedTopic> = session
            .lock_loaded()?
            .entries
            .iter()
            .filter_map(|entry: &ChatEntry| loaded_topic(entry, &tool, started_ms))
            .collect();
        Ok(Some(SessionSystemPrompt {
            record,
            topics_loaded,
        }))
    }

    /// Die Teile einer neuen Session mit den globalen Regeln, die Pfade als Platzhalter.
    pub fn system_prompt_preview(&self) -> Vec<PromptPart> {
        let global: Behavior = settings::load(&self.database)
            .map(|loaded| loaded.behavior)
            .unwrap_or_default();
        crate::agents::claude::process::preview_parts(&global)
    }
}

/// Ein Aufruf von `verwalter_anleitung` mit Thema seit `started_ms` (ms seit 1970); die Liste ohne
/// Thema zählt nicht. Das Thema steht im Ziel des Eintrags (`translate::TARGET_FIELDS`).
fn loaded_topic(entry: &ChatEntry, tool: &str, started_ms: i64) -> Option<LoadedTopic> {
    let ChatEntry::Tool {
        tool: called,
        target,
        at: Some(at),
        ..
    } = entry
    else {
        return None;
    };
    #[allow(clippy::cast_possible_truncation)]
    let at_ms = *at as i64;
    if called != tool || target.is_empty() || at_ms < started_ms {
        return None;
    }
    Some(LoadedTopic {
        at: DateTime::from_timestamp_millis(at_ms)
            .map_or_else(String::new, |time: DateTime<Utc>| {
                time.to_rfc3339_opts(SecondsFormat::Secs, true)
            }),
        topic: target.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::event::ToolState;

    const TOOL: &str = "mcp__verwalter__verwalter_anleitung";
    const HINT: &str = "⚙ Hinweis des Verwalters: …";

    fn locked(commit: bool) -> Behavior {
        Behavior {
            commit,
            ..Behavior::DEFAULT
        }
    }

    #[test]
    fn a_changed_lock_restarts_a_resting_agent_without_a_hint() {
        let restarts = needs_restart(false, false, true, true);
        assert!(restarts);
        assert_eq!(turn_hint(restarts, false, Some(HINT.to_owned())), None);
    }

    #[test]
    fn a_changed_lock_does_not_restart_a_working_agent_and_the_hint_goes_with_the_message() {
        let restarts = needs_restart(false, false, true, false);
        assert!(!restarts);
        assert_eq!(
            turn_hint(restarts, false, Some(HINT.to_owned())).as_deref(),
            Some(HINT)
        );
    }

    #[test]
    fn a_missing_process_or_a_new_effort_restarts_even_a_working_agent() {
        assert!(needs_restart(true, false, false, false));
        assert!(needs_restart(false, true, false, false));
        assert!(!needs_restart(false, false, false, true));
    }

    #[test]
    fn a_compact_carries_no_hint_and_leaves_it_open_for_the_next_message() {
        assert_eq!(turn_hint(false, true, Some(HINT.to_owned())), None);
    }

    #[test]
    fn an_ordinary_turn_carries_the_pending_hint() {
        assert_eq!(
            turn_hint(false, false, Some(HINT.to_owned())).as_deref(),
            Some(HINT)
        );
        assert_eq!(turn_hint(false, false, None), None);
    }

    #[test]
    fn a_running_process_keeps_the_rules_of_its_start_for_a_side_question() {
        let started = locked(true);
        let next = || locked(false);
        assert_eq!(args_rules(true, Some(started), next), started);
        assert_eq!(args_rules(false, Some(started), next), locked(false));
        assert_eq!(args_rules(false, None, next), locked(false));
        assert_eq!(args_rules(true, None, next), locked(false));
    }

    fn call(tool: &str, target: &str, at: f64) -> ChatEntry {
        ChatEntry::Tool {
            seq: 0,
            tool_use_id: "t".to_owned(),
            tool: tool.to_owned(),
            target: target.to_owned(),
            state: ToolState::Done,
            at: Some(at),
            description: None,
        }
    }

    #[test]
    fn a_loaded_topic_is_a_guide_call_with_a_topic_since_the_start() {
        let found = loaded_topic(&call(TOOL, "nachrichten", 2000.0), TOOL, 1000)
            .expect("Aufruf mit Thema nach dem Start");
        assert_eq!(found.topic, "nachrichten");
        assert_eq!(found.at, "1970-01-01T00:00:02Z");
        assert!(
            loaded_topic(&call(TOOL, "umsetzungen", 500.0), TOOL, 1000).is_none(),
            "vor dem Start zählt nicht"
        );
        assert!(
            loaded_topic(&call(TOOL, "", 2000.0), TOOL, 1000).is_none(),
            "die Liste ohne Thema zählt nicht"
        );
        assert!(
            loaded_topic(&call("Bash", "nachrichten", 2000.0), TOOL, 1000).is_none(),
            "ein anderes Werkzeug zählt nicht"
        );
    }
}
