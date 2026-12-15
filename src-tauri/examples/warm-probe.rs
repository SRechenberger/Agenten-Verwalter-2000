//! Misst, ob der Ping des Verwalters den Prompt-Cache einer ruhenden Session warmhält (ADR 082, Taiga
//! 142, Freigabe W3) gegen die **echte** Kommandozeile. Zwei kleine Sessions mit denselben Optionen: Beide
//! bekommen einen frischen `zug0` und gleich danach `zug1` mit `--resume`, den Maßstab. Den Präfix eines
//! frischen ersten Zugs liest kein späterer Aufruf (ADR 082, Grenzen). Nach `n − 10` Minuten bekommt eine
//! Session einen Ping über `run_ping`, dieselbe Funktion des Kerns wie in der App. Nach `n` Minuten bekommen
//! beide einen echten Zug (`zug2`, `--resume`); je Session steht danach `cache_read_input_tokens` und
//! `cache_creation_input_tokens` jedes Zugs in der Ausgabe.
//! Aufruf (HOME vorher auf einen Wegwerf-Ordner setzen, der nur die Anmeldung von `~/.claude` verlinkt, und
//! die `CLAUDE*`-Variablen der eigenen Session entfernen):
//! `warm-probe --measure <Ausgabeordner> [--wait-minutes <n>]` (Standard 65): **kostet Kontingent**, läuft
//! `n` Minuten und schreibt `messung.txt` in den Ausgabeordner.
//! `--selftest` prüft Zeitplan, Ablauf der Züge, Beurteilung und Zeilen ohne Modell.
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use verwalter_lib::agents::claude::locate::find_claude;
use verwalter_lib::agents::claude::process::SpawnOptions;
use verwalter_lib::agents::claude::side::{SideAnswer, SideRequest, run_ping, run_turn};
use verwalter_lib::agents::event::{Effort, Mode, ModelId};

const USAGE: &str =
    "Aufruf: warm-probe --measure <Ausgabeordner> [--wait-minutes <n>] | --selftest";
const DEFAULT_WAIT_MINUTES: u64 = 65;
/// Der Ping kommt so viele Minuten vor dem Ende der Wartezeit.
const PING_LEAD_MINUTES: u64 = 10;
const TURN_TIMEOUT: Duration = Duration::from_secs(240);
const FIRST_PROMPT: &str = "Antworte nur mit dem einen Wort „bereit“.";
const RESUMED_PROMPT: &str = "Antworte nur mit dem einen Wort „weiter“.";
const LAST_PROMPT: &str = "Antworte nur mit dem einen Wort „fertig“.";
/// Wie in der Messung des Wächters: ohne Hooks und Plugins des Benutzers und ohne seine MCP-Server.
const MEASUREMENT_ARGS: [&str; 3] = ["--setting-sources", "project,local", "--strict-mcp-config"];
/// Gelesen mindestens so viel des Präfixes: Der Cache hat gehalten.
const WARM_SHARE: f64 = 0.9;

/// Ein Zug vor der Wartezeit: Name in der Ausgabe, `--resume` oder frisch mit `--session-id`, Text.
struct Opening {
    name: &'static str,
    resume: bool,
    prompt: &'static str,
}

/// `zug0` legt die Session frisch an, `zug1` setzt sie fort: Er ist der Maßstab, an dem der Ping und `zug2`
/// lesen, wie in der App nach dem Ende des ruhenden Hauptprozesses.
const OPENINGS: [Opening; 2] = [
    Opening {
        name: "zug0",
        resume: false,
        prompt: FIRST_PROMPT,
    },
    Opening {
        name: "zug1",
        resume: true,
        prompt: RESUMED_PROMPT,
    },
];

/// Wann der Ping und der letzte Zug kommen, in Minuten nach `zug1`.
#[derive(Debug, PartialEq)]
struct Schedule {
    ping_at: u64,
    last_at: u64,
}

fn schedule(wait_minutes: u64) -> Option<Schedule> {
    (wait_minutes > PING_LEAD_MINUTES).then(|| Schedule {
        ping_at: wait_minutes - PING_LEAD_MINUTES,
        last_at: wait_minutes,
    })
}

