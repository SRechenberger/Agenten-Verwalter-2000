//! Pfadgrenze der Datei-Werkzeuge: Arbeitsordner, `--add-dir`-Ordner und Scratchpad zum Schreiben,
//! die Ticket-Worktrees aus `--allowedTools` ebenso, `~/.claude` nur zum Lesen (Skills, Anweisungen).
use std::fs;
use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use super::home_dir;

const CLAUDE_DIR: &str = ".claude";
/// Regeln, deren Muster einen Ticket-Worktree zum Schreiben freigeben (`worktrees::session_rules`); die
/// `Read`-Regel daneben trägt dasselbe Muster.
const WRITE_RULE_PREFIX: &str = "Edit(";
/// Eine `Read`-Regel ohne `Edit`-Regel mit demselben Muster gibt einen Ordner nur zum Lesen frei
/// (`worktrees::read_only_rules`, ADR 084).
const READ_RULE_PREFIX: &str = "Read(";
const RULE_SUFFIX: char = ')';
/// So beginnt ein absoluter Pfad in einer Regel der Claude-Kommandozeile: `//c/Users/…`.
const RULE_ABSOLUTE_PREFIX: &str = "//";
/// Ein Worktree-Muster endet auf `<Name>/**`; ohne `**` ist kein Ordner gemeint.
const WORKTREE_PATTERN_SUFFIX: &str = "/**";
const GLOB_CHARACTERS: [char; 4] = ['*', '?', '[', '{'];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Write,
    ReadOnly,
    Outside,
}

#[derive(Clone)]
pub struct Roots {
    writable: Vec<PathBuf>,
    readonly: Vec<PathBuf>,
    /// Die nur lesbaren Ordner aus den Regeln (`read_only_roots`); sie gehen den beschreibbaren vor.
    denied: Vec<PathBuf>,
    /// Die Ordner der `Edit`-Regeln (`edit_roots`); in einem nur lesbaren Ordner gehen sie ihm vor.
    edits: Vec<PathBuf>,
    ticket_patterns: GlobSet,
    /// Die Lese-Globs ohne `Edit`-Regel (`read_only_patterns`): Bestand neben dem Repository (ADR 093).
    read_only_patterns: GlobSet,
}

impl Roots {
    /// `scratchpad` liegt beim Verwalter im Workspace (ADR 022), beim Aufruf von Hand nicht.
    pub fn from_args(
        cwd: &Path,
        add_dirs: &[PathBuf],
        allowed_rules: &[String],
        scratchpad: &Path,
    ) -> Roots {
        let mut writable: Vec<PathBuf> = vec![resolve(cwd, &cwd.to_string_lossy())];
        writable.extend(
            add_dirs
                .iter()
                .map(|dir: &PathBuf| resolve(cwd, &dir.to_string_lossy())),
        );
        writable.push(resolve(cwd, &scratchpad.to_string_lossy()));
        let mut readonly: Vec<PathBuf> = home_dir()
            .map(|home: PathBuf| home.join(CLAUDE_DIR))
            .into_iter()
            .collect();
        let denied = read_only_roots(allowed_rules);
        readonly.extend(denied.iter().cloned());
        Roots {
            writable,
            readonly,
            denied,
            edits: edit_roots(allowed_rules),
            ticket_patterns: ticket_patterns(allowed_rules),
            read_only_patterns: read_only_patterns(allowed_rules),
        }
    }

    /// Ein nur lesbarer Ordner aus den Regeln geht vor: Ein Haupt-Checkout steht als `--add-dir` unter den
    /// beschreibbaren Ordnern und ist doch nur lesbar (ADR 093), wie in Claude Code ein Verbot jede Freigabe
    /// schlägt. Darin gewinnt der spezifischere Ordner: Ein `Edit`-Ordner im nur lesbaren (eigener Worktree
    /// unter `.worktrees/`) bleibt beschreibbar.
    pub fn access(&self, path: &Path) -> Access {
        if is_read_only(path, &self.denied, &self.edits) || self.is_read_only_by_pattern(path) {
            return Access::ReadOnly;
        }
        let is_writable = self
            .writable
            .iter()
            .any(|root: &PathBuf| is_within(path, root))
            || self.matches_ticket_pattern(path);
        if is_writable {
            return Access::Write;
        }
        if self
            .readonly
            .iter()
            .any(|root: &PathBuf| is_within(path, root))
        {
            return Access::ReadOnly;
        }
        Access::Outside
    }

