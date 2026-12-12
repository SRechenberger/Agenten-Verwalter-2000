//! Freigaben und Sandbox je Modus (ADR 031): was Codex ohne Rückfrage darf und wohin es schreiben
//! darf. Die Zuordnung steht im Plan unter „Modi → Codex-Freigaben“.
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agents::event::Mode;
use crate::standalone::paths;

/// Codex-Werte der Freigaben (`AskForApproval`) und des Prüfers (`ApprovalsReviewer`).
const APPROVAL_UNTRUSTED: &str = "untrusted";
const APPROVAL_ON_REQUEST: &str = "on-request";
const REVIEWER_USER: &str = "user";
const REVIEWER_AUTO: &str = "auto_review";
/// `SandboxMode` für `thread/start`, `SandboxPolicy.type` für `turn/start`.
const SANDBOX_MODE_READ_ONLY: &str = "read-only";
const SANDBOX_MODE_WORKSPACE_WRITE: &str = "workspace-write";
const SANDBOX_POLICY_READ_ONLY: &str = "readOnly";
const SANDBOX_POLICY_WORKSPACE_WRITE: &str = "workspaceWrite";

/// Manuell fragt vor jedem Befehl; die übrigen Modi fragen nur, wenn Codex selbst es für nötig hält.
pub fn approval_policy(mode: Mode) -> &'static str {
    if mode == Mode::Manual {
        APPROVAL_UNTRUSTED
    } else {
        APPROVAL_ON_REQUEST
    }
}

/// Im Auto-Modus entscheidet Codex' eigener Prüfer statt des Benutzers — das Gegenstück zum
/// Sicherheits-Klassifizierer der Claude-Kommandozeile.
pub fn approvals_reviewer(mode: Mode) -> &'static str {
    if mode == Mode::Auto {
        REVIEWER_AUTO
    } else {
        REVIEWER_USER
    }
}

/// Die grobe Sandbox für `thread/start`; die Ordner liefert erst `turn_policy`.
pub fn sandbox_mode(mode: Mode) -> &'static str {
    if mode == Mode::Plan {
        SANDBOX_MODE_READ_ONLY
    } else {
        SANDBOX_MODE_WORKSPACE_WRITE
    }
}

/// Die Felder für `turn/start`. Neu berechnet vor jedem Turn: ein Ticket-Worktree, den der Agent
/// erst im Gespräch anlegt, ist so ab der nächsten Nachricht beschreibbar.
pub fn turn_policy(
    mode: Mode,
    cwd: &Path,
    add_dirs: &[PathBuf],
    scratchpad: &Path,
    allowed_rules: &[String],
) -> Value {
    json!({
        "approvalPolicy": approval_policy(mode),
        "approvalsReviewer": approvals_reviewer(mode),
        "sandboxPolicy": sandbox_policy(mode, cwd, add_dirs, scratchpad, allowed_rules),
    })
}

fn sandbox_policy(
    mode: Mode,
    cwd: &Path,
    add_dirs: &[PathBuf],
    scratchpad: &Path,
    allowed_rules: &[String],
) -> Value {
    if mode == Mode::Plan {
        return json!({ "type": SANDBOX_POLICY_READ_ONLY });
    }
    let roots = writable_roots(cwd, add_dirs, scratchpad, allowed_rules);
    // Netzzugriff immer an: Paketinstallation und `git push` laufen sonst in die Sandbox.
    json!({
        "type": SANDBOX_POLICY_WORKSPACE_WRITE,
        "writableRoots": roots,
        "networkAccess": true,
    })
}