/// Hat der Zug den Cache gelesen? Mindestens 90 % seines Präfixes aus dem Cache.
fn read_the_cache(answer: &SideAnswer) -> bool {
    let prefix = answer.cache_read_tokens + answer.cache_write_tokens;
    prefix > 0 && answer.cache_read_tokens as f64 >= WARM_SHARE * prefix as f64
}

fn line(label: &str, step: &str, answer: &SideAnswer) -> String {
    format!(
        "{label} {step}: cache_read_input_tokens={} cache_creation_input_tokens={} input_tokens={} output_tokens={}",
        answer.cache_read_tokens,
        answer.cache_write_tokens,
        answer.fresh_input_tokens,
        answer.output_tokens
    )
}

struct Arm {
    label: &'static str,
    gets_ping: bool,
    options: SpawnOptions,
}

fn options(exe: &Path, folder: &Path, session_id: &str, resume: bool) -> SpawnOptions {
    SpawnOptions {
        exe: exe.to_path_buf(),
        leading_args: MEASUREMENT_ARGS.map(str::to_owned).to_vec(),
        cwd: folder.to_path_buf(),
        session_id: session_id.to_owned(),
        resume,
        model: ModelId::Haiku,
        codex_model: None,
        effort: Effort::Low,
        mode: Mode::Auto,
        add_dirs: Vec::new(),
        allowed_rules: Vec::new(),
        local: None,
        rules_file: std::env::temp_dir()
            .join("verwalter-probe-regeln")
            .join("probe-main.json"),
        scratchpad: None,
        artifacts: None,
        artifact_folders: Vec::new(),
        chrome: false,
        codex_exe: None,
        verwalter_mcp: None,
        agent_prompt: None,
    }
}

fn turn(arm: &Arm, resume: bool, prompt: &str) -> Result<SideAnswer, String> {
    let mut options = options(
        &arm.options.exe,
        &arm.options.cwd,
        &arm.options.session_id,
        resume,
    );
    options.leading_args = arm.options.leading_args.clone();
    run_turn(&SideRequest {
        options,
        prompt: prompt.to_owned(),
        timeout: TURN_TIMEOUT,
    })
}

fn wait_until(start: Instant, minutes: u64) {
    let target = start + Duration::from_secs(minutes * 60);
    while Instant::now() < target {
        thread::sleep(Duration::from_secs(30).min(target - Instant::now()));
    }
}

