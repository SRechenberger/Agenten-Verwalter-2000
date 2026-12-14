//! Regel-Spuren (ADR 053): was eine Session über die Regeln des Nutzers verrät — geladene Skills
//! und Hook-Sperren. Der Verwalter sammelt hier, der Skill `session-review` urteilt.
use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::agents::event::{ChatEntry, ToolState};
use crate::db::tool_details;
use crate::error::CommandError;
use crate::skills::model::SkillRef;

use super::tools::{BASH_TOOL, POWERSHELL_TOOL};

/// Das Werkzeug, mit dem der Agent einen Skill lädt.
const SKILL_TOOL: &str = "Skill";
/// So beginnt die Ausgabe eines Aufrufs, den ein Hook gesperrt hat: `PreToolUse:Bash hook error: …`.
const HOOK_PREFIX: &str = "PreToolUse:";
const HOOK_MARKER: &str = " hook error: ";
const MAX_REASON_CHARS: usize = 200;
const MAX_LAST_LINE_CHARS: usize = 120;

/// Was eine Session über die Regeln des Nutzers verrät: geladene Skills und Hook-Sperren.
pub struct RuleTraces {
    /// Skill-Name → (Aufrufe über das Menü, Aufrufe durch den Agenten), sortiert nach Name.
    pub skills: BTreeMap<String, (u32, u32)>,
    /// In der Reihenfolge des Verlaufs.
    pub hook_blocks: Vec<HookBlock>,
    /// Aufruf-ID eines fehlgeschlagenen Aufrufs ohne Hook-Sperre → eine Zeile Fehlertext, höchstens
    /// 200 Zeichen. Ohne ihn lässt sich nicht sagen, woran etwa eine Stationsmeldung scheiterte.
    pub tool_errors: BTreeMap<String, String>,
    /// Aufruf-ID eines fehlgeschlagenen Shell-Aufrufs ohne Hook-Sperre → letzte nicht leere Zeile
    /// der Eingabe (`last_command_line`). Dort steht der Befehl, der den Exit-Code setzt.
    pub tool_last_lines: BTreeMap<String, String>,
}

pub struct HookBlock {
    pub tool_use_id: String,
    pub tool: String,
    pub target: String,
    /// Eine Zeile, höchstens 200 Zeichen.
    pub reason: String,
}

impl RuleTraces {
    pub fn block_reason(&self, tool_use_id: &str) -> Option<&HookBlock> {
        self.hook_blocks
            .iter()
            .find(|block: &&HookBlock| block.tool_use_id == tool_use_id)
    }
}

