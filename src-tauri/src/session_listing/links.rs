//! Absolute Dateipfade aus dem Antworttext des Agenten (ADR 091, Nachtrag Stufe 2): Inline-Code und
//! Ziele von Markdown-Links. Codeblöcke, Werkzeugausgabe, Denken und Nutzernachrichten liest der
//! Aufrufer nicht erst hierher; der Parser selbst überspringt Codeblöcke.
use std::path::Path;

use crate::file_links::{self, OPENABLE_EXTENSIONS};

/// Wie `MAX_PATH_LENGTH` in `src/lib/fileLinks.ts`.
const MAX_PATH_LENGTH: usize = 400;

/// Gespiegelt aus `VIEWABLE_EXTENSIONS` in `src/lib/fileLinks.ts`.
const VIEWABLE_EXTENSIONS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "py", "json", "jsonc", "css", "scss", "sass",
    "less", "vue", "svelte", "yml", "yaml", "toml", "ini", "sh", "ps1", "cmd", "bat", "sql", "kt",
    "kts", "java", "gradle", "xml", "cs", "go", "rb", "php", "c", "h", "cpp", "hpp", "swift",
    "dart", "proto", "graphql", "csv", "log", "lock",
];

/// Dazu Video und Ton, die der Betrachter zeigt.
const MEDIA_EXTENSIONS: &[&str] = &["mp4", "webm", "mp3", "wav", "ogg", "m4a"];

/// Die absoluten Pfade im Text, in der Reihenfolge des ersten Auftretens und ohne Doppelte; ohne
/// angehängte Zeile, mit dem Trenner der Plattform.
pub fn link_candidates(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut fence: Option<char> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let marker = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        match (fence, marker) {
            (None, Some(open)) => {
                fence = Some(open);
                continue;
            }
            (Some(open), Some(close)) if open == close => {
                fence = None;
                continue;
            }
            (Some(_), _) => continue,
            (None, None) => {}
        }
        scan_line(line, &mut found);
    }
    found
}

fn scan_line(line: &str, found: &mut Vec<String>) {
    let mut rest = line;
    while let Some(at) = rest.find(['`', ']']) {
        let tail = &rest[at..];
        if tail.starts_with('`') {
            let run = tail
                .chars()
                .take_while(|character: &char| *character == '`')
                .count();
            let fence = "`".repeat(run);
            let body = &tail[run..];
            match closing_run(body, run) {
                Some(end) => {
                    push(found, &body[..end], false);
                    rest = &body[end + fence.len()..];
                }
                // Kein Ende auf der Zeile: die Zeichen sind Text.
                None => rest = body,
            }
        } else if let Some(target) = tail.strip_prefix("](") {
            let (raw, after) = link_target(target);
            push(found, raw, true);
            rest = after;
        } else {
            rest = &tail[1..];
        }
    }
}

/// Der Anfang des ersten Laufs aus genau `run` Backticks.
fn closing_run(body: &str, run: usize) -> Option<usize> {
    let mut offset = 0;
    while let Some(at) = body[offset..].find('`') {
        let start = offset + at;
        let length = body[start..]
            .chars()
            .take_while(|character: &char| *character == '`')
            .count();
        if length == run {
            return Some(start);
        }
        offset = start + length;
    }
    None
}

/// Das Ziel eines Markdown-Links hinter `](` und der Rest dahinter: `<…>` mit Leerzeichen, sonst bis
/// zum ersten Leerzeichen (danach käme ein Titel) oder zur schließenden Klammer.
fn link_target(after: &str) -> (&str, &str) {
    if let Some(inner) = after.strip_prefix('<') {
        return match inner.find('>') {
            Some(end) => (&inner[..end], &inner[end + 1..]),
            None => ("", inner),
        };
    }
    let mut depth = 0usize;
    for (index, character) in after.char_indices() {
        match character {
            '(' => depth += 1,
            ')' if depth == 0 => return (&after[..index], &after[index..]),
            ')' => depth -= 1,
            character if character.is_whitespace() => {
                return (&after[..index], &after[index..]);
            }
            _ => {}
        }
    }
    (after, "")
}

fn push(found: &mut Vec<String>, raw: &str, is_link: bool) {
    let decoded = if is_link {
        percent_decode(raw)
    } else {
        raw.to_owned()
    };
    if let Some(path) = accept(&decoded)
        && !found.contains(&path)
    {
        found.push(path);
    }
}

