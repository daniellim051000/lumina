//! Run against a dedicated local TEST_DATABASE_URL with no outbox worker:
//! cargo test --locked --workspace --all-features --test task_journey -- --ignored
#[path = "task_journey/http.rs"]
mod http;

use chrono::DateTime;
use http::{Api, Session, ok, rejected};
use lumina_contracts::{Project, Task, TaskInput};
use reqwest::Method;
use serde_json::{Value, json};

#[track_caller]
fn workflow(task: &Task, completed: bool, in_progress: bool) {
    assert_eq!(task.completed, completed);
    assert_eq!(task.completed_at.is_some(), completed);
    assert_eq!(
        task.in_progress,
        Some(in_progress),
        "unexpected in_progress for {}",
        task.title
    );
    DateTime::parse_from_rfc3339(task.created_at.as_deref().expect("missing created_at")).unwrap();
}

fn draft(title: &str) -> Value {
    json!({
        "title":title, "notes":"", "priority":2, "labels":["planning"],
        "completed":false, "in_progress":false, "recurrence":"none"
    })
}

fn reminder(task: &Task, expected: &str) {
    assert_eq!(
        DateTime::parse_from_rfc3339(task.reminder_at.as_deref().unwrap()).unwrap(),
        DateTime::parse_from_rfc3339(expected).unwrap()
    );
}

// Send the editable fields and version from the client's last snapshot.
fn edit(task: &Task, changes: Value) -> Value {
    let input: TaskInput = serde_json::from_value(json!(task)).unwrap();
    let mut body = json!(input);
    body.as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    body
}

async fn save(session: &Session<'_>, task: &Task, body: Value) -> Task {
    let updated: Task = ok(session.put(&task.id, body)).await.json().await.unwrap();
    assert_eq!(updated.id, task.id);
    assert_eq!(updated.version, task.version + 1);
    assert_eq!(updated.created_at, task.created_at);
    updated
}

#[tokio::test]
#[ignore = "starts a Loco test server with a dedicated local PostgreSQL database"]
async fn web_and_mac_share_the_task_lifecycle() {
    let api = Api::start().await;
    let owner = api.register(None).await;
    let web = api.web(&owner).await;
    let owner_mac = api.mac(&owner).await;
    let project: Project = ok(web.post("/projects", json!({"name":"Release", "color":"#007D73"})))
        .await
        .json()
        .await
        .unwrap();
    let member = api.register(Some((&web, &project.id))).await;
    let mac = api.mac(&member).await;
    mac.accept().await;

    let mut input = draft("Weekly review");
    input["project_id"] = json!(project.id);
    input["assignee_id"] = json!(mac.user.id);
    input["scheduled_on"] = json!("2032-01-26");
    input["due_on"] = json!("2032-01-30");
    input["reminder_at"] = json!("2032-01-28T04:00:00Z");
    input["recurrence"] = json!("weekly");
    rejected(web.request(Method::POST, "/tasks").json(&input), 403).await;
    let mut events = mac.events().await;
    let task: Task = ok(web.post("/tasks", input)).await.json().await.unwrap();
    events.refresh().await;
    drop(events);
    assert_eq!(mac.tasks().await, std::slice::from_ref(&task));
    assert_eq!(task.created_by, web.user.id);
    assert_eq!(task.project_id.as_ref(), Some(&project.id));
    assert_eq!(task.assignee_id.as_ref(), Some(&mac.user.id));
    workflow(&task, false, false);

    let mut events = web.events().await;
    let started = save(&mac, &task, edit(&task, json!({"in_progress":true}))).await;
    events.refresh().await;
    drop(events);
    assert_eq!(web.task(&task.id).await, started);
    workflow(&started, false, true);

    // Older clients can reschedule without resetting progress.
    let mut schedule = edit(&started, json!({"scheduled_on":"2032-01-28"}));
    schedule.as_object_mut().unwrap().remove("in_progress");
    let moved = save(&web, &started, schedule).await;
    assert_eq!(mac.task(&task.id).await, moved);
    assert_eq!(moved.scheduled_on.as_deref(), Some("2032-01-28"));
    assert_eq!(moved.due_on.as_deref(), Some("2032-01-30"));
    assert_eq!(moved.reminder_at, task.reminder_at);
    reminder(&moved, "2032-01-28T04:00:00Z");
    workflow(&moved, false, true);
    let invalid = edit(&moved, json!({"scheduled_on":"2032-01-31"}));
    rejected(mac.put(&task.id, invalid), 422).await;
    assert_eq!(web.task(&task.id).await, moved);

    let todo = save(&mac, &moved, edit(&moved, json!({"in_progress":false}))).await;
    workflow(&todo, false, false);
    assert_eq!(web.task(&task.id).await, todo);
    let completed = concurrent_completion(&web, &mac, &todo).await;
    let original = recurrence(&web, &mac, &completed).await;
    let shared = bulk(&web, &mac, &original).await;
    privacy(&web, &owner_mac, &mac, &shared, &project.id).await;

    // Membership has been removed. Each account can now delete its own fixtures.
    ok(mac.post("/me/delete", json!({"password":member.password}))).await;
    ok(web.post("/me/delete", json!({"password":owner.password}))).await;
}

