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
    ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WINDOWS_DENIAL_BUDGET,
    WorktreeScope, class_without, is_folder_character, may_write_now, rule_path, session_rules,
    write_denials, write_denials_within,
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

pub(super) enum Token {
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

/// Die Muster der `Edit`-Verbote, kompiliert: Claude Code prüft auch Write nur gegen sie (Gegenprobe der Lane
/// rechte, Fix-Runde 1). Ein `Write`-Verbot gibt es nur zu `<Ordner>/**`, mit `Edit`-Verbot daneben.
pub(super) fn compiled(denials: &[String]) -> Vec<Vec<Token>> {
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
    for write in patterns("Write(") {
        assert!(
            write.ends_with("/**") && edits.contains(&write),
            "Write ohne Edit: {write}"
        );
    }
    edits
        .iter()
        .map(|pattern: &String| compile(pattern))
        .collect()
}

/// Sperrt eines der Verbote den absoluten Pfad `path` (oder einen Vorfahren)?
pub(super) fn is_denied(denials: &[Vec<Token>], path: &str) -> bool {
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

/// `denials` ohne die Muster der fremden `-wt-` (`wt_complement`), die erst mit AK9 dazukamen: genau die, die mit
/// `Edit(<Eltern>/<Name>-wt-` beginnen, den Anfang aus dem Lese-Glob `Read(<Eltern>/<Name>-wt-*/**)` in `rules`.
/// Die Verbote ganzer Ordner `…/<Name>-wt-<x>/**)` (der andere Worktree einer Station) bleiben stehen, denn die
/// Muster von `wt_complement` enden nie auf `/**)`. Jedes andere zusätzliche Verbot macht den Vergleich rot.
fn without_wt(rules: &[String], denials: Vec<String>) -> Vec<String> {
    let starts: Vec<String> = rules
        .iter()
        .filter_map(|rule: &String| {
            let glob = rule.strip_prefix("Read(")?.strip_suffix("*/**)")?;
            glob.ends_with("-wt-").then(|| format!("Edit({glob}"))
        })
        .collect();
    assert!(!starts.is_empty(), "kein Lese-Glob in {rules:?}");
    denials
        .into_iter()
        .filter(|denial: &String| {
            denial.ends_with("/**)") || !starts.iter().any(|start| denial.starts_with(start))
        })
        .collect()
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
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    for (name, relative, writable) in targets() {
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
fn no_denial_of_the_main_checkout_is_the_bare_folder() {
    let world = in_repository();
    let denials = write_denials(&writing_station(&world)).expect("passt ins Budget");
    // `Edit(<Ordner>/)` sperrte im Claude-Code-Matcher jeden eigenen Worktree darunter.
    let bare: Vec<&String> = denials
        .iter()
        .filter(|denial: &&String| denial.ends_with("/)"))
        .collect();
    assert!(bare.is_empty(), "{bare:?}");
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
        assert_eq!(
            without_wt(&rules, write_denials(&rules).expect("passt ins Budget")),
            denials_before(&rules)
        );
    }
    // Ebenso mit Worktrees im Repository, die die Session nur lesen darf.
    let world = in_repository();
    let reading = rules_of(
        &world.repo,
        &[&world.own],
        WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Read))),
    );
    assert_eq!(
        without_wt(&reading, write_denials(&reading).expect("passt ins Budget")),
        denials_before(&reading)
    );
}

#[test]
fn a_station_is_denied_the_other_worktrees_inside() {
    let world = in_repository();
    let denials = compiled(&write_denials(&writing_station(&world)).expect("passt ins Budget"));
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
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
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
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    for dir in [&world.own, &world.other] {
        assert!(is_denied(&denials, &at(dir, "f.txt")), "{dir:?}");
    }
}

#[test]
fn a_worktree_of_an_inner_repository_stays_writable() {
    let world = in_repository();
    let rules = rules_of(&world.repo, &[&world.inner_worktree], WorktreeScope::Free);
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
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
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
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
    let denials = write_denials(&rules).expect("passt ins Budget");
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
    // `ow[n]` fällt schon als Platzhalter heraus, `ä` und `a b` erst an `is_plain`.
    for name in ["ow[n]", "ä", "a b", "xä"] {
        let odd = world.own.with_file_name(name);
        let rules = rules_of(&world.repo, &[&odd], WorktreeScope::Free);
        assert!(
            rules.contains(&format!("Edit({}/**)", rule_path(&odd))),
            "{name}: {rules:?}"
        );
        assert_eq!(
            without_wt(&rules, write_denials(&rules).expect("passt ins Budget")),
            denials_before(&rules),
            "{name}"
        );
    }
}