/// Der bereinigte Pfad, wenn `raw` als Ganzes ein absoluter Pfad mit bekannter Endung ist.
fn accept(raw: &str) -> Option<String> {
    let cleaned = file_links::clean(raw);
    if cleaned.is_empty()
        || cleaned.len() > MAX_PATH_LENGTH
        || cleaned.contains(['\n', '\r', '\0'])
        || is_network(&cleaned)
    {
        return None;
    }
    let path = Path::new(&cleaned);
    if !path.is_absolute() {
        return None;
    }
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let known = [OPENABLE_EXTENSIONS, VIEWABLE_EXTENSIONS, MEDIA_EXTENSIONS]
        .iter()
        .any(|list: &&[&str]| list.contains(&extension.as_str()));
    known.then_some(cleaned)
}

/// `\\server\share` und `//server/share` (nach `clean` beide mit dem Trenner der Plattform).
fn is_network(cleaned: &str) -> bool {
    cleaned.starts_with("\\\\") || cleaned.starts_with("//")
}

/// `%20` und andere Prozent-Kodierungen; eine ungültige Folge bleibt stehen.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |offset: usize| -> Option<u8> {
            let digit = bytes.get(index + offset).copied()?;
            char::from(digit)
                .to_digit(16)
                .and_then(|value| u8::try_from(value).ok())
        };
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (hex(1), hex(2))
        {
            decoded.push(high * 16 + low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn absolute(name: &str) -> PathBuf {
        std::env::temp_dir().join("verwalter-links").join(name)
    }

    fn text_of(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn an_absolute_path_in_inline_code_is_found() {
        let path = absolute("bild.png");
        let found = link_candidates(&format!("Siehe `{}` dort.", text_of(&path)));
        assert_eq!(found, vec![text_of(&path)]);
    }

    #[test]
    fn a_markdown_link_target_is_found_with_brackets_title_and_percent_encoding() {
        let plain = absolute("a.png");
        let spaced = absolute("mit leerzeichen.png");
        let encoded = text_of(&absolute("kodiert x.png")).replace(' ', "%20");
        let text = format!(
            "[a]({}) [b](<{}> \"Titel\") [c]({} 'Titel')",
            text_of(&plain),
            text_of(&spaced),
            encoded
        );
        assert_eq!(
            link_candidates(&text),
            vec![
                text_of(&plain),
                text_of(&spaced),
                text_of(&absolute("kodiert x.png"))
            ]
        );
    }

    #[test]
    fn a_relative_path_is_not_found() {
        assert!(link_candidates("`src/bild.png` und [x](ordner/bild.png)").is_empty());
    }

    #[test]
    fn a_network_path_is_not_found() {
        assert!(link_candidates("`\\\\server\\share\\a.png` [x](//server/share/a.png)").is_empty());
    }

    #[test]
    fn a_path_in_a_code_block_is_not_found() {
        let path = text_of(&absolute("bild.png"));
        let text = format!("```\n`{path}`\n[x]({path})\n```\nund\n~~~\n`{path}`\n~~~");
        assert!(link_candidates(&text).is_empty());
    }

    #[test]
    fn text_after_a_code_block_is_read_again() {
        let path = text_of(&absolute("bild.png"));
        let text = format!("```\nx\n```\n`{path}`");
        assert_eq!(link_candidates(&text), vec![path]);
    }

    #[test]
    fn a_foreign_extension_is_not_found() {
        let path = text_of(&absolute("programm.exe"));
        assert!(link_candidates(&format!("`{path}` [x]({path})")).is_empty());
    }

    #[test]
    fn a_trailing_line_number_is_cut_off() {
        let path = absolute("lib.rs");
        let found = link_candidates(&format!("`{}:12` `{}:7:3`", text_of(&path), text_of(&path)));
        assert_eq!(found, vec![text_of(&path)]);
    }

    #[test]
    fn a_media_extension_is_found() {
        let video = absolute("film.MP4");
        let sound = absolute("ton.m4a");
        let found = link_candidates(&format!("`{}` `{}`", text_of(&video), text_of(&sound)));
        assert_eq!(found, vec![text_of(&video), text_of(&sound)]);
    }

    #[test]
    fn a_viewable_source_extension_is_found() {
        let path = absolute("quelle.rs");
        assert_eq!(
            link_candidates(&format!("`{}`", text_of(&path))),
            vec![text_of(&path)]
        );
    }

    #[test]
    fn text_that_is_more_than_a_path_in_inline_code_is_not_found() {
        let path = text_of(&absolute("bild.png"));
        assert!(link_candidates(&format!("`cat {path}`")).is_empty());
    }
}
