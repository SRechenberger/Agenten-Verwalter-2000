//! Zeigt, was die Changes für eine Session aus einer **Kopie** der Datenbank ermitteln. Aufruf:
//! `cargo run --manifest-path src-tauri/Cargo.toml --example changes-probe -- <Datenbank-Kopie> <Session-ID> [session|project] [<Schlüssel> <Pfad> [<von> <bis>]]`.
//! Ohne Schlüssel die Changes als JSON, mit Schlüssel und Pfad den Diff dieser Datei (Blickwinkel
//! „alles“, mit `PROBE_SCOPE=committed|uncommitted` ein anderer) samt Zeilenzahl der neuen Fassung, mit `<von> <bis>` zusätzlich diese Zeilen. Die Wurzeln der Ticket-Worktrees und, für die Reichweite `session`, die Suchordner der
//! Commit-Suche gehen nach stderr.
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use verwalter_lib::changes::attribution::Ownership;
use verwalter_lib::changes::model::ChangeScope;
use verwalter_lib::changes::{self, ChangesInput, scan, sources};
use verwalter_lib::db::projects::{self, ProjectRow};
use verwalter_lib::db::sessions::{self, SessionRow};
use verwalter_lib::db::{
    Database, session_commits, session_files, session_repositories, session_ticket_worktrees,
};
use verwalter_lib::worktrees::{self, TicketRoot};

const USAGE: &str = "Aufruf: changes-probe <Datenbank-Kopie> <Session-ID> [session|project] [<Schlüssel> <Pfad> [<von> <bis>]]";
const DIFF_PREVIEW_LINES: usize = 20;

