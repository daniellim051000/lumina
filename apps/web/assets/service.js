// Keep network state in memory. Only editable drafts and appearance survive reload.
export const state = {
  ready: false,
  tasks: [],
  projects: [],
  days: [],
  entries: [],
  history: [],
};
let syncError = "";
let base,
  emit,
  route,
  source,
  pending,
  again,
  generation = 0,
  feedbackTimer;
export let clockOffset = 0;
export function notify(message, sticky = false) {
  const node = document.querySelector("#status");
  if (!node) return;
  node.textContent = message;
  clearTimeout(feedbackTimer);
  if (!sticky)
    feedbackTimer = setTimeout(() => {
      node.textContent = "";
    }, 5500);
}
export function appearance(theme) {
  document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem("lumina.theme", theme);
  } catch {}
  const select = document.querySelector("#auth-theme");
  if (select) select.value = theme;
}
export function navigate(page) {
  document.body.classList.remove("menu-open");
  document.querySelector("dialog[open]")?.close();
  route(page);
}
export function draftKey(kind) {
  return "lumina.draft." + state.profile.id + "." + kind;
}
export function clearSession() {
  window.dispatchEvent(new Event("lumina-signout"));
  generation++;
  source?.close();
  source = null;
  if (state.profile) {
    try {
      const prefix = draftKey("");
      for (const k of Object.keys(localStorage))
        if (k.startsWith(prefix)) localStorage.removeItem(k);
    } catch {
      notify("Device storage unavailable.");
    }
  }
  Object.assign(state, {
    profile: null,
    tasks: [],
    projects: [],
    days: [],
    entries: [],
    history: [],
    focus: null,
    ready: true,
  });
  document.querySelector("dialog[open]")?.close();
  navigate("Today");
  emit(JSON.stringify(state));
  appearance(document.documentElement.dataset.theme || "system");
}
export async function request(path, method = "GET", body, publicRoute = false) {
  const headers = method === "GET" ? {} : { "X-Lumina": "1" };
  let data = body;
  if (body !== undefined && !(body instanceof Blob)) {
    headers["Content-Type"] = "application/json";
    data = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch(base + path, {
      method,
      credentials: "include",
      headers,
      body: data,
      cache: "no-store",
      signal: AbortSignal.timeout(15000),
    });
  } catch {
    throw Error("Connection unavailable. Reconnect and retry.");
  }
  if (!res.ok) {
    if (res.status === 401 && !publicRoute && state.profile) clearSession();
    const problem = await res.json().catch(() => ({}));
    const error = Error(
      res.status === 409
        ? "This record changed on another device. Your draft is still here."
        : problem.message || "Request failed. Please retry.",
    );
    error.status = res.status;
    throw error;
  }
  if (path === "/me/export") return res.blob();
  return res.status === 204 ? null : res.json();
}
async function pages(path) {
  const items = [],
    seen = new Set();
  let cursor;
  do {
    const page = await request(
      path + (cursor ? "?cursor=" + encodeURIComponent(cursor) : ""),
    );
    items.push(...page.items);
    cursor = page.next_cursor;
    if (cursor && seen.has(cursor))
      throw Error("The server returned a repeated page.");
    seen.add(cursor);
  } while (cursor);
  return items;
}
export function localDate(date, timezone) {
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en-US", {
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      timeZone: timezone,
    })
      .formatToParts(date)
      .map(({ type, value }) => [type, value]),
  );
  return [parts.year, parts.month, parts.day].join("-");
}
function render() {
  // Server timestamps and ticks change on every poll. Keep active inputs mounted.
  const snapshot = { ...state, focus: { ...state.focus, server_time: "" } };
  if (snapshot.focus.session?.status === "active")
    snapshot.focus.session = {
      ...snapshot.focus.session,
      remaining_seconds: snapshot.focus.session.duration_seconds,
    };
  const day = (value) =>
    value ? localDate(new Date(value), state.profile.timezone) : null;
  snapshot.tasks = state.tasks.map((t) => ({
    ...t,
    completed_at: day(t.completed_at),
  }));
  snapshot.entries = state.entries.map((e) => ({
    ...e,
    created_at: day(e.created_at),
  }));
  snapshot.history = state.history.map((s) => ({
    ...s,
    started_at: day(s.started_at),
  }));
  const page = document.querySelector("nav .selected")?.dataset.nav;
  if (
    page &&
    !["Today", "Inbox", "Upcoming", "Focus", "Journal", "Insights"].includes(
      page,
    ) &&
    !state.projects.some((p) => p.id === page)
  )
    navigate("Today");
  const input = document.activeElement;
  const searching = input?.id === "search";
  const capturing = input?.matches("#quick-add input");
  const showSearch = document.querySelector("#search-wrap:not([hidden])");
  const caret = capturing ? input.selectionStart : null;
  const position = searching ? input.selectionStart : null;
  emit(JSON.stringify(snapshot));
  if (capturing || showSearch)
    queueMicrotask(() => {
      if (showSearch)
        document.getElementById("search-wrap")?.removeAttribute("hidden");
      if (capturing) {
        const next = document.querySelector("#quick-add input");
        next?.focus();
        next?.setSelectionRange(caret, caret);
      }
    });
  if (searching)
    queueMicrotask(() => {
      const next = document.getElementById("search");
      if (next) {
        next.closest("#search-wrap").hidden = false;
        next.focus();
        next.setSelectionRange(position, position);
      }
    });
}
export async function refresh() {
  if (pending) {
    again = true;
    return pending.then(() => pending || false);
  }
  const epoch = generation;
  pending = (async () => {
    const profile = await request("/me", "GET", undefined, true).catch(
      (err) => {
        if (err.status === 401) {
          clearSession();
          return null;
        }
        throw err;
      },
    );
    if (!profile || epoch !== generation) return;
    if (state.profile && state.profile.id !== profile.id) {
      clearSession();
      again = true;
      return;
    }
    const today = localDate(new Date(), profile.timezone);
    const [tasks, projects, focus, insights, entries, history] =
      await Promise.all([
        pages("/tasks"),
        request("/projects"),
        request("/focus").then((f) => {
          clockOffset = Date.parse(f.server_time) - Date.now();
          return f;
        }),
        request("/insights"),
        pages("/journal"),
        pages("/focus/history"),
      ]);
    if (epoch !== generation) return;
    Object.assign(state, {
      profile,
      today,
      ready: true,
      tasks,
      projects: projects.items,
      invites_left: projects.invites_left,
      focus,
      days: insights.days.sort((a, b) => a.date.localeCompare(b.date)),
      entries,
      history,
      date_label: new Intl.DateTimeFormat("en-US", {
        weekday: "long",
        month: "long",
        day: "numeric",
        timeZone: profile.timezone,
      }).format(new Date()),
    });
    if (
      syncError &&
      document.querySelector("#status")?.textContent === syncError
    )
      notify("");
    syncError = "";
    render();
    window.dispatchEvent(new Event("lumina-refreshed"));
    queueMicrotask(() => window.dispatchEvent(new Event("lumina-tick")));
    if (!document.querySelector('[name="theme"]')) appearance(profile.theme);
    if (!source && window.EventSource) {
      source = new EventSource(base + "/events", { withCredentials: true });
      for (const name of ["message", "invalidate", "change", "refresh"])
        source.addEventListener(name, () => refresh());
    }
    if (!profile.onboarded && !document.querySelector("dialog[open]"))
      window.dispatchEvent(new Event("lumina-onboard"));
    return true;
  })()
    .catch((error) => {
      syncError = error.message;
      notify(syncError, true);
      return false;
    })
    .finally(() => {
      pending = null;
      if (again) {
        again = false;
        refresh();
      }
    });
  return pending;
}
export function initialize(url, update, go) {
  base = url.replace(/\/$/, "");
  emit = update;
  route = go;
  setInterval(() => {
    if (state.profile || !state.ready) refresh();
  }, 8000);
  window.addEventListener("online", () => {
    notify("Reconnecting…");
    refresh();
  });
  window.addEventListener("offline", () =>
    notify(
      "Offline. Your open task and journal drafts stay on this device.",
      true,
    ),
  );
  refresh();
}