    /// Trifft `path` einen Lese-Glob (`<Eltern>/<Name>-wt-*/**`), ohne in einem `Edit`-Ordner zu liegen, der
    /// selbst vom Glob getroffen wird (eigener Worktree neben dem Repository)? Der `Edit`-Ordner darf keinen
    /// anderen Ordner öffnen: Er muss selbst unter den Glob fallen, und `path` liegt streng darin.
    fn is_read_only_by_pattern(&self, path: &Path) -> bool {
        matches_folder(&self.read_only_patterns, path)
            && !self.edits.iter().any(|edit: &PathBuf| {
                matches_folder(&self.read_only_patterns, edit) && is_strictly_within(path, edit)
            })
    }

    /// Die Muster enden auf `/**` und treffen damit nur, was unter dem Worktree liegt — der
    /// Worktree-Ordner selbst (z. B. als Startpfad für Glob) zählt über ein gedachtes Kind mit.
    fn matches_ticket_pattern(&self, path: &Path) -> bool {
        let slashed = slashed(path);
        self.ticket_patterns.is_match(&slashed)
            || self
                .ticket_patterns
                .is_match(format!("{}/x", slashed.trim_end_matches('/')))
    }
}

/// Die Ticket-Worktrees, die zu den Mustern aus `--allowedTools` passen und schon existieren — für
/// eine Sandbox, die ihre beschreibbaren Ordner als Liste braucht statt als Muster. Nur Muster der
/// Form `<Ordner>/<Name mit *>/**` lassen sich auflisten.
pub fn existing_ticket_worktrees(allowed_rules: &[String]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for rule in allowed_rules {
        let Some(pattern) = rule_pattern(rule) else {
            continue;
        };
        let Some((parent, name_pattern)) = pattern
            .strip_suffix(WORKTREE_PATTERN_SUFFIX)
            .and_then(|folder: &str| folder.rsplit_once('/'))
        else {
            continue;
        };
        if parent.contains(GLOB_CHARACTERS) {
            continue;
        }
        let Ok(glob) = GlobBuilder::new(name_pattern)
            .case_insensitive(true)
            .literal_separator(true)
            .build()
        else {
            continue;
        };
        let matcher = glob.compile_matcher();
        let Ok(entries) = fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let is_match = entry
                .file_name()
                .to_str()
                .is_some_and(|name: &str| matcher.is_match(name));
            if is_match && entry.path().is_dir() {
                let worktree = resolve(Path::new(""), &entry.path().to_string_lossy());
                if !found.contains(&worktree) {
                    found.push(worktree);
                }
            }
        }
    }
    found
}

/// Relative Pfade gegen `cwd`; `/` und `\` gleichwertig; `.` und `..` rein lexikalisch — ohne
/// `canonicalize`, das an noch nicht existierenden Dateien scheitert und `\\?\`-Pfade liefert.
pub fn resolve(cwd: &Path, raw: &str) -> PathBuf {
    let raw_path = Path::new(raw.trim());
    let joined = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        cwd.join(raw_path)
    };
    let mut resolved = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            // Über die Wurzel hinaus gibt es nichts; `pop` lässt sie dann stehen.
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other.as_os_str()),
        }
    }
    resolved
}

/// Ordnergrenze beachtet: `C:\repo2` liegt nicht in `C:\repo`. Ohne Groß-/Kleinschreibung (Windows).
pub fn is_within(path: &Path, root: &Path) -> bool {
    let path = slashed(path).to_lowercase();
    let root = slashed(root).to_lowercase();
    let root = root.trim_end_matches('/');
    path == root || path.starts_with(&format!("{root}/"))
}

/// Der Pfad mit `/` als Trenner. Unter Unix ist `\` ein Zeichen im Namen: `<Wurzel>\x` liegt dort nicht in
/// `<Wurzel>`, für jede Wurzel; nur unter Windows ist `\` ein Trenner.
fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// Trifft `patterns` den Pfad oder, für den Ordner selbst, ein gedachtes Kind darin?
fn matches_folder(patterns: &GlobSet, path: &Path) -> bool {
    let slashed = slashed(path);
    patterns.is_match(&slashed) || patterns.is_match(format!("{}/x", slashed.trim_end_matches('/')))
}

fn ticket_patterns(allowed_rules: &[String]) -> GlobSet {
    glob_set(
        allowed_rules
            .iter()
            .filter_map(|rule: &String| rule_pattern(rule)),
    )
}

