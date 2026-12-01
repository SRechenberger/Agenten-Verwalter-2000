//! Master warmhalten (ADR 082, Taiga 142): Ruht der Master einer unfertigen Umsetzung, schickt der
//! Verwalter seinem Prompt-Cache alle 55 Minuten einen unsichtbaren Ping, bis zur eingestellten Ruhezeit.
//! Der Ping ist eine Nebenfrage ohne Eintrag in `state.side` und ohne Platz der Warteschlange.
use std::sync::Arc;
use std::thread;

use tauri::{AppHandle, Manager};

use super::side::SideParts;
use super::{Session, SessionRegistry, SessionState, SessionStatus, now_ms, update};
use crate::agents::claude::locate::{self, find_claude};
use crate::agents::claude::process::SpawnOptions;
use crate::agents::claude::side::{SideAnswer, run_ping};
use crate::db::token_usage::{self, TokenRow};
use crate::endpoints::model::EndpointChoice;
use crate::prompt_cache::TTL_5M_MS;
use crate::settings::{self, model::OperatingMode};
use crate::tempo;

/// Abstand zwischen zwei Anfragen an den Cache: unter der Stunde Haltedauer, mit Luft für Start und Lauf.
pub(super) const PING_AFTER_MS: f64 = 55.0 * 60_000.0;
const HOUR_MS: f64 = 3_600_000.0;

/// Was die Regel wissen muss; jedes Feld ist eine Bedingung des Vertrags V-W.
pub(super) struct Facts {
    /// `prompt_cache.anchor_at` oder der letzte Versuch, je nachdem, was später war: bestimmt den
    /// Zeitpunkt des Pings.
    pub(super) last_request_at: f64,
    /// `prompt_cache.anchor_at`: die letzte erfolgreiche Anfrage. Bestimmt mit `ttl_ms`, ob der Cache
    /// noch warm ist.
    pub(super) cache_anchor_at: f64,
    pub(super) ttl_ms: u32,
    /// `prompt_cache.compacted_at` ist gesetzt: Der Cache ist leer, bis der nächste Zug ihn füllt.
    pub(super) compacted: bool,
    pub(super) master_of_open_implementation: bool,
    pub(super) mode: OperatingMode,
    /// Endpunkt der Session (ADR 083): Warmhalten gilt nur für Claude-Sessions ohne Endpunkt.
    pub(super) endpoint: Option<EndpointChoice>,
    pub(super) status: SessionStatus,
    /// `Registry::project_is_paused` (V-P).
    pub(super) project_paused: bool,
    /// Der letzte eigene Zug der Session.
    pub(super) last_activity_at: f64,
    pub(super) now: f64,
    /// „Master warmhalten bis … Stunden Ruhe“; `None` = aus.
    pub(super) warm_hours: Option<u32>,
}

/// Wann ist der nächste Ping fällig, ms seit 1970? `None`, wenn keiner anliegt. Fällig heißt: der
/// Zeitpunkt liegt nicht in der Zukunft.
pub(super) fn next_ping_at(facts: &Facts) -> Option<f64> {
    let hours = facts.warm_hours?;
    let resting = matches!(
        facts.status,
        SessionStatus::Completed | SessionStatus::Waiting
    );
    let warm_candidate = facts.master_of_open_implementation
        && facts.mode == OperatingMode::Claude
        && facts.endpoint.is_none()
        && resting
        && !facts.compacted
        && facts.ttl_ms != TTL_5M_MS
        && !facts.project_paused;
    if !warm_candidate {
        return None;
    }
    // Ein verfallener Cache wird nicht „aufgewärmt“: Der Ping schriebe den ganzen Verlauf neu (etwa 2×
    // statt 0,1×), und der nächste echte Zug hätte genau einmal geschrieben. Das trifft eine Pause der
    // App und einen gescheiterten Ping (Anker T, Versuch T+55, T+110 ist zu spät) bis zum nächsten Zug.
    if facts.now >= facts.cache_anchor_at + f64::from(facts.ttl_ms) {
        return None;
    }
    let due = facts.last_request_at + PING_AFTER_MS;
    // Auch ein überfälliger Ping hält die Ruhezeit ein.
    let idle_ms = due.max(facts.now) - facts.last_activity_at;
    (idle_ms < f64::from(hours) * HOUR_MS).then_some(due)
}