async fn concurrent_completion(web: &Session<'_>, mac: &Session<'_>, task: &Task) -> Task {
    // Completion wins over a conflicting progress flag. Both writers use the same version.
    let finish = |notes| {
        edit(
            task,
            json!({"notes":notes,"completed":true,"in_progress":true}),
        )
    };
    let (browser, native) = tokio::join!(
        web.put(&task.id, finish("Web")).send(),
        mac.put(&task.id, finish("Mac")).send()
    );
    let (browser, native) = (browser.unwrap(), native.unwrap());
    let (winner, notes) = match (browser.status().as_u16(), native.status().as_u16()) {
        (200, 409) => (browser, "Web"),
        (409, 200) => (native, "Mac"),
        statuses => panic!("expected one successful edit and one stale version, got {statuses:?}"),
    };
    let completed: Task = winner.json().await.unwrap();
    assert_eq!(completed.notes, notes);
    assert_eq!(completed.version, task.version + 1);
    assert_eq!(completed.recurrence, "none");
    workflow(&completed, true, false);
    assert_eq!(web.task(&task.id).await, completed);
    assert_eq!(mac.task(&task.id).await, completed);
    completed
}

async fn recurrence(web: &Session<'_>, mac: &Session<'_>, completed: &Task) -> Task {
    let tasks = mac.tasks().await;
    assert_eq!(tasks.len(), 2);
    let next = tasks.iter().find(|t| t.id != completed.id).unwrap();
    workflow(next, false, false);
    assert_eq!(next.title, completed.title);
    assert_eq!(next.notes, completed.notes);
    assert_eq!(next.project_id, completed.project_id);
    assert_eq!(next.assignee_id, completed.assignee_id);
    assert_eq!(next.recurrence, "weekly");
    assert_eq!(next.scheduled_on.as_deref(), Some("2032-02-04"));
    assert_eq!(next.due_on.as_deref(), Some("2032-02-06"));
    reminder(next, "2032-02-04T04:00:00Z");

    let mut reopen = edit(completed, json!({"completed":false}));
    reopen.as_object_mut().unwrap().remove("in_progress");
    let todo = save(web, completed, reopen).await;
    workflow(&todo, false, false);
    let done = save(mac, &todo, edit(&todo, json!({"completed":true}))).await;
    workflow(&done, true, false);
    let start = edit(&done, json!({"completed":false,"in_progress":true}));
    let active = save(web, &done, start).await;
    workflow(&active, false, true);
    assert_eq!(
        mac.tasks().await.len(),
        2,
        "duplicate recurrence on re-completion"
    );
    assert_eq!(web.task(&next.id).await, *next);
    active
}

async fn bulk(web: &Session<'_>, mac: &Session<'_>, original: &Task) -> Task {
    let mut input = draft("Publish notes");
    input["project_id"] = json!(original.project_id);
    input["in_progress"] = json!(true);
    let previous: Task = ok(mac.post("/tasks", input)).await.json().await.unwrap();
    workflow(&previous, false, true);
    let second = save(mac, &previous, edit(&previous, json!({"notes":"Ready"}))).await;
    workflow(&second, false, true);
    let batch = |a: &Task, b: &Task, completed: bool| {
        json!({
            "tasks":[{"id":a.id,"version":a.version},{"id":b.id,"version":b.version}],
            "completed":completed
        })
    };
    rejected(
        web.post("/tasks/bulk", batch(original, &previous, true)),
        409,
    )
    .await;
    assert_eq!(mac.task(&original.id).await, *original);
    assert_eq!(mac.task(&second.id).await, second);

    ok(web.post("/tasks/bulk", batch(original, &second, true))).await;
    let first_done = mac.task(&original.id).await;
    let second_done = mac.task(&second.id).await;
    workflow(&first_done, true, false);
    workflow(&second_done, true, false);
    assert_eq!(first_done.version, original.version + 1);
    assert_eq!(second_done.version, second.version + 1);
    ok(mac.post("/tasks/bulk", batch(&first_done, &second_done, false))).await;
    workflow(&web.task(&original.id).await, false, false);
    let shared = web.task(&second.id).await;
    workflow(&shared, false, false);
    assert_eq!(web.tasks().await.len(), 3);
    shared
}

async fn privacy(
    web: &Session<'_>,
    owner_mac: &Session<'_>,
    mac: &Session<'_>,
    shared: &Task,
    project: &str,
) {
    let private: Task = ok(owner_mac.post("/tasks", draft("Personal notes")))
        .await
        .json()
        .await
        .unwrap();
    assert!(private.project_id.is_none());
    assert_eq!(web.task(&private.id).await, private);
    assert!(mac.tasks().await.iter().all(|t| t.id != private.id));
    rejected(
        mac.put(&private.id, edit(&private, json!({"completed":true}))),
        404,
    )
    .await;
    rejected(
        web.put(&private.id, edit(&private, json!({"project_id":project}))),
        422,
    )
    .await;
    rejected(
        mac.put(&shared.id, edit(shared, json!({"project_id":null}))),
        422,
    )
    .await;
    assert_eq!(owner_mac.task(&private.id).await, private);
    assert_eq!(mac.task(&shared.id).await, *shared);

    // A removed member loses access even to a project task they created.
    let mut events = mac.events().await;
    let path = format!("/projects/{project}/members/{}", mac.user.id);
    ok(web.request(Method::DELETE, &path).header("X-Lumina", "1")).await;
    events.refresh().await;
    drop(events);
    assert!(mac.tasks().await.is_empty());
    let mut input = draft("After removal");
    input["project_id"] = json!(project);
    rejected(mac.post("/tasks", input), 404).await;
    rejected(
        mac.put(&shared.id, edit(shared, json!({"in_progress":true}))),
        404,
    )
    .await;
    let batch = json!({"tasks":[{"id":shared.id,"version":shared.version}],"completed":true});
    rejected(mac.post("/tasks/bulk", batch), 404).await;
    assert_eq!(web.task(&shared.id).await, *shared);
}
