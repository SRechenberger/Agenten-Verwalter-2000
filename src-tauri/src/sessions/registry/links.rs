//! Die Eingabe der Session-Dateien (ADR 091, Nachtrag Stufe 2): je Session des Zuhauses ihre
//! Scratchpads und ihre geschriebenen und genannten Pfade; dazu das einmalige Nachlesen der alten
//! Antworten.
use std::ops::ControlFlow;
use std::path::PathBuf;

use super::{SessionRegistry, now_ms};
use crate::agents::event::ChatEntry;
use crate::db::sessions as session_rows;
use crate::db::{chat_entries, session_files, session_links};
use crate::error::CommandError;
use crate::session_listing::{Member, links::link_candidates};

impl SessionRegistry {
    /// Die Sessions des Zuhauses von `session_id`, die anfragende eingeschlossen. Antworten aus der
    /// Zeit vor der Erfassung liest sie dabei einmal nach (`links_scanned`).
    pub fn listing_members(&self, session_id: &str) -> Result<Vec<Member>, CommandError> {
        let session = self.get(session_id)?;
        let mut members: Vec<Member> = Vec::new();
        for home in self.home_members(&session) {
            self.scan_old_answers(&home.id)?;
            let (number, name, scratchpad, cli_scratchpad) = {
                let state = home.lock();
                (
                    home.number,
                    state.name.clone(),
                    state.scratchpad_dir.clone(),
                    state.cli_scratchpad_dir.clone(),
                )
            };
            let (written, linked) = self.database.with(|connection| {
                let written = session_files::load_for(connection, std::slice::from_ref(&home.id))?;
                Ok((
                    written.into_keys().collect::<Vec<String>>(),
                    session_links::load_paths(connection, &home.id)?,
                ))
            })?;
            members.push(Member {
                id: home.id.clone(),
                number,
                name,
                scratchpad: scratchpad.map(PathBuf::from),
                cli_scratchpad: cli_scratchpad.map(PathBuf::from),
                written,
                linked,
            });
        }
        Ok(members)
    }

    /// Liest die Antworten einer Session, die vor der Erfassung entstanden, einmal nach Pfaden.
    fn scan_old_answers(&self, session_id: &str) -> Result<(), CommandError> {
        self.database.with(|connection| {
            if session_rows::links_scanned(connection, session_id)? {
                return Ok(());
            }
            let mut found: Vec<(String, f64)> = Vec::new();
            chat_entries::for_each_payload(connection, session_id, |payload: &str| {
                if let Ok(ChatEntry::Text { text, at, .. }) = serde_json::from_str(payload) {
                    let seen_at = at.unwrap_or_else(now_ms);
                    found.extend(
                        link_candidates(&text)
                            .into_iter()
                            .map(|path: String| (path, seen_at)),
                    );
                }
                ControlFlow::Continue(())
            })?;
            if !found.is_empty() {
                session_links::upsert_all(connection, session_id, &found)?;
            }
            session_rows::mark_links_scanned(connection, session_id)
        })
    }
}