#[test]
fn the_main_checkout_matches_its_edit_folders_without_ascii_case() {
    let world = in_repository();
    let repo = rule_path(&world.repo);
    let swapped: String = repo
        .chars()
        .map(|character: char| {
            if character.is_ascii_lowercase() {
                character.to_ascii_uppercase()
            } else {
                character.to_ascii_lowercase()
            }
        })
        .collect();
    assert_ne!(repo, swapped);
    // Der nur lesbare Ordner in anderer ASCII-Schreibweise als die `Edit`-Ordner, wie unter Windows möglich.
    let whole = format!("Read({repo}/**)");
    let rules: Vec<String> = writing_station(&world)
        .into_iter()
        .map(|rule: String| {
            if rule == whole {
                format!("Read({swapped}/**)")
            } else {
                rule
            }
        })
        .collect();
    assert!(rules.contains(&format!("Read({swapped}/**)")));
    let denials = write_denials(&rules).expect("passt ins Budget");
    assert!(!denials.contains(&format!("Edit({swapped}/**)")));
    let denials = compiled(&denials);
    assert!(!is_denied(&denials, &at(&world.own, "f.txt")));
    assert!(is_denied(&denials, &at(&world.repo, "a.txt")));
    assert!(is_denied(&denials, &at(&world.other, "f.txt")));
}

// --- Fremde `-wt-`-Worktrees neben dem Repository (AK9) --------------------------------------------------------

/// Der Ordner `name` neben dem Repository der Welt.
fn beside(world: &InRepository, name: &str) -> PathBuf {
    world.repo.with_file_name(name)
}

/// Eine Datei in dem Ordner `name` neben dem Repository, in der Schreibweise der Regeln.
fn file_beside(world: &InRepository, name: &str) -> String {
    at(&beside(world, name), "f.txt")
}

/// Welche Namen neben `repo` gesperrt sind, wenn nur `repo-wt-a` eigen ist: jeder fremde `repo-wt-…`, auch mit
/// leerem Rest und als Fortsetzung des eigenen Namens; nicht `repo-wt-a` selbst, nicht `repo-wt`, `repo-wtx` und
/// `repo-x`. `repo-wt-A` ist die Groß/Klein-Variante des eigenen (wie T16: bei einem Vergleich ohne Groß/Klein
/// frei, eine Grenze).
const WT_NAMES: [(&str, bool); 12] = [
    ("repo-wt-a", false),
    ("repo-wt-b", true),
    ("repo-wt-", true),
    ("repo-wt-a2", true),
    ("repo-wt-ab", true),
    ("repo-wt-A", false),
    ("repo-wt-ä", true),
    ("repo-wt-\u{1}", true),
    ("repo-wt", false),
    ("repo-wtx", false),
    ("repo-x", false),
    ("repo-wt-.hidden", true),
];

#[test]
fn a_foreign_wt_worktree_is_denied_and_the_own_one_is_free() {
    let world = in_repository();
    let own = beside(&world, "repo-wt-a");
    let other = beside(&world, "repo-wt-b");
    // Eine Nicht-Station schreibt jeden aktiven Worktree des Vorhabens; `repo-wt-b` gehört einem anderen Vorhaben.
    // Eine Station schreibt nur den eigenen; `repo-wt-b` ist dort der andere aktive Worktree des Vorhabens.
    let cases = [
        (
            rules_of(&world.repo, &[&own], WorktreeScope::Free),
            "Nicht-Station",
        ),
        (
            rules_of(
                &world.repo,
                &[&own],
                WorktreeScope::Station(Some((own.clone(), WorktreeAccess::Write))),
            ),
            "Station",
        ),
        (
            rules_of(
                &world.repo,
                &[&own, &other],
                WorktreeScope::Station(Some((own.clone(), WorktreeAccess::Write))),
            ),
            "Station mit zweitem Worktree",
        ),
    ];
    for (rules, who) in cases {
        let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
        for (name, denied) in WT_NAMES {
            assert_eq!(
                is_denied(&denials, &file_beside(&world, name)),
                denied,
                "{who}: {name}"
            );
        }
        // Der Haupt-Checkout bleibt gesperrt, die Worktrees unter `.worktrees/` gehören nicht dazu.
        assert!(is_denied(&denials, &at(&world.repo, "a.txt")), "{who}");
    }
}

#[test]
fn without_an_own_wt_worktree_every_wt_name_is_denied() {
    let world = in_repository();
    let rules = rules_of(&world.repo, &[], WorktreeScope::Free);
    let denials = write_denials(&rules).expect("passt ins Budget");
    // Das Muster, das jeden solchen Namen trifft: nackt für den Namen mit leerem Rest, `?*` für alle anderen.
    let parent = rule_path(world.repo.parent().expect("Elternordner"));
    assert!(
        denials.contains(&format!("Edit({parent}/repo-wt-)")),
        "{denials:?}"
    );
    assert!(
        denials.contains(&format!("Edit({parent}/repo-wt-?*)")),
        "{denials:?}"
    );
    let denials = compiled(&denials);
    for (name, _) in WT_NAMES {
        let denied = name.starts_with("repo-wt-");
        assert_eq!(
            is_denied(&denials, &file_beside(&world, name)),
            denied,
            "{name}"
        );
    }
}

