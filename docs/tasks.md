# Tasks

Open **Tasks** for your personal work and projects. Each new session starts in **List** with all open tasks you can access. Change the layout to see the same work by status or on a calendar. Edits appear in all three layouts and sync to other signed-in devices.

| Preview | List | Board | Calendar |
| --- | --- | --- | --- |
| Web | [Light](images/tasks-list-light.png) | [Dark](images/tasks-board-dark.png) | [Light](images/tasks-calendar-light.png) |
| Mac | [Dark](../apps/apple/Review/List-dark.png) | [Light](../apps/apple/Review/Board-light.png) | [Dark](../apps/apple/Review/Calendar-dark.png) |

## Choose a layout

| Layout | What to try |
| --- | --- |
| **List** | Start with Overdue, Today, Upcoming and No date. Collapse a section, change the sort order or group by project, status, priority or assignee. |
| **Board** | Drag a card between To do, In progress and Done, or change its status in the editor. Reveal completed tasks to reopen one. |
| **Calendar** | Switch between month and week. Pick a day to add work or drag a task from No date to schedule it. Use your profile to set the first day of the week. |

Use the project selector to see only **Personal** tasks or a single project's tasks. From there, create or manage projects and invite teammates. Check the destination when creating a task. A personal task stays private and a project task is visible to all members of that project. The destination is fixed once saved.

Search matches task titles, notes and labels within the active filters. For example, choose a project, filter by assignee, then search for a label. If a task seems to be missing, clear the filters, check the date range and include completed tasks. A task may leave a filtered view when you change its status or date.

**Quick capture** starts a personal task without a date. To add a task directly to a project, select the project and type in the field above the list. Press Return to save. The field keeps a separate draft for each project. Comments are available on shared tasks.

In [Journal](journal.md), **Create task** copies just the checkbox text into a separate personal task. Checking off either item leaves the other unchanged.

## Dates and deadlines

The scheduled date is when you plan to work. The due date is the deadline. If you plan to edit an interview on Wednesday and need it by Friday, the task appears once on Wednesday with a Friday deadline. With only a deadline it appears on Friday. If you miss the planned day, the open task moves into Overdue in List.

Dragging in Calendar changes the scheduled date. It keeps your deadline and any reminder. To move work beyond a deadline, review the dates in the task editor. The saved schedule must be on or before the deadline.

The app uses the time zone in your profile to decide when today begins. **Daily tools** combines the focus timer, daily progress and mood check-in. Filtering the task list leaves your daily totals unchanged.

## Sync and recovery

You need a connection to save changes. Recover unsent text on the same device and review the destination before saving. If another person changes the task first, keep a copy of your edits and reload the latest version. Signing out or losing account access clears local drafts.

Completing recurring work creates one new task in To do. Reopening and completing the old task again does not create another copy.

## Developer notes

Apply the additive task migration before upgrading the API. It adds `in_progress` with a default of false. Existing open tasks remain in To do and completed tasks stay Done. Upgrade API writers before enabling the new clients. Keep the new API and migration in place during a client rollback. Dropping the column discards progress.

| State | `completed` | `in_progress` |
| --- | --- | --- |
| To do | false | false |
| In progress | false | true |
| Done | true | false |

The server sets `created_at`, completion time and version. A legacy edit without `in_progress` preserves an open task's progress. Completion clears progress. A reopen defaults to To do unless the client explicitly requests In progress. Retry a stale edit only after reviewing the current version.

The [shared fixture](../contracts/fixtures/tasks-v1.json) covers both clients. Dates sort earliest first with missing dates last. Priority sorts from urgent to low with unset last. Creation sorts newest first. Break ties by lowercase title and then ID. Run the [local checks](v2.md#local-tools) to exercise cookie and bearer sessions against PostgreSQL.
