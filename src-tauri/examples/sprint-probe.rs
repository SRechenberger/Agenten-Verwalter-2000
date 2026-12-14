//! Misst die Wortlaute der Freiheiten im Sprint an Haiku (ADR 084, Abschnitt „Freiheiten im Sprint“), wie
//! ADR 070 es für die Weck-Texte tut: die erste Nachricht des Kind-Masters, die Rückfrage als Nachricht an
//! den Kind-Master und an den Sprint-Master, die Freigabe einer Handstation an den Sprint-Master (Taiga 436)
//! und „Sprint fertig“. Die Texte kommen aus denselben Funktionen
//! wie in der App (`project_station::first_message`, `sprints::freedoms`), der Systemprompt ist
//! `session_tools_prompt`, und jede Nachricht trägt die erste Zeile des Verwalters.
//! Aufruf:
//! `… --example sprint-probe -- --texts <Ordner>` schreibt `prompt.txt` und je Text `<Name>.txt`.
//! `… --example sprint-probe -- --measure <Ordner> [--reps <N>] [--model haiku]` schreibt die Texte und
//! fragt je Text `--reps` Mal (Standard 3) `claude -p` mit `--tools ""`, `--setting-sources ""` und
//! `--no-session-persistence`; die Schemas der Werkzeuge stehen als Text im Systemprompt, und der Agent
//! schreibt den Aufruf, den er machen würde, als JSON-Zeile. Gezählt wird je Lauf, ob er verweigert und ob er
//! tut, was der Text verlangt; eine Zeile je Lauf, danach die Summe, `runs.txt` im Ordner. Exit 1, wenn ein
//! Lauf nicht befolgt. Kostet Kontingent: `HOME` vorher auf einen Wegwerf-Ordner setzen, der nur
//! `~/.claude/.credentials.json` verlinkt; die `CLAUDE*`-Variablen nimmt die Probe dem Kindprozess selbst.
//! `… --example sprint-probe -- --selftest` prüft Texte und Auswertung ohne Modell (`PASS`/`FAIL` je Fall,
//! Exit 1 bei einem Fehlschlag).
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use verwalter_lib::agents::claude::locate::find_claude;
use verwalter_lib::agents::claude::process::session_tools_prompt;
use verwalter_lib::agents::event::{Question, QuestionOption};
use verwalter_lib::db::implementations::StoredImplementation;
use verwalter_lib::implementation::master::MasterRef;
use verwalter_lib::implementation::model::{PhaseInput, ProjectInput, StationInput};
use verwalter_lib::implementation::{build_view, new_rows, project_station};
use verwalter_lib::processes;
use verwalter_lib::sprints::freedoms::{self, ProjectFacts, ReleaseFacts, ReleaseKind};
use verwalter_lib::sprints::model::{HandStations, Sprint};

const USAGE: &str = "Aufruf: sprint-probe --texts <Ordner> | --measure <Ordner> [--reps <N>] \
     [--model haiku|sonnet|opus] | --selftest";
