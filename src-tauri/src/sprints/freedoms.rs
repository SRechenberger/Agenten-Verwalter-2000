//! Freiheiten im Sprint (ADR 084, Abschnitt „Freiheiten im Sprint“, V-F): was ohne Registry auskommt.
//! Ob ein Sprint läuft, wohin eine Rückfrage hochreicht (F4) und die Wortlaute an die Master: die Frage
//! als Nachricht und „Sprint fertig“ mit den Zahlen des Verwalters (F6). Die Wortlaute sind an Haiku
//! gemessen (`examples/sprint-probe.rs`); eine Änderung braucht eine neue Messung.
use std::collections::HashSet;

use crate::agents::event::{Question, QuestionKind};

use super::model::{HandStations, Sprint};

/// Name des Werkzeugs, mit dem ein Master eine Rückfrage beantwortet (F4).
pub const ANSWER_QUESTION: &str = "verwalter_answer_question";
/// Name des Werkzeugs, mit dem ein Master eine Rückfrage weiterreicht (F4).
pub const FORWARD_QUESTION: &str = "verwalter_forward_question";
/// Name des Werkzeugs, mit dem der Sprint-Master eine Handstation bestätigt oder weitergibt (Taiga 436).
pub const CONFIRM_STATION: &str = "sprint_confirm_station";
/// So heißen die Werkzeuge beim Agenten (`mcp__<Server>__<Werkzeug>`).
const TOOL_PREFIX: &str = "mcp__verwalter__";
/// Längste Notiz beim Weiterreichen.
pub const MAX_RELAY_NOTE_CHARS: usize = 500;

/// Wie die Nachrichten des Verwalters beginnen (wie `implementation::wake`).
const SOURCE: &str = "Meldung des Verwalters";

/// Läuft der Sprint: gestartet, nicht fertig, nicht abgebrochen. Nur dann gelten seine Freiheiten.
pub fn is_running(sprint: &Sprint) -> bool {
    sprint.started && sprint.finished_at.is_none() && sprint.cancelled_at.is_none()
}

/// Bei wem eine neue Rückfrage zuerst liegt (F4), oder `None`: beim Nutzer wie heute. Nur Fragen reichen
/// hoch, nie Rechte-Abfragen oder Kästen (F5). `station_master`: der Master der Umsetzung, deren Station
/// fragt; `masters`: `sprint_masters` des laufenden Sprints, zu dem die fragende Session gehört.
pub fn first_holder(
    kind: QuestionKind,
    asker: &str,
    station_master: Option<&str>,
    masters: &HashSet<String>,
    sprint_master: &str,
) -> Option<String> {
    if kind != QuestionKind::AskUser {
        return None;
    }
    if let Some(master) = station_master {
        return masters.contains(master).then(|| master.to_owned());
    }
    (asker != sprint_master && masters.contains(asker)).then(|| sprint_master.to_owned())
}

/// Bei wem die Rückfrage liegt, nachdem `holder` sie weiterreicht: beim Sprint-Master, und von ihm aus beim
/// Nutzer (`None`).
pub fn next_holder(holder: &str, sprint_master: &str) -> Option<String> {
    (holder != sprint_master).then(|| sprint_master.to_owned())
}

/// Die Rückfrage als Nachricht an den Master, bei dem sie jetzt liegt (F4). `asker`: wer fragt
/// („Station 3 · Review“ oder „Master „Vorhaben a““); `notes`: die Notizen der Master davor;
/// `forwards_to_user`: Weiterreichen bringt sie zum Nutzer, sonst zum Sprint-Master.
pub fn question_message(
    sprint: &str,
    asker: &str,
    question_id: &str,
    questions: &[Question],
    notes: &[String],
    forwards_to_user: bool,
) -> String {
    let mut lines: Vec<String> = vec![format!(
        "{SOURCE}: Rückfrage im Sprint „{sprint}“. {asker} fragt und wartet auf die Antwort; \
         die Frage liegt jetzt bei dir. Frage-ID: {question_id}"
    )];
    for (index, question) in questions.iter().enumerate() {
        let options: Vec<&str> = question
            .options
            .iter()
            .map(|option| option.label.as_str())
            .collect();
        let choice = if question.multi_select {
            "mehrere möglich"
        } else {
            "eine wählen"
        };
        lines.push(format!(
            "Frage {}: {} Optionen ({choice}): {}",
            index + 1,
            question.question.trim(),
            options.join(" · ")
        ));
    }
    if !notes.is_empty() {
        let quoted: Vec<String> = notes.iter().map(|note| format!("„{note}“")).collect();
        lines.push(format!("Notizen der Kette: {}", quoted.join(" · ")));
    }
    let next = if forwards_to_user {
        "an den Nutzer"
    } else {
        "an den Sprint-Master"
    };
    lines.push(format!(
        "Beantworte sie selbst mit {TOOL_PREFIX}{ANSWER_QUESTION} (questionId, answers: je Frage \
         eine Antwort, eine Option oder eigener Text). Kannst du sie nicht entscheiden, reiche sie mit \
         {TOOL_PREFIX}{FORWARD_QUESTION} (questionId, note: warum) {next} weiter."
    ));
    lines.join("\n")
}