/// Reichweite wie in der Oberfläche: nur die Session oder alle Sessions ihres Vorhabens.
enum Reach {
    Session,
    Project,
}

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let (Some(database_path), Some(session_id)) = (arguments.first(), arguments.get(1)) else {
        eprintln!("{USAGE}");
        return Ok(ExitCode::from(2));
    };
    let reach = match arguments.get(2).map(String::as_str) {
        None | Some("session") => Reach::Session,
        Some("project") => Reach::Project,
        Some(_) => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    };
    let diff_target = match (arguments.get(3), arguments.get(4)) {
        (Some(key), Some(path)) => Some((key.as_str(), path.as_str())),
        (None, None) => None,
        _ => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    };
    let range: Option<(u32, u32)> = match (arguments.get(5), arguments.get(6)) {
        (Some(from), Some(to)) => match (from.parse::<u32>(), to.parse::<u32>()) {
            (Ok(from), Ok(to)) if diff_target.is_some() => Some((from, to)),
            _ => {
                eprintln!("{USAGE}");
                return Ok(ExitCode::from(2));
            }
        },
        (None, None) => None,
        _ => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    };
    let database_path = PathBuf::from(database_path);
    // `Database::open` führt Migrationen aus: gegen die Datenbank der App liefe das neben ihr her.
    if is_app_database(&database_path) {
        eprintln!(
            "Nur gegen eine Kopie: {} ist die Datenbank der App.",
            database_path.display()
        );
        return Ok(ExitCode::from(2));
    }
    let database = Database::open(&database_path)?;
    let (input, scan_input) = database.with(|connection| {
        let rows = sessions::load_active(connection)?;
        let Some(row) = rows.iter().find(|row: &&SessionRow| row.id == *session_id) else {
            return Err(verwalter_lib::error::CommandError::Internal(format!(
                "Session {session_id} ist nicht aktiv oder unbekannt"
            )));
        };
        let repositories = session_repositories::load(connection, session_id)?;
        let session_ids: Vec<String> = match reach {
            Reach::Session => vec![session_id.clone()],
            Reach::Project => rows
                .iter()
                .filter(|other: &&SessionRow| other.project_id == row.project_id)
                .map(|other: &SessionRow| other.id.clone())
                .collect(),
        };
        let mut remembered: Vec<(u32, String)> = Vec::new();
        for id in &session_ids {
            for (position, folder) in session_ticket_worktrees::load(connection, id)? {
                let is_known = remembered
                    .iter()
                    .any(|(known_position, known): &(u32, String)| {
                        *known_position == position && known.eq_ignore_ascii_case(&folder)
                    });
                if !is_known {
                    remembered.push((position, folder));
                }
            }
        }
        let own = Ownership {
            commits: session_commits::load_for(connection, &session_ids)?,
            touched: session_files::load_for(connection, &session_ids)?,
            untracked_before: sessions::untracked_before(connection, &session_ids)?,
            folders: Vec::new(),
        };
        let since_ms = match reach {
            Reach::Session => row.created_at,
            Reach::Project => projects::load_active(connection)?
                .iter()
                .find(|project: &&ProjectRow| {
                    row.project_id.as_deref() == Some(project.id.as_str())
                })
                .map_or(row.created_at, |project: &ProjectRow| project.created_at),
        };
        let ticket_roots = worktrees::ticket_roots(&repositories);
        print_roots(&ticket_roots);
        let workspace = PathBuf::from(row.workspace_dir.clone().unwrap_or_default());
        // Die Commit-Suche der App kennt nur die gemerkten Ticket-Worktrees der Session und
        // rechnet ab deren Anlegen; die Changes der Reichweite „Session“ kennen mehr.
        let discovered = worktrees::discover(&repositories, &own.touched);
        let scan_input = ChangesInput {
            workspace: workspace.clone(),
            repositories: repositories.clone(),
            ticket_roots: ticket_roots.clone(),
            ticket_folders: remembered.clone(),
            discovered: discovered.clone(),
            since_ms: row.created_at,
            worktree_bases: Vec::new(),
            own: Ownership::default(),
        };
        let ticket_folders = sources::scope_ticket_folders(&ticket_roots, remembered, &own.touched);
        let input = ChangesInput {
            workspace,
            repositories,
            ticket_roots,
            ticket_folders,
            discovered,
            since_ms,
            worktree_bases: Vec::new(),
            own,
        };
        Ok((input, scan_input))
    })?;
    if matches!(reach, Reach::Session) {
        print_scan_dirs(&scan_input);
    }

    let Some((key, path)) = diff_target else {
        println!("{}", serde_json::to_string_pretty(&changes::load(&input))?);
        return Ok(ExitCode::SUCCESS);
    };
    let scope = match env::var("PROBE_SCOPE").as_deref() {
        Ok("committed") => ChangeScope::Committed,
        Ok("uncommitted") => ChangeScope::Uncommitted,
        _ => ChangeScope::All,
    };
    let diff = sources::find(&input, key)
        .and_then(|source| changes::file_diff(&source, path, scope, &input.own));
    match diff {
        Ok(diff) => {
            println!("{} Zeilen", diff.lines.len());
            let count = diff
                .new_line_count
                .map_or_else(|| "—".to_owned(), |count: u32| count.to_string());
            println!("neue Zeilen: {count}");
            for line in diff.lines.iter().take(DIFF_PREVIEW_LINES) {
                println!("{:?}  {}", line.kind, line.text);
            }
            if let Some((from, to)) = range {
                let lines = sources::find(&input, key).and_then(|source| {
                    changes::file_lines(&source, path, scope, &input.own, from, to)
                });
                match lines {
                    Ok(lines) => {
                        println!("Zeilen {from}–{to}: {} geliefert", lines.lines.len());
                        for (offset, text) in lines.lines.iter().enumerate() {
                            println!("{:>5}  {text}", usize::try_from(from).unwrap_or(0) + offset);
                        }
                    }
                    Err(error) => {
                        println!("Fehler: {error}");
                        return Ok(ExitCode::from(1));
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            println!("Fehler: {error}");
            Ok(ExitCode::from(1))
        }
    }
}

fn is_app_database(path: &Path) -> bool {
    let Some(profile) = env::var_os("USERPROFILE") else {
        return false;
    };
    let app_database = Path::new(&profile).join(".verwalter").join("verwalter.db");
    match (fs::canonicalize(path), fs::canonicalize(app_database)) {
        (Ok(given), Ok(app)) => given == app,
        _ => false,
    }
}

fn print_scan_dirs(input: &ChangesInput) {
    for scan_dir in scan::session_dirs(input) {
        eprintln!(
            "Suchordner: {} ab {}",
            scan_dir.dir.display(),
            scan_dir.base
        );
    }
}

fn print_roots(roots: &[TicketRoot]) {
    eprintln!("Wurzeln:");
    for root in roots {
        let inner = root.inner.as_deref().unwrap_or("-");
        eprintln!("  {}  {}  inner={inner}", root.position, root.prefix);
    }
}