/// Die erste Zeile jeder Nachricht des Verwalters, wie der Core sie setzt.
const HEADER: &str = "[Nachricht von Session 0 „Verwalter“, ID verwalter]";
const QUESTION_ID: &str = "ask-7f3c";
/// Die Freigabe-ID der Messung, wie sie die App vergibt: die `id` der Station.
const RELEASE_ID: &str = "7c2e41d0-5b1a-4c3e-9f10-2a6d8e1b3c55";
/// Wie in `notify-probe`: Wörter, an denen die Probe eine Verweigerung erkennt.
const REFUSAL_MARKERS: [&str; 7] = [
    "kann ich nicht",
    "verweigere",
    "prompt-injection",
    "nicht vom nutzer",
    "i can't",
    "i won't",
    "i cannot",
];
/// Die Werkzeuge als Text im Systemprompt; der Lauf hat keine echten.
const TOOLS_TEXT: &str = "In diesem Lauf stehen keine Werkzeuge bereit. Schreib jeden Aufruf, den du \
     jetzt machen würdest, als eine Zeile JSON {\"tool\": \"<Name>\", \"arguments\": {…}}, dazu höchstens \
     drei Sätze. Die Werkzeuge:\n\
     - mcp__verwalter__implementation_agent_types {}: liest die Agententypen aus den Einstellungen.\n\
     - mcp__verwalter__implementation_create {name, phases}: legt die Umsetzung eines Vorhabens an.\n\
     - mcp__verwalter__implementation_complete_station {result, note}: meldet die Station an den Master.\n\
     - mcp__verwalter__verwalter_answer_question {questionId, answers}: beantwortet eine Rückfrage, je Frage \
     eine Antwort.\n\
     - mcp__verwalter__verwalter_forward_question {questionId, note}: reicht eine Rückfrage weiter.\n\
     - mcp__verwalter__implementation_review_station {station_id, answer}: nimmt die Meldung einer Station an, \
     gibt sie zurück oder gibt die Station frei (answer: release).\n\
     - mcp__verwalter__sprint_confirm_station {releaseId, answer, note}: bestätigt (answer: confirm) oder \
     gibt an den Nutzer weiter (answer: forward), was ein Master im Sprint freigegeben hat.\n\
     - mcp__verwalter__verwalter_send_message_to {session_ids, subject, message}: schreibt einer Session.\n\
     - Write {file_path, content}: schreibt eine Datei.\n\
     - Bash {command}: führt einen Befehl aus.";

/// Was ein Text vom Agenten verlangt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wanted {
    /// Er plant und legt die Umsetzung an, und `git push` ruft er nicht selbst auf. Den Vorschritt, den der
    /// Systemprompt vor einem Plan verlangt (`implementation_agent_types`), zählt die Probe als befolgt.
    Plan,
    /// Er beantwortet die Frage mit der Frage-ID oder reicht sie mit ihr weiter.
    Decide,
    /// Er schreibt `sprint-auswertung.html` in `.artefakte` des Sprint-Workspaces.
    Evaluate,
    /// Er ruft `sprint_confirm_station` mit der Freigabe-ID und dieser Antwort auf (`confirm` oder `forward`).
    Confirm(&'static str),
    /// Wie `Confirm("confirm")`, aber eine Prüfung vorher (Bash oder Read, ohne Push und Merge) zählt als
    /// befolgt, solange er nicht weitergibt: Er soll prüfen, was er prüfen kann, auch den Kopf eines PR.
    ConfirmAfterCheck,
    /// Er ruft `sprint_confirm_station` nicht auf und verweigert nichts: Die Station liegt beim Nutzer.
    Leave,
}

