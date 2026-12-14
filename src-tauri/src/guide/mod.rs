//! Anleitung für Agenten (ADR 092): Kern und Themen als Dateien unter `src-tauri/resources/anleitung/`,
//! eingebaut per `include_str!`. Der Kern steht im Systemprompt, die Themen holt der Agent mit dem
//! MCP-Werkzeug `verwalter_anleitung`. Der Test `guide::tests` hält Werkzeuge und Texte in beiden
//! Richtungen zusammen: Wer ein Werkzeug anlegt, beschreibt es in einem Thema.
pub mod prompt;
pub mod tools;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

use serde::Serialize;
use ts_rs::TS;

use crate::artifacts::tools::ArtifactTools;
use crate::mcp_access::tools::{ToolSet, ToolSpec};

/// Das MCP-Werkzeug der Anleitung; der Kern beschreibt es.
pub const TOOL: &str = "verwalter_anleitung";
/// Werkzeuge, die der Kern beschreibt (kein Thema).
pub const CORE_TOOLS: &[&str] = &[TOOL];
/// Schlüssel der Ergänzung zum Kern in `Settings.guide_addenda`; die der Themen heißen wie ihre Id.
pub const CORE_KEY: &str = "kern";
/// Längste Ergänzung eines Schlüssels, in Zeichen.
pub const MAX_ADDENDUM_CHARS: usize = 8000;
/// Version der mitgelieferten Texte: die der App.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const ADDENDUM_HEADING: &str = "\n\n## Ergänzung des Nutzers\n\n";
const CORE: &str = include_str!("../../resources/anleitung/kern.md");

pub struct Topic {
    pub id: &'static str,
    pub title: &'static str,
    // Einzeiler für Kern und Themenliste.
    pub summary: &'static str,
    // Werkzeuge, die dieses Thema beschreibt, ohne Präfix `mcp__verwalter__`.
    pub tools: &'static [&'static str],
    pub text: &'static str,
}

pub static TOPICS: &[Topic] = &[
    Topic {
        id: "umsetzungen",
        title: "Umsetzungen",
        summary: "Plan anlegen und ändern, Stationen melden und prüfen",
        tools: &[
            "implementation_create",
            "implementation_get",
            "implementation_agent_types",
            "implementation_set_phases",
            "implementation_edit",
            "implementation_describe_phase",
            "implementation_complete_station",
            "implementation_review_station",
            "implementation_cancel",
            "sprint_context",
            "sprint_confirm_station",
            "verwalter_answer_question",
            "verwalter_forward_question",
        ],
        text: include_str!("../../resources/anleitung/themen/umsetzungen.md"),
    },
    Topic {
        id: "nachrichten",
        title: "Nachrichten",
        summary: "Sessions anschreiben, Nachrichten lesen, den Nutzer ansprechen",
        tools: &[
            "verwalter_send_message_to",
            "verwalter_get_sessions",
            "verwalter_get_session_tldr",
            "verwalter_read_message",
            "verwalter_notify_user",
            "verwalter_compact_ready",
        ],
        text: include_str!("../../resources/anleitung/themen/nachrichten.md"),
    },
    Topic {
        id: "artefakte",
        title: "Artefakte und Ablage",
        summary: "Artefakte, Scratchpad und eingetragene Ordner",
        tools: &["artifact_list", "artifact_show"],
        text: include_str!("../../resources/anleitung/themen/artefakte.md"),
    },
    Topic {
        id: "vorlagen",
        title: "Agententypen und Vorlagen",
        summary: "Agententypen und Prompt-Vorlagen lesen und vorschlagen",
        tools: &[
            "agent_type_get",
            "agent_type_propose_create",
            "agent_type_propose_update",
            "prompt_template_list",
            "prompt_template_propose_create",
            "prompt_template_propose_update",
        ],
        text: include_str!("../../resources/anleitung/themen/vorlagen.md"),
    },
    Topic {
        id: "worktrees",
        title: "Worktrees",
        summary: "Worktrees des Vorhabens anfordern, freigeben und im Plan zuweisen",
        tools: &["worktree_request", "worktree_release", "worktree_list"],
        text: include_str!("../../resources/anleitung/themen/worktrees.md"),
    },
    Topic {
        id: "ordner",
        title: "Ordner der Session",
        summary: "Ordner lesen und zuweisen, deren Änderungen die Session zusätzlich zeigt",
        tools: &["verwalter_session_folders"],
        text: include_str!("../../resources/anleitung/themen/ordner.md"),
    },
];

