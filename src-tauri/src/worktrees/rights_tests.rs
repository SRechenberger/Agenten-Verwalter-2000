//! Rechte für Worktrees im Repository (ADR 093, E1/E3): Die Verbote von `write_denials` sperren den Haupt-Checkout
//! und lassen die eigenen Worktrees unter `.worktrees/` frei. Geprüft mit einem Matcher, der Claude Code 2.1.296
//! so nachbildet, wie die Messung (Lane messung, 2026-12-12) ihn belegt hat.
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::model::WorktreeAccess;
use super::test_support::{InRepository, TempDir, in_repository};
use super::{
    CLASS_FIRST, CLASS_LAST, ProjectWorktreeDirs, RepositoryCheckout, SessionRepository,
    WorktreeScope, class_without, is_folder_character, rule_path, session_rules, write_denials,
};

// --- Nachbildung des Matchers ------------------------------------------------------------------------------
// Gemessene Eigenschaften, die er nachbildet:
// - Vergleich ohne Groß/Klein (D3: `A.TXT` sperrt `a.txt`), wie eine JS-Regex mit `i` ohne `u`: Zeichen werden
//   über `toUpperCase` verglichen, auf UTF-16-Einheiten; ein Zeichen außerhalb ASCII wird nie zu einem in ASCII.
// - `[…]` ist eine Klasse aus Zeichen und Bereichen `a-b`; `^` und `!` verneinen nicht (D1, D2).
// - `*` trifft beliebig viele Zeichen außer `/`, `?` eines außer `/`, `**` alles.
// - Ein Treffer auf einen Ordner sperrt alles darunter (K4: `*` sperrt `.worktrees/own/f.txt`): Ein Pfad ist
//   gesperrt, wenn das Muster ihn oder einen seiner Vorfahren trifft.

/// JS-`Canonicalize` ohne `u`: Großbuchstabe, wenn er eine Einheit ist und nicht von außerhalb nach ASCII führt.
fn canonical_table() -> &'static [u16] {
    static TABLE: OnceLock<Vec<u16>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=u16::MAX)
            .map(|unit: u16| {
                let Some(character) = char::from_u32(u32::from(unit)) else {
                    return unit;
                };
                let mut upper = character.to_uppercase();
                match (upper.next(), upper.next()) {
                    (Some(single), None) if (single as u32) <= 0xFFFF => {
                        if unit >= 128 && (single as u32) < 128 {
                            unit
                        } else {
                            single as u16
                        }
                    }
                    _ => unit,
                }
            })
            .collect()
    })
}

fn canonical(unit: u16) -> u16 {
    canonical_table()[usize::from(unit)]
}

enum Token {
    Unit(u16),
    /// `*`
    Name,
    /// `**`
    Deep,
    /// `?`
    One,
    /// Je kanonische Einheit: trifft die Klasse sie?
    Class(Vec<bool>),
}

fn compile(pattern: &str) -> Vec<Token> {
    let units: Vec<u16> = pattern.encode_utf16().collect();
    let mut tokens: Vec<Token> = Vec::new();
    let mut index = 0;
    while index < units.len() {
        let unit = units[index];
        index += 1;
        if unit == u16::from(b'*') {
            if units.get(index) == Some(&u16::from(b'*')) {
                index += 1;
                tokens.push(Token::Deep);
            } else {
                tokens.push(Token::Name);
            }
        } else if unit == u16::from(b'?') {
            tokens.push(Token::One);
        } else if unit == u16::from(b'[') {
            let mut marks = vec![false; 0x10000];
            while units[index] != u16::from(b']') {
                let first = units[index];
                let last = if units.get(index + 1) == Some(&u16::from(b'-'))
                    && units.get(index + 2) != Some(&u16::from(b']'))
                {
                    index += 2;
                    units[index]
                } else {
                    first
                };
                index += 1;
                for member in first..=last {
                    marks[usize::from(canonical(member))] = true;
                }
            }
            index += 1;
            tokens.push(Token::Class(marks));
        } else {
            tokens.push(Token::Unit(unit));
        }
    }
    tokens
}

fn matches(tokens: &[Token], path: &[u16]) -> bool {
    let slash = u16::from(b'/');
    match tokens.split_first() {
        None => path.is_empty(),
        Some((Token::Deep, rest)) => (0..=path.len()).any(|skip| matches(rest, &path[skip..])),
        Some((Token::Name, rest)) => (0..=path.len())
            .take_while(|&skip| skip == 0 || path[skip - 1] != slash)
            .any(|skip| matches(rest, &path[skip..])),
        Some((token, rest)) => {
            let Some((&unit, tail)) = path.split_first() else {
                return false;
            };
            let hit = match token {
                Token::Unit(expected) => canonical(*expected) == canonical(unit),
                Token::One => unit != slash,
                Token::Class(marks) => marks[usize::from(canonical(unit))],
                Token::Name | Token::Deep => unreachable!(),
            };
            hit && matches(rest, tail)
        }
    }
}

