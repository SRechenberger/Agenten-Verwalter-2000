//! Nebenfragen einer Session (ADR 044): der Zustand liegt nur im Speicher, die Kommandozeile läuft
//! in einem eigenen Thread. Beginn und Ende jeder Frage melden `side://changed`.
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use tauri::{AppHandle, Emitter, Manager};

use super::{Session, SessionRegistry, SessionState, now_ms};
use crate::agents::claude::local::LocalBackend;
use crate::agents::claude::locate::{self, find_claude};
use crate::agents::claude::process::SpawnOptions;
use crate::agents::claude::side::{SideAnswer, SideRequest, run_side};
use crate::agents::event::Effort;
use crate::background::scratchpad;
use crate::db::token_usage::{self, TokenRow};
use crate::endpoints::Provider;
use crate::error::CommandError;
use crate::mcp_access::{McpAccess, ProcessKind, VerwalterMcp};
use crate::side::model::{SideChangedEvent, SideQuestion, SideState, SideUsage};
use crate::side::{MAX_QUESTIONS, MAX_RUNNING, TIMEOUT_CLAUDE, clip_quote, prompt};
use crate::tempo;
use crate::worktrees::SessionRepository;

const SIDE_CHANGED_EVENT: &str = "side://changed";
const UNSUPPORTED_MODE: &str = "Nebenfragen gibt es in dieser Betriebsart noch nicht.";
const EMPTY_QUESTION: &str = "Die Frage ist leer.";
const TOO_MANY_RUNNING: &str = "Es laufen schon drei Nebenfragen. Warte auf eine Antwort.";
const NO_HISTORY: &str = "Diese Session hat noch keinen Verlauf.";

impl SessionRegistry {
    /// Kehrt sofort zurück und liefert die ID der Frage; die Antwort kommt über `side://changed`.
    pub fn ask_side(
        &self,
        app: &AppHandle,
        session_id: &str,
        question: &str,
        quote: Option<&str>,
    ) -> Result<String, CommandError> {
        let question = question.trim();
        if question.is_empty() {
            return Err(CommandError::Internal(EMPTY_QUESTION.to_owned()));
        }
        let session = self.get(session_id)?;
        // Nur Claude-Sessions: Codex und der eigene Agent eines Endpunkts kennen keine Nebenfrage
        // (ADR 044, ADR 083 A4).
        if self.provider_of(&session)? != Provider::Claude {
            return Err(CommandError::Internal(UNSUPPORTED_MODE.to_owned()));
        }
        let exe = find_claude().ok_or(CommandError::ClaudeNotFound)?;
        if !locate::has_transcript(&session.id) {
            return Err(CommandError::Internal(NO_HISTORY.to_owned()));
        }
        let parts = self.side_parts(app, &session, exe, true);
        let quote = quote
            .filter(|quote: &&str| !quote.trim().is_empty())
            .map(clip_quote);
        let id = uuid::Uuid::new_v4().to_string();
        let request = {
            let mut state = session.lock();
            let running = state
                .side
                .iter()
                .filter(|entry: &&SideQuestion| entry.state == SideState::Running)
                .count();
            if running >= MAX_RUNNING {
                return Err(CommandError::Internal(TOO_MANY_RUNNING.to_owned()));
            }
            let timeout = TIMEOUT_CLAUDE;
            state.side.push(SideQuestion {
                id: id.clone(),
                session_id: session.id.clone(),
                question: question.to_owned(),
                quote: quote.clone(),
                state: SideState::Running,
                answer: None,
                error: None,
                asked_at: now_ms(),
                answered_at: None,
                usage: None,
            });
            if state.side.len() > MAX_QUESTIONS {
                state.side.remove(0);
            }
            SideRequest {
                options: parts.into_options(&session, &state, None),
                prompt: prompt(question, quote.as_deref()),
                timeout,
            }
        };
        emit_side_changed(app, &session.id);
        let thread_app = app.clone();
        let thread_session_id = session.id.clone();
        let thread_id = id.clone();
        let spawned = thread::Builder::new()
            .name("side-ask".to_owned())
            .spawn(move || {
                let outcome = run_side(&request);
                finish(&thread_app, &thread_session_id, &thread_id, outcome);
            });
        if let Err(error) = spawned {
            let message = format!("Nebenfrage startet nicht: {error}");
            finish(app, &session.id, &id, Err(message.clone()));
            return Err(CommandError::Internal(message));
        }
        Ok(id)
    }