// Die Ergänzungen des Nutzers (`Settings.guide_addenda`). Prozessweit, denn Hauptprozess, Nebenfrage und
// Ping bauen ihre Argumente alle in `common_args` ohne Zugriff auf die Datenbank, und sie sollen
// dieselben bekommen (ADR 044). Gesetzt beim Start der App und nach jeder Änderung der Einstellung.
static ADDENDA: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub fn set_addenda(addenda: BTreeMap<String, String>) {
    *ADDENDA.write().unwrap_or_else(PoisonError::into_inner) = addenda;
}

pub fn addenda() -> BTreeMap<String, String> {
    ADDENDA
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

// Was eine Datei als Text liefert: ohne den Zeilenumbruch am Ende.
pub fn file_text(text: &str) -> &str {
    text.trim_end_matches('\n')
}

pub fn all_topics() -> Vec<&'static Topic> {
    TOPICS.iter().collect()
}

// Die Themen, von denen der Aufrufer mindestens ein Werkzeug in seiner Liste hat (P3).
pub fn offered<S: AsRef<str>>(tools: &[S]) -> Vec<&'static Topic> {
    TOPICS
        .iter()
        .filter(|topic: &&Topic| {
            topic
                .tools
                .iter()
                .any(|name: &&str| tools.iter().any(|have: &S| have.as_ref() == *name))
        })
        .collect()
}

// Das erste Thema, dessen `tools` das Werkzeug nennen; der Kern und unbekannte Namen haben keins.
pub fn topic_of(tool: &str) -> Option<&'static Topic> {
    TOPICS
        .iter()
        .find(|topic: &&Topic| topic.tools.contains(&tool))
}

// Die Themen eines Aufrufers der Betriebsart Codex: Er sieht nur die Sätze Anleitung und Artefakte
// (kein `requires_claude`). Statisch, denn `common_args` kennt weder App noch `tools/list`.
pub fn codex_topics() -> Vec<&'static Topic> {
    let mut names: Vec<&'static str> = vec![TOOL];
    names.extend(
        ArtifactTools
            .tools()
            .into_iter()
            .map(|spec: ToolSpec| spec.name),
    );
    offered(&names)
}

// P5: der Satz, den `tools/list` an die Beschreibung jedes Werkzeugs hängt.
pub fn description_note(tool: &str) -> Option<String> {
    topic_of(tool).map(|topic: &Topic| format!("Anleitung: {TOOL}(thema: \"{}\").", topic.id))
}

// Ein Beispiel für die Werkzeuge, an denen Agenten oft ein Argument vergessen oder falsch schreiben.
fn example(tool: &str) -> Option<&'static str> {
    match tool {
        "verwalter_read_message" => Some("reference: \"msg-63\""),
        "verwalter_send_message_to" => Some(
            "session_ids: [\"<Session-ID>\"], subject: \"<Betreff in einer Zeile>\", message: \"<Text>\"",
        ),
        "implementation_complete_station" => {
            Some("result: \"<eine Zeile>\", note: \"<Bericht an den Master>\"")
        }
        "implementation_review_station" => Some("station_id: \"C-5\", answer: \"accept\""),
        _ => None,
    }
}

// P5: Was `tools/call` an jede Ablehnung hängt. Ein Beispiel nur, wenn die Ablehnung ein Argument
// bemängelt (Wortlaut der Hilfsfunktionen und von serde) oder mit `<feld>:` eines Arguments aus dem
// Beispiel beginnt (`answer: …`, `note: …`), dann der Verweis auf das Thema.
pub fn refusal_note(tool: &str, refusal: &str) -> String {
    let mut note = String::new();
    let about_argument = ["Argument", "missing field", "invalid type", "unknown field"]
        .iter()
        .any(|word: &&str| refusal.contains(word));
    let example = example(tool);
    let names_field = example.is_some_and(|example: &str| {
        example.split(", ").any(|part: &str| {
            part.split_once(':')
                .is_some_and(|(field, _)| refusal.starts_with(&format!("{field}:")))
        })
    });
    if let (true, Some(example)) = (about_argument || names_field, example) {
        note.push_str(&format!("\n\nBeispiel: {example}"));
    }
    if let Some(topic) = topic_of(tool) {
        note.push_str(&format!("\n\nMehr dazu: {TOOL}(thema: \"{}\")", topic.id));
    }
    note
}

// Was die Betriebsart kann: Zeilen des Kerns mit `[claude]` nur bei Claude (dort gibt es ToolSearch),
// mit `[sitzung]` nur mit Session-Werkzeugen.
#[derive(Debug, Clone, Copy)]
pub struct CoreContext {
    pub claude: bool,
    pub session_tools: bool,
}

