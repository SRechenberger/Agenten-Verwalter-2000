//! Übersetzt Zeilen der Claude-Kommandozeile in anbieterneutrale `AgentEvent`s.
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{Map, Value};

use super::protocol::{
    AssistantMessage, CacheCreation, ContentBlock, ControlRequestLine, ControlResponseLine,
    Incoming, MessageLine, ModelUsage, PermissionDenialLine, RateLimitInfoLine, RateLimitLine,
    ResultLine, SystemLine, TaskPatch, Usage, UserContent, UserMessage, WindowLine,
};
use super::{mcp, stats};
use crate::agents::event::{
    AgentEvent, Question, QuestionKind, QuestionOption, RateLimitInfo, TaskEnd, TaskKind, TodoItem,
    TodoState, TurnEnd,
};
use crate::background::output::{head_text, tail_text};
use crate::db::tool_details::{MAX_TOOL_INPUT_BYTES, MAX_TOOL_OUTPUT_BYTES};
use crate::mcp_access::AGENT_TOOL_PREFIX;
use crate::notices::model::Denial;

const ASK_USER_TOOL: &str = "AskUserQuestion";
const TODO_TOOL: &str = "TodoWrite";
const GREP_TOOL: &str = "Grep";
const BASH_TOOL: &str = "Bash";
const POWERSHELL_TOOL: &str = "PowerShell";
const GIT_WORD: &str = "git";
const ABORTED_REASON: &str = "aborted_streaming";
const TASK_TYPE_BASH: &str = "local_bash";
const TASK_TYPE_AGENT: &str = "local_agent";
const MOVED_TO_BACKGROUND_MARKER: &str = "was moved to the background (ID: ";
const OUTPUT_FILE_MARKER: &str = "Output is being written to: ";
const OUTPUT_FILE_SUFFIX: &str = ".output";
const EXIT_CODE_PREFIX: &str = "Exit code ";
const RESOLVED_MODEL_FIELD: &str = "resolvedModel";
const TEXT_BLOCK_TYPE: &str = "text";
const QUOTA_REJECTED_STATUS: &str = "rejected";
const QUOTA_ERROR: &str = "rate_limit";
const QUOTA_API_ERROR: &str = "usage_limit_reached";
const QUOTA_FALLBACK_TEXT: &str = "Das Kontingent ist aufgebraucht.";

static QUOTA_RESULT_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)^You've hit your.*limit")
        .expect("feste, gültige Regex für den Text einer Kontingent-Meldung")
});

const USED_PATH_FIELDS: [&str; 4] = ["file_path", "notebook_path", "path", "command"];

const TARGET_MAX_CHARS: usize = 120;
const TARGET_FIELDS: [&str; 10] = [
    "file_path",
    "notebook_path",
    "path",
    "command",
    "pattern",
    "url",
    "query",
    "description",
    "skill",
    // `verwalter_anleitung`: das geladene Thema (ADR 092).
    "thema",
];

#[derive(Debug, Default)]
pub struct Translator {
    thinking_started: Option<Instant>,
    /// Bash-Aufrufe des Hauptagenten nach `tool_use_id`, bis ihr Ergebnis (Vordergrund) bzw. ihr
    /// `task_started` (Hintergrund) kommt.
    bash_calls: HashMap<String, BashCall>,
    /// `tool_use_id`s, deren `task_started` schon kam.
    started_tasks: HashSet<String>,
    /// Ereignisse aus einem Werkzeug-Ergebnis, das vor seinem `task_started` kam: die Reihenfolge
    /// der beiden ist nicht belegt, ohne Eintrag gingen Ausgabedatei und Modell verloren.
    /// `task_started` schickt sie noch einmal hinterher.
    early_task_events: HashMap<String, Vec<AgentEvent>>,
    /// Vorgänge von Vordergrund-Befehlen (`task_id` → `tool_use_id`), bis ihr Ende oder ihr Wechsel
    /// in den Hintergrund kommt. Sie werden kein eigener Hintergrund-Eintrag.
    foreground_tasks: HashMap<String, String>,
    /// Laufende Bash-/PowerShell-Aufrufe mit `git` im Befehl (Hauptagent und Subagenten, nur
    /// Vordergrund) nach `tool_use_id` → Eingang in ms; ihr Ergebnis schließt das Zeitfenster für
    /// die Commit-Suche (ADR 014).
    git_calls: HashMap<String, f64>,
    /// Bash-/PowerShell-Aufrufe des Hauptagenten bis zu ihrem Ergebnis: bei ihnen behalten die
    /// Werkzeug-Details das Ende der Ausgabe, bei allen anderen den Anfang.
    shell_calls: HashSet<String>,
    /// Nach `compact_boundary`: die nächste synthetische `user`-Zeile ist die Zusammenfassung.
    awaiting_compact_summary: bool,
    /// Kontingent-Signale der laufenden Antwort; die `result`-Zeile räumt sie ab (ADR 051).
    quota: QuotaSignals,
    last_quota_source: Option<QuotaSource>,
}

#[derive(Debug)]
struct BashCall {
    command: String,
    background: bool,
}

/// Was eine Antwort bisher über das Kontingent verraten hat. Stream nie gemessen, die Felder
/// stammen aus den Transkripten der Kommandozeile (ADR 051).
#[derive(Debug, Default)]
struct QuotaSignals {
    /// `rate_limit_event` mit `rejected`.
    rejected: bool,
    /// `assistant`-Zeile des Hauptagenten mit Kontingent-Fehler.
    assistant_error: bool,
    /// Sekunden seit 1970, der erste strukturierte Wert aus einem der beiden Signale.
    resets_at: Option<i64>,
    /// Text der `assistant`-Zeile.
    text: Option<String>,
}

/// Welches Signal einen Kontingent-Fall belegt: das erste in dieser Reihenfolge, das vorlag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaSource {
    RateLimitEvent,
    AssistantError,
    ResultText,
}