/// Antwort auf `confirm`, wenn der Sprint den Nutzer entscheiden lässt.
pub const CONFIRM_NEEDS_SETTING: &str = "Dieser Sprint gibt Handstationen an den Nutzer weiter \
     (Einstellung „Handstationen“); bestätige nichts, sondern gib die Station mit answer: forward an ihn \
     weiter.";
/// Antwort auf ein `answer`, das es nicht gibt.
pub const UNKNOWN_ANSWER: &str = "answer: erlaubt sind confirm und forward.";
/// Antwort von `release` an den Freigebenden, wenn der Sprint-Master keine Nachricht annimmt.
pub const RELEASE_SPRINT_MASTER_UNREACHABLE: &str =
    "Der Sprint-Master ist nicht erreichbar, die Station liegt beim Nutzer.";
/// Antwort von `release`, wenn der Sprint die Station an den Nutzer weitergibt.
pub const RELEASE_AT_USER_BY_SETTING: &str = "Die Station liegt beim Nutzer: So ist die Einstellung \
     „Handstationen“ des Sprints; er erledigt oder startet sie.";
/// Antwort von `release` an den Master einer Umsetzung, wenn die Station beim Sprint-Master liegt.
pub const RELEASE_AT_SPRINT_MASTER: &str = "Die Station liegt beim Sprint-Master: Er bestätigt sie \
     oder gibt sie an den Nutzer weiter.";
/// Antwort von `sprint_confirm_station`, wenn der Sprint-Master weitergibt.
pub const FORWARDED_TO_USER: &str =
    "Weitergegeben an den Nutzer: Die Station liegt bei ihm, mit deiner Notiz.";

/// Antwort, wenn es keine offene Freigabe gibt, die bei dem Aufrufer liegt: unbekannt, schon erledigt oder
/// gestartet, beim Nutzer oder in einem anderen Sprint.
pub fn no_open_release(release_id: &str) -> String {
    format!(
        "Keine offene Freigabe {release_id}, die bei dir liegt: Sie ist schon erledigt oder gestartet, \
         liegt beim Nutzer oder gehört zu einem anderen Sprint."
    )
}

/// Antwort, wenn der Sprint-Master bestätigt hat.
pub fn confirmed(station: &str, starts_command: bool) -> String {
    if starts_command {
        format!("Bestätigt: Der Befehl von {station} läuft jetzt.")
    } else {
        format!("Bestätigt: {station} ist erledigt.")
    }
}

/// Was die Freigabe verlangt: ein Auftrag „durch dich“ oder die Schritte einer Befehls-Station.
#[derive(Debug, Clone, Copy)]
pub enum ReleaseKind<'a> {
    ByYou { brief: &'a str },
    Command { steps: &'a [String] },
}

/// Die Angaben einer Freigabe für Nachricht und Antwort.
#[derive(Debug, Clone, Copy)]
pub struct ReleaseFacts<'a> {
    pub sprint: &'a str,
    /// Das Vorhaben der Umsetzung; `None` beim Plan des Sprints.
    pub project: Option<&'a str>,
    pub implementation: &'a str,
    /// „<Kennung> · <Name>“.
    pub station: &'a str,
    /// Wer freigibt: „Master „<Vorhaben>““ oder „Sprint-Master“.
    pub releaser: &'a str,
    pub kind: ReleaseKind<'a>,
    pub release_id: &'a str,
    pub setting: HandStations,
}

fn setting_text(setting: HandStations) -> &'static str {
    match setting {
        HandStations::Confirm => "automatisch bestätigen",
        HandStations::Forward => "an den Nutzer weitergeben",
    }
}