#[test]
fn an_own_wt_name_outside_the_folder_characters_fails_the_start_with_the_reason() {
    let world = in_repository();
    for name in ["repo-wt-ä", "repo-wt-a b"] {
        let odd = beside(&world, name);
        let rules = rules_of(&world.repo, &[&odd], WorktreeScope::Free);
        assert!(
            rules.contains(&format!("Edit({}/**)", rule_path(&odd))),
            "{name}: {rules:?}"
        );
        let error = write_denials(&rules).expect_err(name);
        for part in [
            "Claude-Start abgebrochen:",
            name,
            "Buchstaben und Ziffern in ASCII",
            "frei",
        ] {
            assert!(error.contains(part), "{part:?} fehlt in {error:?}");
        }
    }
}

#[test]
fn own_wt_names_with_a_common_start_stay_free() {
    let world = in_repository();
    let a = beside(&world, "repo-wt-a");
    let ab = beside(&world, "repo-wt-ab");
    let rules = rules_of(&world.repo, &[&a, &ab], WorktreeScope::Free);
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    for (name, denied) in [
        ("repo-wt-a", false),
        ("repo-wt-ab", false),
        ("repo-wt-a2", true),
        ("repo-wt-abc", true),
        ("repo-wt-aa", true),
        ("repo-wt-b", true),
        ("repo-wt-", true),
        ("repo-wtx", false),
        ("repo-wt", false),
        ("repo-x", false),
    ] {
        assert_eq!(
            is_denied(&denials, &file_beside(&world, name)),
            denied,
            "{name}"
        );
    }
}

#[test]
fn an_adopted_wt_worktree_in_other_case_stays_free() {
    let world = in_repository();
    // Claude vergleicht ohne Groß/Klein: Der übernommene `Repo-wt-a` ist der Ausnahme-Name des Komplements.
    let own = beside(&world, "Repo-wt-a");
    let rules = rules_of(&world.repo, &[&own], WorktreeScope::Free);
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    assert!(!is_denied(&denials, &file_beside(&world, "Repo-wt-a")));
    assert!(is_denied(&denials, &file_beside(&world, "repo-wt-b")));
}

#[test]
fn a_wt_folder_with_its_own_edit_folders_inside_frees_only_those() {
    let world = in_repository();
    // `repo-wt-tools` ist ein zweites Repository der Session, sein Worktree liegt unter `.worktrees/`.
    let tools = beside(&world, "repo-wt-tools");
    let own = tools.join(".worktrees").join("x");
    let rules = session_rules(
        &[
            main_checkout(&world.repo),
            SessionRepository {
                name: "repo-wt-tools".to_owned(),
                repository_path: tools.clone(),
                ..main_checkout(&tools)
            },
        ],
        &ProjectWorktreeDirs {
            active: vec![own.clone()],
            unmanaged: Vec::new(),
            scope: WorktreeScope::Free,
        },
    );
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    assert!(!is_denied(&denials, &at(&own, "f.txt")));
    assert!(is_denied(&denials, &at(&tools, "f.txt")));
    assert!(is_denied(&denials, &file_beside(&world, "repo-wt-other")));
    assert!(is_denied(&denials, &file_beside(&world, "repo-wt-")));
    assert!(is_denied(&denials, &at(&world.repo, "a.txt")));
}

/// `repo-wt-feat/sub` als zweites Repository (oder nur als Pfad im Vorhaben) mit aktivem Worktree `.worktrees/y`;
/// `repo-wt-feat` ist kein Repository der Session. Liefert die Regeln über `session_rules`.
fn deep_wt_rules(world: &InRepository, sub_is_repository: bool) -> (Vec<String>, PathBuf) {
    let sub = beside(world, "repo-wt-feat").join("sub");
    let own = sub.join(".worktrees").join("y");
    let mut repositories = vec![main_checkout(&world.repo)];
    if sub_is_repository {
        repositories.push(SessionRepository {
            name: "repo-wt-feat-sub".to_owned(),
            repository_path: sub.clone(),
            ..main_checkout(&sub)
        });
    }
    let rules = session_rules(
        &repositories,
        &ProjectWorktreeDirs {
            active: vec![own.clone()],
            unmanaged: Vec::new(),
            scope: WorktreeScope::Free,
        },
    );
    (rules, own)
}

