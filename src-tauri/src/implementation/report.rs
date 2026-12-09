//! Lagebericht einer Umsetzung als Text: für `implementation_get`, die Ansicht und Rückfragen.
use std::fs;

use chrono::{DateTime, Local, TimeZone};

use super::changes::describe;
use super::model::{
    ChangeView, ImplementationView, PhaseView, StationState, StationView, station_label,
};
use crate::file_links::{self, LinkRoots};

const INQUIRY_LINE: &str =
    "Diese Session ist eine Rückfrage: lesen, erklären, umplanen; keinen Code ändern.";
// Die Zeile „Jetzt“ einer nicht begonnenen Umsetzung (#53): Ohne den Benutzer startet nichts.
const NOT_BEGUN: &str = "nichts läuft; die Stationen startet der Verwalter, sobald der Benutzer die \
     Umsetzung gestartet hat (mit „Umsetzung starten“ oder ▶ an einer Station)";
// Dasselbe für die Umsetzung eines Sprints: Dort startet „▶ Sprint starten“ (B3).
const NOT_BEGUN_SPRINT: &str = "nichts läuft; die Sprint-Stationen startet der Verwalter, sobald der \
     Benutzer „▶ Sprint starten“ gedrückt hat";
const INDENT: &str = "  ";
// Nicht „ · “: Das steht schon in der Anzeige einer Station („C-5 · Review“).
const SEPARATOR: &str = "; ";
const GOAL_FILE: &str = "README.md";
const MAX_GOAL_CHARS: usize = 300;
const PLAN_CHANGED: &str = "Plan geändert";
const STATE_CHANGED: &str = "Stand geändert";

/// Angaben, die nicht in der Ansicht stehen, sondern aus Dateien und Git kommen. Fehlt eine, fehlt
/// ihre Zeile im Bericht.
#[derive(Debug, Default)]
pub struct Extras {
    /// Erste Textzeile der README der Quelle.
    pub goal: Option<String>,
    /// Zahl der Dateien unter „Alle“ in der Reichweite Vorhaben.
    pub changed_files: Option<u32>,
}

pub fn text(view: &ImplementationView, now_ms: f64, for_inquiry: bool) -> String {
    text_with(view, now_ms, for_inquiry, &Extras::default())
}

pub fn text_with(
    view: &ImplementationView,
    now_ms: f64,
    for_inquiry: bool,
    extras: &Extras,
) -> String {
    let mut lines: Vec<String> = vec![format!(
        "Lage: Umsetzung {} — Stand {}",
        view.name,
        clock(now_ms)
    )];
    if for_inquiry {
        lines.push(INQUIRY_LINE.to_owned());
    }
    if !view.source.is_empty() {
        lines.push(format!("Quelle: {}", view.source));
    }
    if let Some(goal) = &extras.goal {
        lines.push(format!("Ziel: {goal}"));
    }
    lines.push(format!(
        "Stand: Lane {} von {} · {} von {} Sessions fertig",
        view.current_phase,
        view.phases.len(),
        view.stations_done,
        view.stations_total
    ));
    // Die Grenze gilt app-weit (ADR 068); hier nur, wie viele Stationen dieser Umsetzung warten.
    if view.queued > 0 {
        lines.push(format!("Warteschlange (app-weit): {}", view.queued));
    }
    let starts: Vec<&str> = stations(view)
        .filter(|(_, station): &(&PhaseView, &StationView)| station.after.is_empty())
        .map(|(_, station): (&PhaseView, &StationView)| station.plan_id.as_str())
        .collect();
    lines.push(format!("Startstationen: {}", list_or_none(&starts)));
    if let Some(cancelled_at) = view.cancelled_at {
        lines.push(format!("Abgebrochen: {}", stamp(cancelled_at)));
    }
    if let Some(pending) = &view.pending_cancel {
        let action = if pending.delete {
            "abbrechen und löschen"
        } else {
            "abbrechen"
        };
        lines.push(format!(
            "Anfrage aus #{} wartet auf Bestätigen: {action} — {}",
            pending.session_number, pending.reason
        ));
    }
    // Nach „Umsetzung starten“ stehen Stationen im Countdown oder in der Warteschlange, ohne dass
    // die Umsetzung schon begonnen hat: Dann hat der Benutzer sie gestartet.
    let started = stations(view).any(|(_, station): (&PhaseView, &StationView)| {
        station.state == StationState::Countdown || station.queue_position.is_some()
    });
    let idle = if super::has_begun(view) || started {
        "nichts läuft"
    } else if view.sprint_id.is_some() {
        NOT_BEGUN_SPRINT
    } else {
        NOT_BEGUN
    };
    push_section(&mut lines, "Jetzt", now_lines(view), idle);
    push_section(&mut lines, "Fertig", done_lines(view), "noch nichts");
    let open = open_summary(view);
    if open.is_empty() {
        lines.push("Offen: nichts".to_owned());
    } else {
        lines.push(format!("Offen: {open}"));
    }
    push_section(&mut lines, "Plan-Änderungen", change_lines(view), "keine");
    push_section(&mut lines, "Stationen", plan_lines(view), "keine");
    if let Some(count) = extras.changed_files {
        lines.push(format!("Geänderte Dateien: {count}"));
    }
    lines.join("\n")
}