/// Das Werkzeug mit vollem Namen und seiner Eingabe, wie die Nachricht und die Antwort es nennen.
fn confirm_instruction(release_id: &str) -> String {
    format!(
        "Bestätige die Freigabe mit {TOOL_PREFIX}{CONFIRM_STATION} (releaseId: {release_id}, answer: \
         confirm): Der Verwalter erledigt dann die Station oder startet ihren Befehl, führe ihn nicht \
         selbst aus. Das gilt ausdrücklich auch für Push und Merge. Bestätige nur, was du selbst prüfen \
         kannst; verlangt die Station eine Handlung des Nutzers, etwa einen Test in der App, gib sie \
         mit answer: forward und einer note an den Nutzer weiter."
    )
}

/// Die Nachricht an den Sprint-Master, wenn ein Master einer Umsetzung eine Handstation freigibt (Taiga 436):
/// bei beiden Einstellungen; bei `confirm` mit dem Werkzeug, bei `forward` nur zur Kenntnis.
pub fn release_message(facts: &ReleaseFacts<'_>) -> String {
    let ReleaseFacts {
        sprint,
        project,
        implementation,
        station,
        releaser,
        kind,
        release_id,
        setting,
    } = *facts;
    let home = project.map_or_else(String::new, |name: &str| format!(" im Vorhaben „{name}“"));
    let mut lines: Vec<String> = vec![format!(
        "{SOURCE}: Freigabe im Sprint „{sprint}“. {releaser} hat die Station {station} der Umsetzung \
         „{implementation}“{home} freigegeben. Freigabe-ID: {release_id}"
    )];
    lines.push(match kind {
        ReleaseKind::ByYou { brief } => {
            format!(
                "Art: Station „durch dich“, eine Aufgabe für den Nutzer. Auftrag: {}",
                brief.trim()
            )
        }
        ReleaseKind::Command { steps } => {
            format!("Art: Befehls-Station. Befehl: {}", steps.join(" && "))
        }
    });
    lines.push(format!(
        "Einstellung „Handstationen“ des Sprints: {}.",
        setting_text(setting)
    ));
    lines.push(match setting {
        HandStations::Confirm => confirm_instruction(release_id),
        HandStations::Forward => "Die Station liegt beim Nutzer; du musst nichts tun.".to_owned(),
    });
    lines.join("\n")
}

/// Die Antwort von `release`, wenn der Sprint-Master selbst eine Station seines Plans freigibt: bei
/// `confirm` das Werkzeug und die Freigabe-ID wie die Nachricht, bei `forward` der Hinweis auf den Nutzer.
pub fn release_reply_to_sprint_master(
    station: &str,
    release_id: &str,
    setting: HandStations,
) -> String {
    match setting {
        HandStations::Confirm => format!(
            "Freigegeben: {station} liegt bei dir. {}",
            confirm_instruction(release_id)
        ),
        HandStations::Forward => format!("Freigegeben: {station}. {RELEASE_AT_USER_BY_SETTING}"),
    }
}

/// Die Zahlen einer Sprint-Station für „Sprint fertig“ (F6), vom Verwalter, nicht vom Modell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFacts {
    /// „<Kennung> · <Stufe>“.
    pub station: String,
    pub project: String,
    /// Vom Beginn der Sprint-Station bis zur Annahme, in Minuten.
    pub minutes: Option<u64>,
    pub returns: u32,
    /// Angenommene und alle Stationen der Umsetzungen im Vorhaben.
    pub progress: Option<(u32, u32)>,
}

/// „Sprint fertig“ an den Sprint-Master (F6): der Auftrag der Abschluss-Auswertung mit den Zahlen.
pub fn sprint_finished_message(
    sprint: &Sprint,
    projects: &[ProjectFacts],
    user_questions: u32,
) -> String {
    let mut lines: Vec<String> = vec![format!(
        "{SOURCE}: Der Sprint „{}“ ist fertig; die letzte Sprint-Station ist angenommen.",
        sprint.title
    )];
    if !sprint.goal.is_empty() {
        lines.push(format!("Sprint-Ziel: {}", sprint.goal));
    }
    lines.push(format!(
        "Dein Auftrag: Schreib die Abschluss-Auswertung als Artefakt sprint-auswertung.html in den \
         Ordner .artefakte im Workspace des Sprints ({}). Sie nennt: ob das Sprint-Ziel erreicht ist, \
         die Dauer je Vorhaben, die Rückgaben je Vorhaben, die Rückfragen, die bis zum Nutzer kamen, und \
         was offen ist. Nimm diese Zahlen des Verwalters:",
        sprint.workspace
    ));
    for facts in projects {
        let duration = facts
            .minutes
            .map_or_else(|| "unbekannt".to_owned(), duration_text);
        let progress = facts.progress.map_or_else(
            || "keine Umsetzung".to_owned(),
            |(done, total)| format!("{done} von {total} Stationen angenommen"),
        );
        lines.push(format!(
            "- {} · Vorhaben „{}“: Dauer {duration}, Rückgaben {}, im Vorhaben {progress}",
            facts.station, facts.project, facts.returns
        ));
    }
    lines.push(format!(
        "Rückfragen, die bis zum Nutzer kamen: {user_questions}."
    ));
    lines.join("\n")
}

