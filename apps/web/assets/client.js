import {
  initialize,
  state,
  navigate,
  notify,
  request,
  refresh,
  appearance,
} from "./service.js";
import {
  account,
  authRoute,
  authenticate,
  preferences,
  readLink,
  showLink,
} from "./account.js";
import {
  editTask,
  editProject,
  manageProject,
  bulk,
  taskInput,
  quickAdd,
  restoreQuick,
} from "./tasks.js";
import { startClock, action, start, setup, presets } from "./focus.js";
import { writeEntry } from "./journal.js";

function search() {
  if (document.querySelector(".focus-layout,.insights")) {
    navigate("Today");
    queueMicrotask(search);
    return;
  }
  const wrap = document.getElementById("search-wrap");
  if (!wrap) return;
  const input = wrap.querySelector("input");
  if (!wrap.hidden) {
    input.value = "";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    wrap.hidden = true;
  } else {
    wrap.hidden = false;
    input.focus();
  }
}
const commands = {
  menu: () => document.body.classList.toggle("menu-open"),
  retry: refresh,
  account,
  search,
  bulk,
  presets,
  "focus-setup": setup,
  "new-project": () => editProject(),
  project: manageProject,
  "new-task": () => editTask(),
  task: editTask,
  "new-entry": () => writeEntry(),
  entry: writeEntry,
  start: () => start(),
  pause: () => action("pause"),
  resume: () => action("resume"),
  skip: () => action("skip"),
  cancel: () => action("cancel"),
  mood: async (id) => {
    await request("/mood", "PUT", { date: state.today, score: Number(id) });
    await refresh();
  },
  toggle: async (id) => {
    const t = state.tasks.find((t) => t.id === id);
    await request("/tasks/" + id, "PUT", {
      ...taskInput(t),
      completed: !t.completed,
    });
    await refresh();
  },
};
window.luminaInvalid = () =>
  notify("Could not read planner data. Please refresh and retry.", true);
window.luminaBoot = (base, emit, route) => {
  readLink();
  let first = true;
  initialize(
    base,
    (json) => {
      emit(json);
      queueMicrotask(restoreQuick);
      if (first && state.ready) {
        first = false;
        queueMicrotask(showLink);
      }
    },
    (page) => {
      route(page);
      queueMicrotask(restoreQuick);
    },
  );
  startClock();
  window.addEventListener("lumina-onboard", () => preferences(true));
  window.addEventListener("hashchange", () => {
    readLink();
    showLink();
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id === "quick-add") {
      e.preventDefault();
      quickAdd(e.target);
    }
    if (e.target.id === "auth-form") {
      e.preventDefault();
      authenticate(e.target);
    }
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "auth-theme") appearance(e.target.value);
  });
  document.addEventListener("click", async (e) => {
    const b = e.target.closest("[data-nav],[data-do]");
    if (!b) return;
    if (b.dataset.nav) {
      const next = b.dataset.nav;
      if (next.startsWith("auth:")) authRoute(next.slice(5));
      else navigate(next);
      return;
    }
    const cmd = b.dataset.do;
    b.disabled = true;
    try {
      if (cmd !== "menu") document.body.classList.remove("menu-open");
      await commands[cmd](b.dataset.id);
    } catch (error) {
      notify(error.message, true);
      if (error.status === 409) await refresh();
    } finally {
      b.disabled = false;
    }
  });
  document.addEventListener("keydown", (e) => {
    if (
      !state.profile ||
      document.querySelector("dialog[open]") ||
      e.altKey ||
      e.metaKey ||
      e.ctrlKey
    )
      return;
    if (e.key === "Escape") {
      document.body.classList.remove("menu-open");
      if (document.querySelector("#search-wrap:not([hidden])")) search();
      return;
    }
    if (e.target.closest("input,textarea,select,[contenteditable]")) return;
    if (e.key === "/") {
      e.preventDefault();
      search();
    }
    if (e.key.toLowerCase() === "c") {
      e.preventDefault();
      editTask();
    }
  });
};
