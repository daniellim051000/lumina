use lumina_contracts::{Task, TaskInput};
use serde_json::{Value, json};

fn prior_task() -> Value {
    json!({
        "id": "0198dec6-96d3-7865-ae7e-7a814c049b6a",
        "created_by": "0198dec6-98e7-779c-aabf-830131eca7d9",
        "title": "Return microphone",
        "notes": "Bring the case",
        "completed": false,
        "labels": ["Errands"],
        "priority": 2,
        "recurrence": "none",
        "scheduled_on": "2026-12-30",
        "version": 3
    })
}

#[test]
fn reads_old_servers_and_distinguishes_unspecified_progress_from_to_do() {
    let mut old = prior_task();
    let task: Task = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(task.created_at, None);
    assert_eq!(task.in_progress, None);
    for progress in [None, Some(false), Some(true)] {
        if let Some(value) = progress {
            old["in_progress"] = json!(value);
        }
        let draft: TaskInput = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(draft.version, Some(3));
        assert_eq!(draft.in_progress, progress);
        let restored =
            serde_json::from_slice::<TaskInput>(&serde_json::to_vec(&draft).unwrap()).unwrap();
        assert_eq!(restored, draft);
    }
}

#[test]
fn replacement_input_does_not_send_server_owned_timestamps_or_identity() {
    let mut task = prior_task();
    task["created_at"] = json!("2026-12-20T17:55:22Z");
    task["in_progress"] = json!(true);
    let task: Task = serde_json::from_value(task).unwrap();
    assert_eq!(task.created_at.as_deref(), Some("2026-12-20T17:55:22Z"));
    let input: TaskInput = serde_json::from_value(serde_json::to_value(task).unwrap()).unwrap();
    let outgoing = serde_json::to_value(input).unwrap();
    for field in ["id", "created_by", "created_at", "completed_at"] {
        assert!(outgoing.get(field).is_none());
    }
    assert_eq!(outgoing["in_progress"], true);
    assert_eq!(outgoing["version"], 3);
}