#[test]
fn a_deeper_edit_folder_under_a_wt_folder_blocks_all_beside_its_way_with_a_repository() {
    let world = in_repository();
    let (rules, own) = deep_wt_rules(&world, true);
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    let feat = beside(&world, "repo-wt-feat");
    assert!(!is_denied(&denials, &at(&own, "f.txt")));
    for path in [
        at(&feat, "f.txt"),
        at(&feat, "src/f.txt"),
        at(&feat.join("sub"), "f.txt"),
        file_beside(&world, "repo-wt-other"),
    ] {
        assert!(is_denied(&denials, &path), "{path}");
    }
}

#[test]
fn a_deeper_edit_folder_under_a_wt_folder_blocks_all_beside_its_way_without_a_repository() {
    let world = in_repository();
    let (rules, own) = deep_wt_rules(&world, false);
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    let feat = beside(&world, "repo-wt-feat");
    for path in [
        at(&feat, "f.txt"),
        at(&feat, "src/f.txt"),
        at(&feat.join("sub"), "f.txt"),
        file_beside(&world, "repo-wt-other"),
    ] {
        assert!(is_denied(&denials, &path), "{path}");
    }
    // Der Weg zum Worktree ist auch hier frei: die Regeln lassen `.worktrees/y` aus.
    assert!(!is_denied(&denials, &at(&own, "f.txt")));
}

#[test]
fn the_name_error_checks_every_name_on_the_way_and_names_the_worktree() {
    let world = in_repository();
    let odd = beside(&world, "repo-wt-ü");
    let own = odd.join(".worktrees").join("x");
    let rules = session_rules(
        &[
            main_checkout(&world.repo),
            SessionRepository {
                name: "repo-wt-ü".to_owned(),
                repository_path: odd.clone(),
                ..main_checkout(&odd)
            },
        ],
        &ProjectWorktreeDirs {
            active: vec![own.clone()],
            unmanaged: Vec::new(),
            scope: WorktreeScope::Free,
        },
    );
    let error = write_denials(&rules).expect_err("Name mit Zeichen außerhalb der Liste");
    assert!(error.starts_with("Claude-Start abgebrochen:"), "{error}");
    assert!(error.contains(&rule_path(&own)), "{error}");
}

#[test]
fn the_name_error_reaches_a_deeper_name_on_the_way() {
    let world = in_repository();
    // Der erste Name (`repo-wt-feat`) ist unauffällig, erst der tiefere (`sübdir`) hat ein Zeichen außerhalb der Liste.
    let odd = beside(&world, "repo-wt-feat").join("sübdir");
    let own = odd.join(".worktrees").join("y");
    let rules = session_rules(
        &[
            main_checkout(&world.repo),
            SessionRepository {
                name: "repo-wt-feat-sübdir".to_owned(),
                repository_path: odd.clone(),
                ..main_checkout(&odd)
            },
        ],
        &ProjectWorktreeDirs {
            active: vec![own.clone()],
            unmanaged: Vec::new(),
            scope: WorktreeScope::Free,
        },
    );
    let error = write_denials(&rules).expect_err("tieferer Name mit Zeichen außerhalb der Liste");
    assert!(error.starts_with("Claude-Start abgebrochen:"), "{error}");
    assert!(error.contains(&rule_path(&own)), "{error}");
}

#[test]
fn the_wt_denials_are_bare_edit_patterns_and_never_the_read_glob() {
    let world = in_repository();
    let own = beside(&world, "repo-wt-a");
    let rules = rules_of(&world.repo, &[&own], WorktreeScope::Free);
    let denials = write_denials(&rules).expect("passt ins Budget");
    let parent = rule_path(world.repo.parent().expect("Elternordner"));
    let wt: Vec<&String> = denials
        .iter()
        .filter(|denial: &&String| denial.starts_with(&format!("Edit({parent}/repo-wt-")))
        .collect();
    assert!(!wt.is_empty());
    // Nur `Edit(…)`, nackt (nie `/**`) und nie der Glob `repo-wt-*`, der auch den eigenen Worktree sperrte.
    for denial in &denials {
        if denial.contains("-wt-") {
            assert!(denial.starts_with("Edit("), "{denial}");
            assert!(!denial.ends_with("/**)"), "{denial}");
            assert!(!denial.contains("-wt-*"), "{denial}");
        }
    }
    // Der Lese-Glob bleibt in den Regeln, die `--allowedTools` bekommen.
    assert!(rules.contains(&format!("Read({parent}/repo-wt-*/**)")));
}