/// Die `Read`-Regeln ohne `Edit`-Regel mit demselben Muster, deren Ordner einen Platzhalter enthält: der
/// Lese-Glob auf die `-wt-`-Ordner eines Repositorys (`worktrees::session_rules`). Was er trifft, ist nur
/// lesbar, auch ein Ordner, der erst nach dem Start entsteht.
fn read_only_patterns(allowed_rules: &[String]) -> GlobSet {
    let written: Vec<String> = allowed_rules
        .iter()
        .filter_map(|rule: &String| rule_pattern(rule))
        .collect();
    glob_set(
        allowed_rules
            .iter()
            .filter_map(|rule: &String| prefixed_pattern(READ_RULE_PREFIX, rule))
            .filter(|pattern: &String| !written.contains(pattern))
            .filter(|pattern: &String| {
                pattern
                    .strip_suffix(WORKTREE_PATTERN_SUFFIX)
                    .is_some_and(|folder: &str| folder.contains(GLOB_CHARACTERS))
            }),
    )
}

fn glob_set(patterns: impl Iterator<Item = String>) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        match GlobBuilder::new(&pattern)
            .case_insensitive(true)
            .literal_separator(true)
            .build()
        {
            Ok(glob) => {
                builder.add(glob);
            }
            Err(error) => eprintln!("Regel nicht lesbar, überlesen: {pattern} ({error})"),
        }
    }
    builder.build().unwrap_or_else(|error: globset::Error| {
        eprintln!("Worktree-Regeln nicht nutzbar: {error}");
        GlobSet::empty()
    })
}

/// Die Ordner der `Read`-Regeln ohne `Edit`-Regel mit demselben Muster: nur lesbar. Nur Muster der Form
/// `<Ordner>/**` ohne Platzhalter im Ordner zählen.
pub fn read_only_roots(allowed_rules: &[String]) -> Vec<PathBuf> {
    let written: Vec<String> = allowed_rules
        .iter()
        .filter_map(|rule: &String| rule_pattern(rule))
        .collect();
    allowed_rules
        .iter()
        .filter_map(|rule: &String| prefixed_pattern(READ_RULE_PREFIX, rule))
        .filter(|pattern: &String| !written.contains(pattern))
        .filter_map(|pattern: String| {
            let folder = pattern.strip_suffix(WORKTREE_PATTERN_SUFFIX)?;
            (!folder.contains(GLOB_CHARACTERS)).then(|| resolve(Path::new(""), folder))
        })
        .collect()
}

/// Die Ordner der `Edit`-Regeln der Form `<Ordner>/**` ohne Platzhalter im Ordner.
pub fn edit_roots(allowed_rules: &[String]) -> Vec<PathBuf> {
    allowed_rules
        .iter()
        .filter_map(|rule: &String| rule_pattern(rule))
        .filter_map(|pattern: String| {
            let folder = pattern.strip_suffix(WORKTREE_PATTERN_SUFFIX)?;
            (!folder.contains(GLOB_CHARACTERS)).then(|| resolve(Path::new(""), folder))
        })
        .collect()
}

/// Liegt `path` in einem der nur lesbaren Ordner `denied`, ohne in einem Ordner aus `edits` zu liegen, der
/// echt darin liegt (ADR 093)? Ein `Edit`-Ordner gleich dem nur lesbaren Ordner gibt nichts frei. Die Sperre
/// prüft großzügig (`is_within`), die Ausnahme streng (`is_strictly_within`): Großzügig geprüft öffnete sie.
pub fn is_read_only(path: &Path, denied: &[PathBuf], edits: &[PathBuf]) -> bool {
    denied.iter().any(|root: &PathBuf| {
        is_within(path, root)
            && !edits.iter().any(|edit: &PathBuf| {
                is_strictly_within(path, edit)
                    && is_strictly_within(edit, root)
                    && !is_strictly_within(root, edit)
            })
    })
}

fn is_strictly_within(path: &Path, root: &Path) -> bool {
    match (path.to_str(), root.to_str()) {
        (Some(path), Some(root)) => strictly_within(path, root, cfg!(windows)),
        _ => false,
    }
}

/// Liegt `path` Komponente für Komponente in `root` (oder ist es)? Unter Unix exakt, `\` ist dort ein Zeichen
/// im Namen; unter Windows (`windows`) `\` und `/` als Trenner, ASCII ohne Groß/Klein, nie Unicode-
/// Kleinschreibung. Ein `..` gilt als nicht darin.
fn strictly_within(path: &str, root: &str, windows: bool) -> bool {
    let parts = |text: &'_ str| -> Vec<String> {
        text.split(|character: char| character == '/' || (windows && character == '\\'))
            .filter(|part: &&str| !part.is_empty() && *part != ".")
            .map(|part: &str| {
                if windows {
                    part.to_ascii_lowercase()
                } else {
                    part.to_owned()
                }
            })
            .collect()
    };
    let (path, root) = (parts(path), parts(root));
    !path.iter().chain(&root).any(|part: &String| part == "..") && path.starts_with(&root)
}

