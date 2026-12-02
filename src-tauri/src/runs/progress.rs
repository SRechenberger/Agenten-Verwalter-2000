//! Fortschritt und letzte Zeile aus dem Ende der Ausgabe eines laufenden Befehls.
use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::model::{ProgressUnit, RunProgress};
use crate::background::output::strip_ansi;

/// So viel vom Ende der Ausgabedatei liest der Wächter je Durchgang.
pub const TAIL_BYTES: u64 = 4096;
/// Längere letzte Zeilen werden gekürzt.
pub const MAX_LAST_LINE_CHARS: usize = 160;

const PERCENT_TOTAL: u32 = 100;
/// Eine Zählung bis 1 sagt nichts über den Fortschritt.
const MIN_COUNT_TOTAL: u32 = 2;

/// `12/40`, `[ 3 / 9]`, `(7/12)` — nicht innerhalb eines Pfads wie `C:/a/2/3/x`.
static COUNT_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s\[(])(\d{1,7})\s?/\s?(\d{1,7})(?:$|[\s\]),.:;])")
        .expect("Muster ist ein Literal")
});
/// `45%`, `[ 45.5 %]`.
static PERCENT_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s\[(])(\d{1,3})(?:[.,]\d+)?\s?%").expect("Muster ist ein Literal")
});

/// Fortschritt der jüngsten Zeile mit Treffer und die letzte nicht leere Zeile.
pub fn read(tail: &str) -> (Option<RunProgress>, Option<String>) {
    let plain = strip_ansi(tail);
    let lines: Vec<&str> = plain
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|line: &&str| !line.is_empty())
        .collect();
    let last_line = lines.last().map(|line: &&str| shorten(line));
    let progress = lines
        .iter()
        .rev()
        .find_map(|line: &&str| line_progress(line));
    (progress, last_line)
}

fn line_progress(line: &str) -> Option<RunProgress> {
    let count = COUNT_PATTERN
        .captures_iter(line)
        .filter_map(|captures: Captures| count_of(&captures))
        .last();
    if count.is_some() {
        return count;
    }
    PERCENT_PATTERN
        .captures_iter(line)
        .filter_map(|captures: Captures| percent_of(&captures))
        .last()
}

fn count_of(captures: &Captures) -> Option<RunProgress> {
    let done: u32 = captures.get(1)?.as_str().parse().ok()?;
    let total: u32 = captures.get(2)?.as_str().parse().ok()?;
    if total < MIN_COUNT_TOTAL || done > total {
        return None;
    }
    Some(RunProgress {
        done,
        total,
        unit: ProgressUnit::Count,
    })
}

fn percent_of(captures: &Captures) -> Option<RunProgress> {
    let done: u32 = captures.get(1)?.as_str().parse().ok()?;
    if done > PERCENT_TOTAL {
        return None;
    }
    Some(RunProgress {
        done,
        total: PERCENT_TOTAL,
        unit: ProgressUnit::Percent,
    })
}

fn shorten(line: &str) -> String {
    match line.char_indices().nth(MAX_LAST_LINE_CHARS) {
        Some((end, _)) => line[..end].to_owned(),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress_of(text: &str) -> Option<RunProgress> {
        read(text).0
    }

    #[test]
    fn a_count_in_brackets_is_read_as_done_of_total() {
        let progress = progress_of("[ 3 / 9] baut\n").expect("Zählung");
        assert_eq!((progress.done, progress.total), (3, 9));
        assert_eq!(progress.unit, ProgressUnit::Count);
    }

    #[test]
    fn a_percentage_is_read_with_a_total_of_one_hundred() {
        let progress = progress_of("Lade 45,5 %\n").expect("Prozent");
        assert_eq!((progress.done, progress.total), (45, 100));
        assert_eq!(progress.unit, ProgressUnit::Percent);
    }

    #[test]
    fn a_path_is_no_count_and_a_total_of_one_says_nothing() {
        assert_eq!(progress_of("C:/a/2/3/x.rs"), None);
        assert_eq!(progress_of("Schritt 1/1"), None);
        assert_eq!(progress_of("Schritt 5/3"), None);
    }

    #[test]
    fn the_newest_line_with_a_hit_wins() {
        let progress = progress_of("[1/4] a\n[2/4] b\nohne Zahl\n").expect("Zählung");
        assert_eq!(progress.done, 2);
    }

    #[test]
    fn the_last_line_is_plain_text_without_ansi_and_at_most_160_characters() {
        let long = "ä".repeat(300);
        let (_, last) = read(&format!("erste\n\u{1b}[32mgrün\u{1b}[0m\n{long}\n\n"));
        assert_eq!(
            last.map(|line| line.chars().count()),
            Some(MAX_LAST_LINE_CHARS)
        );
        let (_, last) = read("erste\n\u{1b}[32mgrün\u{1b}[0m\n");
        assert_eq!(last.as_deref(), Some("grün"));
    }
}