#[test]
fn a_planned_worktree_beside_the_repository_is_writable_from_the_start() {
    use super::managed::{CreateSpec, create};
    use super::test_support::{fixture, plenty};
    use crate::agents::event::Mode;
    use crate::settings::model::WorktreeLocation;
    use crate::standalone::paths::{Access, Roots};

    let fixture = fixture();
    let made = create(
        &CreateSpec {
            repository: &fixture.repo,
            branch: "feat/x",
            base: None,
            need_bytes: 0,
            setup: None,
            location: WorktreeLocation::BesideRepository,
        },
        &plenty,
    )
    .expect("angelegt");
    let worktree = fixture.repo.with_file_name("repo-wt-feat-x");
    assert_eq!(made.path, worktree);
    let rules = rules_of(
        &fixture.repo,
        &[&worktree],
        WorktreeScope::Station(Some((worktree.clone(), WorktreeAccess::Write))),
    );
    // Claude: Der Worktree aus dem Plan ist frei, ein fremder daneben und der Haupt-Checkout sind gesperrt.
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    assert!(!is_denied(&denials, &at(&worktree, "f.txt")));
    assert!(!is_denied(&denials, &at(&worktree, "src/f.txt")));
    let foreign = fixture.repo.with_file_name("repo-wt-fremd");
    assert!(is_denied(&denials, &at(&foreign, "f.txt")));
    assert!(is_denied(&denials, &at(&fixture.repo, "start.txt")));
    // Codex und eigener Agent: wie unter `.worktrees/`.
    let workspace = fixture.base.path().join("workspace");
    fs::create_dir_all(&workspace).expect("Workspace");
    let add_dirs = vec![fixture.repo.clone()];
    let policy =
        crate::codex::policy::turn_policy(Mode::Auto, &workspace, &add_dirs, Path::new(""), &rules);
    let writable: Vec<PathBuf> = policy["sandboxPolicy"]["writableRoots"]
        .as_array()
        .expect("Liste")
        .iter()
        .map(|root| PathBuf::from(root.as_str().expect("Text")))
        .collect();
    assert!(writable.contains(&worktree), "{writable:?}");
    assert!(!writable.contains(&foreign), "{writable:?}");
    let roots = Roots::from_args(
        &workspace,
        &add_dirs,
        &rules,
        &workspace.join(".scratchpad"),
    );
    assert_eq!(roots.access(&worktree.join("a.rs")), Access::Write);
    // Ein fremder `-wt-`-Ordner daneben ist nur lesbar: Der Lese-Glob gilt auch für ihn (Story 503).
    assert_eq!(roots.access(&foreign.join("a.rs")), Access::ReadOnly);
    // Außerhalb aller Wurzeln: Der eigene Agent fragt dort in jedem Modus (`standalone::permissions::decide`).
    assert_eq!(
        roots.access(&fixture.repo.with_file_name("anderswo").join("a.rs")),
        Access::Outside
    );
}

// --- Budget ---------------------------------------------------------------------------------------------------

/// Die Regeln einer Nicht-Station mit `names` als aktiven Worktrees unter `<repo>/.worktrees/`, nur als Text.
fn rules_with_worktrees(repo: &str, names: &[&str]) -> Vec<String> {
    let mut rules = vec![format!("Read({repo}/**)")];
    for name in names {
        rules.push(format!("Edit({repo}/.worktrees/{name}/**)"));
        rules.push(format!("Read({repo}/.worktrees/{name}/**)"));
    }
    rules
}

fn cost(denials: &[String]) -> usize {
    denials
        .iter()
        .map(|denial: &String| denial.encode_utf16().count() + 3)
        .sum()
}

const LONG_NAMES: [&str; 3] = [
    "feat-worktrees-im-repo",
    "feat-worktrees-im-repo-rechte",
    "fix-nacharbeiten-434",
];
/// `first_failing_count(&[])`, gemessen am 2026-12-12.
const FAILING_WITHOUT_WORKTREES: usize = 58;
const FIRST_REPO: &str = "//home/srechenberger/Coding/Agenten-Verwalter-2000";
const SECOND_REPO: &str = "//home/srechenberger/Coding/Agenten-Verwalter-2000-zwei";

/// Die Regeln von `count` nur lesbaren Repositorys unter einem Windows-Pfad, je mit dem Lese-Glob der
/// `-wt-`-Ordner und den Worktrees `names` unter `.worktrees/` (eine Nicht-Station).
fn windows_repositories(count: usize, names: &[&str]) -> Vec<String> {
    (0..count)
        .flat_map(|index: usize| {
            let repo = format!("//c/Users/srechenberger/Coding/Agenten-Verwalter-2000-{index:02}");
            let mut rules = rules_with_worktrees(&repo, names);
            rules.push(format!("Read({repo}-wt-*/**)"));
            rules
        })
        .collect()
}

