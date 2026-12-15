//! Verhalten der Agenten (ADR 092): Kommunikationsstil und fünf Aktions-Schalter auf vier Ebenen
//! (global, Vorhaben, Agententyp, Session), die engere gewinnt je Feld. Der Systemprompt trägt die
//! Sätze, Committen und Pushen aus sperren den Befehl, und eine Änderung erreicht eine laufende Session
//! als Hinweis mit der nächsten Nachricht.
pub mod store;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::guide::file_text;
use crate::guide::prompt::PromptPart;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    Compact,
    Normal,
    Detailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    De,
    En,
    User,
}

// Die wirksamen Regeln einer Session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Behavior {
    pub style: Style,
    pub vault: bool,
    pub ticket: bool,
    pub commit: bool,
    pub push: bool,
    pub language: Language,
}

impl Behavior {
    /// Die Vorgaben global (P11).
    pub const DEFAULT: Behavior = Behavior {
        style: Style::Normal,
        vault: true,
        ticket: true,
        commit: true,
        push: true,
        language: Language::De,
    };
}

impl Default for Behavior {
    fn default() -> Self {
        Behavior::DEFAULT
    }
}

// Was eine Ebene setzt; jedes Feld `None` erbt von der weiteren Ebene.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BehaviorOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub style: Option<Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub vault: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ticket: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub push: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub language: Option<Language>,
}

impl BehaviorOverrides {
    pub fn is_empty(&self) -> bool {
        *self == BehaviorOverrides::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Global,
    Project,
    AgentType,
    Session,
}

// Auf welcher Ebene jedes Feld gesetzt ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BehaviorSources {
    pub style: Level,
    pub vault: Level,
    pub ticket: Level,
    pub commit: Level,
    pub push: Level,
    pub language: Level,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveBehavior {
    pub value: Behavior,
    pub sources: BehaviorSources,
}

/// Global → Vorhaben → Agententyp → Session; die engere Ebene gewinnt je Feld. Eine Ebene, die es für
/// die Session nicht gibt (Station ohne Typ, Sprint-Session ohne Vorhaben), übergibt `None`.
pub fn resolve(
    global: &Behavior,
    project: Option<&BehaviorOverrides>,
    agent_type: Option<&BehaviorOverrides>,
    session: Option<&BehaviorOverrides>,
) -> EffectiveBehavior {
    // Von eng nach weit; die erste Ebene mit einem Wert gilt.
    let layers: [(Level, Option<&BehaviorOverrides>); 3] = [
        (Level::Session, session),
        (Level::AgentType, agent_type),
        (Level::Project, project),
    ];
    fn pick<T: Copy>(
        layers: &[(Level, Option<&BehaviorOverrides>); 3],
        field: impl Fn(&BehaviorOverrides) -> Option<T>,
        global: T,
    ) -> (T, Level) {
        layers
            .iter()
            .find_map(|(level, set)| set.and_then(&field).map(|value: T| (value, *level)))
            .unwrap_or((global, Level::Global))
    }
    let (style, style_level) = pick(&layers, |set| set.style, global.style);
    let (vault, vault_level) = pick(&layers, |set| set.vault, global.vault);
    let (ticket, ticket_level) = pick(&layers, |set| set.ticket, global.ticket);
    let (commit, commit_level) = pick(&layers, |set| set.commit, global.commit);
    let (push, push_level) = pick(&layers, |set| set.push, global.push);
    let (language, language_level) = pick(&layers, |set| set.language, global.language);
    EffectiveBehavior {
        value: Behavior {
            style,
            vault,
            ticket,
            commit,
            push,
            language,
        },
        sources: BehaviorSources {
            style: style_level,
            vault: vault_level,
            ticket: ticket_level,
            commit: commit_level,
            push: push_level,
            language: language_level,
        },
    }
}

// Die Sätze, je Schalter und Wert eine Datei (ADR 092).
const STYLE_COMPACT: &str = include_str!("../../resources/anleitung/verhalten/stil-kompakt.md");
const STYLE_NORMAL: &str = include_str!("../../resources/anleitung/verhalten/stil-normal.md");
const STYLE_DETAILED: &str =
    include_str!("../../resources/anleitung/verhalten/stil-ausfuehrlich.md");
const VAULT_ON: &str = include_str!("../../resources/anleitung/verhalten/vault-an.md");
const VAULT_OFF: &str = include_str!("../../resources/anleitung/verhalten/vault-aus.md");
const TICKET_ON: &str = include_str!("../../resources/anleitung/verhalten/ticket-an.md");
const TICKET_OFF: &str = include_str!("../../resources/anleitung/verhalten/ticket-aus.md");
const COMMIT_ON: &str = include_str!("../../resources/anleitung/verhalten/commit-an.md");
const COMMIT_OFF: &str = include_str!("../../resources/anleitung/verhalten/commit-aus.md");
const PUSH_ON: &str = include_str!("../../resources/anleitung/verhalten/push-an.md");
const PUSH_OFF: &str = include_str!("../../resources/anleitung/verhalten/push-aus.md");
const LANGUAGE_DE: &str = include_str!("../../resources/anleitung/verhalten/sprache-de.md");
const LANGUAGE_EN: &str = include_str!("../../resources/anleitung/verhalten/sprache-en.md");
const LANGUAGE_USER: &str = include_str!("../../resources/anleitung/verhalten/sprache-nutzer.md");

fn switch(on: bool, when_on: &'static str, when_off: &'static str) -> &'static str {
    file_text(if on { when_on } else { when_off })
}