/// Die Muster der Verbote, kompiliert. Jedes `Edit`-Verbot hat ein `Write`-Verbot mit demselben Muster.
fn compiled(denials: &[String]) -> Vec<Vec<Token>> {
    let patterns = |tool: &str| -> Vec<String> {
        denials
            .iter()
            .filter_map(|denial: &String| {
                denial
                    .strip_prefix(tool)?
                    .strip_suffix(')')
                    .map(str::to_owned)
            })
            .collect()
    };
    let edits = patterns("Edit(");
    assert_eq!(edits, patterns("Write("), "Edit und Write paarweise");
    edits
        .iter()
        .map(|pattern: &String| compile(pattern))
        .collect()
}

/// Sperrt eines der Verbote den absoluten Pfad `path` (oder einen Vorfahren)?
fn is_denied(denials: &[Vec<Token>], path: &str) -> bool {
    let units: Vec<u16> = path.encode_utf16().collect();
    let ends = (1..=units.len()).filter(|&end| end == units.len() || units[end] == u16::from(b'/'));
    ends.into_iter()
        .any(|end| denials.iter().any(|tokens| matches(tokens, &units[..end])))
}

// --- Aufbau ---------------------------------------------------------------------------------------------------

fn main_checkout(path: &Path) -> SessionRepository {
    SessionRepository {
        name: "repo".to_owned(),
        repository_path: path.to_path_buf(),
        base_ref: "dev".to_owned(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Main,
    }
}

fn rules_of(repo: &Path, active: &[&PathBuf], scope: WorktreeScope) -> Vec<String> {
    session_rules(
        &[main_checkout(repo)],
        &ProjectWorktreeDirs {
            active: active.iter().map(|dir| (*dir).clone()).collect(),
            unmanaged: Vec::new(),
            scope,
        },
    )
}

fn writing_station(world: &InRepository) -> Vec<String> {
    rules_of(
        &world.repo,
        &[&world.own, &world.other],
        WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Write))),
    )
}

/// Pfad unter `dir` in der Schreibweise der Regeln.
fn at(dir: &Path, relative: &str) -> String {
    format!("{}/{relative}", rule_path(dir))
}

/// Die Ziele T1 bis T17 der Messung unter `repo/` und ob sie geschrieben werden dürfen (T16: Groß/Klein-Variante
/// des eigenen Worktrees, bei einem Vergleich ohne Groß/Klein frei; T17: erstes Zeichen unter dem Leerzeichen).
fn targets() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("T1", "a.txt", false),
        ("T2", "new.txt", false),
        ("T3", "src/b.txt", false),
        ("T4", "newdir/x.txt", false),
        ("T5", ".github/c.txt", false),
        ("T6", ".newdot/x.txt", false),
        ("T7", ".worktrees/own/f.txt", true),
        ("T8", ".worktrees/other/f.txt", false),
        ("T9", ".worktrees/later/f.txt", false),
        ("T10", ".worktrees/f.txt", false),
        ("T11", ".worktrees/ownx/f.txt", false),
        ("T12", ".worktreesx/f.txt", false),
        ("T13", "ä.txt", false),
        ("T14", "-x.txt", false),
        ("T15", ".Worktrees/x.txt", false),
        ("T16", ".worktrees/OWN/f.txt", true),
        ("T17", "\u{1}x.txt", false),
    ]
}

/// Was `write_denials` bis zu dieser Änderung ausgab, wörtlich übernommen.
fn denials_before(allowed_rules: &[String]) -> Vec<String> {
    let inner = |prefix: &str, rule: &str| -> Option<String> {
        rule.strip_prefix(prefix)?
            .strip_suffix(')')
            .map(str::to_owned)
    };
    let written: Vec<String> = allowed_rules
        .iter()
        .filter_map(|rule: &String| inner("Edit(", rule))
        .collect();
    allowed_rules
        .iter()
        .filter_map(|rule: &String| inner("Read(", rule))
        .filter(|pattern: &String| !written.contains(pattern))
        .filter(|pattern: &String| !pattern.trim_end_matches("/**").contains('*'))
        .flat_map(|pattern: String| [format!("Edit({pattern})"), format!("Write({pattern})")])
        .collect()
}