/// Ein Durchlauf über den Verlauf; die gespeicherte Ausgabe wird nur für fehlgeschlagene
/// Werkzeug-Aufrufe geladen. Ein Aufruf ohne Zeile in `tool_details` gilt als nicht gesperrt.
pub fn collect(
    connection: &Connection,
    session_id: &str,
    entries: &[ChatEntry],
) -> Result<RuleTraces, CommandError> {
    let mut traces = RuleTraces {
        skills: BTreeMap::new(),
        hook_blocks: Vec::new(),
        tool_errors: BTreeMap::new(),
        tool_last_lines: BTreeMap::new(),
    };
    for entry in entries {
        match entry {
            ChatEntry::User {
                skill: Some(SkillRef { name, .. }),
                ..
            } => traces.skills.entry(name.clone()).or_default().0 += 1,
            ChatEntry::Tool {
                tool,
                target,
                tool_use_id,
                state,
                ..
            } => {
                if tool == SKILL_TOOL {
                    traces.skills.entry(target.clone()).or_default().1 += 1;
                }
                if *state != ToolState::Failed {
                    continue;
                }
                let Some(detail) = tool_details::load(connection, session_id, tool_use_id)? else {
                    continue;
                };
                if let Some(reason) = parse_hook_block(&detail.output) {
                    traces.hook_blocks.push(HookBlock {
                        tool_use_id: tool_use_id.clone(),
                        tool: tool.clone(),
                        target: target.clone(),
                        reason,
                    });
                } else {
                    if let Some(text) = one_line(&detail.output) {
                        traces.tool_errors.insert(tool_use_id.clone(), text);
                    }
                    let is_shell = tool == BASH_TOOL || tool == POWERSHELL_TOOL;
                    // Eine gekürzte Eingabe endet nicht mit dem Befehl, der den Exit-Code setzt.
                    if is_shell
                        && !detail.input_truncated
                        && let Some(line) =
                            last_command_line(&detail.input).filter(|line: &String| line != target)
                    {
                        traces.tool_last_lines.insert(tool_use_id.clone(), line);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(traces)
}

/// Die Ausgabe einer Hook-Sperre im Wortlaut von Claude Code; `parse_hook_block` liest sie zurück.
pub fn hook_block_output(tool: &str, reason: &str) -> String {
    format!("{HOOK_PREFIX}{tool}{HOOK_MARKER}{reason}")
}

/// Der Sperrgrund, wenn die Ausgabe von einem Hook stammt, sonst `None`. Die einzige Stelle, die
/// das Präfix kennt: ändert Claude Code es, fällt die Erkennung hier aus.
pub fn parse_hook_block(output: &str) -> Option<String> {
    let trimmed = output.trim_start();
    if !trimmed.starts_with(HOOK_PREFIX) {
        return None;
    }
    let (_, reason) = trimmed.split_once(HOOK_MARKER)?;
    one_line(reason)
}

/// Die letzte nicht leere Zeile der Eingabe eines Shell-Aufrufs, getrimmt; über 120 Zeichen steht
/// das Ende der Zeile hinter `…`. Ihr Befehl setzt den Exit-Code des Aufrufs.
fn last_command_line(input: &str) -> Option<String> {
    let line = input
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let count = line.chars().count();
    if count <= MAX_LAST_LINE_CHARS {
        return Some(line.to_owned());
    }
    let tail: String = line.chars().skip(count - MAX_LAST_LINE_CHARS).collect();
    Some(format!("…{tail}"))
}

/// Der Text auf eine Zeile gebracht und auf `MAX_REASON_CHARS` gekürzt; `None`, wenn er leer ist.
fn one_line(text: &str) -> Option<String> {
    let joined = text.replace(['\r', '\n'], " ");
    let joined = joined.trim();
    if joined.is_empty() {
        return None;
    }
    if joined.chars().count() <= MAX_REASON_CHARS {
        return Some(joined.to_owned());
    }
    let shortened: String = joined.chars().take(MAX_REASON_CHARS).collect();
    Some(format!("{shortened}…"))
}

/// `mode-planning (Agent ×2), project-committing (Menü ×1, Agent ×1)` oder `keine`.
pub fn skills_line(traces: &RuleTraces) -> String {
    if traces.skills.is_empty() {
        return "keine".to_owned();
    }
    let parts: Vec<String> = traces
        .skills
        .iter()
        .map(|(name, (menu, agent)): (&String, &(u32, u32))| {
            let mut origins: Vec<String> = Vec::new();
            if *menu > 0 {
                origins.push(format!("Menü ×{menu}"));
            }
            if *agent > 0 {
                origins.push(format!("Agent ×{agent}"));
            }
            format!("{name} ({})", origins.join(", "))
        })
        .collect();
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::{collect, hook_block_output, parse_hook_block};
    use crate::agents::event::{ChatEntry, ToolState};
    use crate::db::tool_details;
    use rusqlite::Connection;

    #[test]
    fn claude_wording_yields_the_reason() {
        let output = "PreToolUse:Bash hook error: [cmd]: Sperre zum Test";
        assert_eq!(
            parse_hook_block(output).as_deref(),
            Some("[cmd]: Sperre zum Test")
        );
    }

    #[test]
    fn text_without_prefix_or_marker_is_no_block() {
        assert_eq!(parse_hook_block("Von einem Hook blockiert."), None);
        assert_eq!(parse_hook_block("PreToolUse:Bash failed"), None);
    }

    #[test]
    fn written_block_reads_back_as_its_reason() {
        let output = hook_block_output("Bash", "Von einem Hook blockiert.");
        assert_eq!(
            output,
            "PreToolUse:Bash hook error: Von einem Hook blockiert."
        );
        assert_eq!(
            parse_hook_block(&output).as_deref(),
            Some("Von einem Hook blockiert.")
        );
    }

    fn failed_call(id: &str, tool: &str, target: &str) -> ChatEntry {
        ChatEntry::Tool {
            seq: 1,
            tool_use_id: id.to_owned(),
            tool: tool.to_owned(),
            target: target.to_owned(),
            state: ToolState::Failed,
            at: None,
            description: None,
        }
    }

    fn database(calls: &[(&str, &str, &str)]) -> Connection {
        let mut connection = Connection::open_in_memory().expect("Datenbank");
        crate::db::migrations::run(&mut connection).expect("Migrationen");
        connection
            .execute_batch("PRAGMA foreign_keys = OFF")
            .expect("ohne Session-Zeile");
        for (id, input, output) in calls {
            tool_details::set_input(&connection, "s", id, input, false).expect("Eingabe");
            tool_details::set_output(&connection, "s", id, output, false).expect("Ausgabe");
        }
        connection
    }

    #[test]
    fn last_line_of_a_failed_shell_call_is_kept_apart_from_the_first() {
        let script = "mb=$!\nsleep 1\nkill $mb\nwait $mb\n\n";
        let connection = database(&[("a", script, "Exit code 143")]);
        let entries = [failed_call("a", "Bash", "mb=$! …")];
        let traces = collect(&connection, "s", &entries).expect("Spuren");
        assert_eq!(
            traces.tool_last_lines.get("a").map(String::as_str),
            Some("wait $mb")
        );
    }

    #[test]
    fn last_line_is_dropped_when_the_target_already_holds_it() {
        let connection = database(&[("a", "ls .gitlab-ci.yml\n", "Exit code 2")]);
        let entries = [failed_call("a", "Bash", "ls .gitlab-ci.yml")];
        let traces = collect(&connection, "s", &entries).expect("Spuren");
        assert!(traces.tool_last_lines.is_empty());
    }

    #[test]
    fn long_last_line_is_cut_from_the_back_to_120_characters() {
        let last = format!("echo {}ENDE", "x".repeat(200));
        let connection = database(&[("a", &format!("cd /\n{last}"), "Exit code 1")]);
        let entries = [failed_call("a", "PowerShell", "cd / …")];
        let traces = collect(&connection, "s", &entries).expect("Spuren");
        let kept = traces.tool_last_lines.get("a").expect("letzte Zeile");
        assert_eq!(kept.chars().count(), 121);
        assert!(kept.starts_with('…') && kept.ends_with("xxENDE"));
    }

    #[test]
    fn only_failed_shell_calls_without_hook_block_keep_a_last_line() {
        let connection = database(&[
            ("read", "a.rs\nb.rs", "Datei fehlt"),
            ("hook", "rm x\nrm y", "PreToolUse:Bash hook error: gesperrt"),
            ("none", "", "Exit code 1"),
        ]);
        let entries = [
            failed_call("read", "Read", "a.rs"),
            failed_call("hook", "Bash", "rm x …"),
            failed_call("none", "Bash", "ls"),
            failed_call("missing", "Bash", "ls"),
        ];
        let traces = collect(&connection, "s", &entries).expect("Spuren");
        assert!(traces.tool_last_lines.is_empty());
    }
}