/// Die Sätze der Regeln in der festen Reihenfolge Stil, Vault, Ticket, Committen, Pushen, Sprache.
pub fn sentences(behavior: &Behavior) -> [&'static str; 6] {
    [
        file_text(match behavior.style {
            Style::Compact => STYLE_COMPACT,
            Style::Normal => STYLE_NORMAL,
            Style::Detailed => STYLE_DETAILED,
        }),
        switch(behavior.vault, VAULT_ON, VAULT_OFF),
        switch(behavior.ticket, TICKET_ON, TICKET_OFF),
        switch(behavior.commit, COMMIT_ON, COMMIT_OFF),
        switch(behavior.push, PUSH_ON, PUSH_OFF),
        file_text(match behavior.language {
            Language::De => LANGUAGE_DE,
            Language::En => LANGUAGE_EN,
            Language::User => LANGUAGE_USER,
        }),
    ]
}

/// Der Text des Teils „Verhalten“: ein Satz je Zeile.
pub fn text(behavior: &Behavior) -> String {
    sentences(behavior).join("\n")
}

/// Committen aus (P9). Eine Regel auf `:*` ist in Claude Code ein Präfix, ein `*` davor gilt darin
/// wörtlich; darum `git -C <Ordner> commit` mit eigenen Regeln, nackt und mit Argumenten (wie
/// `worktrees::SPRINT_DENIED_TOOLS`).
pub const COMMIT_DENIED_TOOLS: [&str; 3] = [
    "Bash(git commit:*)",
    "Bash(git -C * commit)",
    "Bash(git -C * commit *)",
];
/// Pushen aus (P9): dieselben Regeln wie im Sprint.
pub const PUSH_DENIED_TOOLS: [&str; 3] = [
    "Bash(git push:*)",
    "Bash(git -C * push)",
    "Bash(git -C * push *)",
];

/// Was die Regeln sperren, für `deny` der Regeldatei von Claude. Nur die Claude-Kommandozeile setzt es durch; bei
/// Endpunkten und Codex bleibt der Satz (Grenze wie S4 in ADR 084).
pub fn denied_tools(behavior: &Behavior) -> Vec<&'static str> {
    let mut denied: Vec<&'static str> = Vec::new();
    if !behavior.commit {
        denied.extend(COMMIT_DENIED_TOOLS);
    }
    if !behavior.push {
        denied.extend(PUSH_DENIED_TOOLS);
    }
    denied
}