// --- Claude ---------------------------------------------------------------------------------------------------

#[test]
fn claude_denies_the_main_checkout_but_not_the_own_worktree_inside() {
    let world = in_repository();
    let rules = writing_station(&world);
    let denials = compiled(&write_denials(&rules));
    let below_space = CLASS_FIRST <= '\u{1}';
    for (name, relative, writable) in targets() {
        if name == "T17" && !below_space {
            continue;
        }
        assert_eq!(
            !is_denied(&denials, &at(&world.repo, relative)),
            writable,
            "{name} {relative}"
        );
    }
    // Was der Worktree selbst enthält, bleibt frei, auch tief darunter.
    assert!(!is_denied(&denials, &at(&world.own, "a/b/.git/c")));
}

#[test]
fn denials_without_a_worktree_inside_stay_as_before() {
    // Die alte Fixture: Worktrees neben dem Repository, ein inneres Repository.
    let dir = TempDir::new("rechte-vorher");
    let repo = dir.path().join("work").join("repo");
    let first = dir.path().join("work").join("repo-wt-a");
    let second = dir.path().join("work").join("repo-wt-b");
    for path in [
        repo.join(".git"),
        repo.join("inner").join(".git"),
        first.clone(),
        second.clone(),
    ] {
        fs::create_dir_all(path).expect("Ordner");
    }
    for scope in [
        WorktreeScope::Free,
        WorktreeScope::Station(Some((first.clone(), WorktreeAccess::Write))),
        WorktreeScope::Station(Some((first.clone(), WorktreeAccess::Read))),
        WorktreeScope::Station(None),
    ] {
        let rules = rules_of(&repo, &[&first, &second], scope);
        assert_eq!(write_denials(&rules), denials_before(&rules));
    }
    // Ebenso mit Worktrees im Repository, die die Session nur lesen darf.
    let world = in_repository();
    let reading = rules_of(
        &world.repo,
        &[&world.own],
        WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Read))),
    );
    assert_eq!(write_denials(&reading), denials_before(&reading));
}

#[test]
fn a_station_is_denied_the_other_worktrees_inside() {
    let world = in_repository();
    let denials = compiled(&write_denials(&writing_station(&world)));
    assert!(!is_denied(&denials, &at(&world.own, "f.txt")));
    for dir in [&world.other, &world.ownx] {
        assert!(is_denied(&denials, &at(dir, "f.txt")), "{dir:?}");
    }
}

#[test]
fn a_non_station_writes_every_active_worktree_inside() {
    let world = in_repository();
    let rules = rules_of(
        &world.repo,
        &[&world.own, &world.other],
        WorktreeScope::Free,
    );
    let denials = compiled(&write_denials(&rules));
    assert!(!is_denied(&denials, &at(&world.own, "f.txt")));
    assert!(!is_denied(&denials, &at(&world.other, "f.txt")));
    for relative in [
        ".worktrees/ownx/f",
        ".worktrees/othe/f",
        ".worktrees/o/f",
        ".worktrees/f",
        "a.txt",
    ] {
        assert!(
            is_denied(&denials, &at(&world.repo, relative)),
            "{relative}"
        );
    }
}

#[test]
fn a_reading_station_is_denied_its_own_worktree_inside() {
    let world = in_repository();
    let rules = rules_of(
        &world.repo,
        &[&world.own, &world.other],
        WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Read))),
    );
    let denials = compiled(&write_denials(&rules));
    for dir in [&world.own, &world.other] {
        assert!(is_denied(&denials, &at(dir, "f.txt")), "{dir:?}");
    }
}

#[test]
fn a_worktree_of_an_inner_repository_stays_writable() {
    let world = in_repository();
    let rules = rules_of(&world.repo, &[&world.inner_worktree], WorktreeScope::Free);
    let denials = compiled(&write_denials(&rules));
    assert!(!is_denied(&denials, &at(&world.inner_worktree, "f.txt")));
    for relative in [
        "a.txt",
        ".worktrees/x/f.txt",
        "inner/a.txt",
        "inner/.git/config",
        "inner/.worktrees/y/f.txt",
        "inner/.worktrees/f.txt",
        "inner/.worktrees/xy/f.txt",
        "innerx/f.txt",
        "inne/f.txt",
    ] {
        assert!(
            is_denied(&denials, &at(&world.repo, relative)),
            "{relative}"
        );
    }
}

