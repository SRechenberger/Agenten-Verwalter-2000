//! Der Verlauf einer Session als Textdatei für die Vorhaben-Retro: wie das TL;DR-Transkript,
//! dazu die Werkzeug-Aufrufe, die schiefgingen — dort stecken die Korrekturen des Nutzers. Eine
//! Hook-Sperre steht als solche im Verlauf, nicht als Fehlschlag (ADR 053).
use super::traces::{HookBlock, RuleTraces, skills_line};
use crate::agents::event::{ChatEntry, ModelId, TodoItem, ToolState};
use crate::sessions::model::SessionStatus;
use crate::skills::model::SkillRef;
use crate::tldr::transcript::{Block, entry_block, fit_with_flag, status_label, todo_block};

/// Der Skill, dessen Aufruf eine Session als Retro-Session ausweist.
const RETRO_SKILL: &str = "session-review";

/// Das Transkript und ob es gekürzt wurde. Werkzeug-Aufrufe erscheinen nur, wenn sie
/// fehlschlugen oder abgebrochen wurden.
pub fn retro_transcript(entries: &[ChatEntry], traces: &RuleTraces) -> (String, bool) {
    let mut blocks: Vec<Block> = entries
        .iter()
        .filter_map(|entry: &ChatEntry| retro_block(entry, traces))
        .collect();
    let last_todos: Option<&Vec<TodoItem>> =
        entries
            .iter()
            .rev()
            .find_map(|entry: &ChatEntry| match entry {
                ChatEntry::Todos { items, .. } => Some(items),
                _ => None,
            });
    if let Some(items) = last_todos {
        blocks.push(Block {
            text: todo_block(items),
            is_user: false,
        });
    }
    fit_with_flag(blocks)
}

fn retro_block(entry: &ChatEntry, traces: &RuleTraces) -> Option<Block> {
    let ChatEntry::Tool {
        tool_use_id,
        tool,
        target,
        state,
        ..
    } = entry
    else {
        return entry_block(entry);
    };
    if let Some(HookBlock { reason, .. }) = traces.block_reason(tool_use_id) {
        return Some(Block {
            text: format!("Hook-Sperre: {tool} {target} — {reason}"),
            is_user: false,
        });
    }
    let label = match state {
        ToolState::Failed => "Werkzeug fehlgeschlagen",
        ToolState::Interrupted => "Werkzeug abgebrochen",
        ToolState::Running | ToolState::Done => return None,
    };
    // Bei einem Shell-Aufruf steht hinter dem Ziel sein letzter Befehl: er setzt den Exit-Code.
    let end = match traces.tool_last_lines.get(tool_use_id) {
        Some(last_line) => format!(" … {last_line}"),
        None => String::new(),
    };
    let text = match traces.tool_errors.get(tool_use_id) {
        Some(error) => format!("{label}: {tool} {target}{end} — {error}"),
        None => format!("{label}: {tool} {target}{end}"),
    };
    Some(Block {
        text,
        is_user: false,
    })
}

/// Alle Werkzeug-Aufrufe, davon fehlgeschlagen, davon abgebrochen.
pub fn tool_counts(entries: &[ChatEntry]) -> (u32, u32, u32) {
    let (mut all, mut failed, mut interrupted) = (0, 0, 0);
    for entry in entries {
        if let ChatEntry::Tool { state, .. } = entry {
            all += 1;
            match state {
                ToolState::Failed => failed += 1,
                ToolState::Interrupted => interrupted += 1,
                ToolState::Running | ToolState::Done => {}
            }
        }
    }
    (all, failed, interrupted)
}

/// Ob die erste Nachricht der Session den Skill `session-review` aufruft — solche Sessions gehören
/// zu einer früheren Retro und gehen nicht in die nächste ein. Beginnt sie mit der Nachricht einer
/// anderen Session, ist sie keine Retro-Session.
pub fn is_retro_session(entries: &[ChatEntry]) -> bool {
    let first_message = entries.iter().find(|entry: &&ChatEntry| {
        matches!(
            entry,
            ChatEntry::User { .. } | ChatEntry::SessionMessage { .. }
        )
    });
    matches!(
        first_message,
        Some(ChatEntry::User { skill: Some(SkillRef { name, .. }), .. }) if name == RETRO_SKILL
    )
}

/// Der Inhalt von `session-<N>.md`.
pub fn session_file(
    number: u32,
    name: &str,
    status: SessionStatus,
    model: ModelId,
    entries: &[ChatEntry],
    traces: &RuleTraces,
) -> String {
    let (transcript, is_truncated) = retro_transcript(entries, traces);
    let (tools, failed, interrupted) = tool_counts(entries);
    format!(
        "# Session #{number} – {name}\n\
         Status: {}\n\
         Modell: {}\n\
         Werkzeug-Aufrufe: {tools}, davon fehlgeschlagen: {failed}, abgebrochen: {interrupted}\n\
         Hook-Sperren: {}\n\
         Skills: {}\n\
         Gekürzt: {}\n\n\
         {transcript}\n",
        status_label(status),
        model.cli_id(),
        traces.hook_blocks.len(),
        skills_line(traces),
        if is_truncated { "ja" } else { "nein" },
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::retro_transcript;
    use crate::agents::event::{ChatEntry, ToolState};
    use crate::retro::traces::RuleTraces;

    fn failed(tool: &str, target: &str) -> ChatEntry {
        ChatEntry::Tool {
            seq: 1,
            tool_use_id: "t1".to_owned(),
            tool: tool.to_owned(),
            target: target.to_owned(),
            state: ToolState::Failed,
            at: None,
            description: None,
        }
    }

    fn traces(error: Option<&str>, last_line: Option<&str>) -> RuleTraces {
        let pick = |text: Option<&str>| -> BTreeMap<String, String> {
            text.map(|text: &str| ("t1".to_owned(), text.to_owned()))
                .into_iter()
                .collect()
        };
        RuleTraces {
            skills: BTreeMap::new(),
            hook_blocks: Vec::new(),
            tool_errors: pick(error),
            tool_last_lines: pick(last_line),
        }
    }

    #[test]
    fn failed_shell_call_shows_its_last_line() {
        let entries = [failed("Bash", "mb=$! …")];
        let (text, _) =
            retro_transcript(&entries, &traces(Some("Exit code 143"), Some("wait $mb")));
        assert_eq!(
            text,
            "Werkzeug fehlgeschlagen: Bash mb=$! … … wait $mb — Exit code 143"
        );
    }

    #[test]
    fn failed_shell_call_without_error_text_ends_after_its_last_line() {
        let entries = [failed("Bash", "mb=$! …")];
        let (text, _) = retro_transcript(&entries, &traces(None, Some("wait $mb")));
        assert_eq!(text, "Werkzeug fehlgeschlagen: Bash mb=$! … … wait $mb");
    }

    #[test]
    fn failed_call_without_stored_last_line_stays_as_before() {
        let entries = [failed("Bash", "ls x")];
        let (text, _) = retro_transcript(&entries, &traces(Some("Exit code 2"), None));
        assert_eq!(text, "Werkzeug fehlgeschlagen: Bash ls x — Exit code 2");
    }

    #[test]
    fn failed_non_shell_call_stays_as_before() {
        let entries = [failed("Read", "a.rs")];
        let (text, _) = retro_transcript(&entries, &traces(Some("Datei fehlt"), None));
        assert_eq!(text, "Werkzeug fehlgeschlagen: Read a.rs — Datei fehlt");
    }
}
