//! JSON protocol shared by Leptos, Loco and the OpenAPI generator.
//! All IDs are UUID strings. Dates are YYYY-MM-DD, instants are RFC 3339 UTC.
use serde::{Deserialize, Serialize};

macro_rules! model {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(feature="schema", derive(schemars::JsonSchema))]
        pub struct $name { $(pub $field: $ty),* }
    };
}

model!(Problem {
    code: String,
    message: String
});
model!(OkResult { ok: bool });
model!(IdResult { id: String });
model!(Version { version: i64 });
model!(Credentials {
    email: String,
    password: String
});
model!(Registration {
    email: String,
    password: String,
    name: String,
    invitation: String,
    timezone: String
});
model!(EmailInput { email: String });
model!(Code { token: String });
model!(Reset {
    token: String,
    password: String
});
model!(PasswordChange {
    current_password: String,
    new_password: String
});
model!(Confirm { password: String });
model!(Profile {
    id:String, email:String, name:String, timezone:String, theme:String, week_start:i32,
    notifications:bool, onboarded:bool, avatar_url:Option<String>, version:i64
});
model!(Preferences {
    name: String,
    timezone: String,
    theme: String,
    week_start: i32,
    notifications: bool,
    onboarded: bool,
    version: i64
});
model!(Login {
    user:Profile, bearer:Option<String>
});
model!(Device {
    id: String,
    name: String,
    created_at: String,
    last_seen_at: String,
    current: bool
});
model!(Devices { items:Vec<Device> });
model!(FeedbackInput {
    category: String,
    body: String
});
model!(Person { id:String, name:String, avatar_url:Option<String> });
model!(Project {
    id:String, name:String, color:String, owner_id:String, members:Vec<Person>, version:i64
});
model!(Projects { items:Vec<Project>, invites_left:i32 });
model!(ProjectInput { name:String, color:String, version:Option<i64> });
model!(MemberInput { user_id: String });
model!(Invitation {
    id: String,
    project_id: String,
    project_name: String,
    email: String,
    expires_at: String
});
model!(Invitations { items:Vec<Invitation> });
// Old servers and locally recovered drafts may lack workflow fields.
// An omitted in_progress on edit preserves the current open task's state.
model!(Task {
    id:String, title:String, notes:String, completed:bool, project_id:Option<String>,
    assignee_id:Option<String>, parent_id:Option<String>, labels:Vec<String>, priority:i32,
    scheduled_on:Option<String>, due_on:Option<String>, reminder_at:Option<String>,
    recurrence:String, version:i64, completed_at:Option<String>, created_by:String,
    in_progress:Option<bool>, created_at:Option<String>
});
model!(TaskInput {
    title:String, notes:String, completed:bool, project_id:Option<String>,
    assignee_id:Option<String>, parent_id:Option<String>, labels:Vec<String>, priority:i32,
    scheduled_on:Option<String>, due_on:Option<String>, reminder_at:Option<String>,
    recurrence:String, version:Option<i64>, in_progress:Option<bool>
});
model!(Tasks { items:Vec<Task>, next_cursor:Option<String> });
model!(TaskRef {
    id: String,
    version: i64
});
model!(BulkTasks {tasks:Vec<TaskRef>,completed:bool});
model!(Comment {
    id: String,
    author: Person,
    body: String,
    created_at: String
});
model!(Comments {items:Vec<Comment>});
model!(TextInput { body: String });

model!(FocusPreset {
    name: String,
    work_seconds: i32,
    short_seconds: i32,
    long_seconds: i32,
    interval: i32
});
model!(FocusSettings {presets:Vec<FocusPreset>, selected:i32, version:i64});
model!(FocusSession {
    id:String, task_id:Option<String>, kind:String, status:String, duration_seconds:i32,
    remaining_seconds:i32, started_at:String, ends_at:Option<String>, version:i64
});
model!(Focus { session:Option<FocusSession>, settings:FocusSettings, server_time:String, cycle:i32 });
model!(FocusStart {task_id:Option<String>,kind:String,request_id:String});
model!(FocusAction {
    action: String,
    version: i64
});
model!(FocusHistory {items:Vec<FocusSession>,next_cursor:Option<String>});

model!(Entry {id:String,body:String,tags:Vec<String>,created_at:String,updated_at:String,version:i64});
model!(Entries {items:Vec<Entry>,next_cursor:Option<String>});
model!(EntryInput {body:String,tags:Vec<String>,version:Option<i64>});
mod journal;
pub use journal::*;

model!(Mood {
    date: String,
    score: i32
});
model!(DaySummary {date:String,completed:i64,focus_seconds:i64,sessions:i64,mood:Option<i32>});
model!(Insights {days:Vec<DaySummary>});