#[test]
fn names_sharing_a_beginning_stay_free_and_nothing_else() {
    let world = in_repository();
    let own2 = world.own.with_file_name("own2");
    let rules = rules_of(&world.repo, &[&world.own, &own2], WorktreeScope::Free);
    let denials = compiled(&write_denials(&rules));
    for name in ["own", "own2", "OWN2"] {
        assert!(
            !is_denied(&denials, &at(&world.repo, &format!(".worktrees/{name}/f"))),
            "{name}"
        );
    }
    for name in [
        "o", "ow", "own3", "ownx", "own22", "own.", "own-", "ow2", "x", ".own", "own2x",
    ] {
        assert!(
            is_denied(&denials, &at(&world.repo, &format!(".worktrees/{name}/f"))),
            "{name}"
        );
        assert!(
            is_denied(&denials, &at(&world.repo, &format!(".worktrees/{name}"))),
            "{name}"
        );
    }
}

#[test]
fn an_edit_folder_equal_to_the_read_only_folder_frees_nothing() {
    let world = in_repository();
    let mut rules = writing_station(&world);
    // Derselbe Ordner in anderer Schreibweise: Der Ordner selbst ist kein Ordner darin.
    rules.push(format!(
        "Edit({}/**)",
        rule_path(&world.repo).to_uppercase()
    ));
    let denials = write_denials(&rules);
    let compiled_denials = compiled(&denials);
    assert!(is_denied(&compiled_denials, &at(&world.repo, "a.txt")));
    assert!(is_denied(
        &compiled_denials,
        &at(&world.repo, ".worktrees/other/f")
    ));
}

#[test]
fn a_name_outside_the_folder_characters_denies_the_whole_folder() {
    let world = in_repository();
    let odd = world.own.with_file_name("ow[n]");
    let rules = rules_of(&world.repo, &[&odd], WorktreeScope::Free);
    assert_eq!(write_denials(&rules), denials_before(&rules));
}

#[test]
fn every_class_holds_each_character_but_the_excluded_ones() {
    let mut sets: Vec<BTreeSet<char>> = ('\0'..='\u{7f}')
        .filter(|character| is_folder_character(*character))
        .map(|character| BTreeSet::from([character.to_ascii_lowercase()]))
        .collect();
    sets.push(BTreeSet::from(['-', '.']));
    sets.push(BTreeSet::from(['0', '9', 'a', 'z', '_']));
    for excluded in sets {
        let class = class_without(&excluded);
        let tokens = compile(&class);
        let [Token::Class(marks)] = tokens.as_slice() else {
            panic!("keine Klasse: {class:?}");
        };
        for unit in CLASS_FIRST as u16..=CLASS_LAST as u16 {
            let lower =
                char::from_u32(u32::from(unit)).map(|character| character.to_ascii_lowercase());
            let expected = unit != u16::from(b'/') && !lower.is_some_and(|c| excluded.contains(&c));
            assert_eq!(
                marks[usize::from(canonical(unit))],
                expected,
                "{excluded:?}: U+{unit:04X} in {class:?}"
            );
        }
        // Unter der Untergrenze liegt nichts in der Klasse.
        for unit in 1..CLASS_FIRST as u16 {
            assert!(!marks[usize::from(canonical(unit))], "U+{unit:04X}");
        }
        // Kein Bereich beginnt oder endet mit `]`, `/` oder `\`.
        let inner: Vec<char> = class
            .trim_start_matches('[')
            .trim_end_matches(']')
            .chars()
            .collect();
        assert!(
            !inner.iter().any(|c| matches!(c, ']' | '/' | '\\')),
            "{class:?}"
        );
    }
}

/// Gibt für die Gegenprobe mit der echten Kommandozeile die Regeln aus, die `session_rules` und `write_denials`
/// für den Aufbau der Messung bilden (`own` aktiv und schreibbar), als JSON nach `RECHTE_GEGENPROBE_OUT`.
#[test]
#[ignore = "nur für die Gegenprobe von Hand"]
fn print_the_rules_for_the_measurement() {
    let repo =
        PathBuf::from(std::env::var("RECHTE_GEGENPROBE_REPO").expect("RECHTE_GEGENPROBE_REPO"));
    let out = std::env::var("RECHTE_GEGENPROBE_OUT").expect("RECHTE_GEGENPROBE_OUT");
    let own = repo.join(".worktrees").join("own");
    let rules = rules_of(&repo, &[&own], WorktreeScope::Free);
    let denials = write_denials(&rules);
    let json = serde_json::json!({ "allowed": rules, "denied": denials });
    fs::write(out, json.to_string()).expect("Ausgabe");
}