impl SessionRegistry {
    /// Im Takt des Reapers: schickt jedem Master, dessen Ping fällig ist, einen Ping in einem eigenen
    /// Thread. Billige Bedingungen zuerst, Datenbank und Vorhaben erst, wenn sonst alles passt.
    pub(super) fn warm_tick(&self, app: &AppHandle) {
        let Ok(loaded) = settings::load(&self.database) else {
            return;
        };
        if loaded.master_warm_hours.is_none() || loaded.operating_mode != OperatingMode::Claude {
            return;
        }
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        for session in sessions {
            let now = now_ms();
            let Some(mut facts) = Self::warm_facts(&session, &loaded, now) else {
                continue;
            };
            // Der teure Rest nur für einen Kandidaten, dessen Zeit gekommen ist.
            facts.master_of_open_implementation = true;
            if next_ping_at(&facts).is_none_or(|due: f64| due > now) {
                continue;
            }
            facts.master_of_open_implementation =
                self.is_master_of_open_implementation(&session.id);
            facts.project_paused = session
                .project_id()
                .is_some_and(|project_id: &str| self.project_is_paused(project_id));
            if next_ping_at(&facts).is_none_or(|due: f64| due > now) {
                continue;
            }
            self.send_ping(app, &session, now);
        }
    }

    fn warm_facts(
        session: &Session,
        loaded: &settings::model::Settings,
        now: f64,
    ) -> Option<Facts> {
        let state = session.lock();
        let cache = state.prompt_cache.as_ref()?;
        Some(Facts {
            last_request_at: cache.anchor_at.max(state.warm_ping_at.unwrap_or_default()),
            cache_anchor_at: cache.anchor_at,
            ttl_ms: cache.ttl_ms,
            compacted: cache.compacted_at.is_some(),
            master_of_open_implementation: false,
            mode: loaded.operating_mode,
            endpoint: state.endpoint.clone(),
            status: state.status,
            project_paused: false,
            last_activity_at: state.last_activity_at,
            now,
            warm_hours: loaded.master_warm_hours,
        })
    }

    fn send_ping(&self, app: &AppHandle, session: &Arc<Session>, now: f64) {
        if !locate::has_transcript(&session.id) {
            return;
        }
        let Some(exe) = find_claude() else {
            return;
        };
        let parts: SideParts = self.side_parts(app, session, exe, true);
        let options: SpawnOptions = {
            let mut state = session.lock();
            // Zwischen Vorprüfung und hier kann ein Zug begonnen haben oder ein Ping gelaufen sein.
            if !matches!(
                state.status,
                SessionStatus::Completed | SessionStatus::Waiting
            ) || state
                .warm_ping_at
                .is_some_and(|at: f64| now - at < PING_AFTER_MS)
            {
                return;
            }
            state.warm_ping_at = Some(now);
            parts.into_options(session, &state, None)
        };
        let thread_app = app.clone();
        let session_id = session.id.clone();
        let spawned = thread::Builder::new()
            .name("master-warm".to_owned())
            .spawn(move || {
                let outcome = run_ping(options);
                finish_ping(&thread_app, &session_id, outcome);
            });
        if let Err(error) = spawned {
            session.log_line(format!("Master warmhalten: Ping startet nicht: {error}"));
        }
    }
}

/// Ein Ping zählt wie eine Nebenfrage beim Tacho der Session (`ping-<uuid>`) und setzt den Anker des
/// Caches neu; sein Scheitern steht nur im Protokoll der Session, nie im Chat.
fn finish_ping(app: &AppHandle, session_id: &str, outcome: Result<SideAnswer, String>) {
    let registry = app.state::<SessionRegistry>();
    let Ok(session) = registry.get(session_id) else {
        return;
    };
    let answer = match outcome {
        Ok(answer) => answer,
        Err(error) => {
            session.log_line(format!("Master warmhalten: Ping gescheitert: {error}"));
            return;
        }
    };
    let row = ping_row(&answer, now_ms());
    let saved = session
        .database
        .with(|connection| token_usage::upsert_all(connection, session_id, &[row]));
    match saved {
        Ok(()) => tempo::notify_changed(app, session_id),
        Err(error) => session.log_line(format!("Tokens des Pings nicht gespeichert: {error}")),
    }
    let _ = update(app, &session, |state: &mut SessionState, outbox| {
        // Nach einem Compact hat der Ping den Cache nicht gelesen: Der Anker bleibt.
        if let Some(cache) = state
            .prompt_cache
            .as_mut()
            .filter(|cache| cache.compacted_at.is_none())
        {
            cache.anchor_at = now_ms();
            outbox.summary_dirty = true;
        }
        Ok(())
    });
}