fn measure(out: &Path, wait_minutes: u64) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let Some(plan) = schedule(wait_minutes) else {
        eprintln!("--wait-minutes muss größer als {PING_LEAD_MINUTES} sein.");
        return Ok(ExitCode::from(2));
    };
    let Some(exe) = find_claude() else {
        eprintln!("Claude-Kommandozeile nicht gefunden");
        return Ok(ExitCode::from(1));
    };
    fs::create_dir_all(out)?;
    let mut arms = Vec::new();
    for (label, gets_ping) in [("mit_ping", true), ("ohne_ping", false)] {
        let folder = out.join(format!("arbeit-{label}"));
        fs::create_dir_all(&folder)?;
        let session_id = uuid::Uuid::new_v4().to_string();
        arms.push(Arm {
            label,
            gets_ping,
            options: options(&exe, &folder, &session_id, false),
        });
    }
    let mode = arms[0].options.mode.cli_value();
    let mut report: Vec<String> = vec![format!(
        "wartezeit: {wait_minutes} Minuten · zug0 frisch, zug1 mit --resume (Maßstab) · Modus der Züge: {mode} (Modus einer neuen Session in der App) · Modus des Pings: dontAsk"
    )];
    let say = |report: &mut Vec<String>, text: String| {
        println!("{text}");
        report.push(text);
    };
    // Der Zeitplan zählt ab `zug1`, dem Maßstab.
    let mut start = Instant::now();
    for opening in &OPENINGS {
        start = Instant::now();
        for arm in &arms {
            match turn(arm, opening.resume, opening.prompt) {
                Ok(answer) => say(&mut report, line(arm.label, opening.name, &answer)),
                Err(error) => {
                    say(
                        &mut report,
                        format!("{} {} FEHLER: {error}", arm.label, opening.name),
                    );
                    fs::write(out.join("messung.txt"), report.join("\n") + "\n")?;
                    return Ok(ExitCode::from(1));
                }
            }
        }
    }
    wait_until(start, plan.ping_at);
    for arm in arms.iter().filter(|arm: &&Arm| arm.gets_ping) {
        let ping = options(
            &arm.options.exe,
            &arm.options.cwd,
            &arm.options.session_id,
            true,
        );
        let ping = SpawnOptions {
            leading_args: arm.options.leading_args.clone(),
            ..ping
        };
        match run_ping(ping) {
            Ok(answer) => say(&mut report, line(arm.label, "ping", &answer)),
            Err(error) => say(&mut report, format!("{} ping FEHLER: {error}", arm.label)),
        }
    }
    wait_until(start, plan.last_at);
    let mut failed = false;
    for arm in &arms {
        match turn(arm, true, LAST_PROMPT) {
            Ok(answer) => {
                say(&mut report, line(arm.label, "zug2", &answer));
                say(
                    &mut report,
                    format!(
                        "{} liest den Cache: {}",
                        arm.label,
                        if read_the_cache(&answer) {
                            "ja"
                        } else {
                            "nein"
                        }
                    ),
                );
            }
            Err(error) => {
                failed = true;
                say(&mut report, format!("{} zug2 FEHLER: {error}", arm.label));
            }
        }
    }
    fs::write(out.join("messung.txt"), report.join("\n") + "\n")?;
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn answer(read: u64, write: u64) -> SideAnswer {
    SideAnswer {
        text: String::new(),
        input_tokens: read + write + 3,
        cache_read_tokens: read,
        cache_write_tokens: write,
        fresh_input_tokens: 3,
        output_tokens: 2,
        turns: 1,
    }
}

fn selftest() -> ExitCode {
    let mut failures = 0;
    let mut check = |name: &str, ok: bool| {
        println!("{} {name}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            failures += 1;
        }
    };
    check(
        "the_ping_comes_ten_minutes_before_the_last_turn",
        schedule(65)
            == Some(Schedule {
                ping_at: 55,
                last_at: 65,
            }),
    );
    check(
        "zug0_starts_the_session_fresh_and_zug1_resumes_it_as_the_yardstick",
        OPENINGS.map(|opening: Opening| (opening.name, opening.resume))
            == [("zug0", false), ("zug1", true)],
    );
    check(
        "a_wait_of_ten_minutes_or_less_is_refused",
        schedule(10).is_none(),
    );
    check(
        "a_turn_that_reads_90_percent_of_its_prefix_counts_as_warm",
        read_the_cache(&answer(9000, 1000)),
    );
    check(
        "a_turn_that_rewrites_the_cache_counts_as_cold",
        !read_the_cache(&answer(0, 9000)),
    );
    check(
        "a_turn_without_any_cache_numbers_counts_as_cold",
        !read_the_cache(&answer(0, 0)),
    );
    check(
        "a_result_line_names_both_cache_numbers",
        line("mit_ping", "zug2", &answer(9000, 100))
            .contains("cache_read_input_tokens=9000 cache_creation_input_tokens=100"),
    );
    if failures > 0 {
        eprintln!("{failures} Fälle gescheitert");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("--selftest") => Ok(selftest()),
        Some("--measure") => {
            let Some(out) = arguments
                .get(1)
                .filter(|out: &&String| !out.starts_with("--"))
            else {
                eprintln!("{USAGE}");
                return Ok(ExitCode::from(2));
            };
            let wait = match arguments
                .iter()
                .position(|a: &String| a == "--wait-minutes")
            {
                None => DEFAULT_WAIT_MINUTES,
                Some(index) => match arguments
                    .get(index + 1)
                    .and_then(|n: &String| n.parse().ok())
                {
                    Some(minutes) => minutes,
                    None => {
                        eprintln!("{USAGE}");
                        return Ok(ExitCode::from(2));
                    }
                },
            };
            measure(&PathBuf::from(out), wait)
        }
        _ => {
            eprintln!("{USAGE}");
            Ok(ExitCode::from(2))
        }
    }
}
