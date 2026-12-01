//! Sessions und Umsetzungen ohne Vorhaben (ADR 084) bleiben beim Host: Ein Gast sieht sie in keiner Liste,
//! und eine ID ohne Vorhaben lehnt der Gast-Zugang ab.
use super::*;

const PROJECT: &str = "project";

/// Ein Host mit einer Session im Vorhaben und einer eines Sprints, die kein Vorhaben hat.
struct Stub;

impl Host for Stub {
    fn project_of(&self, target: &TargetId) -> Option<String> {
        match (target.kind, target.value.as_str()) {
            (IdKind::Session, "own-session") | (IdKind::Project, PROJECT) => {
                Some(PROJECT.to_owned())
            }
            // Wie `project_of` der Registry für eine Session eines Sprints.
            _ => None,
        }
    }

    fn project(&self, _: &str) -> Result<Value, CommandError> {
        Ok(Value::Null)
    }

    fn projects_changed(&self, _: &[String]) {}

    fn list(&self, command: &str) -> Result<Vec<Value>, CommandError> {
        Ok(match command {
            "session_list" => vec![
                json!({ "id": "own-session", "projectId": PROJECT, "sprintId": null }),
                json!({ "id": "sprint-master", "projectId": null, "sprintId": "sprint" }),
            ],
            "implementation_list" => vec![
                json!({ "id": "own-plan", "projectId": PROJECT, "sprintId": null }),
                json!({ "id": "sprint-plan", "projectId": null, "sprintId": "sprint" }),
            ],
            _ => Vec::new(),
        })
    }

    fn dashboard_snapshot(&self) -> Result<Snapshot, CommandError> {
        Err(CommandError::Internal("nicht gebraucht".to_owned()))
    }

    fn agent_queue(&self) -> AgentQueue {
        AgentQueue::default()
    }

    fn inbox_list(&self) -> Result<Vec<WaitingMessage>, CommandError> {
        Ok(Vec::new())
    }

    fn invoke(&self, _: &str, _: Value) -> Result<Value, CommandError> {
        Ok(Value::Null)
    }

    fn artifacts_dir(&self, _: &str) -> Result<PathBuf, CommandError> {
        Ok(std::env::temp_dir())
    }

    fn workspace(&self, _: &str) -> Result<PathBuf, CommandError> {
        Ok(std::env::temp_dir())
    }
}

fn device() -> DeviceRef {
    DeviceRef {
        id: "a".to_owned(),
        name: "Gerät a".to_owned(),
    }
}

/// `PROJECT` ist freigegeben und wird von Gerät `a` gesteuert.
fn held_by_a() -> RemoteControl {
    let control = RemoteControl::default();
    control.with(|control| {
        control.share(PROJECT);
        control.take(PROJECT, device()).expect("freigegeben");
    });
    control
}

fn ids(items: &[Value]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect()
}

#[test]
fn a_guest_sees_no_session_and_no_implementation_without_project() {
    let control = held_by_a();
    for (command, own) in [
        ("session_list", "own-session"),
        ("implementation_list", "own-plan"),
    ] {
        let items = Stub.list(command).expect("Liste");
        let shown = filter_list(&Stub, &control, &device(), command, items);
        assert_eq!(ids(&shown), [own], "{command}");
    }
}

#[test]
fn the_guest_access_refuses_a_session_id_without_project() {
    let control = held_by_a();
    let own = answer(
        &Stub,
        &control,
        &device(),
        "scratchpad_list",
        json!({ "sessionId": "own-session" }),
    );
    assert!(own.is_ok(), "{own:?}");
    for command in ["scratchpad_list", "chat_send"] {
        let refused = answer(
            &Stub,
            &control,
            &device(),
            command,
            json!({ "sessionId": "sprint-master", "text": "Hallo" }),
        );
        assert!(refused.is_err(), "{command}: {refused:?}");
    }
}