#[cfg(test)]
impl SessionRegistry {
    /// Nur für Tests ohne `AppHandle`: eine Session mit Arbeitsordner und Scratchpads.
    pub(crate) fn add_session_in_for_test(
        &self,
        session_id: &str,
        number: u32,
        workspace: &std::path::Path,
        scratchpad: Option<&std::path::Path>,
        cli_scratchpad: Option<&std::path::Path>,
    ) {
        use super::{Session, SessionState};
        use crate::agents::event::{Effort, Mode, ModelId};
        use std::sync::Arc;
        let mut state = SessionState::new(
            format!("Session {number}"),
            ModelId::Sonnet,
            Effort::High,
            Mode::Auto,
        );
        state.scratchpad_dir = scratchpad.map(|dir| dir.to_string_lossy().into_owned());
        state.cli_scratchpad_dir = cli_scratchpad.map(|dir| dir.to_string_lossy().into_owned());
        let session = Arc::new(Session {
            id: session_id.to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number,
            workspace: workspace.to_path_buf(),
            repositories: std::sync::RwLock::new(Vec::new()),
            database: Arc::clone(&self.database),
            state: std::sync::Mutex::new(state),
            deleted: std::sync::atomic::AtomicBool::new(false),
        });
        self.lock_sessions().insert(session_id.to_owned(), session);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use rusqlite::params;

    use super::super::{Outbox, SessionRegistry, persist};
    use crate::agents::event::AgentEvent;
    use crate::db::sessions as session_rows;
    use crate::db::{Database, chat_entries, session_links};
    use crate::remote::RemoteControl;

    fn path_text(name: &str) -> String {
        std::env::temp_dir()
            .join("verwalter-erfassen")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    /// Eine Registry mit der Session `a` samt Zeile in `sessions`.
    fn registry() -> SessionRegistry {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        database
            .with(|connection| {
                connection.execute_batch(
                    "INSERT INTO sessions (id, name, status, model, effort, mode, created_at, \
                         running_ms, context_used, context_window, has_agent_history, workspace_dir, \
                         number, last_activity_at, chrome, name_auto) \
                     VALUES ('a', 'S', 'completed', 'sonnet', 'medium', 'claude', 1.0, 0.0, 0, 0, 0, \
                         'w', 1, 1.0, 0, 0)",
                )?;
                Ok(())
            })
            .expect("Zeile");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry.add_session_in_for_test("a", 1, Path::new("w"), None, None);
        registry
    }

    /// Spielt die Ereignisse in die Session `a` und schreibt sie wie `update` nach jeder Änderung.
    fn play(registry: &SessionRegistry, events: Vec<AgentEvent>) -> Outbox {
        let session = registry.get("a").expect("Session");
        let mut state = session.lock();
        let mut outbox = Outbox::default();
        for event in events {
            state.apply_event(&mut outbox, event);
        }
        persist(&session, &mut state, &mut outbox);
        outbox
    }

    fn links(registry: &SessionRegistry) -> Vec<String> {
        registry
            .database
            .with(|connection| session_links::load_paths(connection, "a"))
            .expect("Pfade")
    }

    #[test]
    fn an_answer_text_stores_its_absolute_paths_and_nothing_else_does() {
        let registry = registry();
        let wanted = path_text("bild.png");
        let in_block = path_text("block.png");
        let text = format!("Siehe `{wanted}`.\n```\n`{in_block}`\n```\n");
        play(
            &registry,
            vec![
                AgentEvent::Thinking {
                    text: format!("`{}`", path_text("gedacht.png")),
                    seconds: 1,
                },
                AgentEvent::Text(text),
            ],
        );
        assert_eq!(links(&registry), vec![wanted]);
    }

    #[test]
    fn a_second_mention_raises_only_the_last_seen_time() {
        let registry = registry();
        let path = path_text("bild.png");
        play(&registry, vec![AgentEvent::Text(format!("`{path}`"))]);
        let first = registry
            .database
            .with(|connection| {
                Ok(connection.query_row(
                    "SELECT first_seen_at, last_seen_at FROM session_links WHERE session_id = 'a'",
                    [],
                    |row| Ok((row.get::<_, f64>(0)?, row.get::<_, f64>(1)?)),
                )?)
            })
            .expect("Zeile");
        registry
            .database
            .with(|connection| {
                connection.execute(
                    "UPDATE session_links SET last_seen_at = ?1 WHERE session_id = 'a'",
                    params![first.1 - 1000.0],
                )?;
                Ok(())
            })
            .expect("älter");
        play(&registry, vec![AgentEvent::Text(format!("`{path}`"))]);
        let again = registry
            .database
            .with(|connection| {
                Ok(connection.query_row(
                    "SELECT COUNT(*), min(first_seen_at), max(last_seen_at) FROM session_links",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, f64>(1)?,
                            row.get::<_, f64>(2)?,
                        ))
                    },
                )?)
            })
            .expect("Zeile");
        assert_eq!(again.0, 1, "dieselbe Zeile");
        assert!(
            (again.1 - first.0).abs() < f64::EPSILON,
            "erste Zeit bleibt"
        );
        assert!(again.2 > first.1 - 1000.0, "letzte Zeit steigt");
    }

    #[test]
    fn the_scratchpad_event_of_the_cli_stores_the_folder_once() {
        let registry = registry();
        let dir = path_text("cli-pad");
        let outbox = play(&registry, vec![AgentEvent::ScratchpadDir(dir.clone())]);
        assert_eq!(outbox.cli_scratchpad_dir.as_deref(), Some(dir.as_str()));
        assert_eq!(
            registry
                .cli_scratchpad_dir("a")
                .expect("Session")
                .map(|path| path.to_string_lossy().into_owned()),
            Some(dir.clone())
        );
        let stored = registry
            .database
            .with(|connection| session_rows::load_cli_scratchpad(connection, "a"))
            .expect("gespeichert");
        assert_eq!(stored, Some(dir.clone()));
        // Dasselbe Ereignis noch einmal ändert nichts mehr.
        let outbox = play(&registry, vec![AgentEvent::ScratchpadDir(dir)]);
        assert!(outbox.cli_scratchpad_dir.is_none());
    }

    #[test]
    fn the_old_answers_of_a_session_are_read_exactly_once() {
        let registry = registry();
        let path = path_text("alt.png");
        registry
            .database
            .with(|connection| {
                chat_entries::upsert_all(
                    connection,
                    "a",
                    &[crate::agents::event::ChatEntry::Text {
                        seq: 0,
                        text: format!("Alt: `{path}`"),
                        unsourced: Vec::new(),
                        at: Some(5.0),
                    }],
                )
            })
            .expect("Eintrag");
        let members = registry.listing_members("a").expect("Mitglieder");
        assert_eq!(members[0].linked, vec![path.clone()]);
        // Die Zeile weg und noch einmal fragen: gelesen wird nicht wieder.
        registry
            .database
            .with(|connection| {
                connection.execute("DELETE FROM session_links", [])?;
                Ok(())
            })
            .expect("gelöscht");
        let members = registry.listing_members("a").expect("Mitglieder");
        assert!(members[0].linked.is_empty(), "{:?}", members[0].linked);
        assert!(
            registry
                .database
                .with(|connection| session_rows::links_scanned(connection, "a"))
                .expect("Marke")
        );
    }
}