fn ping_row(answer: &SideAnswer, at_ms: f64) -> TokenRow {
    TokenRow {
        message_id: format!("ping-{}", uuid::Uuid::new_v4()),
        at_ms,
        model: String::new(),
        input: answer.fresh_input_tokens,
        cache_write: answer.cache_write_tokens,
        cache_read: answer.cache_read_tokens,
        output: answer.output_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt_cache::TTL_1H_MS;

    const MINUTE: f64 = 60_000.0;
    const T0: f64 = 1_800_000_000_000.0;

    /// Ein Master, der seit 10 Minuten ruht, mit 1-Stunden-Cache, Claude, Standard 8 Stunden.
    fn due_facts() -> Facts {
        Facts {
            last_request_at: T0,
            cache_anchor_at: T0,
            ttl_ms: TTL_1H_MS,
            compacted: false,
            master_of_open_implementation: true,
            mode: OperatingMode::Claude,
            endpoint: None,
            status: SessionStatus::Completed,
            project_paused: false,
            last_activity_at: T0 - 10.0 * MINUTE,
            now: T0 + 56.0 * MINUTE,
            warm_hours: Some(8),
        }
    }

    #[test]
    fn the_ping_is_due_exactly_55_minutes_after_the_last_request() {
        assert_eq!(next_ping_at(&due_facts()), Some(T0 + 55.0 * MINUTE));
    }

    #[test]
    fn after_a_ping_the_next_one_counts_from_the_ping() {
        let facts = Facts {
            last_request_at: T0 + 55.0 * MINUTE,
            cache_anchor_at: T0 + 55.0 * MINUTE,
            now: T0 + 111.0 * MINUTE,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), Some(T0 + 110.0 * MINUTE));
    }

    #[test]
    fn no_ping_once_the_cache_has_expired_after_a_pause_of_the_app() {
        let facts = Facts {
            now: T0 + 70.0 * MINUTE,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn no_ping_after_a_failed_ping_until_the_next_turn_sets_a_new_anchor() {
        // Anker T, gescheiterter Versuch bei T+55: bei T+110 ist der Cache längst verfallen.
        let facts = Facts {
            last_request_at: T0 + 55.0 * MINUTE,
            now: T0 + 110.0 * MINUTE,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn no_ping_for_a_session_that_is_no_master_of_an_open_implementation() {
        let facts = Facts {
            master_of_open_implementation: false,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn no_ping_outside_the_claude_operating_mode() {
        assert_eq!(
            next_ping_at(&Facts {
                mode: OperatingMode::Codex,
                ..due_facts()
            }),
            None
        );
        // Claude mit Endpunkt: der eigene Agent hat keinen Prompt-Cache von Claude (ADR 083).
        assert_eq!(
            next_ping_at(&Facts {
                endpoint: Some(EndpointChoice {
                    endpoint_id: "e1".to_owned(),
                    model: "qwen3".to_owned(),
                }),
                ..due_facts()
            }),
            None
        );
    }

    #[test]
    fn a_ping_waits_for_a_resting_session_and_skips_a_running_or_stopped_one() {
        for status in [SessionStatus::Completed, SessionStatus::Waiting] {
            assert!(
                next_ping_at(&Facts {
                    status,
                    ..due_facts()
                })
                .is_some()
            );
        }
        for status in [
            SessionStatus::Running,
            SessionStatus::Starting,
            SessionStatus::Paused,
            SessionStatus::Error,
            SessionStatus::Cancelled,
            SessionStatus::New,
        ] {
            assert_eq!(
                next_ping_at(&Facts {
                    status,
                    ..due_facts()
                }),
                None
            );
        }
    }

    #[test]
    fn no_ping_after_a_compact_until_the_next_turn_fills_the_cache() {
        let facts = Facts {
            compacted: true,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn no_ping_for_a_five_minute_cache() {
        let facts = Facts {
            ttl_ms: TTL_5M_MS,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn no_ping_while_the_project_is_paused() {
        let facts = Facts {
            project_paused: true,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn the_ping_stops_once_the_idle_time_since_the_last_own_turn_reaches_the_setting() {
        let at = |hours_idle_before_due: f64| Facts {
            last_activity_at: T0 + 55.0 * MINUTE - hours_idle_before_due * 60.0 * MINUTE,
            ..due_facts()
        };
        assert!(next_ping_at(&at(7.9)).is_some(), "unter 8 Stunden");
        assert_eq!(next_ping_at(&at(8.0)), None, "genau 8 Stunden");
        assert_eq!(next_ping_at(&at(9.0)), None, "über 8 Stunden");
    }

    #[test]
    fn an_empty_setting_turns_the_ping_off() {
        let facts = Facts {
            warm_hours: None,
            ..due_facts()
        };
        assert_eq!(next_ping_at(&facts), None);
    }

    #[test]
    fn a_ping_row_is_named_ping_and_carries_the_cache_numbers_of_the_answer() {
        let answer = SideAnswer {
            text: "ok".to_owned(),
            input_tokens: 9203,
            cache_read_tokens: 9000,
            cache_write_tokens: 200,
            fresh_input_tokens: 3,
            output_tokens: 2,
            turns: 1,
        };
        let row = ping_row(&answer, T0);
        assert!(row.message_id.starts_with("ping-"));
        assert_eq!(
            (row.input, row.cache_write, row.cache_read, row.output),
            (3, 200, 9000, 2)
        );
    }
}