/// Der Bericht ohne die Zeile „Lage“ mit der Uhrzeit: damit vergleicht eine Rückfrage, ob sich
/// seit dem letzten Anhang etwas geändert hat.
pub fn stripped(text: &str) -> String {
    text.split_once('\n')
        .map_or_else(String::new, |(_, rest): (&str, &str)| rest.to_owned())
}

/// Name der Anhangs-Datei: „lagebericht-1405.md“.
pub fn file_name(now_ms: f64) -> String {
    let time = Local
        .timestamp_millis_opt(now_ms as i64)
        .single()
        .map(|time: DateTime<Local>| time.format("%H%M").to_string())
        .unwrap_or_default();
    format!("lagebericht-{time}.md")
}

/// Die kürzeste Änderung zwischen zwei Berichten (beide ohne die Zeile „Lage“): eine
/// Plan-Änderung vor einer neu fertigen Station vor „Stand geändert“.
pub fn change_summary(old: &str, new: &str) -> String {
    if section(old, "Plan-Änderungen") != section(new, "Plan-Änderungen") {
        return PLAN_CHANGED.to_owned();
    }
    let before = section(old, "Fertig");
    let finished = section(new, "Fertig")
        .into_iter()
        .find(|entry: &&str| !before.contains(entry));
    if let Some(entry) = finished {
        let head = entry
            .split_once(" #")
            .or_else(|| entry.split_once(" — "))
            .map(|(head, _): (&str, &str)| head);
        if let Some(head) = head {
            return format!("{head} fertig");
        }
    }
    STATE_CHANGED.to_owned()
}

/// Wenn der letzte Bericht nicht mehr bekannt ist (nach einem Neustart der App).
pub fn unknown_change() -> String {
    STATE_CHANGED.to_owned()
}

/// Zeilen eines Abschnitts: Rest der Kopfzeile („Offen: …“) und die eingerückten Zeilen danach.
fn section<'a>(text: &'a str, title: &str) -> Vec<&'a str> {
    let header = format!("{title}:");
    let mut entries: Vec<&str> = Vec::new();
    let mut is_inside = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(header.as_str()) {
            is_inside = true;
            if !rest.trim().is_empty() {
                entries.push(rest.trim());
            }
            continue;
        }
        if is_inside && line.starts_with(INDENT) {
            entries.push(line.trim());
            continue;
        }
        is_inside = false;
    }
    entries
}