/// Dazu die Sperren der Regeln unter den Regeln einer Session, neben denen des Sprints und ohne Doppel
/// (`worktrees::deny_rules` kennzeichnet sie als Verbote).
pub fn with_denials(mut rules: Vec<String>, behavior: &Behavior) -> Vec<String> {
    for rule in crate::worktrees::deny_rules(&denied_tools(behavior)) {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

/// Ändert sich zwischen den beiden Ständen eine Sperre? Dann braucht der Agent einen neuen Prozess.
pub fn locks_differ(left: &Behavior, right: &Behavior) -> bool {
    left.commit != right.commit || left.push != right.push
}

const HINT_HEADER: &str = "⚙ Hinweis des Verwalters: Ab jetzt gilt für diese Session:";

/// Der Hinweis, den die nächste Nachricht bekäme: Kopfzeile und je geänderter Regel ihr Satz, jeder in
/// einer eigenen Zeile. `None`, wenn `known` (was der Agent kennt) und `now` sich nicht unterscheiden.
pub fn hint_text(known: &Behavior, now: &Behavior) -> Option<String> {
    let before = sentences(known);
    let after = sentences(now);
    let changed: Vec<&str> = before
        .iter()
        .zip(after)
        .filter(|(old, new)| **old != *new)
        .map(|(_, new)| new)
        .collect();
    (!changed.is_empty()).then(|| format!("{HINT_HEADER}\n{}", changed.join("\n")))
}

/// Der Hinweis geht an den Agenten, nicht in den Chat. Er steht vor der Nachricht; eine Nachricht, die
/// mit `/` (Skill) oder mit der Kopfzeile einer Session-Nachricht beginnt, behält ihre erste Zeile, und
/// der Hinweis folgt ihr.
pub fn with_hint(agent_text: String, hint: Option<&str>) -> String {
    match hint {
        None => agent_text,
        Some(hint) if agent_text.starts_with('/') || agent_text.starts_with("[Nachricht von ") => {
            format!("{agent_text}\n\n{hint}")
        }
        Some(hint) => format!("{hint}\n\n{agent_text}"),
    }
}

// Die Aufzeichnung des Systemprompts beim letzten Start des Agentenprozesses (P12), JSON in
// `sessions.system_prompt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SystemPromptRecord {
    // RFC 3339.
    pub started_at: String,
    pub parts: Vec<PromptPart>,
    // Was der Agent kennt.
    pub rules: Behavior,
    // Seit `started_at`.
    pub hints: Vec<PromptHint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PromptHint {
    pub at: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionBehavior {
    pub effective: EffectiveBehavior,
    // Ebene Session.
    pub overrides: BehaviorOverrides,
    // Typ der Station, sonst fehlt das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent_type: Option<String>,
    // Was mit der nächsten Nachricht vorangestellt würde.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pending_hint: Option<String>,
    // Die Regeln, die der Agent kennt (Aufzeichnung samt Hinweisen seither), sonst fehlt das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub known_rules: Option<Behavior>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionSystemPrompt {
    pub record: SystemPromptRecord,
    pub topics_loaded: Vec<LoadedTopic>,
}

// Ein Aufruf von `verwalter_anleitung` im Chat seit `started_at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LoadedTopic {
    pub at: String,
    pub topic: String,
}

/// Die Herkunft des Teils „Verhalten“: die beteiligten Ebenen, etwa „global, Vorhaben, Typ developer“.
/// „global“ steht immer, jede engere Ebene nur, wenn sie ein Feld setzt.
pub fn origin(sources: &BehaviorSources, agent_type: Option<&str>) -> String {
    let all = [
        sources.style,
        sources.vault,
        sources.ticket,
        sources.commit,
        sources.push,
        sources.language,
    ];
    let mut names: Vec<String> = vec!["global".to_owned()];
    if all.contains(&Level::Project) {
        names.push("Vorhaben".to_owned());
    }
    if all.contains(&Level::AgentType) {
        names.push(match agent_type {
            Some(name) => format!("Typ {name}"),
            None => "Typ".to_owned(),
        });
    }
    if all.contains(&Level::Session) {
        names.push("Session".to_owned());
    }
    names.join(", ")
}

// Der Teil „Verhalten“ je Session, den der nächste Start in den Systemprompt setzt. `SpawnOptions`
// wird von Proben und Tests wörtlich gebaut; ein neues Feld bräche sie, darum der Weg über die Session-ID
// wie bei den Ergänzungen der Anleitung (`guide::set_addenda`).
static PROMPT_PARTS: Mutex<Option<HashMap<String, PromptPart>>> = Mutex::new(None);

// Merkt den Teil „Verhalten“ der Session für ihre nächsten Prozessstarts (Hauptprozess und Nebenfrage).
pub fn set_prompt_part(session_id: &str, behavior: &Behavior, origin: &str) {
    PROMPT_PARTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(
            session_id.to_owned(),
            PromptPart::new("Verhalten", origin, text(behavior)),
        );
}

// Der Teil „Verhalten“ der Session; ohne gemerkten Teil (Proben, Tests) steht keiner im Systemprompt.
pub fn prompt_part(session_id: &str) -> Option<PromptPart> {
    PROMPT_PARTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|parts| parts.get(session_id).cloned())
}

// Der Teil „Verhalten“ mit den globalen Regeln, für die Vorschau einer neuen Session.
pub fn preview_part(global: &Behavior) -> PromptPart {
    let sources = resolve(global, None, None, None).sources;
    PromptPart::new("Verhalten", &origin(&sources, None), text(global))
}
