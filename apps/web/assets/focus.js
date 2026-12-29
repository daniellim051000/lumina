import { state, request, refresh, clockOffset, notify } from "./service.js";
import { dialog, field, form, submit, button, el } from "./dialog.js";
let pendingStart,
  completing = false,
  lastNotification;
const active = () => state.focus?.session;
function soundlessAlert(message) {
  if (
    state.profile?.notifications &&
    window.Notification?.permission === "granted"
  ) {
    try {
      new Notification("Lumina", { body: message });
    } catch {
      notify(message);
    }
  }
}
export async function start(task_id = null, kind = "work") {
  if (
    !pendingStart ||
    pendingStart.task_id !== task_id ||
    pendingStart.kind !== kind
  )
    pendingStart = { task_id, kind, request_id: crypto.randomUUID() };
  await request("/focus", "POST", pendingStart);
  pendingStart = null;
  await refresh();
}
export async function action(name) {
  const session = active();
  if (!session) throw Error("This session is no longer active.");
  await request("/focus/" + session.id + "/action", "POST", {
    action: name,
    version: session.version,
  });
  await refresh();
}
export function setup() {
  const d = dialog("Focus settings");
  if (active() && ["active", "paused"].includes(active().status)) {
    d.append(
      el("p", "A session is in progress."),
      button("Reset timer", async () => {
        await action("reset");
        d.close();
      }),
    );
  } else {
    const f = form(d);
    field(f, "task", "Link a task", "", [
      ["", "No linked task"],
      ...state.tasks.filter((t) => !t.completed).map((t) => [t.id, t.title]),
    ]);
    field(f, "kind", "Session", "work", [
      ["work", "Focus"],
      ["short_break", "Short break"],
      ["long_break", "Long break"],
    ]);
    submit(f, "Start session", (v) => start(v.task || null, v.kind));
  }
  d.append(button("Manage presets", presets, "link"));
}
export function presets() {
  const settings = structuredClone(state.focus.settings),
    d = dialog("Focus presets"),
    f = form(d);
  const pick = field(f, "selected", "Current preset", settings.selected, [
    ...settings.presets.map((p, i) => [i, p.name]),
    ["new", "Add preset…"],
  ]);
  const name = field(f, "name", "Name", "", "text", { required: true });
  const controls = {};
  for (const [key, label] of Object.entries({
    work_seconds: "Focus minutes",
    short_seconds: "Short break minutes",
    long_seconds: "Long break minutes",
    interval: "Sessions before a long break",
  })) {
    controls[key] = field(f, key, label, "", "number", {
      min: 1,
      max: key === "interval" ? 20 : 240,
      required: true,
    });
  }
  function load() {
    const p = settings.presets[pick.value] || {
      name: "",
      work_seconds: 1500,
      short_seconds: 300,
      long_seconds: 900,
      interval: 4,
    };
    name.value = p.name;
    for (const [key, input] of Object.entries(controls))
      input.value = key === "interval" ? p[key] : p[key] / 60;
  }
  pick.onchange = load;
  load();
  submit(f, "Save preset", async (v) => {
    const next = structuredClone(settings);
    next.selected =
      pick.value === "new" ? next.presets.length : Number(pick.value);
    next.presets[next.selected] = {
      name: v.name,
      work_seconds: Number(v.work_seconds) * 60,
      short_seconds: Number(v.short_seconds) * 60,
      long_seconds: Number(v.long_seconds) * 60,
      interval: Number(v.interval),
    };
    await request("/focus/settings", "PUT", next);
  });
}
function tick() {
  const session = active();
  if (session?.status !== "active" || !session.ends_at) return;
  const seconds = Math.max(
    0,
    Math.ceil((Date.parse(session.ends_at) - Date.now() - clockOffset) / 1000),
  );
  const node = document.querySelector("lumina-timer");
  if (node) {
    const text =
      String(Math.floor(seconds / 60)).padStart(2, "0") +
      ":" +
      String(seconds % 60).padStart(2, "0");
    if (node.textContent !== text) {
      node.textContent = text;
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
        node.animate([{ opacity: 0.72 }, { opacity: 1 }], { duration: 230 });
    }
  }
  if (!seconds && !completing) {
    completing = true;
    if (lastNotification !== session.id) {
      lastNotification = session.id;
      soundlessAlert("Your session has ended.");
      notify("Session finished.");
    }
    action("complete")
      .catch(() => refresh())
      .finally(() =>
        setTimeout(() => {
          completing = false;
        }, 5000),
      );
  }
}
const reminders = new Set();
export function startClock() {
  window.addEventListener("lumina-signout", () => {
    pendingStart = null;
    lastNotification = null;
    reminders.clear();
  });
  window.addEventListener("lumina-tick", tick);
  setInterval(tick, 300);
  setInterval(() => {
    for (const t of state.tasks) {
      const due = Date.parse(t.reminder_at),
        key = t.id + ":" + t.reminder_at;
      if (
        !t.completed &&
        due <= Date.now() &&
        Date.now() - due < 60000 &&
        !reminders.has(key)
      ) {
        reminders.add(key);
        soundlessAlert("You have a task reminder.");
        notify("A task reminder is due.");
      }
    }
  }, 5000);
}
