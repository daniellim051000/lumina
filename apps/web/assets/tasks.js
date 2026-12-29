import { state, request, refresh, navigate, notify } from "./service.js";
import {
  dialog,
  field,
  form,
  submit,
  details,
  values,
  el,
  button,
  draft,
  reloadDraft,
  fail,
  menu,
  confirmAction,
} from "./dialog.js";

const nullable = (v) => v || null;
const csv = (v) =>
  v
    .split(",")
    .map((x) => x.trim())
    .filter(Boolean);
const current = () =>
  document.querySelector("nav button.selected")?.dataset.nav;
const localTime = (v) =>
  v
    ? new Date(Date.parse(v) - new Date(v).getTimezoneOffset() * 60000)
        .toISOString()
        .slice(0, 16)
    : "";
export function taskInput(task) {
  const {
    title,
    notes,
    completed,
    project_id,
    assignee_id,
    parent_id,
    labels,
    priority,
    scheduled_on,
    due_on,
    reminder_at,
    recurrence,
    version,
  } = task;
  return {
    title,
    notes,
    completed,
    project_id,
    assignee_id,
    parent_id,
    labels,
    priority,
    scheduled_on,
    due_on,
    reminder_at,
    recurrence,
    version,
  };
}
export function editTask(id, parent) {
  const original = state.tasks.find((t) => t.id === id);
  const inherited = state.tasks.find((t) => t.id === parent);
  const project =
    original || inherited
      ? (original || inherited).project_id
      : state.projects.find((p) => p.id === current())?.id;
  const cache = draft("task." + (id || (parent ? "child." + parent : "new"))),
    saved = cache.read();
  if (id && !original) throw Error("That task is no longer available.");
  const base = original || {
    title: "",
    notes: "",
    labels: [],
    completed: false,
    recurrence: "none",
    priority: 0,
    scheduled_on: inherited?.scheduled_on ?? defaultDate(current()),
    parent_id: parent || null,
    project_id: project,
  };
  const t = { ...base, ...saved };
  if (!id && !parent && !saved)
    t.title = document.querySelector("#quick-add input")?.value || "";
  const d = dialog(id ? "Edit task" : parent ? "Add subtask" : "New task"),
    f = form(d);
  const title = field(f, "title", "Task name", t.title, "text", {
    required: true,
    maxLength: 500,
  });
  field(f, "notes", "Notes", t.notes, "textarea");
  const row = el("div", undefined, { className: "form-row" });
  f.append(row);
  field(row, "scheduled_on", "Scheduled", t.scheduled_on, "date");
  field(row, "due_on", "Due", t.due_on, "date");
  const extra = details(f, "Project, priority and more");
  const scope = field(
    extra,
    "project_id",
    "Project",
    t.project_id,
    [["", "Personal"], ...state.projects.map((p) => [p.id, p.name])],
    { disabled: !!(id || parent) },
  );
  const assignee = field(extra, "assignee_id", "Assigned to", "", []);
  function members() {
    assignee.replaceChildren(new Option("Unassigned", ""));
    for (const m of state.projects.find((p) => p.id === scope.value)?.members ||
      [])
      assignee.append(new Option(m.name, m.id));
    assignee.disabled = !scope.value;
  }
  members();
  assignee.value = t.assignee_id || "";
  scope.onchange = members;
  field(extra, "priority", "Priority", t.priority, [
    [0, "None"],
    [1, "Urgent"],
    [2, "High"],
    [3, "Medium"],
    [4, "Low"],
  ]);
  field(
    extra,
    "labels",
    "Labels, separated by commas",
    Array.isArray(t.labels) ? t.labels.join(", ") : t.labels,
  );
  field(extra, "recurrence", "Repeat", t.recurrence, [
    "none",
    "daily",
    "weekly",
    "monthly",
  ]);
  field(
    extra,
    "reminder_at",
    "Reminder (device time)",
    localTime(t.reminder_at),
    "datetime-local",
  );
  const payload = () => {
    const v = values(f);
    return {
      title: v.title.trim(),
      notes: v.notes,
      completed: !!t.completed,
      project_id: nullable(scope.value),
      assignee_id: nullable(assignee.value),
      parent_id: t.parent_id || null,
      labels: csv(v.labels),
      priority: Number(v.priority),
      scheduled_on: nullable(v.scheduled_on),
      due_on: nullable(v.due_on),
      reminder_at: v.reminder_at ? new Date(v.reminder_at).toISOString() : null,
      recurrence: v.recurrence,
      version: t.version,
    };
  };
  f.oninput = () => cache.store(payload());
  if (saved) {
    d.append(el("small", "Recovered draft from this device."));
    d.append(
      button(
        "Discard draft",
        () => {
          cache.clear();
          editTask(id, parent);
        },
        "link",
      ),
    );
  }
  submit(f, "Save task", async () => {
    const body = payload();
    cache.store(body);
    try {
      await request(id ? "/tasks/" + id : "/tasks", id ? "PUT" : "POST", body);
      cache.clear();
      if (!id && !parent) draft("quick." + current()).clear();
    } catch (e) {
      if (e.status === 409) reloadDraft(d, cache, () => editTask(id, parent));
      throw e;
    }
  });
  if (id) {
    const actions = el("div", undefined, { className: "actions" });
    d.append(actions);
    if (!original.parent_id) {
      actions.append(button("Add subtask", () => editTask(null, id)));
      for (const child of state.tasks.filter((t) => t.parent_id === id)) {
        d.append(
          button("Subtask · " + child.title, () => editTask(child.id), "link"),
        );
      }
    }
    actions.append(
      button("Comments", () => comments(id)),
      button(
        "Delete task",
        () =>
          confirmAction(
            "Delete task?",
            original.title,
            "Delete task",
            async () => {
              await request(
                "/tasks/" + id + "?version=" + original.version,
                "DELETE",
              );
              cache.clear();
            },
          ),
        "quiet danger",
      ),
    );
  }
  title.focus();
}
async function comments(id) {
  const d = dialog("Task comments"),
    list = el("div");
  d.append(list);
  const load = async () => {
    const r = await request("/tasks/" + id + "/comments");
    list.replaceChildren(
      ...r.items.map((c) => {
        const p = el("p");
        p.append(el("strong", c.author.name), el("div", c.body));
        return p;
      }),
    );
    if (!r.items.length) list.append(el("p", "No comments yet."));
  };
  const controller = new AbortController();
  d.addEventListener("close", () => controller.abort(), { once: true });
  window.addEventListener(
    "lumina-refreshed",
    () => load().catch((error) => fail(error, d)),
    { signal: controller.signal },
  );
  try {
    await load();
  } catch (error) {
    fail(error, d);
  }
  const f = form(d),
    input = field(f, "body", "New comment", "", "textarea", {
      required: true,
      maxLength: 5000,
    });
  submit(
    f,
    "Post comment",
    async (v) => {
      await request("/tasks/" + id + "/comments", "POST", v);
      input.value = "";
      await load();
    },
    { keep: true },
  );
}
export function bulk() {
  const rows = [...document.querySelectorAll(".complete[data-id]")]
    .map((b) => state.tasks.find((t) => t.id === b.dataset.id))
    .filter((t) => t && !t.completed);
  const d = dialog("Complete tasks"),
    f = form(d);
  if (!rows.length) {
    d.append(el("p", "No open tasks in this view."));
    return;
  }
  for (const t of rows) field(f, t.id, t.title, false, "checkbox");
  submit(f, "Complete selected", async () => {
    const tasks = rows
      .filter((t) => f.elements.namedItem(t.id).checked)
      .map(({ id, version }) => ({ id, version }));
    if (!tasks.length) throw Error("Select at least one task.");
    await request("/tasks/bulk", "POST", { tasks, completed: true });
  });
}
export function editProject(id) {
  const p = state.projects.find((p) => p.id === id),
    d = dialog(p ? "Project details" : "Create project"),
    f = form(d);
  field(f, "name", "Project name", p?.name, "text", {
    required: true,
    maxLength: 100,
  });
  field(f, "color", "Project color", p?.color || "#38776c", "color");
  submit(
    f,
    p ? "Save changes" : "Create project",
    (v) =>
      request(p ? "/projects/" + id : "/projects", p ? "PUT" : "POST", {
        ...v,
        version: p?.version,
      }),
    {
      after: async (result) => {
        await refresh();
        navigate(result.id);
      },
    },
  );
}
export function manageProject(id) {
  const p = state.projects.find((p) => p.id === id);
  const owner = p.owner_id === state.profile.id;
  const actions = [
    ["Members (" + p.members.length + ")", () => members(p, owner)],
  ];
  if (owner)
    actions.push(
      ["Edit project", () => editProject(id)],
      [
        "Invite a member",
        () => {
          const d = dialog("Invite to " + p.name),
            f = form(d);
          d.append(
            el(
              "small",
              state.invites_left + " new-account invitations available.",
            ),
          );
          field(f, "email", "Email address", "", "email", { required: true });
          submit(f, "Send invitation", async (v) => {
            await request("/projects/" + id + "/invitations", "POST", v);
            notify("Invitation requested.");
          });
        },
      ],
      ["Sent invitations", () => invitations(id)],
      [
        "Delete project",
        () =>
          confirmAction(
            "Delete project?",
            p.name + " and its shared tasks will be deleted.",
            "Delete project",
            async () => {
              await request(
                "/projects/" + id + "?version=" + p.version,
                "DELETE",
              );
              navigate("Today");
            },
          ),
      ],
    );
  menu(p.name, actions);
}
function members(p, owner) {
  const d = dialog("Project members");
  for (const m of p.members) {
    const row = el("div", undefined, { className: "history" });
    row.append(el("strong", m.name));
    if (m.id === p.owner_id) row.append(el("span", "Owner"));
    else if (owner)
      row.append(
        button("Transfer ownership", () =>
          confirmAction(
            "Transfer ownership?",
            m.name + " will own " + p.name + ".",
            "Transfer",
            () =>
              request("/projects/" + p.id + "/transfer", "POST", {
                user_id: m.id,
              }),
          ),
        ),
        button("Remove", () =>
          confirmAction(
            "Remove member?",
            m.name + " will lose access to this project.",
            "Remove member",
            () => request("/projects/" + p.id + "/members/" + m.id, "DELETE"),
          ),
        ),
      );
    d.append(row);
  }
}
async function invitations(id) {
  const d = dialog("Sent invitations"),
    r = await request("/invitations"),
    items = r.items.filter((i) => i.project_id === id);
  if (!items.length) d.append(el("p", "No pending invitations."));
  for (const i of items) {
    const row = el("div", undefined, { className: "history" });
    row.append(
      el("span", i.email),
      button("Revoke", async () => {
        await request("/invitations/" + i.id, "DELETE");
        await invitations(id);
      }),
    );
    d.append(row);
  }
}