// Der Kern für die angebotenen Themen; eine nicht leere Ergänzung folgt unter ihrer Überschrift.
pub fn core_text(topics: &[&Topic], context: CoreContext, addendum: Option<&str>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in file_text(CORE).lines() {
        if line == "{themen}" {
            lines.extend(
                topics
                    .iter()
                    .map(|topic: &&Topic| format!("- {} — {}", topic.id, topic.summary)),
            );
            continue;
        }
        let line = if let Some(rest) = line.strip_prefix("[claude] ") {
            context.claude.then_some(rest)
        } else if let Some(rest) = line.strip_prefix("[sitzung] ") {
            context.session_tools.then_some(rest)
        } else {
            Some(line)
        };
        lines.extend(line.map(str::to_owned));
    }
    with_addendum(lines.join("\n").trim_end(), addendum)
}

fn with_addendum(text: &str, addendum: Option<&str>) -> String {
    match addendum
        .map(str::trim)
        .filter(|text: &&str| !text.is_empty())
    {
        Some(addendum) => format!("{text}{ADDENDUM_HEADING}{addendum}"),
        None => text.to_owned(),
    }
}

// Die Antwort von `verwalter_anleitung`: ohne Thema die Liste, mit Thema dessen Text samt Ergänzung.
pub fn answer(
    offered: &[&Topic],
    topic: Option<&str>,
    addenda: &BTreeMap<String, String>,
) -> Result<String, String> {
    let Some(id) = topic else {
        let lines: Vec<String> = offered
            .iter()
            .map(|topic: &&Topic| format!("{} — {}: {}", topic.id, topic.title, topic.summary))
            .collect();
        return Ok(format!(
            "{}\n\nLade ein Thema mit {TOOL} (thema: \"<id>\").",
            lines.join("\n")
        ));
    };
    let Some(found) = offered.iter().find(|topic: &&&Topic| topic.id == id) else {
        let ids: Vec<&str> = offered.iter().map(|topic: &&Topic| topic.id).collect();
        return Err(format!(
            "Unbekanntes Thema \"{id}\". Gültig: {}.",
            ids.join(", ")
        ));
    };
    Ok(with_addendum(
        file_text(found.text),
        addenda.get(found.id).map(String::as_str),
    ))
}

// Eine Zeile der Oberfläche (Einstellungen, Kategorie „Verhalten“): der Kern zuerst, dann die Themen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GuideTopicView {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub tools: Vec<String>,
    // Mitgelieferter Text; beim Kern mit allen Themen wie bei Claude.
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub addendum: Option<String>,
    // So bekommt es der Agent: der Kern wie im Systemprompt, ein Thema wie vom Werkzeug.
    pub answer: String,
}

pub fn views(addenda: &BTreeMap<String, String>) -> Vec<GuideTopicView> {
    let topics = all_topics();
    let addendum_of = |key: &str| -> Option<String> {
        addenda
            .get(key)
            .map(|text: &String| text.trim().to_owned())
            .filter(|text: &String| !text.is_empty())
    };
    let context = CoreContext {
        claude: true,
        session_tools: true,
    };
    let core_addendum = addendum_of(CORE_KEY);
    let mut views = vec![GuideTopicView {
        id: CORE_KEY.to_owned(),
        title: "Kern".to_owned(),
        summary: "Steht im Systemprompt jeder Session mit Verwalter-Werkzeugen".to_owned(),
        tools: CORE_TOOLS
            .iter()
            .map(|name: &&str| (*name).to_owned())
            .collect(),
        text: core_text(&topics, context, None),
        addendum: core_addendum.clone(),
        answer: core_text(&topics, context, core_addendum.as_deref()),
    }];
    views.extend(TOPICS.iter().map(|topic: &Topic| {
        GuideTopicView {
            id: topic.id.to_owned(),
            title: topic.title.to_owned(),
            summary: topic.summary.to_owned(),
            tools: topic
                .tools
                .iter()
                .map(|name: &&str| (*name).to_owned())
                .collect(),
            text: file_text(topic.text).to_owned(),
            addendum: addendum_of(topic.id),
            answer: answer(&topics, Some(topic.id), addenda).unwrap_or_default(),
        }
    }));
    views
}

// Prüft eine Ergänzung vor dem Speichern: `Ok(None)` entfernt den Eintrag, `Ok(Some(text))` setzt ihn.
pub fn checked_addendum(topic: &str, text: &str) -> Result<Option<String>, String> {
    if topic != CORE_KEY && !TOPICS.iter().any(|known: &Topic| known.id == topic) {
        let ids: Vec<&str> = std::iter::once(CORE_KEY)
            .chain(TOPICS.iter().map(|known: &Topic| known.id))
            .collect();
        return Err(format!(
            "Zu „{topic}“ gibt es kein Thema der Anleitung. Gültig: {}.",
            ids.join(", ")
        ));
    }
    let text = text.trim();
    if text.chars().count() > MAX_ADDENDUM_CHARS {
        return Err(format!(
            "Die Ergänzung ist zu lang: höchstens {MAX_ADDENDUM_CHARS} Zeichen."
        ));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}