/// Die kleinste Zahl solcher Repositorys, die das Budget von Windows sprengt, bis `limit` (jedes Komplement
/// kostet 65 535 Schritte je Ebene, darum nicht mehr als nötig); ohne Budget geht jede.
fn first_failing_count(names: &[&str], limit: usize) -> usize {
    let fits = |count: usize| -> bool {
        write_denials_within(
            &windows_repositories(count, names),
            Some(WINDOWS_DENIAL_BUDGET),
        )
        .is_ok()
    };
    let first = (1..=limit)
        .find(|count: &usize| !fits(*count))
        .expect("irgendwann zu viele");
    assert!(!fits(limit));
    assert!(write_denials_within(&windows_repositories(limit, names), None).is_ok());
    first
}

#[test]
fn denials_over_the_budget_fail_with_the_reason_instead_of_falling_back() {
    // Der Fall aus dem Review: zwei Repositorys mit je drei langen Worktree-Namen. Ohne Budget kommt alles.
    let mut rules = rules_with_worktrees(FIRST_REPO, &LONG_NAMES);
    rules.extend(rules_with_worktrees(SECOND_REPO, &LONG_NAMES));
    let full = write_denials_within(&rules, None).expect("ohne Budget");
    let error = write_denials_within(&rules, Some(WINDOWS_DENIAL_BUDGET)).expect_err("zu lang");
    // Die Meldung nennt Zahl der Verbote, Einheiten und Budget, und es bleibt nichts von einem Rückfall.
    for part in [
        "Claude-Start abgebrochen".to_owned(),
        format!("{} Verbote", full.len()),
        format!(
            "({} Einheiten, Budget {WINDOWS_DENIAL_BUDGET};",
            cost(&full)
        ),
        // Der Ordner mit den meisten Einheiten: der mit dem längeren Namen.
        format!("die meisten für {SECOND_REPO}:"),
        "Befehlszeile".to_owned(),
    ] {
        assert!(error.contains(&part), "{part:?} fehlt in {error:?}");
    }
    // Auch wenn schon `<Ordner>/**` allein das Budget sprengt.
    let whole = denials_before(&rules);
    assert!(write_denials_within(&rules, Some(cost(&whole) - 1)).is_err());
    // Ohne Komplement (kein `Edit`-Ordner darin) gilt dasselbe Budget: Es greift auf alle Verbote.
    let plain = vec![format!("Read({FIRST_REPO}/**)")];
    assert!(write_denials_within(&plain, Some(10)).is_err());
}

#[test]
fn write_denials_applies_the_budget_of_the_platform() {
    // Unter Linux gleichwertig; in der Windows-CI fängt der Test eine `write_denials` ohne Budget.
    let mut rules = rules_with_worktrees(FIRST_REPO, &LONG_NAMES);
    rules.extend(rules_with_worktrees(SECOND_REPO, &LONG_NAMES));
    assert!(write_denials_within(&rules, None).is_ok());
    assert!(write_denials_within(&rules, Some(WINDOWS_DENIAL_BUDGET)).is_err());
    let budget = if cfg!(windows) {
        Some(WINDOWS_DENIAL_BUDGET)
    } else {
        None
    };
    assert_eq!(write_denials(&rules), write_denials_within(&rules, budget));
}

#[test]
fn the_budget_counts_each_rule_with_its_separators() {
    let rules = rules_with_worktrees(FIRST_REPO, &LONG_NAMES[..1]);
    let full = write_denials_within(&rules, None).expect("ohne Budget");
    let exact = cost(&full);
    // Kosten gleich Budget geht, eine Einheit weniger scheitert.
    assert_eq!(write_denials_within(&rules, Some(exact)), Ok(full));
    let error = write_denials_within(&rules, Some(exact - 1)).expect_err("eine Einheit zu wenig");
    assert!(error.contains(&format!("({exact} Einheiten")), "{error}");
    assert!(error.contains(&format!("Budget {};", exact - 1)), "{error}");
}

#[test]
fn many_repositories_fail_the_start_above_a_known_count() {
    // Nur lesbare Repositorys mit Windows-Pfaden gegen das Budget von Windows: Der Test hält fest, ab wie
    // vielen der Start scheitert. Mit drei langen Worktree-Namen je Repository sind es schon zwei (je Namen
    // ein Komplement von rund 3 000 Einheiten); ohne eigene Worktrees fassen die Verbote mehr als zehn.
    assert_eq!(first_failing_count(&LONG_NAMES, 4), 2);
    let without_worktrees = first_failing_count(&[], 80);
    assert!(without_worktrees > 10, "{without_worktrees}");
    assert_eq!(without_worktrees, FAILING_WITHOUT_WORKTREES);
}

