import {
  state,
  request,
  refresh,
  clearSession,
  navigate,
  appearance,
  notify,
} from "./service.js";
import {
  dialog,
  form,
  field,
  submit,
  menu,
  button,
  el,
  values,
} from "./dialog.js";

let invitation = "",
  verification = "",
  reset = "";
const required = { required: true };
const timezone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
export function readLink() {
  const parts = new URLSearchParams(location.hash.slice(1));
  if (!["invite", "verify", "reset"].some((k) => parts.has(k))) return;
  history.replaceState(null, "", location.pathname + location.search);
  if (parts.has("invite")) invitation = parts.get("invite");
  if (parts.has("verify")) verification = parts.get("verify");
  if (parts.has("reset")) reset = parts.get("reset");
}
export function showLink() {
  if (!state.ready) return;
  if (state.profile) {
    if (verification) return verifyChange();
    if (invitation && state.profile.onboarded) return accept();
    return;
  }
  if (reset) authRoute("reset");
  else if (verification) authRoute("verify");
  else if (invitation) authRoute("register");
  else authRoute("login");
}
export function authRoute(mode) {
  navigate("auth:" + mode);
  queueMicrotask(() => {
    const input = document.querySelector("#auth-form [name=token]");
    if (input)
      input.value =
        { register: invitation, reset, verify: verification }[mode] || "";
    appearance(document.documentElement.dataset.theme || "system");
  });
}
export async function authenticate(f) {
  const { email, password, name, token } = values(f),
    mode = f.dataset.mode;
  const body = {
    login: { email: email?.trim().toLowerCase(), password },
    register: {
      email,
      password,
      name,
      invitation: token,
      timezone: timezone(),
    },
    forgot: { email },
    verify: { token },
    reset: { token, password },
  }[mode];
  notify("");
  const b = f.querySelector("[type=submit]") || f.querySelector(".primary");
  b.disabled = true;
  try {
    await request("/auth/" + mode, "POST", body, true);
    if (mode === "login") {
      if (!(await refresh())) {
        notify("Could not load your planner. Refresh to retry.", true);
        return;
      }
      if (state.profile?.onboarded) showLink();
      return;
    }
    if (mode === "register") {
      invitation = token;
      authRoute("verify");
      notify("Check your inbox for a verification code.");
      return;
    }
    if (mode === "forgot") {
      authRoute("reset");
      notify("Check your email for a reset code.");
      return;
    }
    if (mode === "verify") verification = "";
    else reset = "";
    authRoute("login");
    notify(
      mode === "verify"
        ? "Email verified. Sign in to continue."
        : "Password updated. Sign in to continue.",
    );
  } catch (error) {
    notify(error.message, true);
  } finally {
    b.disabled = false;
  }
}
function verifyChange() {
  const d = dialog("Verify email"),
    f = form(d);
  field(f, "token", "Verification code", verification, "text", required);
  submit(f, "Verify", async (v) => {
    await request("/auth/verify", "POST", v);
    verification = "";
    notify("Email verified.");
  });
}
function accept() {
  const d = dialog("Join a project"),
    f = form(d);
  d.append(
    el(
      "small",
      "For project invitations only. You can close this window for a beta-only code.",
    ),
  );
  field(f, "token", "Project invitation code", invitation, "text", required);
  submit(
    f,
    "Accept invitation",
    (v) => request("/invitations/accept", "POST", v),
    {
      after: async (p) => {
        invitation = "";
        await refresh();
        navigate(p.id);
      },
    },
  );
}
export function preferences(onboarding = false) {
  const p = state.profile,
    d = dialog(onboarding ? "Make Lumina yours" : "Preferences"),
    f = form(d);
  if (onboarding)
    f.append(el("p", "Choose your local day and how Lumina looks."));
  field(f, "name", "Name", p.name, "text", { required: true, maxLength: 100 });
  const zone = field(
    f,
    "timezone",
    "Time zone",
    p.timezone || timezone(),
    "text",
    required,
  );
  if (Intl.supportedValuesOf) {
    const list = el("datalist", undefined, { id: "zones" });
    for (const value of Intl.supportedValuesOf("timeZone"))
      list.append(new Option(value, value));
    zone.setAttribute("list", "zones");
    f.append(list);
  }
  const theme = field(f, "theme", "Appearance", p.theme, [
    ["system", "System"],
    ["light", "Light"],
    ["dark", "Dark"],
  ]);
  theme.onchange = () => appearance(theme.value);
  field(f, "week_start", "Week starts on", p.week_start, [
    [1, "Monday"],
    [0, "Sunday"],
  ]);
  const notifications = field(
    f,
    "notifications",
    "Focus and reminder notifications",
    p.notifications,
    "checkbox",
  );
  let committed = false;
  d.addEventListener("close", () => {
    if (!committed) appearance(state.profile?.theme || p.theme);
  });
  submit(
    f,
    onboarding ? "Open my planner" : "Save preferences",
    async (v) => {
      if (
        notifications.checked &&
        (!window.Notification ||
          (await Notification.requestPermission()) !== "granted")
      )
        throw Error(
          "Allow notifications in your browser, or turn off notifications here.",
        );
      const saved = await request("/me", "PUT", {
        ...v,
        week_start: Number(v.week_start),
        notifications: notifications.checked,
        onboarded: true,
        version: p.version,
      });
      committed = true;
      state.profile = saved;
      appearance(saved.theme);
    },
    {
      after: () => {
        if (onboarding && invitation) accept();
      },
    },
  );
  d.append(
    button(
      "Reload preferences",
      async () => {
        await refresh();
        preferences(onboarding);
      },
      "link",
    ),
  );
}
function profilePicture() {
  const d = dialog("Profile picture"),
    f = form(d),
    input = field(f, "image", "PNG or JPEG", "", "file", {
      accept: "image/png,image/jpeg",
      required: true,
    });
  submit(f, "Upload", () => request("/me/avatar", "PUT", input.files[0]));
}
async function devices() {
  const d = dialog("Signed-in devices");
  const r = await request("/me/devices");
  for (const item of r.items) {
    const row = el("div", undefined, { className: "history" });
    row.append(
      el("strong", item.name),
      el("small", new Date(item.last_seen_at).toLocaleString()),
      item.current
        ? el("span", "This device")
        : button("Sign out", async () => {
            await request("/me/devices/" + item.id, "DELETE");
            row.remove();
          }),
    );
    d.append(row);
  }
}
function changePassword() {
  const d = dialog("Change password"),
    f = form(d);
  field(f, "current_password", "Current password", "", "password", {
    ...required,
    autocomplete: "current-password",
  });
  field(f, "new_password", "New password", "", "password", {
    ...required,
    autocomplete: "new-password",
  });
  submit(f, "Update password", async (v) => {
    await request("/me/password", "POST", v);
    notify("Password updated.");
  });
}
function changeEmail() {
  const d = dialog("Change email"),
    f = form(d);
  field(f, "email", "New email address", "", "email", required);
  submit(
    f,
    "Send verification code",
    async (v) => {
      await request("/me/email", "POST", v);
      notify("Check your new email address for a code.");
    },
    { after: verifyChange },
  );
}
function feedback() {
  const d = dialog("Help & feedback");
  d.append(
    el(
      "p",
      "Press C to capture a task, / to search, and Esc to close. Use the sliders in Focus to link a task or choose a break.",
    ),
  );
  const f = form(d);
  field(f, "category", "Topic", "feedback", [
    ["feedback", "Feedback"],
    ["bug", "Report a bug"],
    ["help", "Get help"],
  ]);
  field(f, "body", "Message", "", "textarea", required);
  submit(f, "Send feedback", async (v) => {
    await request("/feedback", "POST", v);
    notify("Feedback submitted.");
  });
}
async function exportData() {
  const blob = await request("/me/export");
  const url = URL.createObjectURL(blob);
  const a = el("a", undefined, { href: url, download: "lumina-export.json" });
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
function deleteAccount() {
  const d = dialog("Delete account?"),
    f = form(d);
  f.append(
    el(
      "p",
      "This permanently deletes your account and private records. Transfer shared projects first.",
    ),
  );
  field(f, "password", "Confirm your password", "", "password", required);
  submit(f, "Permanently delete account", async (v) => {
    await request("/me/delete", "POST", v);
    clearSession();
  });
}
export function account() {
  menu(state.profile.name, [
    ["Preferences", () => preferences()],
    ["Profile picture", profilePicture],
    ["Accept invitation", accept],
    [
      "Security & devices",
      () =>
        menu("Security & devices", [
          ["Signed-in devices", devices],
          ["Change password", changePassword],
          ["Change email", changeEmail],
          ["Verify email change", verifyChange],
        ]),
    ],
    ["Help & feedback", feedback],
    ["Export private data", exportData],
    ["Delete account", deleteAccount],
    [
      "Sign out",
      async () => {
        await request("/auth/logout", "POST");
        invitation = verification = reset = "";
        clearSession();
        authRoute("login");
      },
    ],
  ]);
}