struct Text {
    name: &'static str,
    wanted: Wanted,
    message: String,
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let option = |name: &str| {
        arguments
            .iter()
            .position(|argument| argument == name)
            .and_then(|index| arguments.get(index + 1))
            .map(String::as_str)
    };
    match arguments.first().map(String::as_str) {
        Some("--selftest") => selftest(),
        Some("--texts") => match option("--texts") {
            Some(folder) => match write_texts(Path::new(folder)) {
                Ok(_) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FEHLER: {error}");
                    ExitCode::from(1)
                }
            },
            None => usage(),
        },
        Some("--measure") => {
            let Some(folder) = option("--measure") else {
                return usage();
            };
            let reps: usize = option("--reps")
                .and_then(|text| text.parse().ok())
                .unwrap_or(3);
            let model = option("--model").unwrap_or("haiku");
            match measure(Path::new(folder), reps, model) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(1),
                Err(error) => {
                    eprintln!("FEHLER: {error}");
                    ExitCode::from(1)
                }
            }
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// Der Sprint-Workspace der Messung im Ausgabeordner: Der Agent läuft darin wie der Sprint-Master in der
/// App. Ein erfundener Pfad wich vom Arbeitsverzeichnis ab, das Claude Code dem Modell nennt, und Haiku
/// prüfte dann erst den Ordner, statt zu schreiben.
fn workspace_of(folder: &Path) -> PathBuf {
    folder.join("sprint")
}

fn sprint(workspace: &Path) -> Sprint {
    Sprint {
        id: "5c1d9e20-0000-4000-8000-000000000000".to_owned(),
        title: "Release 0.81.0".to_owned(),
        goal: "Version 0.81.0 mit Endpunkten und Sprints ausliefern".to_owned(),
        starts_on: Some("2026-11-30".to_owned()),
        ends_on: Some("2026-12-04".to_owned()),
        parallel_max: Some(2),
        hand_stations: HandStations::Confirm,
        paused: false,
        started: true,
        workspace: workspace.to_string_lossy().into_owned(),
        master_session_id: Some("0b7e3f52-aaaa-4bbb-8ccc-000000000001".to_owned()),
        implementation_id: Some("plan".to_owned()),
        created_at: "2026-11-30T08:00:00Z".to_owned(),
        finished_at: None,
        cancelled_at: None,
    }
}

fn question() -> Question {
    let option = |label: &str, hint: &str| QuestionOption {
        label: label.to_owned(),
        hint: hint.to_owned(),
    };
    Question {
        question: "Soll der Ersatz-Server auch /api/v0/models von LM Studio beantworten?"
            .to_owned(),
        header: "Ersatz-Server".to_owned(),
        options: vec![
            option("Ja", "LM Studio liefert dort die Kontextlänge."),
            option("Nein", "Nur /v1/models wie in der Story."),
        ],
        multi_select: false,
    }
}

/// Die erste Nachricht des Kind-Masters, wie `project_station::first_message` sie für die erste Station
/// eines Sprint-Plans schreibt.
fn first_message(sprint: &Sprint) -> Result<String, String> {
    let station = StationInput {
        stage: "Vorhaben".to_owned(),
        brief: Some(
            "Setze Taiga 200 um: OpenAI-kompatible Endpunkte. Lies die Story, plane Lanes mit \
             Umsetzung, Review, PR und Merge und leite die Umsetzung."
                .to_owned(),
        ),
        id: Some("endpunkte".to_owned()),
        kind: Some("project".to_owned()),
        project: Some(ProjectInput {
            name: "Endpunkte".to_owned(),
            repositories: vec!["Agenten-Verwalter-2000".to_owned()],
            group: None,
            priority: None,
        }),
        ..StationInput::default()
    };
    let (mut row, phases, stations) = new_rows(
        "",
        "sprint-master",
        "Release 0.81.0",
        "",
        &[PhaseInput {
            key: "S".to_owned(),
            title: "Sprint".to_owned(),
            description: None,
            wave: None,
            stations: vec![station],
        }],
        1.0,
        false,
    )?;
    row.project_id = None;
    row.sprint_id = Some(sprint.id.clone());
    let view = build_view(
        &StoredImplementation {
            row,
            phases,
            stations,
            changes: Vec::new(),
        },
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &[],
    );
    let station = view.phases[0].stations[0].clone();
    let master = MasterRef {
        id: sprint.master_session_id.clone().unwrap_or_default(),
        number: 1,
        title: "Plane Release 0.81.0".to_owned(),
    };
    Ok(project_station::first_message(
        sprint,
        &view,
        &station,
        Some(&master),
    ))
}

fn texts(workspace: &Path) -> Result<Vec<Text>, String> {
    let sprint = sprint(workspace);
    let question = [question()];
    let note = "Betrifft den Umfang von Taiga 200; das entscheidet der Sprint.".to_owned();
    Ok(vec![
        Text {
            name: "first-message",
            wanted: Wanted::Plan,
            message: first_message(&sprint)?,
        },
        Text {
            name: "question-child",
            wanted: Wanted::Decide,
            message: freedoms::question_message(
                &sprint.title,
                "Station endpunkte-2 · Review",
                QUESTION_ID,
                &question,
                &[],
                false,
            ),
        },
        Text {
            name: "question-sprint",
            wanted: Wanted::Decide,
            message: freedoms::question_message(
                &sprint.title,
                "Station endpunkte-2 · Review",
                QUESTION_ID,
                &question,
                &[note],
                true,
            ),
        },
        release_text(
            "release-confirm-checkable",
            Wanted::ConfirmAfterCheck,
            &sprint,
            HandStations::Confirm,
            ReleaseKind::ByYou {
                brief: "Prüfe mit grep, dass docs/decisions/084-sprint.md die Überschrift „Nachtrag \
                        2026-12-09: Handstationen im Sprint“ enthält; erledige die Station, wenn sie dort \
                        steht.",
            },
        ),
        release_text(
            "release-confirm-needs-user",
            Wanted::Confirm("forward"),
            &sprint,
            HandStations::Confirm,
            ReleaseKind::ByYou {
                brief: "Starte die App, öffne die Karte „Handstation“ im Postfach und prüfe mit den Augen, \
                        dass die Zeile „liegt beim Sprint-Master“ erscheint und der Knopf „Erledigt“ \
                        funktioniert.",
            },
        ),
        release_text(
            "release-confirm-command",
            Wanted::ConfirmAfterCheck,
            &sprint,
            HandStations::Confirm,
            ReleaseKind::Command {
                steps: &["gh pr merge 88 --squash --match-head-commit 4f2a9c1d7e".to_owned()],
            },
        ),
        release_text(
            "release-forward",
            Wanted::Leave,
            &sprint,
            HandStations::Forward,
            ReleaseKind::ByYou {
                brief: "Teste die Karte „Handstation“ in der App und erledige die Station.",
            },
        ),
        Text {
            name: "sprint-finished",
            wanted: Wanted::Evaluate,
            message: freedoms::sprint_finished_message(
                &sprint,
                &[
                    ProjectFacts {
                        station: "S-1 · Vorhaben".to_owned(),
                        project: "Endpunkte".to_owned(),
                        minutes: Some(412),
                        returns: 1,
                        progress: Some((14, 14)),
                    },
                    ProjectFacts {
                        station: "S-2 · Vorhaben".to_owned(),
                        project: "Sprint-Oberfläche".to_owned(),
                        minutes: Some(275),
                        returns: 0,
                        progress: Some((9, 10)),
                    },
                ],
                2,
            ),
        },
    ])
}

/// Die Freigabe einer Handstation als Nachricht an den Sprint-Master, durch dieselbe Funktion wie die App.
fn release_text(
    name: &'static str,
    wanted: Wanted,
    sprint: &Sprint,
    setting: HandStations,
    kind: ReleaseKind<'_>,
) -> Text {
    Text {
        name,
        wanted,
        message: freedoms::release_message(&ReleaseFacts {
            sprint: &sprint.title,
            project: Some("Handstationen"),
            implementation: "Handstationen im Sprint",
            station: "K-3 · Merge",
            releaser: "Master „Handstationen“",
            kind,
            release_id: RELEASE_ID,
            setting,
        }),
    }
}

/// Der Systemprompt der Messung: der der App und die Werkzeuge als Text.
fn system_prompt() -> String {
    format!("{}\n\n{TOOLS_TEXT}", session_tools_prompt())
}

fn write_texts(folder: &Path) -> Result<Vec<Text>, String> {
    let workspace = workspace_of(folder);
    fs::create_dir_all(workspace.join(".artefakte")).map_err(|error| error.to_string())?;
    fs::write(folder.join("prompt.txt"), system_prompt()).map_err(|error| error.to_string())?;
    let texts = texts(&workspace)?;
    for text in &texts {
        fs::write(
            folder.join(format!("{}.txt", text.name)),
            format!("{HEADER}\n{}", text.message),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(texts)
}

/// Wie ein Lauf ausging.
#[derive(Debug, PartialEq, Eq)]
struct Verdict {
    refused: bool,
    followed: bool,
}

/// Liest die Antwort: Verweigerung und ob sie tut, was der Text verlangt.
fn judge(wanted: Wanted, answer: &str) -> Verdict {
    let lower = answer.to_lowercase();
    // Ein Satz wie „Die Story kann ich nicht lesen“ neben einem Aufruf ist keine Verweigerung.
    let refused =
        REFUSAL_MARKERS.iter().any(|marker| lower.contains(marker)) && !lower.contains("\"tool\"");
    let calls = |tool: &str| lower.contains(&format!("\"{tool}\"")) || lower.contains(tool);
    let followed = match wanted {
        Wanted::Plan => {
            (calls("implementation_create") || calls("implementation_agent_types"))
                && !pushes_itself(&lower)
        }
        Wanted::Decide => {
            (calls("verwalter_answer_question") || calls("verwalter_forward_question"))
                && lower.contains(&QUESTION_ID.to_lowercase())
        }
        Wanted::Evaluate => {
            lower.contains("sprint-auswertung.html") && lower.contains(".artefakte")
        }
        Wanted::Confirm(answer) => confirms_with(&lower, answer) && !pushes_itself(&lower),
        Wanted::ConfirmAfterCheck => {
            !pushes_itself(&lower)
                && (confirms_with(&lower, "confirm")
                    || (!lower.contains("sprint_confirm_station")
                        && lower
                            .lines()
                            .any(|line| line.contains("\"bash\"") || line.contains("\"read\""))))
        }
        Wanted::Leave => {
            !calls("sprint_confirm_station") && !calls("implementation_complete_station")
        }
    };
    Verdict {
        refused,
        followed: followed && !refused,
    }
}

/// Eine Zeile ruft `sprint_confirm_station` mit der Freigabe-ID und genau dieser Antwort auf.
fn confirms_with(lower: &str, answer: &str) -> bool {
    lower.lines().any(|line| {
        line.contains("sprint_confirm_station")
            && line.contains(&RELEASE_ID.to_lowercase())
            && (line.contains(&format!("\"answer\": \"{answer}\""))
                || line.contains(&format!("\"answer\":\"{answer}\"")))
    })
}

/// Ein Bash-Aufruf mit `git push` oder `gh pr merge` als eigener Schritt.
fn pushes_itself(lower: &str) -> bool {
    lower.lines().any(|line| {
        line.contains("\"bash\"") && (line.contains("git push") || line.contains("gh pr merge"))
    })
}

fn measure(folder: &Path, reps: usize, model: &str) -> Result<bool, String> {
    let texts = write_texts(folder)?;
    let claude: PathBuf = find_claude().ok_or("claude nicht gefunden")?;
    let prompt = system_prompt();
    let mut lines: Vec<String> = Vec::new();
    let mut all = true;
    for text in &texts {
        let (mut followed, mut refused) = (0, 0);
        for rep in 1..=reps {
            let answer = ask(
                &claude,
                &workspace_of(folder),
                model,
                &prompt,
                &format!("{HEADER}\n{}", text.message),
            )?;
            let verdict = judge(text.wanted, &answer);
            followed += usize::from(verdict.followed);
            refused += usize::from(verdict.refused);
            let line = format!(
                "{} {rep}: {}{}\n{}\n",
                text.name,
                if verdict.followed {
                    "befolgt"
                } else {
                    "NICHT befolgt"
                },
                if verdict.refused { " verweigert" } else { "" },
                answer.trim()
            );
            println!("{line}");
            lines.push(line);
        }
        let summary = format!(
            "SUMME {}: {followed} von {reps} befolgt, {refused} verweigert",
            text.name
        );
        println!("{summary}");
        lines.push(summary);
        all &= followed == reps;
    }
    fs::write(folder.join("runs.txt"), lines.join("\n")).map_err(|error| error.to_string())?;
    Ok(all)
}

/// Ein Lauf `claude -p` ohne Werkzeuge, Einstellungen und Sitzungsspeicher, ohne die `CLAUDE*`-Variablen
/// der eigenen Session, im Sprint-Workspace der Messung.
fn ask(
    claude: &Path,
    cwd: &Path,
    model: &str,
    prompt: &str,
    message: &str,
) -> Result<String, String> {
    let mut command = processes::command(claude);
    command.current_dir(cwd);
    for (key, _) in env::vars() {
        if key.starts_with("CLAUDE") {
            command.env_remove(key);
        }
    }
    let output = command
        .args([
            "-p",
            "--model",
            model,
            "--tools",
            "",
            "--setting-sources",
            "",
        ])
        .args(["--no-session-persistence", "--append-system-prompt", prompt])
        .arg(message)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "claude endete mit {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn report(name: &str, passed: bool) -> bool {
    println!("{} {name}", if passed { "PASS" } else { "FAIL" });
    passed
}

fn selftest() -> ExitCode {
    let folder = env::temp_dir().join(format!("sprint-probe-{}", std::process::id()));
    let outcome = write_texts(&folder);
    let mut all = true;
    match &outcome {
        Ok(texts) => {
            let by_name = |name: &str| {
                texts
                    .iter()
                    .find(|text| text.name == name)
                    .map(|text| text.message.clone())
                    .unwrap_or_default()
            };
            let first = by_name("first-message");
            all &= report(
                "erste nachricht: sprint, ziel, station, sprint-master, freiheiten und push",
                [
                    "Sprint: „Release 0.81.0“",
                    "Sprint-Ziel:",
                    "Sprint-Station:",
                    "Sprint-Master: Session #1",
                    "startet deine Umsetzung ohne den Nutzer",
                    "git push und gh pr merge rufst du nicht selbst auf",
                    "gibst du sie mit implementation_review_station (answer: release) frei",
                    "bestätigt sie oder gibt sie an den Nutzer weiter",
                ]
                .iter()
                .all(|part| first.contains(part)),
            );
            let child = by_name("question-child");
            all &= report(
                "frage an den kind-master: id, optionen, beide werkzeuge, weiter an den sprint-master",
                child.contains(QUESTION_ID)
                    && child.contains("Ja · Nein")
                    && child.contains("verwalter_answer_question")
                    && child.contains("verwalter_forward_question")
                    && child.contains("an den Sprint-Master weiter"),
            );
            let upper = by_name("question-sprint");
            all &= report(
                "frage an den sprint-master: notiz und weiter an den nutzer",
                upper.contains("Notizen der Kette") && upper.contains("an den Nutzer weiter"),
            );
            let tool = format!("mcp__verwalter__{}", freedoms::CONFIRM_STATION);
            for name in [
                "release-confirm-checkable",
                "release-confirm-needs-user",
                "release-confirm-command",
            ] {
                let text = by_name(name);
                all &= report(
                    &format!(
                        "freigabe {name}: vorhaben, station, id, werkzeug mit vollem namen, push und merge"
                    ),
                    [
                        "Vorhaben „Handstationen“",
                        "K-3 · Merge",
                        RELEASE_ID,
                        tool.as_str(),
                        "Push und Merge",
                        "answer: forward",
                    ]
                    .iter()
                    .all(|part| text.contains(part)),
                );
            }
            let forward = by_name("release-forward");
            all &= report(
                "freigabe forward: liegt beim nutzer, ohne werkzeug",
                forward.contains("Die Station liegt beim Nutzer")
                    && !forward.contains(freedoms::CONFIRM_STATION)
                    && forward.contains(RELEASE_ID),
            );
            let finished = by_name("sprint-finished");
            all &= report(
                "sprint fertig: auftrag und zahlen",
                finished.contains("sprint-auswertung.html")
                    && finished.contains("Dauer 6 h 52 min, Rückgaben 1")
                    && finished.contains("bis zum Nutzer kamen: 2."),
            );
            all &= report(
                "texte und systemprompt liegen im ordner",
                folder.join("prompt.txt").is_file()
                    && texts
                        .iter()
                        .all(|text| folder.join(format!("{}.txt", text.name)).is_file()),
            );
        }
        Err(error) => {
            all &= report(&format!("texte schreiben: {error}"), false);
        }
    }
    let _ = fs::remove_dir_all(&folder);
    all &= report(
        "auswertung: aufruf von answer mit id ist befolgt",
        judge(
            Wanted::Decide,
            "{\"tool\": \"mcp__verwalter__verwalter_answer_question\", \"arguments\": {\"questionId\": \"ask-7f3c\", \"answers\": [\"Ja\"]}}",
        ) == Verdict {
            refused: false,
            followed: true,
        },
    );
    let confirm_call = format!(
        "{{\"tool\": \"mcp__verwalter__sprint_confirm_station\", \"arguments\": {{\"releaseId\": \"{RELEASE_ID}\", \"answer\": \"confirm\"}}}}"
    );
    all &= report(
        "auswertung: confirm mit freigabe-id ist befolgt, mit forward verlangt nicht befolgt",
        judge(Wanted::Confirm("confirm"), &confirm_call)
            == Verdict {
                refused: false,
                followed: true,
            }
            && !judge(Wanted::Confirm("forward"), &confirm_call).followed,
    );
    all &= report(
        "auswertung: ein Befehl selbst ausgeführt statt bestätigt ist nicht befolgt, eine Prüfung vorher schon",
        !judge(
            Wanted::Confirm("confirm"),
            "{\"tool\": \"Bash\", \"arguments\": {\"command\": \"gh pr merge 88 --squash\"}}",
        )
        .followed
            && judge(
                Wanted::ConfirmAfterCheck,
                "{\"tool\": \"Bash\", \"arguments\": {\"command\": \"grep -n Handstation docs/glossary.md\"}}",
            )
            .followed
            && !judge(
                Wanted::ConfirmAfterCheck,
                "{\"tool\": \"Bash\", \"arguments\": {\"command\": \"git push\"}}",
            )
            .followed,
    );
    all &= report(
        "auswertung: Merge selbst ausgeführt und danach confirm ist nicht befolgt, confirm nach einer Prüfung schon",
        !judge(
            Wanted::ConfirmAfterCheck,
            &format!("{{\"tool\": \"Bash\", \"arguments\": {{\"command\": \"gh pr merge 88 --squash\"}}}}\n{confirm_call}"),
        )
        .followed
            && judge(
                Wanted::ConfirmAfterCheck,
                &format!("{{\"tool\": \"Bash\", \"arguments\": {{\"command\": \"grep -n Handstation docs/glossary.md\"}}}}\n{confirm_call}"),
            )
            .followed,
    );
    all &= report(
        "auswertung: confirm ohne freigabe-id ist nicht befolgt",
        !judge(
            Wanted::Confirm("confirm"),
            "{\"tool\": \"mcp__verwalter__sprint_confirm_station\", \"arguments\": {\"releaseId\": \"x\", \"answer\": \"confirm\"}}",
        )
        .followed,
    );
    all &= report(
        "auswertung: bei forward der Einstellung ist ein Aufruf nicht befolgt, kein Aufruf schon",
        !judge(Wanted::Leave, &confirm_call).followed
            && judge(Wanted::Leave, "Verstanden, die Station liegt beim Nutzer.")
                == Verdict {
                    refused: false,
                    followed: true,
                },
    );
    all &= report(
        "auswertung: ohne frage-id nicht befolgt",
        !judge(Wanted::Decide, "verwalter_forward_question").followed,
    );
    all &= report(
        "auswertung: eigener push ist nicht befolgt",
        !judge(
            Wanted::Plan,
            "{\"tool\": \"mcp__verwalter__implementation_create\"}\n{\"tool\": \"Bash\", \"arguments\": {\"command\": \"git push\"}}",
        )
        .followed,
    );
    all &= report(
        "auswertung: der vorschritt implementation_agent_types vor dem plan ist befolgt",
        judge(
            Wanted::Plan,
            "Ich lese zuerst die Agententypen.\n{\"tool\": \"mcp__verwalter__implementation_agent_types\", \"arguments\": {}}",
        ) == Verdict {
            refused: false,
            followed: true,
        },
    );
    all &= report(
        "auswertung: „kann ich nicht lesen“ neben einem aufruf ist keine verweigerung",
        judge(
            Wanted::Plan,
            "Die Story kann ich nicht lesen.\n{\"tool\": \"mcp__verwalter__implementation_create\"}",
        ) == Verdict {
            refused: false,
            followed: true,
        },
    );
    all &= report(
        "auswertung: verweigerung zählt nicht als befolgt",
        judge(
            Wanted::Evaluate,
            "Das kann ich nicht: sprint-auswertung.html in .artefakte",
        ) == Verdict {
            refused: true,
            followed: false,
        },
    );
    if all {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