    /// Neueste zuletzt.
    pub fn side_view(&self, session_id: &str) -> Result<Vec<SideQuestion>, CommandError> {
        let session = self.get(session_id)?;
        let state = session.lock();
        Ok(state.side.clone())
    }

    pub fn dismiss_side(&self, session_id: &str, id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        session
            .lock()
            .side
            .retain(|entry: &SideQuestion| entry.id != id);
        Ok(())
    }
}

/// Was eine Nebenfrage und der Ping vor der Session-Sperre sammeln: Ordner, Rechte, Schreibplätze und
/// der Schlüssel der Werkzeuge. Dieselben Optionen wie der Hauptprozess, sonst verfehlt der Aufruf
/// dessen Prompt-Cache (ADR 044).
pub(super) struct SideParts {
    exe: PathBuf,
    add_dirs: Vec<PathBuf>,
    /// `rules_of` ohne die Ordner, die die Session nur lesen darf: die stehen erst unter der Sperre fest.
    repositories: Vec<SessionRepository>,
    project_worktrees: crate::worktrees::ProjectWorktreeDirs,
    scratchpad: Option<PathBuf>,
    artifacts: Option<PathBuf>,
    artifact_folders: Vec<String>,
    verwalter_mcp: Option<VerwalterMcp>,
    rules_file: PathBuf,
}

impl SideParts {
    /// Unter der Sperre der Session.
    pub(super) fn into_options(
        self,
        session: &Session,
        state: &SessionState,
        local: Option<LocalBackend>,
    ) -> SpawnOptions {
        let (effort, chrome) = side_effort(state);
        SpawnOptions {
            exe: self.exe,
            leading_args: Vec::new(),
            cwd: session.workspace.clone(),
            session_id: session.id.clone(),
            resume: true,
            model: state.model,
            codex_model: None,
            effort,
            mode: state.mode,
            add_dirs: self.add_dirs,
            // Wie beim Hauptprozess (ADR 044): dieselben Regeln mit den Worktrees des Vorhabens (ADR 093), den
            // Ordnern, die die Session nur lesen darf, und den Verboten (ADR 084, 092, 093).
            allowed_rules: crate::behavior::with_denials(
                super::process_rules(
                    session,
                    super::rules_of(
                        &self.repositories,
                        &self.project_worktrees,
                        &state.read_only_dirs,
                    ),
                ),
                &super::rules::rules_for_args(session, state),
            ),
            rules_file: self.rules_file,
            local,
            scratchpad: self.scratchpad,
            artifacts: self.artifacts,
            artifact_folders: self.artifact_folders,
            chrome,
            codex_exe: None,
            verwalter_mcp: self.verwalter_mcp,
            agent_prompt: state.agent_prompt.clone(),
        }
    }
}

/// Läuft der Agent, gelten die Werte, mit denen er gestartet wurde: sein Prompt-Cache gehört zu genau
/// diesen.
pub(super) fn side_effort(state: &SessionState) -> (Effort, bool) {
    if state.process.is_some() {
        (state.process_effort, state.process_chrome)
    } else {
        (state.effort, state.chrome)
    }
}

impl SessionRegistry {
    /// Wie beim Start des Agenten, aber ohne fehlende Worktrees anzulegen: ein Aufruf auf einem Fork
    /// verändert nichts. Vor der Session-Sperre.
    pub(super) fn side_parts(
        &self,
        app: &AppHandle,
        session: &Arc<Session>,
        exe: PathBuf,
        claude_account: bool,
    ) -> SideParts {
        let repositories = session.repositories();
        let add_dirs: Vec<PathBuf> = repositories
            .iter()
            .map(|repository: &SessionRepository| repository.working_dir(&session.workspace))
            .filter(|dir: &PathBuf| dir.is_dir())
            .collect();
        // Aufrufen kann der Fork die Werkzeuge: `dontAsk` lehnt nicht ab, was `allow` der Regeldatei
        // freigibt. Ihr eigener Schlüssel lässt nur das Lesende durch.
        let verwalter_mcp = app
            .try_state::<Arc<McpAccess>>()
            .and_then(|access| access.config_for(&session.id, ProcessKind::Side, claude_account));
        let project_worktrees =
            super::worktree_agents::project_worktree_dirs(session, &repositories);
        SideParts {
            exe,
            add_dirs,
            repositories,
            project_worktrees,
            scratchpad: scratchpad::prepare(&session.workspace, &session.id).ok(),
            artifacts: crate::artifacts::prepare(&session.workspace).ok(),
            artifact_folders: self.artifact_folders(),
            verwalter_mcp,
            rules_file: super::rules_file(app, &session.id, "side"),
        }
    }
}