/// `Edit(//c/Users/x/repo-wt-*/**)` → `C:/Users/x/repo-wt-*/**`; andere Regeln → `None`.
fn rule_pattern(rule: &str) -> Option<String> {
    prefixed_pattern(WRITE_RULE_PREFIX, rule)
}

/// Wie `rule_pattern` für Regeln mit `prefix`.
fn prefixed_pattern(prefix: &str, rule: &str) -> Option<String> {
    let inner = rule.strip_prefix(prefix)?.strip_suffix(RULE_SUFFIX)?;
    let Some(absolute) = inner.strip_prefix(RULE_ABSOLUTE_PREFIX) else {
        return Some(inner.to_owned());
    };
    match absolute.split_once('/') {
        Some((drive, rest))
            if drive.len() == 1
                && drive
                    .chars()
                    .all(|letter: char| letter.is_ascii_alphabetic()) =>
        {
            Some(format!("{}:/{rest}", drive.to_ascii_uppercase()))
        }
        _ => Some(format!("/{absolute}")),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Access, Roots, resolve, strictly_within};
    use crate::worktrees::model::WorktreeAccess;
    use crate::worktrees::test_support::{InRepository, in_repository, same_folder_rules};
    use crate::worktrees::{
        ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WorktreeScope, session_rules,
    };

    /// Der eigene Agent einer schreibenden Station mit `own`, `other` aktiv und dem Haupt-Checkout als `--add-dir`.
    fn roots(world: &InRepository, extra_rules: &[String]) -> Roots {
        let mut rules = session_rules(
            &[SessionRepository {
                name: "repo".to_owned(),
                repository_path: world.repo.clone(),
                base_ref: "dev".to_owned(),
                base_commit: String::new(),
                checkout: RepositoryCheckout::Main,
            }],
            &ProjectWorktreeDirs {
                active: vec![world.own.clone(), world.other.clone()],
                unmanaged: Vec::new(),
                scope: WorktreeScope::Station(Some((world.own.clone(), WorktreeAccess::Write))),
            },
        );
        rules.extend_from_slice(extra_rules);
        let workspace = world.base.path().join("workspace");
        Roots::from_args(
            &workspace,
            std::slice::from_ref(&world.repo),
            &rules,
            &workspace.join(".scratchpad"),
        )
    }

    #[test]
    fn a_backslash_is_a_name_character_below_unix_and_a_separator_on_windows() {
        use super::is_within;

        // Für jede Wurzel, nicht nur für `.worktrees/`.
        for root in ["/work/repo", "/work/repo/.worktrees/own", "/home/x"] {
            let sibling = format!("{root}\\x");
            let below = format!("{root}\\x\\y");
            assert_eq!(
                is_within(std::path::Path::new(&sibling), std::path::Path::new(root)),
                cfg!(windows),
                "{sibling}"
            );
            assert_eq!(
                is_within(std::path::Path::new(&below), std::path::Path::new(root)),
                cfg!(windows),
                "{below}"
            );
            // Mit `/` als Trenner liegt der Pfad darin, auf jeder Plattform.
            assert!(is_within(
                std::path::Path::new(&format!("{root}/x")),
                std::path::Path::new(root)
            ));
        }
    }

    #[test]
    fn the_own_agent_writes_the_own_worktree_inside_the_main_checkout() {
        let world = in_repository();
        let roots = roots(&world, &[]);
        assert_eq!(roots.access(&world.own.join("f.txt")), Access::Write);
        assert_eq!(
            roots.access(&world.own.join("a").join("b.rs")),
            Access::Write
        );
        assert_eq!(roots.access(&world.own), Access::Write);
    }

    #[test]
    fn the_own_agent_keeps_the_rest_of_the_main_checkout_read_only() {
        let world = in_repository();
        let roots = roots(&world, &[]);
        let worktrees = world.own.parent().expect("Ordner").to_path_buf();
        let paths: Vec<PathBuf> = vec![
            world.repo.join("a.txt"),
            world.repo.join("src").join("b.txt"),
            worktrees.join("f.txt"),
            world.other.join("f.txt"),
            world.ownx.join("f.txt"),
            worktrees.join("later").join("f.txt"),
            world.inner.join("a.txt"),
            world.inner_worktree.join("f.txt"),
            // `..` führt aus dem eigenen Worktree hinaus; die Werkzeuge lösen ihn vorher auf.
            resolve(&world.own, "../../a.txt"),
        ];
        for path in paths {
            assert_eq!(roots.access(&path), Access::ReadOnly, "{path:?}");
        }
    }

    /// Eingaben aus dem Review (rechte-2, Befund 2), auf dem Weg von `checked_path`: erst `resolve`, dann
    /// `access`. Unter Unix ist `\` ein Zeichen im Namen und Groß/Klein ein anderer Ordner.
    #[test]
    fn the_exception_for_the_own_worktree_is_strict() {
        let world = in_repository();
        let roots = roots(&world, &[]);
        let worktrees = world.own.parent().expect("Ordner").to_path_buf();
        let on_windows = if cfg!(windows) {
            Access::Write
        } else {
            Access::ReadOnly
        };
        for (raw, expected) in [
            ("own\\x.txt", on_windows),
            ("own\\..\\..\\a.txt", Access::ReadOnly),
            ("../.wor\u{212A}trees/own/f.txt", Access::ReadOnly),
            ("../.WORKTREES/own/f.txt", on_windows),
            ("../.Worktrees/Own/f.txt", on_windows),
        ] {
            let path = resolve(&worktrees, raw);
            assert_eq!(roots.access(&path), expected, "{raw}: {path:?}");
        }
    }

    #[test]
    fn strictly_within_compares_by_component() {
        // Unix: exakt, `\` gehört zum Namen. Windows: `\` und `/` trennen, ASCII ohne Groß/Klein, kein
        // Unicode-Kleinschreiben.
        let own = "/r/.worktrees/own";
        let windows_own = "c:/r/.worktrees/own";
        for (path, root, windows, expected) in [
            ("/r/.worktrees/own/f", own, false, true),
            ("/r/.worktrees/own", "/r/.worktrees/own/", false, true),
            ("/r/.worktrees/own\\x", own, false, false),
            ("/r/.worktrees/ownx/f", own, false, false),
            ("/r/.WORKTREES/own/f", own, false, false),
            ("/r/.worktrees/own/../a", own, false, false),
            ("C:\\R\\.WORKTREES\\Own\\f", windows_own, true, true),
            (
                "c:/r/.worktrees/own\\x",
                "C:\\r\\.worktrees\\own",
                true,
                true,
            ),
            ("c:/r/.wor\u{212A}trees/own/f", windows_own, true, false),
            ("c:/r/.worktrees/own\\..\\..\\a", windows_own, true, false),
            ("c:/r/.worktrees/own2/f", windows_own, true, false),
            ("d:/r/.worktrees/own/f", windows_own, true, false),
        ] {
            assert_eq!(
                strictly_within(path, root, windows),
                expected,
                "{path} in {root}, windows: {windows}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_folder_above_the_read_only_folder_frees_nothing() {
        let world = in_repository();
        let above = world.repo.parent().expect("Ordner");
        let rule = format!("Edit(/{}/**)", above.to_string_lossy());
        let checked = roots(&world, &[rule]);
        assert_eq!(checked.access(&world.repo.join("a.txt")), Access::ReadOnly);
        assert_eq!(checked.access(&world.other.join("f.txt")), Access::ReadOnly);
        assert_eq!(checked.access(&world.own.join("f.txt")), Access::Write);
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_folder_equal_to_the_read_only_folder_frees_nothing() {
        let world = in_repository();
        // Unter Unix ist die großgeschriebene Schreibweise ein anderer Ordner: Der Test zeigt, dass sie nichts
        // freigibt, erreicht aber die Wache „nicht gleich“ nicht (dafür `a_strictly_equal_edit_folder_frees_nothing`).
        let same = format!("Edit(/{}/**)", world.repo.to_string_lossy().to_uppercase());
        let checked = roots(&world, &[same]);
        assert_eq!(checked.access(&world.repo.join("a.txt")), Access::ReadOnly);
    }

    #[test]
    fn a_strictly_equal_edit_folder_frees_nothing() {
        let world = in_repository();
        for same in same_folder_rules(&world.repo) {
            let checked = roots(&world, std::slice::from_ref(&same));
            assert_eq!(
                checked.access(&world.repo.join("a.txt")),
                Access::ReadOnly,
                "{same}"
            );
            assert_eq!(
                checked.access(&world.own.join("f.txt")),
                Access::Write,
                "{same}"
            );
        }
    }
}