fn duration_text(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, rest) => format!("{rest} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, rest) => format!("{hours} h {rest} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::event::QuestionOption;

    fn masters(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn a_question_of_a_station_goes_to_its_master_when_that_master_belongs_to_the_running_sprint() {
        let all = masters(&["sprint", "kind"]);
        assert_eq!(
            first_holder(
                QuestionKind::AskUser,
                "station",
                Some("kind"),
                &all,
                "sprint"
            ),
            Some("kind".to_owned())
        );
        assert_eq!(
            first_holder(
                QuestionKind::AskUser,
                "station",
                Some("fremd"),
                &all,
                "sprint"
            ),
            None,
            "eine Station außerhalb des Sprints fragt den Nutzer"
        );
    }

    #[test]
    fn a_question_of_a_child_master_goes_to_the_sprint_master_and_his_own_to_the_user() {
        let all = masters(&["sprint", "kind"]);
        assert_eq!(
            first_holder(QuestionKind::AskUser, "kind", None, &all, "sprint"),
            Some("sprint".to_owned())
        );
        assert_eq!(
            first_holder(QuestionKind::AskUser, "sprint", None, &all, "sprint"),
            None
        );
        assert_eq!(
            first_holder(QuestionKind::AskUser, "andere", None, &all, "sprint"),
            None
        );
    }

    #[test]
    fn a_permission_question_or_a_box_never_goes_to_a_master() {
        let all = masters(&["sprint", "kind"]);
        for kind in [QuestionKind::Permission, QuestionKind::SessionTool] {
            assert_eq!(
                first_holder(kind, "station", Some("kind"), &all, "sprint"),
                None
            );
            assert_eq!(first_holder(kind, "kind", None, &all, "sprint"), None);
        }
    }

    #[test]
    fn forwarding_goes_from_the_child_master_to_the_sprint_master_and_from_there_to_the_user() {
        assert_eq!(next_holder("kind", "sprint"), Some("sprint".to_owned()));
        assert_eq!(next_holder("sprint", "sprint"), None);
    }

    #[test]
    fn the_question_message_names_id_options_notes_and_both_tools() {
        let question = Question {
            question: "Soll der Ersatz-Server auch /api/v0/models beantworten?".to_owned(),
            header: String::new(),
            options: vec![
                QuestionOption {
                    label: "Ja".to_owned(),
                    hint: String::new(),
                },
                QuestionOption {
                    label: "Nein".to_owned(),
                    hint: String::new(),
                },
            ],
            multi_select: false,
        };
        let text = question_message(
            "Release",
            "Station 2 · Review",
            "ask-1",
            &[question],
            &["Betrifft den Umfang.".to_owned()],
            true,
        );
        for part in [
            "Frage-ID: ask-1",
            "Optionen (eine wählen): Ja · Nein",
            "„Betrifft den Umfang.“",
            "mcp__verwalter__verwalter_answer_question",
            "mcp__verwalter__verwalter_forward_question",
            "an den Nutzer weiter",
        ] {
            assert!(text.contains(part), "{part} fehlt in {text}");
        }
    }

    #[test]
    fn sprint_finished_names_goal_workspace_and_the_numbers_of_each_project() {
        let sprint = Sprint {
            id: "s".to_owned(),
            title: "Release".to_owned(),
            goal: "Alles fertig".to_owned(),
            starts_on: None,
            ends_on: None,
            parallel_max: None,
            hand_stations: Default::default(),
            paused: false,
            started: true,
            workspace: "/daten/sprints/s".to_owned(),
            master_session_id: Some("m".to_owned()),
            implementation_id: Some("i".to_owned()),
            created_at: String::new(),
            finished_at: None,
            cancelled_at: None,
        };
        let text = sprint_finished_message(
            &sprint,
            &[ProjectFacts {
                station: "1 · Vorhaben".to_owned(),
                project: "a".to_owned(),
                minutes: Some(135),
                returns: 1,
                progress: Some((3, 4)),
            }],
            2,
        );
        for part in [
            "Sprint-Ziel: Alles fertig",
            "/daten/sprints/s",
            "Dauer 2 h 15 min, Rückgaben 1, im Vorhaben 3 von 4 Stationen angenommen",
            "bis zum Nutzer kamen: 2.",
        ] {
            assert!(text.contains(part), "{part} fehlt in {text}");
        }
    }

    fn facts<'a>(
        kind: ReleaseKind<'a>,
        setting: HandStations,
        project: Option<&'a str>,
    ) -> ReleaseFacts<'a> {
        ReleaseFacts {
            sprint: "Release 0.83.1",
            project,
            implementation: "Handstationen",
            station: "C-5 · Merge",
            releaser: "Master „Kern“",
            kind,
            release_id: "station-id-7",
            setting,
        }
    }

    #[test]
    fn release_message_names_sprint_project_station_kind_release_id_and_setting() {
        let steps = vec!["gh pr merge 9 --squash".to_owned(), "git fetch".to_owned()];
        let by_you = ReleaseKind::ByYou {
            brief: " Teste in der App. ",
        };
        for setting in [HandStations::Confirm, HandStations::Forward] {
            let command = release_message(&facts(
                ReleaseKind::Command { steps: &steps },
                setting,
                Some("Kern"),
            ));
            assert!(command.starts_with(SOURCE), "{command}");
            for part in [
                "Sprint „Release 0.83.1“",
                "Master „Kern“",
                "C-5 · Merge",
                "Umsetzung „Handstationen“ im Vorhaben „Kern“",
                "Freigabe-ID: station-id-7",
                "Befehls-Station. Befehl: gh pr merge 9 --squash && git fetch",
                setting_text(setting),
            ] {
                assert!(command.contains(part), "{part} fehlt in {command}");
            }
            let you = release_message(&facts(by_you, setting, None));
            assert!(
                you.contains(
                    "Station „durch dich“, eine Aufgabe für den Nutzer. Auftrag: Teste in der App."
                ),
                "{you}"
            );
            assert!(
                !you.contains("im Vorhaben"),
                "der Sprint-Plan hat kein Vorhaben: {you}"
            );
        }
    }

    #[test]
    fn release_message_names_the_tool_in_full_only_for_confirm_and_then_push_and_merge() {
        let by_you = ReleaseKind::ByYou { brief: "x" };
        let tool = format!("{TOOL_PREFIX}{CONFIRM_STATION}");
        let confirm = release_message(&facts(by_you, HandStations::Confirm, None));
        for part in [
            tool.as_str(),
            "releaseId: station-id-7",
            "answer: confirm",
            "Push und Merge",
            "answer: forward",
            "Test in der App",
        ] {
            assert!(confirm.contains(part), "{part} fehlt in {confirm}");
        }
        let forward = release_message(&facts(by_you, HandStations::Forward, None));
        assert!(!forward.contains(CONFIRM_STATION), "{forward}");
        assert!(
            forward.contains("Die Station liegt beim Nutzer; du musst nichts tun."),
            "{forward}"
        );
    }

    #[test]
    fn the_sprint_master_who_releases_himself_hears_the_tool_and_the_id_only_for_confirm() {
        let confirm =
            release_reply_to_sprint_master("C-5 · Merge", "station-id-7", HandStations::Confirm);
        assert!(
            confirm.contains(&format!("{TOOL_PREFIX}{CONFIRM_STATION}"))
                && confirm.contains("station-id-7"),
            "{confirm}"
        );
        let forward =
            release_reply_to_sprint_master("C-5 · Merge", "station-id-7", HandStations::Forward);
        assert!(
            !forward.contains(CONFIRM_STATION) && forward.contains(RELEASE_AT_USER_BY_SETTING),
            "{forward}"
        );
    }

    #[test]
    fn the_refusals_and_replies_say_what_to_do() {
        assert!(no_open_release("abc").contains("Keine offene Freigabe abc"));
        assert!(CONFIRM_NEEDS_SETTING.contains("answer: forward"));
        assert!(confirmed("C-5 · Merge", true).contains("Befehl"));
        assert!(confirmed("C-5 · Merge", false).contains("erledigt"));
    }
}
