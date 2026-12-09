//! Sprint (ADR 084, Taiga 353): eine Ebene über allen Vorhaben. Ein Sprint hat einen eigenen Workspace
//! `<Daten>/sprints/<8 Zeichen der ID>` mit `.artefakte` und `.scratchpad` wie ein Vorhaben; sein Master
//! ist eine Session ohne Vorhaben, sein Plan eine Umsetzung ohne Vorhaben. Hier liegt, was ohne Registry
//! auskommt: Prüfen der Eingaben, Anlegen des Workspaces, Anwenden einer Änderung. Anlegen und Löschen
//! samt Master laufen über `SessionRegistry` (`sessions/registry/sprint.rs`).
pub mod freedoms;
pub mod model;
pub mod tools;

use std::fs;
use std::path::{Path, PathBuf};

use crate::artifacts;
use crate::error::CommandError;

use self::model::{Sprint, SprintPatch};

/// Das Ereignis mit der ganzen Liste nach jeder Änderung.
pub const SPRINTS_CHANGED_EVENT: &str = "sprints://changed";
/// Ordner der Sprint-Workspaces unter dem Datenordner.
pub const SPRINTS_DIR: &str = "sprints";
const SCRATCHPAD_DIR: &str = ".scratchpad";
const SHORT_ID_CHARS: usize = 8;

const TITLE_MISSING: &str = "Ein Sprint braucht einen Titel.";
const TASK_MISSING: &str = "„Neuer Sprint“ braucht einen Auftrag für den Sprint-Master.";
const PARALLEL_ZERO: &str = "„Parallel max.“ eines Sprints ist mindestens 1.";
const STARTED_STATION: &str =
    "Der Sprint lässt sich nicht löschen: Eine Station seiner Umsetzung ist schon gestartet.";

/// Prüft Titel, Zeitraum und „Parallel max.“ eines Sprints.
pub fn validate(sprint: &Sprint) -> Result<(), CommandError> {
    if sprint.title.trim().is_empty() {
        return Err(CommandError::Implementation(TITLE_MISSING.to_owned()));
    }
    for (label, day) in [("Start", &sprint.starts_on), ("Ende", &sprint.ends_on)] {
        if let Some(day) = day
            && !is_day(day)
        {
            return Err(CommandError::Implementation(format!(
                "{label} des Sprints ist kein Datum der Form JJJJ-MM-TT: {day}"
            )));
        }
    }
    if let (Some(starts_on), Some(ends_on)) = (&sprint.starts_on, &sprint.ends_on)
        && ends_on < starts_on
    {
        return Err(CommandError::Implementation(format!(
            "Das Ende des Sprints ({ends_on}) liegt vor seinem Start ({starts_on})."
        )));
    }
    if sprint.parallel_max == Some(0) {
        return Err(CommandError::Implementation(PARALLEL_ZERO.to_owned()));
    }
    Ok(())
}

/// Der Planungsauftrag des Sprint-Masters darf nicht leer sein.
pub fn require_task(task: &str) -> Result<(), CommandError> {
    if task.trim().is_empty() {
        return Err(CommandError::Implementation(TASK_MISSING.to_owned()));
    }
    Ok(())
}

/// `sprint_delete` nur ohne gestartete Station der Sprint-Umsetzung.
pub fn refuse_delete_after_start(has_started_station: bool) -> Result<(), CommandError> {
    if has_started_station {
        return Err(CommandError::Implementation(STARTED_STATION.to_owned()));
    }
    Ok(())
}

/// `JJJJ-MM-TT` mit Monat 1–12 und Tag 1–31; mehr prüft die Anzeige nicht.
fn is_day(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    let digits = |part: &str, length: usize| {
        part.len() == length && part.bytes().all(|byte: u8| byte.is_ascii_digit())
    };
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let month: u32 = month.parse().unwrap_or(0);
    let day: u32 = day.parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

/// Die Änderung auf den Sprint anwenden; Titel und Ziel werden getrimmt.
pub fn apply_patch(sprint: &mut Sprint, patch: SprintPatch) {
    if let Some(title) = patch.title {
        sprint.title = title.trim().to_owned();
    }
    if let Some(goal) = patch.goal {
        sprint.goal = goal.trim().to_owned();
    }
    if let Some(starts_on) = patch.starts_on {
        sprint.starts_on = starts_on;
    }
    if let Some(ends_on) = patch.ends_on {
        sprint.ends_on = ends_on;
    }
    if let Some(parallel_max) = patch.parallel_max {
        sprint.parallel_max = parallel_max;
    }
    if let Some(hand_stations) = patch.hand_stations {
        sprint.hand_stations = hand_stations;
    }
}

/// Legt den Workspace des Sprints an: `<data_dir>/sprints/<8 Zeichen>` (belegt: die volle ID) mit
/// `.artefakte` und `.scratchpad`.
pub fn create_workspace(data_dir: &Path, sprint_id: &str) -> Result<PathBuf, CommandError> {
    let root = data_dir.join(SPRINTS_DIR);
    let short_id: String = sprint_id.chars().take(SHORT_ID_CHARS).collect();
    let mut workspace = root.join(short_id);
    if workspace.exists() {
        workspace = root.join(sprint_id);
    }
    fs::create_dir_all(workspace.join(artifacts::DIR_NAME))?;
    fs::create_dir_all(workspace.join(SCRATCHPAD_DIR))?;
    Ok(workspace)
}

/// Jetzt als RFC 3339 in UTC, sekundengenau.
pub fn now_text() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed: std::time::Duration| elapsed.as_secs());
    crate::codex::rate_limits::iso_utc(seconds)
}

#[cfg(test)]
mod tests;
