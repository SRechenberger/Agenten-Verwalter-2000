use std::path::PathBuf;

use super::model::{HandStations, Sprint, SprintInput, SprintPatch};
use super::*;

/// Ein Wegwerf-Ordner unter dem Temp-Ordner; er wird beim Verlassen entfernt.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "verwalter-sprints-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sprint() -> Sprint {
    Sprint {
        id: "s".to_owned(),
        title: "Sprint 1".to_owned(),
        goal: "Ziel".to_owned(),
        starts_on: Some("2026-12-01".to_owned()),
        ends_on: Some("2026-12-14".to_owned()),
        parallel_max: Some(2),
        hand_stations: Default::default(),
        paused: false,
        started: false,
        workspace: String::new(),
        master_session_id: None,
        implementation_id: None,
        created_at: "2026-11-30T10:00:00Z".to_owned(),
        finished_at: None,
        cancelled_at: None,
    }
}

#[test]
fn a_sprint_needs_a_title_valid_days_in_order_and_parallel_max_of_at_least_one() {
    assert!(validate(&sprint()).is_ok());
    let blank = Sprint {
        title: "  ".to_owned(),
        ..sprint()
    };
    assert!(validate(&blank).is_err(), "leerer Titel");
    for day in [
        "2026-13-01",
        "2026-1-01",
        "01.12.2026",
        "2026-12-00",
        "heute",
    ] {
        let wrong = Sprint {
            starts_on: Some(day.to_owned()),
            ..sprint()
        };
        assert!(validate(&wrong).is_err(), "{day}");
    }
    let reversed = Sprint {
        starts_on: Some("2026-12-15".to_owned()),
        ..sprint()
    };
    assert!(validate(&reversed).is_err(), "Ende vor Start");
    let zero = Sprint {
        parallel_max: Some(0),
        ..sprint()
    };
    assert!(validate(&zero).is_err(), "Parallel max. 0");
    let open = Sprint {
        starts_on: None,
        ends_on: None,
        parallel_max: None,
        ..sprint()
    };
    assert!(validate(&open).is_ok(), "ohne Zeitraum und Grenze");
}

#[test]
fn a_patch_changes_only_present_fields_and_null_clears_a_nullable_one() {
    let patch: SprintPatch =
        serde_json::from_str(r#"{"title":" Neu ","endsOn":null}"#).expect("lesbar");
    let mut changed = sprint();
    apply_patch(&mut changed, patch);
    assert_eq!(changed.title, "Neu");
    assert_eq!(changed.goal, "Ziel", "fehlt: bleibt");
    assert_eq!(
        changed.starts_on.as_deref(),
        Some("2026-12-01"),
        "fehlt: bleibt"
    );
    assert_eq!(changed.ends_on, None, "null: geleert");
    assert_eq!(changed.parallel_max, Some(2));
}

#[test]
fn the_sprint_workspace_lies_under_sprints_with_artefakte_and_scratchpad() {
    let data = Scratch::new("workspace");
    let workspace = create_workspace(&data.0, "0123456789abcdef").expect("angelegt");
    assert_eq!(workspace, data.0.join(SPRINTS_DIR).join("01234567"));
    assert!(workspace.join(".artefakte").is_dir());
    assert!(workspace.join(".scratchpad").is_dir());
    let second = create_workspace(&data.0, "01234567-zweiter").expect("angelegt");
    assert_eq!(
        second,
        data.0.join(SPRINTS_DIR).join("01234567-zweiter"),
        "belegt: die volle ID"
    );
}

#[test]
fn delete_is_refused_once_a_station_of_the_sprint_implementation_has_started() {
    assert!(refuse_delete_after_start(false).is_ok());
    assert!(refuse_delete_after_start(true).is_err());
}

#[test]
fn hand_stations_default_to_forward_and_a_patch_changes_them_only_when_present() {
    let input: SprintInput = serde_json::from_str(
        r#"{"title":"T","goal":"","startsOn":null,"endsOn":null,"parallelMax":null,"task":"x","model":"sonnet","effort":"high"}"#,
    )
    .expect("ohne handStations lesbar");
    assert_eq!(
        input.hand_stations.unwrap_or_default(),
        HandStations::Forward
    );
    assert_eq!(sprint().hand_stations, HandStations::Forward);
    let absent: SprintPatch = serde_json::from_str(r#"{"title":"Neu"}"#).expect("lesbar");
    let mut changed = sprint();
    changed.hand_stations = HandStations::Confirm;
    apply_patch(&mut changed, absent);
    assert_eq!(
        changed.hand_stations,
        HandStations::Confirm,
        "fehlt: bleibt"
    );
    let present: SprintPatch =
        serde_json::from_str(r#"{"handStations":"forward"}"#).expect("lesbar");
    apply_patch(&mut changed, present);
    assert_eq!(changed.hand_stations, HandStations::Forward);
    let json = serde_json::to_value(&changed).expect("json");
    assert_eq!(json["handStations"], "forward", "camelCase auf der Grenze");
}