export function restoreQuick() {
  const input = document.querySelector("#quick-add input");
  if (!input || !state.profile) return;
  const cache = draft("quick." + current());
  if (input.oninput) return;
  input.value = cache.read() || "";
  input.oninput = () => cache.store(input.value);
}
export async function quickAdd(f) {
  const input = f.elements.title,
    title = input.value.trim();
  if (!title) return editTask();
  const page = current(),
    cache = draft("quick." + page);
  const project_id = state.projects.find((p) => p.id === page)?.id || null;
  const scheduled_on = defaultDate(page);
  input.disabled = true;
  try {
    await request("/tasks", "POST", {
      title,
      notes: "",
      completed: false,
      project_id,
      labels: [],
      priority: 0,
      scheduled_on,
      recurrence: "none",
    });
    input.value = "";
    cache.clear();
    await refresh();
    document.querySelector("#quick-add input")?.focus();
  } catch (error) {
    notify(error.message + " Your draft is here. Press Enter to retry.", true);
  } finally {
    input.disabled = false;
  }
}
function defaultDate(page) {
  if (page === "Today") return state.today;
  if (page !== "Upcoming") return null;
  const date = new Date(state.today + "T12:00:00Z");
  date.setUTCDate(date.getUTCDate() + 1);
  return date.toISOString().slice(0, 10);
}