impl QuotaSignals {
    /// Kontingent-Fall, wenn die `assistant`-Zeile oder der `result`-Text ihn belegen (auch ohne
    /// `is_error`: die synthetische Meldung kann eine erfolgreiche Antwort beenden), oder bei
    /// `rejected` in einer gescheiterten Antwort. Ein `rejected` allein bei Erfolg (etwa mit
    /// Überziehung) zählt nicht, ein Abbruch hat immer Vorrang.
    ///
    /// Obergrenze: Eine Antwort des Modells, die selbst mit „You've hit your … limit“ beginnt,
    /// zählt ebenfalls; der `result`-Text ist von der Meldung nicht zu unterscheiden.
    fn verdict(self, result: &ResultLine) -> Option<(QuotaSource, TurnEnd)> {
        if result.terminal_reason.as_deref() == Some(ABORTED_REASON) {
            return None;
        }
        let result_text = result
            .result
            .as_deref()
            .filter(|text: &&str| !text.trim().is_empty());
        let has_result_text =
            result_text.is_some_and(|text: &str| QUOTA_RESULT_TEXT.is_match(text));
        let source =
            if self.rejected && (result.is_error || self.assistant_error || has_result_text) {
                QuotaSource::RateLimitEvent
            } else if self.assistant_error {
                QuotaSource::AssistantError
            } else if has_result_text {
                QuotaSource::ResultText
            } else {
                return None;
            };
        let text = self
            .text
            .or_else(|| result_text.map(str::to_owned))
            .unwrap_or_else(|| QUOTA_FALLBACK_TEXT.to_owned());
        Some((
            source,
            TurnEnd::QuotaExhausted {
                text,
                resets_at: self.resets_at,
            },
        ))
    }
}

impl Translator {
    /// Für `quota-probe`: das Signal, das die letzte Antwort zum Kontingent-Fall gemacht hat.
    pub fn last_quota_source(&self) -> Option<QuotaSource> {
        self.last_quota_source
    }

