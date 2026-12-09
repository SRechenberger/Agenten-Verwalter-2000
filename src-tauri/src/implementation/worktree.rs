//! Ein Schreiber je Worktree (ADR 093): Zwei Stationen mit `access: write` auf denselben Ordner müssen über
//! `after` geordnet sein, auch über Zwischenstationen. Sonst lehnen `implementation_create` und
//! `implementation_edit` ab.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::db::implementations::StationRow;
use crate::worktrees::model::WorktreeAccess;
use crate::worktrees::normalized_dir;

/// Prüft den ganzen Plan: `folder_of` nennt den Ordner einer Station (aufgelöst oder geplant), `None` ohne
/// Worktree. Fertige und verworfene Stationen zählen nicht, gestartete mit. Der Satz nennt beide Stationen mit ihrer
/// Kennung: `<A>` ist die spätere im Plan, `<B>` die frühere.
pub fn check_single_writers(
    plan: &[StationRow],
    folder_of: &dyn Fn(&StationRow) -> Option<PathBuf>,
) -> Result<(), String> {
    let writers: Vec<(&StationRow, PathBuf)> = plan
        .iter()
        .filter(|row: &&StationRow| {
            row.completed_at.is_none()
                && row.discarded_at.is_none()
                && row
                    .worktree
                    .as_ref()
                    .is_some_and(|spec| spec.access() == WorktreeAccess::Write)
        })
        .filter_map(|row: &StationRow| folder_of(row).map(|folder: PathBuf| (row, folder)))
        .collect();
    let after: HashMap<&str, &[String]> = plan
        .iter()
        .map(|row: &StationRow| (row.plan_id.as_str(), row.after.as_slice()))
        .collect();
    for (index, (later, folder)) in writers.iter().enumerate() {
        for (earlier, other) in &writers[..index] {
            if normalized_dir(folder) != normalized_dir(other) {
                continue;
            }
            if precedes(&after, &earlier.plan_id, &later.plan_id)
                || precedes(&after, &later.plan_id, &earlier.plan_id)
            {
                continue;
            }
            let (a, b) = (&later.plan_id, &earlier.plan_id);
            return Err(format!(
                "Abgelehnt: {a} und {b} könnten gleichzeitig in {} schreiben. Ein Worktree hat zu jeder \
                 Zeit höchstens einen Schreiber. Ordne {a} nach {b} (after) oder nenne einen eigenen \
                 Worktree (worktree: {{ repository, branch }}).",
                folder.display()
            ));
        }
    }
    Ok(())
}

/// Steht `first` vor `second`: Nennt `second` es in `after`, direkt oder über Vorgänger?
fn precedes(after: &HashMap<&str, &[String]>, first: &str, second: &str) -> bool {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut open: Vec<&str> = vec![second];
    while let Some(current) = open.pop() {
        for predecessor in after.get(current).copied().unwrap_or_default() {
            if predecessor == first {
                return true;
            }
            if seen.insert(predecessor.as_str()) {
                open.push(predecessor.as_str());
            }
        }
    }
    false
}

#[cfg(test)]
mod tests;