/// Arbeitsordner, `--add-dir`-Ordner, Scratchpad und vorhandene Ticket-Worktrees — nur Ordner, die
/// es gibt, weil Codex einen fehlenden beschreibbaren Ordner nicht anlegt. Ohne die nur lesbaren Ordner der
/// Regeln: Ein Haupt-Checkout kommt als `--add-dir` und ist doch nur lesbar (ADR 093). Ein `Edit`-Ordner darin
/// (eigener Worktree unter `.worktrees/`) bleibt beschreibbar; Codex nimmt den spezifischeren Ordner.
fn writable_roots(
    cwd: &Path,
    add_dirs: &[PathBuf],
    scratchpad: &Path,
    allowed_rules: &[String],
) -> Vec<String> {
    let mut candidates: Vec<PathBuf> = vec![paths::resolve(cwd, &cwd.to_string_lossy())];
    candidates.extend(
        add_dirs
            .iter()
            .map(|dir: &PathBuf| paths::resolve(cwd, &dir.to_string_lossy())),
    );
    if !scratchpad.as_os_str().is_empty() {
        candidates.push(paths::resolve(cwd, &scratchpad.to_string_lossy()));
    }
    candidates.extend(paths::existing_ticket_worktrees(allowed_rules));
    let read_only = paths::read_only_roots(allowed_rules);
    let edits = paths::edit_roots(allowed_rules);
    let mut roots: Vec<String> = Vec::new();
    for candidate in candidates {
        let root = candidate.to_string_lossy().into_owned();
        let is_read_only = paths::is_read_only(&candidate, &read_only, &edits);
        if candidate.is_dir() && !is_read_only && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::writable_roots;
    use crate::worktrees::model::WorktreeAccess;
    use crate::worktrees::test_support::{InRepository, in_repository, same_folder_rules};
    use crate::worktrees::{
        ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WorktreeScope, session_rules,
    };

    fn rules(world: &InRepository, scope: WorktreeScope) -> Vec<String> {
        session_rules(
            &[SessionRepository {
                name: "repo".to_owned(),
                repository_path: world.repo.clone(),
                base_ref: "dev".to_owned(),
                base_commit: String::new(),
                checkout: RepositoryCheckout::Main,
            }],
            &ProjectWorktreeDirs {
                active: vec![world.own.clone(), world.other.clone()],
                unmanaged: Vec::new(),
                scope,
            },
        )
    }

    /// Die beschreibbaren Ordner mit dem Haupt-Checkout als `--add-dir`, wie der Verwalter Codex startet.
    fn roots(world: &InRepository, scope: WorktreeScope) -> Vec<PathBuf> {
        let workspace = world.base.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("Workspace");
        writable_roots(
            &workspace,
            std::slice::from_ref(&world.repo),
            Path::new(""),
            &rules(world, scope),
        )
        .into_iter()
        .map(PathBuf::from)
        .collect()
    }

    fn writing_station(world: &InRepository) -> WorktreeScope {
        WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Write)))
    }

    #[test]
    fn codex_writes_the_own_worktree_inside_the_main_checkout() {
        let world = in_repository();
        assert!(roots(&world, writing_station(&world)).contains(&world.own));
        let free = roots(&world, WorktreeScope::Free);
        assert!(free.contains(&world.own), "{free:?}");
        assert!(free.contains(&world.other), "{free:?}");
    }

    #[test]
    fn codex_never_writes_the_rest_of_the_main_checkout() {
        let world = in_repository();
        for (scope, allowed) in [
            (WorktreeScope::Free, vec![&world.own, &world.other]),
            (writing_station(&world), vec![&world.own]),
            (
                WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Read))),
                Vec::new(),
            ),
        ] {
            let roots = roots(&world, scope);
            let inside: Vec<&PathBuf> = roots
                .iter()
                .filter(|root| root.starts_with(&world.repo))
                .collect();
            assert_eq!(inside, allowed, "{roots:?}");
        }
    }

    #[test]
    fn a_strictly_equal_edit_folder_frees_nothing_for_codex() {
        let world = in_repository();
        let workspace = world.base.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("Workspace");
        for same in same_folder_rules(&world.repo) {
            let mut allowed = rules(&world, writing_station(&world));
            allowed.push(same.clone());
            let roots: Vec<PathBuf> = writable_roots(
                &workspace,
                std::slice::from_ref(&world.repo),
                Path::new(""),
                &allowed,
            )
            .into_iter()
            .map(PathBuf::from)
            .collect();
            assert!(!roots.contains(&world.repo), "{same}: {roots:?}");
            assert!(roots.contains(&world.own), "{same}: {roots:?}");
        }
    }
}