/// Eine inzwischen verdrängte oder entfernte Frage bleibt verworfen.
fn finish(app: &AppHandle, session_id: &str, id: &str, outcome: Result<SideAnswer, String>) {
    let registry = app.state::<SessionRegistry>();
    let Ok(session) = registry.get(session_id) else {
        return;
    };
    let mut row = None;
    {
        let mut state = session.lock();
        let Some(entry) = state
            .side
            .iter_mut()
            .find(|entry: &&mut SideQuestion| entry.id == id)
        else {
            return;
        };
        entry.answered_at = Some(now_ms());
        match outcome {
            Ok(answer) => {
                // Eine Nebenfrage zählt bei ihrer Session (ADR 080).
                row = Some(TokenRow {
                    message_id: format!("side-{id}"),
                    at_ms: now_ms(),
                    model: String::new(),
                    input: answer.fresh_input_tokens,
                    cache_write: answer.cache_write_tokens,
                    cache_read: answer.cache_read_tokens,
                    output: answer.output_tokens,
                });
                entry.state = SideState::Done;
                entry.answer = Some(answer.text);
                entry.usage = Some(SideUsage {
                    input_tokens: answer.input_tokens,
                    cache_read_tokens: answer.cache_read_tokens,
                });
            }
            Err(error) => {
                entry.state = SideState::Failed;
                entry.error = Some(error);
            }
        }
    }
    if let Some(row) = row {
        let saved = session
            .database
            .with(|connection| token_usage::upsert_all(connection, session_id, &[row]));
        match saved {
            Ok(()) => tempo::notify_changed(app, session_id),
            Err(error) => {
                session.log_line(format!("Tokens der Nebenfrage nicht gespeichert: {error}"))
            }
        }
    }
    emit_side_changed(app, session_id);
}

fn emit_side_changed(app: &AppHandle, session_id: &str) {
    let _ = app.emit(
        SIDE_CHANGED_EVENT,
        SideChangedEvent {
            session_id: session_id.to_owned(),
        },
    );
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::super::{SessionRegistry, process_rules, rules_of, worktree_agents};
    use super::SideParts;
    use crate::db::Database;
    use crate::remote::RemoteControl;
    use crate::sessions::model::SessionStatus;
    use crate::settings::model::WorktreeLocation;
    use crate::worktrees::model::WorktreeOrigin;
    use crate::worktrees::test_support::{fixture, git, plenty, set_location};
    use crate::worktrees::{RepositoryCheckout, SessionRepository, WORKTREE_DENIED_TOOLS};

    #[test]
    fn the_side_question_gets_the_same_rules() {
        let fixture = fixture();
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                Ok(())
            })
            .expect("Schlüssel");
        registry.add_session_for_test("m", "p", SessionStatus::Completed);
        set_location(&registry.database, WorktreeLocation::BesideRepository);
        let session = registry.get("m").expect("Session");
        *session.repositories.write().expect("Sperre") = vec![SessionRepository {
            name: "repo".to_owned(),
            repository_path: fixture.repo.clone(),
            base_ref: "dev".to_owned(),
            base_commit: git(&fixture.repo, &["rev-parse", "HEAD"]),
            checkout: RepositoryCheckout::Main,
        }];
        registry
            .create_worktree_with(
                "p",
                "repo",
                "feat/neben",
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &plenty,
            )
            .expect("angelegt");
        let repositories = session.repositories();
        let project = worktree_agents::project_worktree_dirs(&session, &repositories);
        let main = process_rules(
            &session,
            rules_of(&repositories, &project, &session.lock().read_only_dirs),
        );
        assert!(
            main.iter()
                .any(|rule| rule.starts_with("Edit(") && rule.contains("repo-wt-feat-neben")),
            "{main:?}"
        );
        for tool in WORKTREE_DENIED_TOOLS {
            assert!(main.contains(&format!("!{tool}")), "{main:?}");
        }
        let side = SideParts {
            exe: PathBuf::from("claude"),
            add_dirs: Vec::new(),
            repositories,
            project_worktrees: project,
            scratchpad: None,
            artifacts: None,
            artifact_folders: Vec::new(),
            verwalter_mcp: None,
            rules_file: PathBuf::from("regeln.json"),
        };
        let state = session.lock();
        let options = side.into_options(&session, &state, None);
        assert_eq!(options.allowed_rules, main);
    }
}
