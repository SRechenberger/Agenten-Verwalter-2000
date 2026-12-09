//! Migration 044 (ADR 084) auf einem Bestand mit Umsetzungen, und Sessions ohne Vorhaben in der Tabelle.
use rusqlite::Connection;

use crate::db::migrations;
use crate::db::sessions::{self as session_rows, SessionRow};

/// Die Schemaversion vor der Sprint-Migration, an ihrem Inhalt bestimmt: Folgen ihr weitere, prüft der
/// Test weiter 044; wird die Datei umbenannt, bricht er beim Kompilieren.
fn before_sprints() -> usize {
    migrations::first(usize::MAX)
        .position(|script| script == include_str!("../migrations/044_sprints.sql"))
        .expect("Migration 044 in der Liste")
}

/// Ein Bestand im Stand vor der Migration: ein Vorhaben, zwei Sessions, eine unfertige und eine fertige
/// Umsetzung desselben Masters, Phasen, Stationen (eine mit Session) und eine Änderung.
fn old_database() -> Connection {
    let connection = Connection::open_in_memory().expect("Datenbank");
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .expect("Fremdschlüssel");
    for script in migrations::first(before_sprints()) {
        connection.execute_batch(script).expect("alte Migration");
    }
    let columns: Vec<String> = connection
        .prepare(
            "SELECT name FROM pragma_table_info('sessions') \
             WHERE \"notnull\" = 1 AND dflt_value IS NULL AND name <> 'id'",
        )
        .expect("Spalten")
        .query_map([], |row| row.get(0))
        .expect("lesbar")
        .collect::<rusqlite::Result<_>>()
        .expect("Zeilen");
    let names = columns.join(", ");
    let values = vec!["'x'"; columns.len()].join(", ");
    connection
        .execute_batch(&format!(
            "PRAGMA user_version = {before}; \
             INSERT INTO projects (id, name, created_at) VALUES ('p', 'Vorhaben', 1.0); \
             INSERT INTO sessions (id, {names}) VALUES ('m', {values}), ('s', {values}); \
             UPDATE sessions SET project_id = 'p'; \
             INSERT INTO implementations (id, project_id, name, created_at, master_session_id, \
                 auto_resume, cancelled_at) \
                 VALUES ('offen', 'p', 'Offen', 2.0, 'm', 1, NULL); \
             INSERT INTO implementations (id, project_id, name, created_at, master_session_id, \
                 finished_at) VALUES ('fertig', 'p', 'Fertig', 1.0, 'm', 3.0); \
             INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                 VALUES ('lane', 'offen', 0, 'a', 'Lane'), ('alt', 'fertig', 0, 'a', 'Alt'); \
             INSERT INTO implementation_stations (id, phase_id, position, stage, session_id, plan_id) \
                 VALUES ('st1', 'lane', 0, 'Umsetzung', 's', 'a-1'), ('st2', 'lane', 1, 'Review', NULL, 'a-2'), \
                        ('st3', 'alt', 0, 'Umsetzung', NULL, 'a-1'); \
             INSERT INTO implementation_changes (id, implementation_id, at, summary, \
                 stations_before, stations_after) VALUES ('c1', 'offen', 2.5, 'Plan', 1, 2);",
            before = before_sprints(),
        ))
        .expect("Bestand");
    connection
}

fn count(connection: &Connection, table: &str) -> i64 {
    connection
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("Zahl")
}

fn broken_references(connection: &Connection) -> usize {
    connection
        .prepare("PRAGMA foreign_key_check")
        .expect("Prüfung")
        .query_map([], |_| Ok(()))
        .expect("lesbar")
        .count()
}