    pub fn handle_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let Ok(incoming) = serde_json::from_str::<Incoming>(line) else {
            return vec![AgentEvent::Unknown(line.to_owned())];
        };
        match incoming {
            Incoming::System(system) => self.handle_system(*system),
            Incoming::Assistant(assistant) => self.handle_assistant(assistant),
            Incoming::User(user) => self.handle_user(user),
            Incoming::ControlRequest(request) => handle_control_request(request, line),
            Incoming::Result(result) => {
                let verdict = std::mem::take(&mut self.quota).verdict(&result);
                let (source, quota_end) = verdict.unzip();
                self.last_quota_source = source;
                // Ein Zug, der beim Denken endet (Abbruch mit Esc), hat keinen `thinking`-Block, der die Phase schließt.
                self.thinking_started = None;
                vec![turn_ended(result, quota_end)]
            }
            Incoming::ControlResponse(line) => control_answered(line),
            Incoming::RateLimitEvent(line) => {
                self.note_rejected(&line);
                rate_limit(line).into_iter().collect()
            }
            Incoming::Other => Vec::new(),
        }
    }

    fn note_rejected(&mut self, line: &RateLimitLine) {
        let Some(info) = &line.rate_limit_info else {
            return;
        };
        if info.status.as_deref() == Some(QUOTA_REJECTED_STATUS) {
            self.quota.rejected = true;
            self.quota.resets_at = self.quota.resets_at.or(info.resets_at);
        }
    }

    /// Merkt sich die synthetische Meldung am Kontingent; `true`, wenn die Zeile eine ist. Sie wird
    /// nicht weiter übersetzt: ihr Text käme sonst doppelt in den Chat, ihre leere `usage` setzte
    /// den Kontext auf null.
    fn note_quota_line(&mut self, line: &MessageLine<AssistantMessage>) -> bool {
        if line.error.as_deref() != Some(QUOTA_ERROR)
            && line.api_error.as_deref() != Some(QUOTA_API_ERROR)
        {
            return false;
        }
        let resets_at = line
            .api_error_params
            .as_ref()
            .and_then(|params: &RateLimitLine| params.rate_limit_info.as_ref())
            .and_then(|info: &RateLimitInfoLine| info.resets_at)
            .or_else(|| {
                line.quota_limits
                    .as_ref()
                    .and_then(|info: &RateLimitInfoLine| info.resets_at)
            });
        let text = line
            .message
            .content
            .iter()
            .find_map(|block: &ContentBlock| match block {
                ContentBlock::Text { text } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            });
        self.quota.assistant_error = true;
        self.quota.resets_at = self.quota.resets_at.or(resets_at);
        self.quota.text = self.quota.text.take().or(text);
        true
    }

    fn handle_system(&mut self, system: SystemLine) -> Vec<AgentEvent> {
        match system.subtype.as_str() {
            "init" => {
                let mut events = vec![AgentEvent::Ready {
                    model: system.model.unwrap_or_default(),
                    slash_commands: system.slash_commands,
                }];
                if let Some(dir) = system.scratchpad_path {
                    events.push(AgentEvent::ScratchpadDir(dir));
                }
                events
            }
            "thinking_tokens" => {
                if self.thinking_started.is_some() {
                    return Vec::new();
                }
                self.thinking_started = Some(Instant::now());
                vec![AgentEvent::ThinkingStarted]
            }
            "task_started" => self.task_started(system),
            "task_updated" => self.task_updated(system),
            "task_progress" => task_progress(system).into_iter().collect(),
            "task_notification" => {
                // Ende eines Vordergrund-Befehls: das meldet sein Werkzeug-Ergebnis.
                if let Some(task_id) = &system.task_id
                    && self.foreground_tasks.remove(task_id).is_some()
                {
                    return Vec::new();
                }
                task_ended(system).into_iter().collect()
            }
            "compact_boundary" => {
                self.awaiting_compact_summary = true;
                vec![compacted(system)]
            }
            "status" => system
                .permission_mode
                .map(AgentEvent::PermissionMode)
                .into_iter()
                .collect(),
            "informational" => system
                .content
                .filter(|content: &String| !content.trim().is_empty())
                .map(AgentEvent::Info)
                .into_iter()
                .collect(),
            "model_refusal_fallback" => model_fallback(system).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    fn task_started(&mut self, system: SystemLine) -> Vec<AgentEvent> {
        let (Some(task_id), Some(tool_use_id)) = (system.task_id, system.tool_use_id) else {
            return Vec::new();
        };
        let kind = match system.task_type.as_deref() {
            Some(TASK_TYPE_BASH) => TaskKind::Process,
            Some(TASK_TYPE_AGENT) => TaskKind::Subagent,
            _ => return Vec::new(),
        };
        let is_foreground_command = kind == TaskKind::Process
            && system.is_backgrounded == Some(false)
            && self
                .bash_calls
                .get(&tool_use_id)
                .is_some_and(|call: &BashCall| !call.background);
        if is_foreground_command {
            self.foreground_tasks
                .insert(task_id.clone(), tool_use_id.clone());
            return vec![AgentEvent::CommandTask {
                tool_use_id,
                task_id,
            }];
        }
        let description = system.description.unwrap_or_default();
        let title = match kind {
            TaskKind::Process => self.process_title(&tool_use_id, description.clone()),
            TaskKind::Subagent => description.clone(),
        };
        // Bei einem Prozess ersetzt der Befehl die Beschreibung als Titel; sie bleibt als eigener
        // Text. Fehlt der Befehl, ist die Beschreibung schon der Titel und braucht keine Kopie.
        let description = Some(description.trim().to_owned()).filter(|text: &String| {
            kind == TaskKind::Process && !text.is_empty() && *text != title
        });
        self.started_tasks.insert(tool_use_id.clone());
        let output_file = system.output_file;
        let mut events = vec![AgentEvent::TaskStarted {
            task_id,
            tool_use_id: tool_use_id.clone(),
            kind,
            title,
            subagent_type: system.subagent_type,
            description,
        }];
        if let Some(path) = output_file.filter(|path: &String| !path.is_empty()) {
            events.push(AgentEvent::TaskOutputFile {
                tool_use_id: tool_use_id.clone(),
                path,
            });
        }
        events.extend(
            self.early_task_events
                .remove(&tool_use_id)
                .unwrap_or_default(),
        );
        events
    }

    /// Ein Vordergrund-Befehl, der sein Zeitlimit überschreitet, läuft als Hintergrundprozess
    /// weiter. Ab hier gilt er als Vorgang: sein Werkzeug-Ergebnis beendet ihn nicht mehr, sondern
    /// liefert nur die Ausgabedatei. Kam das Ergebnis schon vorher, beendet es den Befehl nur, wenn es
    /// nicht den Wechsel mit dem eigenen Vorgang meldet (der Vorgang ist ab `task_started` bekannt).
    fn task_updated(&mut self, system: SystemLine) -> Vec<AgentEvent> {
        let is_backgrounded = system
            .patch
            .and_then(|patch: TaskPatch| patch.is_backgrounded)
            == Some(true);
        let Some(task_id) = system.task_id.filter(|_: &String| is_backgrounded) else {
            return Vec::new();
        };
        let Some(tool_use_id) = self.foreground_tasks.remove(&task_id) else {
            return Vec::new();
        };
        // Ohne Eintrag in `bash_calls` erkennt `handle_user` den Aufruf über `started_tasks` als
        // Vorgang.
        self.bash_calls.remove(&tool_use_id);
        self.started_tasks.insert(tool_use_id.clone());
        // Ohne Scratchpad lag die Ausgabedatei bis hierher in `early_task_events`.
        let early = self
            .early_task_events
            .remove(&tool_use_id)
            .unwrap_or_default();
        let mut events = vec![AgentEvent::CommandBackgrounded {
            tool_use_id,
            task_id,
        }];
        events.extend(early);
        events
    }

    /// Der Befehl des Bash-Aufrufs, sonst die `description` der Kommandozeile. Ein Aufruf aus dem
    /// Vordergrund bleibt gemerkt: sein Ergebnis beendet noch den ausgeführten Befehl, auch wenn
    /// die Kommandozeile ihn inzwischen in den Hintergrund geschoben hat.
    fn process_title(&mut self, tool_use_id: &str, description: String) -> String {
        let Some(call) = self.bash_calls.get(tool_use_id) else {
            return description;
        };
        let command = call.command.clone();
        if call.background {
            self.bash_calls.remove(tool_use_id);
        }
        if command.is_empty() {
            description
        } else {
            command
        }
    }

    fn handle_assistant(&mut self, line: MessageLine<AssistantMessage>) -> Vec<AgentEvent> {
        for block in &line.message.content {
            self.remember_git_call(block);
        }
        // Die `usage` eines Subagenten gilt seinem eigenen Kontext, nicht dem Balken der Session; verbraucht
        // hat er sie trotzdem.
        if let Some(parent) = line.parent_tool_use_id {
            let mut events: Vec<AgentEvent> = tokens_used(&line.message).into_iter().collect();
            events.extend(subagent_events(&parent, line.message.content));
            return events;
        }
        if self.note_quota_line(&line) {
            return Vec::new();
        }
        let mut events: Vec<AgentEvent> = tokens_used(&line.message).into_iter().collect();
        if let Some(usage) = line.message.usage {
            events.push(AgentEvent::ContextUsed(context_used(&usage)));
            events.extend(cache_used(line.message.id, &usage));
        }
        for block in line.message.content {
            let command_started = self.remember_bash(&block);
            events.extend(self.translate_block(block));
            events.extend(command_started);
        }
        events
    }

    /// Merkt sich den Eingang eines Vordergrund-Befehls mit `git`, auch den eines Subagenten.
    fn remember_git_call(&mut self, block: &ContentBlock) {
        let ContentBlock::ToolUse { id, name, input } = block else {
            return;
        };
        if !is_shell_tool(name) {
            return;
        }
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_background = input.get("run_in_background").and_then(Value::as_bool) == Some(true);
        if command.contains(GIT_WORD) && !is_background {
            self.git_calls.insert(id.clone(), now_ms());
        }
    }

    /// Schließt die Zeitfenster der Git-Befehle, deren Ergebnis in `blocks` steht.
    fn ended_git_calls(&mut self, blocks: &[ContentBlock]) -> Vec<AgentEvent> {
        blocks
            .iter()
            .filter_map(|block: &ContentBlock| {
                let ContentBlock::ToolResult { tool_use_id, .. } = block else {
                    return None;
                };
                let started_at = self.git_calls.remove(tool_use_id)?;
                Some(AgentEvent::GitCommandEnded {
                    started_at,
                    ended_at: now_ms(),
                })
            })
            .collect()
    }

    /// Merkt sich einen Bash-Aufruf; im Vordergrund beginnt damit ein ausgeführter Befehl.
    fn remember_bash(&mut self, block: &ContentBlock) -> Option<AgentEvent> {
        let ContentBlock::ToolUse { id, name, input } = block else {
            return None;
        };
        if !is_shell_tool(name) {
            return None;
        }
        let command = input
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let background = input.get("run_in_background").and_then(Value::as_bool) == Some(true);
        self.bash_calls.insert(
            id.clone(),
            BashCall {
                command: command.clone(),
                background,
            },
        );
        if background {
            return None;
        }
        Some(AgentEvent::CommandStarted {
            tool_use_id: id.clone(),
            command,
            description: description_of(name, input),
        })
    }

    /// Werkzeug-Ergebnisse des Hauptagenten; die eines Subagenten zeigt nur dessen Schrittliste.
    fn handle_user(&mut self, line: MessageLine<UserMessage>) -> Vec<AgentEvent> {
        if self.awaiting_compact_summary
            && line.is_synthetic
            && line.parent_tool_use_id.is_none()
            && let UserContent::Text(text) = &line.message.content
        {
            self.awaiting_compact_summary = false;
            return vec![AgentEvent::CompactSummary(text.clone())];
        }
        let resolved_model: Option<String> = line
            .tool_use_result
            .as_ref()
            .and_then(|result: &Value| result.get(RESOLVED_MODEL_FIELD))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let UserContent::Blocks(blocks) = line.message.content else {
            return Vec::new();
        };
        let mut events = self.ended_git_calls(&blocks);
        // Von einem Subagenten zählt nur das Ende eines Git-Befehls; seine Ergebnisse zeigt nur
        // seine Schrittliste.
        if line.parent_tool_use_id.is_some() {
            return events;
        }
        for block in blocks {
            let ContentBlock::ToolResult {
                tool_use_id,
                is_error,
                content,
            } = block
            else {
                continue;
            };
            let failed = is_error == Some(true);
            events.push(AgentEvent::ToolFinished {
                tool_use_id: tool_use_id.clone(),
                failed,
            });
            let text = result_text(content.as_ref());
            let own_task =
                self.foreground_tasks
                    .iter()
                    .find_map(|(task, call): (&String, &String)| {
                        (*call == tool_use_id).then_some(task)
                    });
            let is_background_bash = match self.bash_calls.get(&tool_use_id) {
                // Zeitlimit: der Befehl läuft weiter, das Ergebnis meldet nur den Wechsel mit dem
                // eigenen Vorgang. Der Aufruf bleibt gemerkt; `task_updated` macht ihn zum Vorgang.
                Some(call)
                    if !call.background
                        && own_task
                            .is_some_and(|task: &String| moved_to_background(&text, task)) =>
                {
                    true
                }
                Some(call) if !call.background => {
                    self.bash_calls.remove(&tool_use_id);
                    events.push(command_finished(tool_use_id.clone(), &text, failed));
                    false
                }
                Some(_) => true,
                None => false,
            };
            let is_task = is_background_bash || self.started_tasks.contains(&tool_use_id);
            if is_task && let Some(path) = output_file_of(&text) {
                let event = AgentEvent::TaskOutputFile {
                    tool_use_id: tool_use_id.clone(),
                    path,
                };
                self.push_task_detail(&tool_use_id, event, &mut events);
            }
            if let Some(model) = &resolved_model {
                let event = AgentEvent::SubagentModel {
                    tool_use_id: tool_use_id.clone(),
                    model: model.clone(),
                };
                self.push_task_detail(&tool_use_id, event, &mut events);
            }
            let keeps_end = self.shell_calls.remove(&tool_use_id);
            if !text.is_empty() {
                let (detail, truncated) = if keeps_end {
                    tail_text(&text, MAX_TOOL_OUTPUT_BYTES)
                } else {
                    head_text(&text, MAX_TOOL_OUTPUT_BYTES)
                };
                events.push(AgentEvent::ToolOutput {
                    tool_use_id,
                    text,
                    detail,
                    truncated,
                });
            }
        }
        events
    }

    fn push_task_detail(
        &mut self,
        tool_use_id: &str,
        event: AgentEvent,
        events: &mut Vec<AgentEvent>,
    ) {
        if !self.started_tasks.contains(tool_use_id) {
            self.early_task_events
                .entry(tool_use_id.to_owned())
                .or_default()
                .push(event.clone());
        }
        events.push(event);
    }

    fn translate_block(&mut self, block: ContentBlock) -> Option<AgentEvent> {
        match block {
            ContentBlock::Text { text } => {
                if text.trim().is_empty() {
                    None
                } else {
                    Some(AgentEvent::Text(text))
                }
            }
            ContentBlock::Thinking { thinking } => Some(AgentEvent::Thinking {
                seconds: self.take_thinking_seconds(),
                text: thinking,
            }),
            ContentBlock::ToolUse { id, name, input } => {
                if is_shell_tool(&name) {
                    self.shell_calls.insert(id.clone());
                }
                translate_tool_use(id, name, &input)
            }
            ContentBlock::ToolResult { .. } | ContentBlock::Other => None,
        }
    }

    fn take_thinking_seconds(&mut self) -> u32 {
        let Some(started) = self.thinking_started.take() else {
            return 1;
        };
        let rounded_seconds = (started.elapsed().as_millis() + 500) / 1000;
        u32::try_from(rounded_seconds).unwrap_or(u32::MAX).max(1)
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed: Duration| elapsed.as_secs_f64() * 1000.0)
}

fn context_used(usage: &Usage) -> u32 {
    let total = usage.input_tokens.unwrap_or(0)
        + usage.cache_creation_input_tokens.unwrap_or(0)
        + usage.cache_read_input_tokens.unwrap_or(0);
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// Die Token der Zeile, wenn sie eine `usage` trägt; fehlende Zahlen zählen 0 (Codex ohne Cache).
fn tokens_used(message: &AssistantMessage) -> Option<AgentEvent> {
    let usage = message.usage.as_ref()?;
    let count = |tokens: Option<u64>| u32::try_from(tokens.unwrap_or(0)).unwrap_or(u32::MAX);
    Some(AgentEvent::TokensUsed {
        message_id: message.id.clone(),
        model: message.model.clone(),
        input: count(usage.input_tokens),
        cache_write: count(usage.cache_creation_input_tokens),
        cache_read: count(usage.cache_read_input_tokens),
        output: count(usage.output_tokens),
    })
}

/// Nur wenn die Antwort den Cache gelesen oder geschrieben hat.
fn cache_used(message_id: Option<String>, usage: &Usage) -> Option<AgentEvent> {
    let cached =
        usage.cache_creation_input_tokens.unwrap_or(0) + usage.cache_read_input_tokens.unwrap_or(0);
    if cached == 0 {
        return None;
    }
    let creation = usage.cache_creation.as_ref();
    let written = |tokens: Option<u64>| u32::try_from(tokens.unwrap_or(0)).unwrap_or(u32::MAX);
    Some(AgentEvent::CacheUsed {
        message_id,
        tokens: context_used(usage),
        written_5m: written(
            creation.and_then(|cache: &CacheCreation| cache.ephemeral_5m_input_tokens),
        ),
        written_1h: written(
            creation.and_then(|cache: &CacheCreation| cache.ephemeral_1h_input_tokens),
        ),
    })
}

/// Der Agent „Autark“ schickt `compact_boundary` ohne `compact_metadata`.
fn compacted(system: SystemLine) -> AgentEvent {
    let Some(metadata) = system.compact_metadata else {
        return AgentEvent::Compacted {
            trigger: None,
            pre_tokens: None,
            post_tokens: None,
        };
    };
    AgentEvent::Compacted {
        trigger: metadata.trigger,
        pre_tokens: metadata.pre_tokens,
        post_tokens: metadata.post_tokens,
    }
}

fn model_fallback(system: SystemLine) -> Option<AgentEvent> {
    Some(AgentEvent::ModelFallback {
        original_model: system.original_model?,
        fallback_model: system.fallback_model?,
        direction: system.direction.unwrap_or_default(),
        text: system.content,
    })
}

fn rate_limit(line: RateLimitLine) -> Option<AgentEvent> {
    let info = line.rate_limit_info?;
    let utilization =
        |window: Option<WindowLine>| window.and_then(|line: WindowLine| line.utilization);
    let (five_hour, seven_day) = match info.unified_windows {
        Some(windows) => (
            utilization(windows.five_hour),
            utilization(windows.seven_day),
        ),
        None => (None, None),
    };
    Some(AgentEvent::RateLimit(RateLimitInfo {
        status: info.status?,
        rate_limit_type: info.rate_limit_type,
        resets_at: info.resets_at,
        five_hour,
        seven_day,
    }))
}

fn translate_tool_use(id: String, name: String, input: &Value) -> Option<AgentEvent> {
    match name.as_str() {
        TODO_TOOL => Some(AgentEvent::Todos(todo_items(input))),
        // Die Frage selbst kommt als `can_use_tool`-Anfrage.
        ASK_USER_TOOL => None,
        _ => {
            let target = target_of(&name, input);
            let description = description_of(&name, input);
            let (detail_input, input_truncated) =
                head_text(&input_text(&name, input), MAX_TOOL_INPUT_BYTES);
            Some(AgentEvent::ToolStarted {
                tool_use_id: id,
                tool: name,
                target,
                description,
                used_paths: used_paths(input),
                input: detail_input,
                input_truncated,
            })
        }
    }
}

fn is_shell_tool(name: &str) -> bool {
    name == BASH_TOOL || name == POWERSHELL_TOOL
}

/// Was der Befehl bewirkt, in den Worten des Agenten (`description` der Eingabe); nur bei Bash und
/// PowerShell. Leer oder fehlend → `None`, lange Texte werden auf eine Zeile gekürzt.
fn description_of(name: &str, input: &Value) -> Option<String> {
    if !is_shell_tool(name) {
        return None;
    }
    let text = input.get("description").and_then(Value::as_str)?.trim();
    if text.is_empty() {
        return None;
    }
    Some(shorten_to_line(text))
}

/// Bei Bash/PowerShell der Befehl wie geschrieben, sonst die ganze Eingabe als JSON.
fn input_text(name: &str, input: &Value) -> String {
    if is_shell_tool(name)
        && let Some(command) = input.get("command").and_then(Value::as_str)
    {
        return command.to_owned();
    }
    serde_json::to_string_pretty(input).unwrap_or_default()
}

fn todo_items(input: &Value) -> Vec<TodoItem> {
    let Some(todos) = input.get("todos").and_then(Value::as_array) else {
        return Vec::new();
    };
    todos
        .iter()
        .filter_map(|todo: &Value| {
            let label = todo.get("content").and_then(Value::as_str)?;
            Some(TodoItem {
                label: label.to_owned(),
                state: todo_state(todo.get("status").and_then(Value::as_str)),
            })
        })
        .collect()
}

fn todo_state(status: Option<&str>) -> TodoState {
    match status {
        Some("completed") => TodoState::Done,
        Some("in_progress") => TodoState::Active,
        _ => TodoState::Todo,
    }
}

/// Werkzeugaufrufe und Text eines Subagenten, zugeordnet über seinen `Agent`-Aufruf.
fn subagent_events(parent: &str, content: Vec<ContentBlock>) -> Vec<AgentEvent> {
    content
        .into_iter()
        .filter_map(|block: ContentBlock| match block {
            ContentBlock::ToolUse { name, input, .. } => Some(AgentEvent::SubagentStep {
                parent_tool_use_id: parent.to_owned(),
                target: target_of(&name, &input),
                used_paths: used_paths(&input),
                tool: name,
            }),
            ContentBlock::Text { text } if !text.trim().is_empty() => {
                Some(AgentEvent::SubagentText {
                    parent_tool_use_id: parent.to_owned(),
                    text,
                })
            }
            _ => None,
        })
        .collect()
}

fn task_progress(system: SystemLine) -> Option<AgentEvent> {
    Some(AgentEvent::TaskProgress {
        task_id: system.task_id?,
        tool_uses: system.usage?.tool_uses?,
    })
}

fn task_ended(system: SystemLine) -> Option<AgentEvent> {
    let end = match system.status.as_deref() {
        Some("completed") => TaskEnd::Completed,
        Some("stopped" | "killed") => TaskEnd::Stopped,
        _ => TaskEnd::Failed,
    };
    Some(AgentEvent::TaskEnded {
        task_id: system.task_id?,
        end,
        summary: system.summary,
        output_file: system.output_file,
    })
}

/// Der Text eines Werkzeug-Ergebnisses: ein String direkt, bei einem Array die `text`-Blöcke.
fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|block: &&Value| {
                block.get("type").and_then(Value::as_str) == Some(TEXT_BLOCK_TYPE)
            })
            .filter_map(|block: &Value| block.get("text").and_then(Value::as_str))
            .collect::<Vec<&str>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Ein fehlgeschlagener Befehl beginnt mit `Exit code <n>`; diese Zeile wird zum Exit-Code und
/// verschwindet aus der Ausgabe. Ein Fehler ohne sie (z.B. abgelehnt) hat keinen Exit-Code.
fn command_finished(tool_use_id: String, text: &str, failed: bool) -> AgentEvent {
    if !failed {
        return AgentEvent::CommandFinished {
            tool_use_id,
            output: text.to_owned(),
            exit_code: Some(0),
        };
    }
    let parsed = text.strip_prefix(EXIT_CODE_PREFIX).and_then(|rest: &str| {
        let (first_line, output) = rest.split_once('\n').unwrap_or((rest, ""));
        let code = first_line.trim().parse::<i32>().ok()?;
        Some((code, output))
    });
    match parsed {
        Some((code, output)) => AgentEvent::CommandFinished {
            tool_use_id,
            output: output.to_owned(),
            exit_code: Some(code),
        },
        None => AgentEvent::CommandFinished {
            tool_use_id,
            output: text.to_owned(),
            exit_code: None,
        },
    }
}

/// Das Ergebnis eines Vordergrund-Befehls, der sein Zeitlimit überschritten hat: „… was moved to the
/// background (ID: <task_id>) …“ mit dem Vorgang dieses Aufrufs. Kein Ende: der Befehl läuft als
/// Hintergrundprozess weiter. Ein Ergebnis, das den Satz nur zitiert (`grep`), zählt nicht.
fn moved_to_background(text: &str, task_id: &str) -> bool {
    text.contains(&format!("{MOVED_TO_BACKGROUND_MARKER}{task_id})"))
}

/// Aus „… Output is being written to: <Datei>“ im sofortigen Ergebnis eines Hintergrund-Aufrufs.
fn output_file_of(text: &str) -> Option<String> {
    let start = text.find(OUTPUT_FILE_MARKER)? + OUTPUT_FILE_MARKER.len();
    let line = text[start..].lines().next().unwrap_or_default().trim();
    // Hinter dem Pfad folgt auf derselben Zeile ein Satz („. You will be notified …“): bis zum letzten
    // `.output` schneiden; ohne `.output` bleibt die Zeile.
    let path = line.rfind(OUTPUT_FILE_SUFFIX).map_or(line, |index: usize| {
        &line[..index + OUTPUT_FILE_SUFFIX.len()]
    });
    if path.is_empty() {
        return None;
    }
    Some(path.to_owned())
}

fn handle_control_request(request: ControlRequestLine, line: &str) -> Vec<AgentEvent> {
    let ControlRequestLine {
        request_id,
        request: body,
    } = request;
    if body.subtype != "can_use_tool" {
        return vec![AgentEvent::Unknown(line.to_owned())];
    }
    let input = body.input.unwrap_or_else(|| Value::Object(Map::new()));
    let tool = body.tool_name.unwrap_or_default();
    let reason_type = body.decision_reason_type;
    if tool.starts_with(AGENT_TOOL_PREFIX) {
        return vec![AgentEvent::SessionToolPermission { request_id, input }];
    }
    let (question_kind, questions) = if tool == ASK_USER_TOOL {
        (QuestionKind::AskUser, ask_user_questions(&input))
    } else {
        (
            QuestionKind::Permission,
            vec![permission_question(&tool, &input)],
        )
    };
    vec![AgentEvent::QuestionAsked {
        request_id,
        question_kind,
        questions,
        tool,
        reason_type,
        input,
    }]
}

/// Erkennung am Inhalt: `get_context_usage` trägt `categories` und `maxTokens`, `mcp_status`
/// trägt `mcpServers`, `mcp_authenticate` trägt `requiresUserAction`. Alles andere — leere Bestätigungen und Fehler — geht mit seiner Request-ID
/// weiter; die Registry wertet nur IDs aus, die sie selbst für eine MCP-Aktion vergeben hat.
fn control_answered(line: ControlResponseLine) -> Vec<AgentEvent> {
    let body = line.response;
    let request_id = body.request_id.unwrap_or_default();
    if body.subtype != "success" {
        return vec![AgentEvent::ControlFailed {
            request_id,
            error: body.error.unwrap_or_default(),
        }];
    }
    let Some(response) = body.response else {
        return vec![AgentEvent::ControlSucceeded { request_id }];
    };
    if let Some(breakdown) = stats::context_breakdown(&response) {
        return vec![AgentEvent::ContextBreakdown(breakdown)];
    }
    if let Some(servers) = mcp::mcp_servers(&response) {
        return vec![AgentEvent::McpServers(servers)];
    }
    if let Some(answer) = mcp::mcp_auth(&response) {
        return vec![AgentEvent::McpAuthStarted {
            request_id,
            auth_url: answer.auth_url,
            callback_expected: answer.callback_expected,
        }];
    }
    vec![AgentEvent::ControlSucceeded { request_id }]
}

fn ask_user_questions(input: &Value) -> Vec<Question> {
    let Some(questions) = input.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    questions
        .iter()
        .map(|question: &Value| Question {
            question: string_field(question, "question"),
            header: string_field(question, "header"),
            options: question_options(question),
            multi_select: question
                .get("multiSelect")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

fn question_options(question: &Value) -> Vec<QuestionOption> {
    let Some(options) = question.get("options").and_then(Value::as_array) else {
        return Vec::new();
    };
    options
        .iter()
        .map(|option: &Value| QuestionOption {
            label: string_field(option, "label"),
            hint: string_field(option, "description"),
        })
        .collect()
}

fn permission_question(tool: &str, input: &Value) -> Question {
    let target = target_of(tool, input);
    let tool_label = if tool.is_empty() {
        "ein Werkzeug"
    } else {
        tool
    };
    let question = if target.is_empty() {
        format!("Claude möchte {tool_label} ausführen")
    } else {
        format!("Claude möchte {tool_label} ausführen: {target}")
    };
    Question {
        question,
        header: String::new(),
        options: vec![
            QuestionOption {
                label: "Erlauben".to_owned(),
                hint: "Nur diesen Aufruf".to_owned(),
            },
            QuestionOption {
                label: "Ablehnen".to_owned(),
                hint: "Claude bekommt eine Absage und sucht einen anderen Weg".to_owned(),
            },
        ],
        multi_select: false,
    }
}

fn turn_ended(result: ResultLine, quota_end: Option<TurnEnd>) -> AgentEvent {
    // Größtes Fenster statt „erster Eintrag“: `modelUsage` ist eine Map ohne Reihenfolge und
    // listet neben dem Hauptmodell auch Hilfsmodelle, deren Fenster kleiner sein kann.
    let context_window = result.model_usage.as_ref().and_then(|usage_by_model| {
        usage_by_model
            .values()
            .filter_map(|usage: &ModelUsage| usage.context_window)
            .max()
    });
    let end = if result.terminal_reason.as_deref() == Some(ABORTED_REASON) {
        TurnEnd::Aborted
    } else if let Some(end) = quota_end {
        end
    } else if result.is_error {
        let message = result
            .result
            .filter(|text: &String| !text.trim().is_empty())
            .unwrap_or(result.subtype);
        TurnEnd::Failed(message)
    } else {
        TurnEnd::Completed
    };
    let denials = result
        .permission_denials
        .unwrap_or_default()
        .into_iter()
        .map(denial)
        .collect();
    AgentEvent::TurnEnded {
        end,
        context_window,
        denials,
        total_cost_usd: result.total_cost_usd,
    }
}

fn denial(line: PermissionDenialLine) -> Denial {
    let tool = line.tool_name.unwrap_or_default();
    let input = line.tool_input.unwrap_or_else(|| Value::Object(Map::new()));
    Denial {
        target: target_of(&tool, &input),
        tool,
    }
}

/// Kurzbeschreibung, worauf ein Werkzeug zielt: eine Zeile, höchstens 120 Zeichen.
fn target_of(tool: &str, input: &Value) -> String {
    let grep_target = if tool == GREP_TOOL {
        grep_target(input)
    } else {
        None
    };
    let full_target = grep_target
        .or_else(|| first_string_field(input))
        .unwrap_or_default();
    shorten_to_line(&full_target)
}

fn used_paths(input: &Value) -> Vec<String> {
    USED_PATH_FIELDS
        .iter()
        .filter_map(|field: &&str| input.get(*field).and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn grep_target(input: &Value) -> Option<String> {
    let pattern = input.get("pattern").and_then(Value::as_str)?;
    match input.get("path").and_then(Value::as_str) {
        Some(path) => Some(format!("\"{pattern}\" in {path}")),
        None => Some(format!("\"{pattern}\"")),
    }
}

fn first_string_field(input: &Value) -> Option<String> {
    TARGET_FIELDS
        .iter()
        .find_map(|field: &&str| input.get(*field).and_then(Value::as_str))
        .map(str::to_owned)
}

fn shorten_to_line(text: &str) -> String {
    let trimmed = text.trim();
    let first_line = trimmed.lines().next().unwrap_or_default().trim_end();
    let is_cut = trimmed.contains('\n') || first_line.chars().count() > TARGET_MAX_CHARS;
    if !is_cut {
        return first_line.to_owned();
    }
    let mut shortened: String = first_line.chars().take(TARGET_MAX_CHARS - 1).collect();
    shortened.push('…');
    shortened
}

fn string_field(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOREGROUND: &str = include_str!("testdata/vordergrund.jsonl");
    const TIMEOUT: &str = include_str!("testdata/zeitlimit.jsonl");
    const TIMEOUT_WITHOUT_SCRATCHPAD: &str =
        include_str!("testdata/zeitlimit-ohne-scratchpad.jsonl");

    fn events(recording: &str) -> Vec<AgentEvent> {
        let mut translator = Translator::default();
        recording
            .lines()
            .flat_map(|line: &str| translator.handle_line(line))
            .collect()
    }

    #[test]
    fn a_foreground_command_gets_no_background_entry_of_its_own() {
        let events = events(FOREGROUND);
        assert_eq!(
            events
                .iter()
                .filter(|event: &&AgentEvent| matches!(event, AgentEvent::CommandTask { .. }))
                .count(),
            1
        );
        assert!(!events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::TaskStarted { .. } | AgentEvent::TaskEnded { .. }
        )));
    }

    #[test]
    fn a_command_past_its_time_limit_is_reported_as_backgrounded() {
        let events = events(TIMEOUT);
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::CommandBackgrounded { task_id, .. } if task_id == "benonhjwg"
        )));
    }

    /// Die Aufzeichnung mit vertauschtem `task_updated` und `tool_result` des Zeitlimits.
    fn timeout_swapped() -> Vec<AgentEvent> {
        let mut lines: Vec<&str> = TIMEOUT.lines().take(10).collect();
        lines.swap(4, 5);
        let mut translator = Translator::default();
        lines
            .into_iter()
            .flat_map(|line: &str| translator.handle_line(line))
            .collect()
    }

    #[test]
    fn a_command_moved_to_the_background_does_not_end_in_either_order() {
        let in_order = events(TIMEOUT);
        for (name, events) in [
            ("aufgezeichnet", in_order),
            ("vertauscht", timeout_swapped()),
        ] {
            let finished = events
                .iter()
                .any(|event: &AgentEvent| matches!(event, AgentEvent::CommandFinished { .. }));
            assert!(!finished, "{name}: das Zeitlimit ist kein Ende");
            assert!(
                events.iter().any(|event: &AgentEvent| matches!(
                    event,
                    AgentEvent::CommandBackgrounded { task_id, .. } if task_id == "benonhjwg"
                )),
                "{name}: der Wechsel kommt an"
            );
        }
    }

    fn bash_result_after(task_started: &str, result: &str) -> Vec<AgentEvent> {
        let mut translator = Translator::default();
        let mut events = translator.handle_line(&bash_line(r#"{"command":"grep -rn x ."}"#));
        events.extend(translator.handle_line(task_started));
        events.extend(translator.handle_line(&format!(
            r#"{{"type":"user","message":{{"content":[{{"tool_use_id":"t1","type":"tool_result","content":"{result}"}}]}}}}"#
        )));
        events
    }

    fn finished(events: &[AgentEvent]) -> bool {
        events
            .iter()
            .any(|event: &AgentEvent| matches!(event, AgentEvent::CommandFinished { .. }))
    }

    #[test]
    fn a_result_quoting_the_time_limit_sentence_without_a_task_ends_the_command() {
        let events = bash_result_after("{}", "M = was moved to the background (ID: ");
        assert!(finished(&events));
    }

    #[test]
    fn a_result_quoting_the_time_limit_sentence_of_another_task_ends_the_command() {
        let started = r#"{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"t1","description":"d","is_backgrounded":false,"task_type":"local_bash"}"#;
        let events = bash_result_after(started, "x was moved to the background (ID: other) y");
        assert!(finished(&events));
        let own = bash_result_after(started, "x was moved to the background (ID: b1) y");
        assert!(!finished(&own));
    }

    #[test]
    fn a_task_id_that_only_starts_with_the_own_one_does_not_count_as_the_move() {
        let started = r#"{"type":"system","subtype":"task_started","task_id":"abc","tool_use_id":"t1","description":"d","is_backgrounded":false,"task_type":"local_bash"}"#;
        let events = bash_result_after(started, "x was moved to the background (ID: abcd) y");
        assert!(finished(&events));
    }

    #[test]
    fn the_output_file_of_a_command_moved_to_the_background_arrives_without_a_scratchpad() {
        // Ohne Init-Zeile kennt die Übersetzung kein Scratchpad; das Ergebnis kommt vor `task_updated`.
        let events = events(TIMEOUT_WITHOUT_SCRATCHPAD);
        let backgrounded = events
            .iter()
            .position(|event: &AgentEvent| matches!(event, AgentEvent::CommandBackgrounded { .. }))
            .expect("der Wechsel kommt an");
        // Das Ergebnis kam vor dem Wechsel; die Registry kennt den Vorgang erst danach, die Datei muss
        // also nach dem Wechsel noch einmal kommen.
        assert!(
            events[backgrounded..]
                .iter()
                .any(|event: &AgentEvent| matches!(
                    event,
                    AgentEvent::TaskOutputFile { path, .. } if path.ends_with("\\tasks\\benonhjwg.output")
                )),
            "die Ausgabedatei kommt an, ohne auf task_notification zu warten"
        );
    }

    #[test]
    fn the_output_file_ends_at_the_last_output_suffix_of_its_line() {
        let with_tail = "x. Output is being written to: C:\\t\\tasks\\a.output. You will be notified when it completes. It is running now.";
        assert_eq!(
            output_file_of(with_tail).as_deref(),
            Some("C:\\t\\tasks\\a.output")
        );
        let plain = "Output is being written to: /tmp/tasks/a.output\nweiter";
        assert_eq!(
            output_file_of(plain).as_deref(),
            Some("/tmp/tasks/a.output")
        );
        let without_suffix = "Output is being written to: /tmp/tasks/a.log";
        assert_eq!(
            output_file_of(without_suffix).as_deref(),
            Some("/tmp/tasks/a.log")
        );
        assert_eq!(output_file_of("kein Hinweis"), None);
    }

    #[test]
    fn a_powershell_call_in_the_foreground_starts_a_command_with_its_description() {
        let line = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"t1","name":"PowerShell","input":{"command":"Get-ChildItem","description":"Dateien listen"}}]},"parent_tool_use_id":null}"#;
        let events = Translator::default().handle_line(line);
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::CommandStarted { command, description: Some(text), .. }
                if command == "Get-ChildItem" && text == "Dateien listen"
        )));
    }

    #[test]
    fn several_thinking_tokens_of_one_phase_start_the_thinking_once() {
        let mut translator = Translator::default();
        let started = (0..3)
            .flat_map(|_| {
                translator.handle_line(r#"{"type":"system","subtype":"thinking_tokens"}"#)
            })
            .filter(|event: &AgentEvent| matches!(event, AgentEvent::ThinkingStarted))
            .count();
        assert_eq!(started, 1);
    }

    #[test]
    fn thinking_starts_again_after_a_turn_ended_while_thinking() {
        let mut translator = Translator::default();
        let thinking = r#"{"type":"system","subtype":"thinking_tokens"}"#;
        let result = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming"}"#;
        let mut started = 0;
        for line in [thinking, result, thinking] {
            started += translator
                .handle_line(line)
                .iter()
                .filter(|event: &&AgentEvent| matches!(event, AgentEvent::ThinkingStarted))
                .count();
        }
        assert_eq!(started, 2);
    }

    fn bash_line(input: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"id":"m","content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{input}}}]}},"parent_tool_use_id":null}}"#
        )
    }

    #[test]
    fn the_description_of_a_shell_call_reaches_the_command_event() {
        let events = Translator::default().handle_line(&bash_line(
            r#"{"command":"ls","description":" Dateien listen "}"#,
        ));
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::CommandStarted { description: Some(text), .. } if text == "Dateien listen"
        )));
    }

    #[test]
    fn an_empty_description_counts_as_none() {
        let events =
            Translator::default().handle_line(&bash_line(r#"{"command":"ls","description":""}"#));
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::CommandStarted {
                description: None,
                ..
            }
        )));
    }

    #[test]
    fn a_process_without_a_known_call_has_the_description_as_title() {
        let events = Translator::default()
            .handle_line(&bash_line(
                r#"{"command":"npm run dev","description":"Dev-Server starten","run_in_background":true}"#,
            ))
            .into_iter()
            .chain(Translator::default().handle_line(
                r#"{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"t1","description":"Dev-Server starten","task_type":"local_bash"}"#,
            ))
            .collect::<Vec<AgentEvent>>();
        // Ohne Aufruf davor (zweiter Übersetzer) ist die Beschreibung schon der Titel.
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::TaskStarted { title, description: None, .. } if title == "Dev-Server starten"
        )));
    }

    #[test]
    fn a_process_started_after_its_call_has_the_command_as_title_and_the_description_aside() {
        let mut translator = Translator::default();
        translator.handle_line(&bash_line(
            r#"{"command":"npm run dev","description":"Dev-Server starten","run_in_background":true}"#,
        ));
        let events = translator.handle_line(
            r#"{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"t1","description":"Dev-Server starten","task_type":"local_bash"}"#,
        );
        assert!(events.iter().any(|event: &AgentEvent| matches!(
            event,
            AgentEvent::TaskStarted { title, description: Some(text), .. }
                if title == "npm run dev" && text == "Dev-Server starten"
        )));
    }

    #[test]
    fn a_permission_request_carries_the_reason_the_cli_asks() {
        let reason_of = |extra: &str| -> Option<String> {
            let line = format!(
                r#"{{"type":"control_request","request_id":"r","request":{{"subtype":"can_use_tool","tool_name":"Edit","input":{{"file_path":"/x/a.rs"}}{extra}}}}}"#
            );
            match Translator::default().handle_line(&line).as_slice() {
                [AgentEvent::QuestionAsked { reason_type, .. }] => reason_type.clone(),
                other => panic!("keine Rechte-Abfrage: {other:?}"),
            }
        };
        assert_eq!(
            reason_of(r#","decision_reason_type":"workingDir""#).as_deref(),
            Some("workingDir")
        );
        assert_eq!(
            reason_of(r#","decision_reason_type":"safetyCheck""#).as_deref(),
            Some("safetyCheck")
        );
        assert_eq!(reason_of(""), None, "ohne Grund keiner");
    }
}