#[test]
fn without_a_budget_every_complement_comes() {
    let mut rules = rules_with_worktrees(FIRST_REPO, &LONG_NAMES);
    rules.extend(rules_with_worktrees(SECOND_REPO, &LONG_NAMES));
    let denials = write_denials_within(&rules, None).expect("passt ins Budget");
    assert!(cost(&denials) > WINDOWS_DENIAL_BUDGET, "{}", cost(&denials));
    let compiled_denials = compiled(&denials);
    for repo in [FIRST_REPO, SECOND_REPO] {
        assert!(!denials.contains(&format!("Edit({repo}/**)")));
        for name in LONG_NAMES {
            let path = format!("{repo}/.worktrees/{name}/f.txt");
            assert!(!is_denied(&compiled_denials, &path), "{path}");
        }
    }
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
        // Die Grenzen wörtlich: U+0001 (Gegenprobe der Lane rechte) bis U+FFFF (Messung).
        for unit in 0x0001..=0xFFFF_u16 {
            let lower =
                char::from_u32(u32::from(unit)).map(|character| character.to_ascii_lowercase());
            let expected = unit != u16::from(b'/') && !lower.is_some_and(|c| excluded.contains(&c));
            assert_eq!(
                marks[usize::from(canonical(unit))],
                expected,
                "{excluded:?}: U+{unit:04X} in {class:?}"
            );
        }
        // Unter der Untergrenze liegt nur NUL, und das nicht in der Klasse.
        assert!(!marks[0], "U+0000");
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
    let denials = write_denials(&rules).expect("passt ins Budget");
    let json = serde_json::json!({ "allowed": rules, "denied": denials });
    fs::write(out, json.to_string()).expect("Ausgabe");
}

/// Gibt für die Messung mit der echten Kommandozeile (AK9) die Argumente aus, die `common_args` für eine
/// Nicht-Station mit den aktiven Worktrees `<Eltern>/repo-wt-own` und `<Eltern>/repo/.worktrees/own2` baut:
/// `--allowedTools`, `--disallowedTools` und `--add-dir`, als JSON nach `RECHTE_MESSUNG_OUT`. Die Ordner müssen
/// vorher stehen (`RECHTE_MESSUNG_PARENT`).
#[test]
#[ignore = "nur für die Messung von Hand"]
fn print_the_arguments_for_the_measurement() {
    use crate::agents::claude::process::{SpawnOptions, common_args};
    use crate::agents::event::{Effort, Mode, ModelId};

    let parent =
        PathBuf::from(std::env::var("RECHTE_MESSUNG_PARENT").expect("RECHTE_MESSUNG_PARENT"));
    let out = std::env::var("RECHTE_MESSUNG_OUT").expect("RECHTE_MESSUNG_OUT");
    let repo = parent.join("repo");
    let own = parent.join("repo-wt-own");
    let own2 = repo.join(".worktrees").join("own2");
    let rules = rules_of(&repo, &[&own, &own2], WorktreeScope::Free);
    let options = SpawnOptions {
        exe: PathBuf::from("claude"),
        leading_args: Vec::new(),
        cwd: parent.clone(),
        session_id: "messung".to_owned(),
        resume: false,
        model: ModelId::Sonnet,
        codex_model: None,
        effort: Effort::High,
        mode: Mode::Auto,
        add_dirs: vec![repo.clone()],
        allowed_rules: rules,
        local: None,
        scratchpad: None,
        artifacts: None,
        artifact_folders: Vec::new(),
        chrome: false,
        codex_exe: None,
        verwalter_mcp: None,
        agent_prompt: None,
    };
    let mut command = crate::processes::command("claude");
    common_args(&mut command, &options, "auto").expect("passt ins Budget");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let after = |flag: &str| -> Vec<String> {
        let start = args
            .iter()
            .position(|arg| arg == flag)
            .map_or(args.len(), |at| at + 1);
        args[start..]
            .iter()
            .take_while(|arg| !arg.starts_with("--"))
            .cloned()
            .collect()
    };
    let json = serde_json::json!({
        "allowed": after("--allowedTools"),
        "disallowed": after("--disallowedTools"),
        "add_dirs": after("--add-dir"),
    });
    fs::write(out, json.to_string()).expect("Ausgabe");
}

// --- Über beide Lanes: Anlegen im Repository und Rechte ---------------------------------------------------------