#[test]
fn the_sprint_migration_keeps_implementations_stations_and_changes_with_their_index_and_references()
{
    let mut connection = old_database();
    let tables = [
        "implementations",
        "implementation_phases",
        "implementation_stations",
        "implementation_changes",
        "sessions",
        "projects",
    ];
    let before: Vec<i64> = tables
        .iter()
        .map(|table| count(&connection, table))
        .collect();
    assert_eq!(broken_references(&connection), 0, "vorher");

    migrations::run(&mut connection).expect("wandert");

    let after: Vec<i64> = tables
        .iter()
        .map(|table| count(&connection, table))
        .collect();
    assert_eq!(before, after, "alle Zeilen bleiben");
    assert_eq!(broken_references(&connection), 0, "nachher");
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("Version");
    assert_eq!(version, migrations::LATEST);
    let kept: (String, String, Option<f64>, bool, Option<String>) = connection
        .query_row(
            "SELECT project_id, master_session_id, finished_at, auto_resume, sprint_id \
             FROM implementations WHERE id = 'offen'",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .expect("Zeile");
    assert_eq!(kept, ("p".to_owned(), "m".to_owned(), None, true, None));
    // Index 036 wirkt weiter: Derselbe Master führt keine zweite unfertige Umsetzung.
    let second = connection.execute(
        "INSERT INTO implementations (id, project_id, name, created_at, master_session_id) \
         VALUES ('zweite', 'p', 'Zweite', 4.0, 'm')",
        [],
    );
    assert!(
        second.is_err(),
        "Index implementations_one_unfinished_per_master"
    );
    // Die Kind-Tabellen verweisen weiter auf die neue Tabelle: Löschen nimmt sie mit.
    connection
        .execute("DELETE FROM implementations WHERE id = 'offen'", [])
        .expect("gelöscht");
    assert_eq!(count(&connection, "implementation_phases"), 1);
    assert_eq!(count(&connection, "implementation_stations"), 1);
    assert_eq!(count(&connection, "implementation_changes"), 0);
}

#[test]
fn after_the_sprint_migration_an_implementation_belongs_to_a_sprint_instead_of_a_project() {
    let mut connection = old_database();
    migrations::run(&mut connection).expect("wandert");
    connection
        .execute_batch(
            "INSERT INTO sprints (id, title, workspace, created_at) \
                 VALUES ('sp', 'Sprint', 'w', '2026-11-30T10:00:00Z'); \
             INSERT INTO implementations (id, sprint_id, name, created_at, master_session_id) \
                 VALUES ('plan', 'sp', 'Plan', 5.0, 'sm');",
        )
        .expect("Umsetzung ohne Vorhaben");
    let row: (Option<String>, Option<String>) = connection
        .query_row(
            "SELECT project_id, sprint_id FROM implementations WHERE id = 'plan'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("Zeile");
    assert_eq!(row, (None, Some("sp".to_owned())));
    assert!(
        connection
            .execute(
                "INSERT INTO implementations (id, sprint_id, name, created_at) \
                 VALUES ('kaputt', 'fehlt', 'Kaputt', 6.0)",
                [],
            )
            .is_err(),
        "sprint_id verweist auf sprints"
    );
}

fn row(id: &str, project_id: Option<&str>, sprint_id: Option<&str>) -> SessionRow {
    use crate::agents::event::{Effort, Mode, ModelId};
    use crate::sessions::model::SessionStatus;
    SessionRow {
        id: id.to_owned(),
        name: "Sprint-Master".to_owned(),
        status: SessionStatus::Paused,
        model: ModelId::Sonnet,
        effort: Effort::High,
        mode: Mode::Auto,
        created_at: 1.0,
        running_ms: 0.0,
        context_used: 0,
        context_window: 0,
        has_agent_history: false,
        workspace_dir: Some("w".to_owned()),
        scratchpad_dir: None,
        project_id: project_id.map(str::to_owned),
        sprint_id: sprint_id.map(str::to_owned),
        number: 1,
        tldr: None,
        tldr_at: None,
        tldr_seq: None,
        last_activity_at: 1.0,
        seen_at: 1.0,
        handoff_line: None,
        chrome: false,
        codex_model: None,
        prompt_cache: None,
        name_auto: true,
        inquiry_of: None,
        agent_prompt: None,
        answer_at: None,
        answer_excerpt: None,
        answer_kind: None,
        answer_line: None,
        card_dismissed_at: None,
        endpoint: None,
    }
}

#[test]
fn a_session_of_a_sprint_survives_saving_and_loading_and_none_without_project_and_sprint_is_kept() {
    let mut connection = Connection::open_in_memory().expect("Datenbank");
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .expect("Fremdschlüssel");
    migrations::run(&mut connection).expect("Schema");
    connection
        .execute(
            "INSERT INTO sprints (id, title, workspace, created_at) \
             VALUES ('sp', 'Sprint', 'w', '2026-11-30T10:00:00Z')",
            [],
        )
        .expect("Sprint");
    session_rows::upsert(&connection, &row("master", None, Some("sp"))).expect("gespeichert");
    assert!(
        session_rows::upsert(&connection, &row("leer", None, None)).is_err(),
        "ohne Vorhaben und ohne Sprint wird nichts angelegt"
    );
    assert!(
        session_rows::upsert(&connection, &row("beides", Some("p"), Some("sp"))).is_err(),
        "nicht beides zugleich"
    );
    // Eine Zeile ohne beides, wie sie ein älterer Stand hätte hinterlassen können: Sie wird nicht
    // geladen, und es entsteht kein Vorhaben aus ihr (früher `COALESCE(project_id, id)`).
    connection
        .execute(
            "INSERT INTO sessions (id, name, status, model, effort, mode, created_at, running_ms, \
             context_used, context_window, has_agent_history) \
             VALUES ('waise', 'n', 'paused', 'sonnet', 'high', 'auto', 0, 0, 0, 0, 0)",
            [],
        )
        .expect("Waise");
    let loaded = session_rows::load_active(&connection).expect("geladen");
    let ids: Vec<&str> = loaded.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["master"]);
    assert_eq!(loaded[0].project_id, None);
    assert_eq!(loaded[0].sprint_id.as_deref(), Some("sp"));
    let projects: i64 = connection
        .query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))
        .expect("Zahl");
    assert_eq!(projects, 0, "kein erfundenes Vorhaben");
}

#[test]
fn migration_055_adds_hand_stations_with_forward_to_a_database_of_the_version_before() {
    use crate::db::sprints::{load, update_fields};
    use crate::sprints::model::HandStations;
    let mut connection = Connection::open_in_memory().expect("Datenbank");
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .expect("Fremdschlüssel");
    let before = migrations::first(usize::MAX)
        .position(|script| script == include_str!("../migrations/055_sprint_hand_stations.sql"))
        .expect("Migration 055 in der Liste");
    for script in migrations::first(before) {
        connection.execute_batch(script).expect("alte Migration");
    }
    connection
        .execute_batch(&format!("PRAGMA user_version = {before}"))
        .expect("Version");
    connection
        .execute(
            "INSERT INTO sprints (id, title, workspace, created_at) \
             VALUES ('alt', 'Alter Sprint', '/w', '2026-12-01T00:00:00Z')",
            [],
        )
        .expect("Sprint der alten Version");
    migrations::run(&mut connection).expect("wandert");
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("Version");
    assert_eq!(version, migrations::LATEST);
    let old = load(&connection, "alt").expect("lesbar").expect("Zeile");
    assert_eq!(
        old.hand_stations,
        HandStations::Forward,
        "Standard `forward`"
    );
    let mut changed = old;
    changed.hand_stations = HandStations::Confirm;
    update_fields(&connection, &changed).expect("gespeichert");
    let stored = load(&connection, "alt").expect("lesbar").expect("Zeile");
    assert_eq!(stored.hand_stations, HandStations::Confirm);
}