/// Erste Textzeile (nicht leer, keine Überschrift) der README im Ordner `source`. Der Pfad kommt
/// vom Agenten und muss, wie ein Dateiverweis im Chat, im Vorhaben liegen.
pub fn goal_of(source: &str, roots: &LinkRoots) -> Option<String> {
    let folder = source.trim().trim_end_matches(['/', '\\']);
    if folder.is_empty() {
        return None;
    }
    let readme = file_links::resolve(&format!("{folder}/{GOAL_FILE}"), roots).ok()?;
    let content = fs::read_to_string(readme).ok()?;
    content
        .lines()
        .map(str::trim)
        .find(|line: &&str| !line.is_empty() && !line.starts_with('#'))
        .map(|line: &str| line.chars().take(MAX_GOAL_CHARS).collect())
}

/// Übernommene Änderungen in Reihenfolge, dazu ein offener Vorschlag.
fn change_lines(view: &ImplementationView) -> Vec<String> {
    let mut entries: Vec<String> = view
        .changes
        .iter()
        .map(|change: &ChangeView| {
            format!(
                "{} aus #{}: {}",
                stamp(change.at),
                change.session_number,
                describe(&change.summary)
            )
        })
        .collect();
    if let Some(pending) = &view.pending_change {
        entries.push(format!(
            "Vorschlag aus #{} wartet auf Übernehmen: {}",
            pending.session_number,
            describe(&pending.summary)
        ));
    }
    entries
}

/// Je Station: Anzeige („C-5 · Review“), Lane, Stufe im Ablauf, Zustand (mit Platz in der Warteschlange), Vorgänger und Nachfolger
/// als Kennungen (ADR 061).
fn plan_lines(view: &ImplementationView) -> Vec<String> {
    let plan_id_of = |id: &String| -> Option<&str> {
        stations(view)
            .find(|(_, other): &(&PhaseView, &StationView)| other.id == *id)
            .map(|(_, other): (&PhaseView, &StationView)| other.plan_id.as_str())
    };
    stations(view)
        .map(|(phase, station): (&PhaseView, &StationView)| {
            let next: Vec<&str> = station.next.iter().filter_map(plan_id_of).collect();
            let after: Vec<&str> = station.after.iter().map(String::as_str).collect();
            let state = match station.queue_position {
                Some(place) => format!("Warteschlange {place}"),
                None => state_label(station.state).to_owned(),
            };
            format!(
                "{} — Lane {} · Stufe {} · {state} · wartet auf: {} · danach: {}",
                station_label(&station.plan_id, &station.stage),
                phase.key,
                station.level,
                list_or_none(&after),
                list_or_none(&next)
            )
        })
        .collect()
}

fn state_label(state: StationState) -> &'static str {
    match state {
        StationState::Pending => "wartet",
        StationState::Ready => "bereit",
        StationState::Countdown => "Countdown",
        StationState::Starting | StationState::Running => "läuft",
        StationState::WaitsForScript => "wartet auf einen Hintergrund-Befehl",
        StationState::WaitsForQuota => "setzt automatisch fort",
        StationState::Asking => "fragt",
        StationState::WaitsForYou => "wartet auf dich",
        StationState::Reported => "gemeldet, der Master entscheidet",
        StationState::Done => "fertig",
        StationState::Error => "Fehler",
        StationState::Discarded => "verworfen",
    }
}

fn list_or_none(ids: &[&str]) -> String {
    if ids.is_empty() {
        return "–".to_owned();
    }
    ids.join(", ")
}

fn push_section(lines: &mut Vec<String>, title: &str, entries: Vec<String>, empty: &str) {
    if entries.is_empty() {
        lines.push(format!("{title}: {empty}"));
        return;
    }
    lines.push(format!("{title}:"));
    lines.extend(
        entries
            .into_iter()
            .map(|entry: String| format!("{INDENT}{entry}")),
    );
}

/// Stationen mit Session, die noch nicht angenommen sind.
fn now_lines(view: &ImplementationView) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    for (_, station) in stations(view) {
        let label = match station.state {
            StationState::Starting | StationState::Running => "läuft",
            StationState::WaitsForScript => "wartet auf einen Hintergrund-Befehl",
            StationState::WaitsForQuota => "setzt automatisch fort",
            StationState::Asking => "fragt dich:",
            StationState::WaitsForYou => "wartet auf dich",
            StationState::Reported => "gemeldet, der Master entscheidet",
            StationState::Error => "Fehler",
            _ => continue,
        };
        entries.push(format!(
            "{}{} {label}",
            station_label(&station.plan_id, &station.stage),
            number_in_brackets(station)
        ));
        if let Some(question) = &station.question {
            entries.push(format!("{INDENT}{}", first_line(question)));
        }
    }
    entries
}

