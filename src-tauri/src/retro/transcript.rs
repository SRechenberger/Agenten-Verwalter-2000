//! Der Verlauf einer Session als Textdatei für die Vorhaben-Retro: wie das TL;DR-Transkript,
//! dazu die Werkzeug-Aufrufe (erfolgreiche als Zeile, fehlgeschlagene mit Fehler) — dort stecken die Korrekturen des Nutzers. Eine
//! Hook-Sperre steht als solche im Verlauf, nicht als Fehlschlag (ADR 053).
use super::traces::{HookBlock, RuleTraces, skills_line};
use crate::agents::event::{ChatEntry, ModelId, TodoItem, ToolState};
use crate::sessions::model::SessionStatus;
use crate::skills::model::SkillRef;
use crate::tldr::transcript::{
    BLOCK_SEPARATOR, Block, entry_block, exceeds_limit, fit_with_flag, status_label, todo_block,
};

/// Der Skill, dessen Aufruf eine Session als Retro-Session ausweist.
const RETRO_SKILL: &str = "session-review";

/// Hinweis am Ende, wenn der Verlauf mit den ok-Zeilen gekürzt würde und sie darum fehlen.
const OK_LINES_OMITTED: &str =
    "Hinweis: Erfolgreiche Werkzeug-Aufrufe ausgelassen (Verlauf zu lang).";

/// Das Transkript und ob es gekürzt wurde. Erfolgreiche Aufrufe erscheinen als Zeile `Werkzeug ok`,
/// solange der Verlauf damit nicht gekürzt würde; sonst fehlen sie, und ein Hinweis steht am Ende.
pub fn retro_transcript(entries: &[ChatEntry], traces: &RuleTraces) -> (String, bool) {
    let with_ok = transcript_blocks(entries, traces, true);
    if !exceeds_limit(&with_ok) {
        return fit_with_flag(with_ok);
    }
    // Der Hinweis kommt nach der Kürzung dazu und zählt nicht zur Grenze: so kürzt der Rückfall
    // keine Session, die ohne ok-Zeilen ungekürzt bliebe.
    let (text, cut) = fit_with_flag(transcript_blocks(entries, traces, false));
    (format!("{text}{BLOCK_SEPARATOR}{OK_LINES_OMITTED}"), cut)
}

fn transcript_blocks(entries: &[ChatEntry], traces: &RuleTraces, with_ok: bool) -> Vec<Block> {
    let mut blocks: Vec<Block> = entries
        .iter()
        .filter_map(|entry: &ChatEntry| retro_block(entry, traces, with_ok))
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
    blocks
}