#[test]
fn a_created_worktree_in_the_repository_is_writable_for_its_station() {
    use std::path::PathBuf;

    use super::managed::{CreateSpec, create};
    use super::model::WorktreeAccess;
    use super::test_support::{fixture, plenty};
    use crate::agents::event::Mode;
    use crate::settings::model::WorktreeLocation;
    use crate::standalone::paths::{Access, Roots};

    let fixture = fixture();
    let made = create(
        &CreateSpec {
            repository: &fixture.repo,
            branch: "feat/x",
            base: None,
            need_bytes: 0,
            setup: None,
            location: WorktreeLocation::default(),
        },
        &plenty,
    )
    .expect("angelegt");
    let worktree = fixture.repo.join(super::IN_REPOSITORY_DIR).join("feat-x");
    assert_eq!(
        made.path, worktree,
        "der Standard legt ihn im Repository an"
    );
    let rules = rules_of(
        &fixture.repo,
        &[&worktree],
        WorktreeScope::Station(Some((worktree.clone(), WorktreeAccess::Write))),
    );
    // Claude: Der Haupt-Checkout ist gesperrt, der Worktree darin nicht.
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    assert!(!is_denied(&denials, &at(&worktree, "f.txt")));
    assert!(!is_denied(&denials, &at(&worktree, "src/f.txt")));
    assert!(is_denied(&denials, &at(&fixture.repo, "start.txt")));
    assert!(is_denied(&denials, &at(&fixture.repo, "neu.txt")));
    // Codex: Der Worktree steht unter `writableRoots`, der Haupt-Checkout nicht.
    let workspace = fixture.base.path().join("workspace");
    fs::create_dir_all(&workspace).expect("Workspace");
    let add_dirs = vec![fixture.repo.clone()];
    let policy =
        crate::codex::policy::turn_policy(Mode::Auto, &workspace, &add_dirs, Path::new(""), &rules);
    let writable: Vec<PathBuf> = policy["sandboxPolicy"]["writableRoots"]
        .as_array()
        .expect("Liste")
        .iter()
        .map(|root| PathBuf::from(root.as_str().expect("Text")))
        .collect();
    assert!(writable.contains(&worktree), "{writable:?}");
    assert!(!writable.contains(&fixture.repo), "{writable:?}");
    // Eigener Agent: `Roots::access`.
    let roots = Roots::from_args(
        &workspace,
        &add_dirs,
        &rules,
        &workspace.join(".scratchpad"),
    );
    assert_eq!(roots.access(&worktree.join("a.rs")), Access::Write);
    assert_eq!(
        roots.access(&fixture.repo.join("start.txt")),
        Access::ReadOnly
    );
}

fn write_input(path: &Path) -> serde_json::Value {
    serde_json::json!({ "file_path": path.to_string_lossy() })
}

#[test]
fn write_now_sees_a_worktree_in_the_repository_like_one_beside_it() {
    let world = in_repository();
    let beside = world.repo.with_file_name("repo-wt-b");
    fs::create_dir_all(&beside).expect("Ordner");
    let dirs = |active: &[&PathBuf]| ProjectWorktreeDirs {
        active: active.iter().map(|dir| (*dir).clone()).collect(),
        unmanaged: Vec::new(),
        scope: WorktreeScope::Free,
    };
    for worktree in [&world.own, &beside] {
        let dirs = dirs(&[worktree]);
        assert!(
            may_write_now(&dirs, "Write", &write_input(&worktree.join("neu.txt"))),
            "{worktree:?}"
        );
        assert!(
            !may_write_now(&dirs, "Write", &write_input(&world.repo.join("a.txt"))),
            "der Haupt-Checkout bleibt nur lesbar"
        );
    }
    // Ein Worktree im Repository, der nicht aktiv im Vorhaben ist (anderes Vorhaben, anderes Repository).
    let foreign = world
        .base
        .path()
        .join("work")
        .join("fremd")
        .join(".worktrees")
        .join("x");
    fs::create_dir_all(&foreign).expect("Ordner");
    let own_only = dirs(&[&world.own]);
    assert!(!may_write_now(
        &own_only,
        "Write",
        &write_input(&world.other.join("f.txt"))
    ));
    assert!(!may_write_now(
        &own_only,
        "Write",
        &write_input(&foreign.join("f.txt"))
    ));
}

#[test]
fn a_new_worktree_in_the_repository_is_denied_until_it_is_active_and_free_after() {
    let world = in_repository();
    let before = compiled(
        &write_denials(&rules_of(&world.repo, &[], WorktreeScope::Free)).expect("passt ins Budget"),
    );
    // Vor dem Anlegen (und bis die Regeln neu gebildet sind) sperrt das Verbot `.worktrees/<b>/f`.
    assert!(is_denied(&before, &at(&world.own, "f.txt")));
    assert!(is_denied(&before, &at(&world.repo, ".worktrees/neu/f.txt")));
    // Nach dem Neubilden mit dem aktiven Worktree ist er frei, ein anderer bleibt gesperrt.
    let after = compiled(
        &write_denials(&rules_of(&world.repo, &[&world.own], WorktreeScope::Free))
            .expect("passt ins Budget"),
    );
    assert!(!is_denied(&after, &at(&world.own, "f.txt")));
    assert!(is_denied(&after, &at(&world.repo, ".worktrees/neu/f.txt")));
}