fn done_lines(view: &ImplementationView) -> Vec<String> {
    stations(view)
        .filter(|(_, station): &(&PhaseView, &StationView)| station.state == StationState::Done)
        .map(|(_, station): (&PhaseView, &StationView)| {
            let number = station
                .session_number
                .map(|number: u32| format!(" #{number}"))
                .unwrap_or_default();
            let result = station.result.as_deref().unwrap_or("ohne Ergebnis");
            format!(
                "{}{number} — {result}",
                station_label(&station.plan_id, &station.stage)
            )
        })
        .collect()
}

/// Kommende Stationen gruppiert: „2-3 · Review; Lane 3–5; Abschluss“. Ganz offene Lanes mit
/// Nummer in Folge werden zusammengezogen, teils offene nennen ihre offenen Stationen.
pub fn open_summary(view: &ImplementationView) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    for phase in &view.phases {
        let open: Vec<&StationView> = phase
            .stations
            .iter()
            .filter(|station: &&StationView| is_upcoming(station))
            .collect();
        let is_fully_open = !open.is_empty() && open.len() == phase.stations.len();
        if is_fully_open && is_numbered(&phase.key) {
            run.push(&phase.key);
            continue;
        }
        flush_run(&mut parts, &mut run);
        if is_fully_open {
            parts.push(phase_label(&phase.key));
            continue;
        }
        if !open.is_empty() {
            let labels: Vec<String> = open
                .iter()
                .map(|station: &&StationView| station_label(&station.plan_id, &station.stage))
                .collect();
            parts.push(labels.join(", "));
        }
    }
    flush_run(&mut parts, &mut run);
    parts.join(SEPARATOR)
}

fn flush_run(parts: &mut Vec<String>, run: &mut Vec<&str>) {
    match run.as_slice() {
        [] => {}
        [only] => parts.push(phase_label(only)),
        [first, .., last] => parts.push(format!("{}–{last}", phase_label(first))),
    }
    run.clear();
}

/// „Lane 3“ für einen Schlüssel, der mit einer Ziffer beginnt; sonst der Schlüssel selbst
/// („Abschluss“).
fn phase_label(key: &str) -> String {
    if is_numbered(key) {
        format!("Lane {key}")
    } else {
        key.to_owned()
    }
}

fn is_numbered(key: &str) -> bool {
    key.starts_with(|character: char| character.is_ascii_digit())
}

fn is_upcoming(station: &StationView) -> bool {
    station.session_id.is_none()
        && !matches!(station.state, StationState::Done | StationState::Discarded)
}

fn stations(view: &ImplementationView) -> impl Iterator<Item = (&PhaseView, &StationView)> {
    view.phases.iter().flat_map(|phase: &PhaseView| {
        phase
            .stations
            .iter()
            .map(move |station: &StationView| (phase, station))
    })
}

fn number_in_brackets(station: &StationView) -> String {
    station
        .session_number
        .map(|number: u32| format!(" (#{number})"))
        .unwrap_or_default()
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}

/// Ortszeit „TT.MM. HH:MM“.
fn stamp(at_ms: f64) -> String {
    Local
        .timestamp_millis_opt(at_ms as i64)
        .single()
        .map(|time: DateTime<Local>| time.format("%d.%m. %H:%M").to_string())
        .unwrap_or_default()
}

/// Ortszeit „HH:MM“.
fn clock(now_ms: f64) -> String {
    Local
        .timestamp_millis_opt(now_ms as i64)
        .single()
        .map(|time: DateTime<Local>| time.format("%H:%M").to_string())
        .unwrap_or_default()
}