fn retro_block(entry: &ChatEntry, traces: &RuleTraces, with_ok: bool) -> Option<Block> {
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
        ToolState::Done if with_ok => {
            let text = format!("Werkzeug ok: {tool} {target}");
            return Some(Block {
                text: text.trim_end().to_owned(),
                is_user: false,
            });
        }
        ToolState::Running | ToolState::Done => return None,
    };
    // Bei einem Shell-Aufruf steht hinter dem Ziel sein letzter Befehl: er setzt den Exit-Code.
    let end = match traces.tool_last_lines.get(tool_use_id) {
        Some(last_line) => format!(" · letzte Zeile: {last_line}"),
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

    use super::{retro_transcript, session_file};
    use crate::agents::event::{ChatEntry, ModelId, ToolState};
    use crate::retro::traces::RuleTraces;
    use crate::sessions::model::SessionStatus;
    use crate::tldr::transcript::MAX_TRANSCRIPT_CHARS;

    const OMITTED_NOTE: &str =
        "Hinweis: Erfolgreiche Werkzeug-Aufrufe ausgelassen (Verlauf zu lang).";

    fn call(id: usize, tool: &str, target: &str, state: ToolState) -> ChatEntry {
        ChatEntry::Tool {
            seq: id as u32,
            tool_use_id: format!("u{id}"),
            tool: tool.to_owned(),
            target: target.to_owned(),
            state,
            at: None,
            description: None,
        }
    }

    fn user(text: &str) -> ChatEntry {
        ChatEntry::User {
            seq: 0,
            text: text.to_owned(),
            sent_at: 0.0,
            attachments: Vec::new(),
            skill: None,
            comments: Vec::new(),
            origin: None,
            queued: false,
            discarded: false,
        }
    }

    fn said(text: &str) -> ChatEntry {
        ChatEntry::Text {
            seq: 0,
            text: text.to_owned(),
            unsourced: Vec::new(),
            at: None,
        }
    }

    fn no_traces() -> RuleTraces {
        traces(None, None)
    }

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
            "Werkzeug fehlgeschlagen: Bash mb=$! … · letzte Zeile: wait $mb — Exit code 143"
        );
    }

    #[test]
    fn failed_shell_call_without_error_text_ends_after_its_last_line() {
        let entries = [failed("Bash", "mb=$! …")];
        let (text, _) = retro_transcript(&entries, &traces(None, Some("wait $mb")));
        assert_eq!(
            text,
            "Werkzeug fehlgeschlagen: Bash mb=$! … · letzte Zeile: wait $mb"
        );
    }

    #[test]
    fn truncated_last_line_shows_as_one_marked_line() {
        let entries = [failed("Bash", "a …")];
        let (text, _) = retro_transcript(&entries, &traces(None, Some("…rwalter-2000; ls x")));
        assert_eq!(
            text,
            "Werkzeug fehlgeschlagen: Bash a … · letzte Zeile: …rwalter-2000; ls x"
        );
        assert!(!text.contains("… …"));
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

    #[test]
    fn done_call_appears_as_ok_line() {
        let entries = [
            user("Aufgabe"),
            call(1, "Bash", "ls x", ToolState::Done),
            said("fertig"),
        ];
        let (text, _) = retro_transcript(&entries, &no_traces());
        assert_eq!(
            text,
            "Nutzer: Aufgabe\n\nWerkzeug ok: Bash ls x\n\nClaude: fertig"
        );
    }

    #[test]
    fn running_call_does_not_appear() {
        let entries = [user("Aufgabe"), call(1, "Bash", "ls x", ToolState::Running)];
        let (text, _) = retro_transcript(&entries, &no_traces());
        assert_eq!(text, "Nutzer: Aufgabe");
    }

    #[test]
    fn ok_line_without_target_has_no_trailing_space() {
        let entries = [call(1, "ToolSearch", "", ToolState::Done)];
        let (text, _) = retro_transcript(&entries, &no_traces());
        assert_eq!(text, "Werkzeug ok: ToolSearch");
    }

    /// Mit den ok-Zeilen über der Grenze, ohne sie darunter.
    fn only_ok_lines_overflow() -> (Vec<ChatEntry>, Vec<ChatEntry>) {
        let mut with_calls = vec![user("Aufgabe")];
        let target = "x".repeat(300);
        for id in 1..=(MAX_TRANSCRIPT_CHARS / 300 + 10) {
            with_calls.push(call(id, "Bash", &target, ToolState::Done));
        }
        with_calls.push(said("fertig"));
        let without = vec![user("Aufgabe"), said("fertig")];
        (with_calls, without)
    }

    #[test]
    fn ok_lines_fall_away_when_transcript_would_be_cut() {
        let (entries, without) = only_ok_lines_overflow();
        let (text, cut) = retro_transcript(&entries, &no_traces());
        let (plain, plain_cut) = retro_transcript(&without, &no_traces());
        assert!(!cut && !plain_cut);
        assert!(!text.contains("Werkzeug ok:"));
        assert_eq!(text, format!("{plain}\n\n{OMITTED_NOTE}"));
    }

    #[test]
    fn note_survives_a_cut_and_session_file_reports_it() {
        let mut entries = vec![user("Aufgabe")];
        for id in 1..=1000 {
            entries.push(said(&"y".repeat(400)));
            entries.push(call(id, "Bash", "ls", ToolState::Done));
        }
        let (text, cut) = retro_transcript(&entries, &no_traces());
        assert!(cut);
        assert!(text.ends_with(OMITTED_NOTE));
        assert!(!text.contains("Werkzeug ok:"));
        let file = session_file(
            1,
            "Test",
            SessionStatus::Completed,
            ModelId::Sonnet,
            &entries,
            &no_traces(),
        );
        assert!(file.contains("Gekürzt: ja"));
    }

    #[test]
    fn transcript_within_limit_keeps_ok_lines_and_no_note() {
        let entries = [user("Aufgabe"), call(1, "Read", "a.rs", ToolState::Done)];
        let (text, cut) = retro_transcript(&entries, &no_traces());
        assert!(!cut);
        assert!(text.contains("Werkzeug ok: Read a.rs"));
        assert!(!text.contains("ausgelassen"));
    }

    #[test]
    fn note_does_not_cut_a_transcript_just_below_the_limit() {
        // Ohne ok-Zeilen genau an der Grenze (je Block Länge plus 2 Trenner), mit ihnen darüber.
        let filler = MAX_TRANSCRIPT_CHARS - "Nutzer: Aufgabe".len() - "Claude: ".len() - 2 * 2;
        let without = vec![user("Aufgabe"), said(&"x".repeat(filler))];
        let mut entries = without.clone();
        entries.push(call(1, "Bash", "ls", ToolState::Done));
        let (text, cut) = retro_transcript(&entries, &no_traces());
        let (plain, plain_cut) = retro_transcript(&without, &no_traces());
        assert!(!cut && !plain_cut);
        assert!(!text.contains("Werkzeug ok:"));
        assert_eq!(text, format!("{plain}\n\n{OMITTED_NOTE}"));
    }
}
