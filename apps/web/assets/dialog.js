import { refresh, notify, draftKey } from "./service.js";

export function el(tag, text, props = {}) {
  const node = Object.assign(document.createElement(tag), props);
  if (text !== undefined) node.textContent = text;
  return node;
}
export function button(text, action, style = "quiet") {
  const b = el("button", text, { type: "button", className: style });
  b.onclick = async () => {
    b.disabled = true;
    try {
      await action();
    } catch (e) {
      fail(e, b.closest("dialog"));
    } finally {
      b.disabled = false;
    }
  };
  return b;
}
export function dialog(title) {
  document.querySelector("dialog[open]")?.close();
  const d = el("dialog", undefined, { className: "dialog" }),
    head = el("div", undefined, { className: "dialog-head" }),
    h = el("h2", title, { id: "dialog-title" });
  d.setAttribute("aria-labelledby", "dialog-title");
  const close = button("×", () => d.close(), "");
  close.setAttribute("aria-label", "Close dialog");
  head.append(h, close);
  d.append(head);
  document.body.append(d);
  d.addEventListener("close", () => d.remove(), { once: true });
  d.showModal();
  return d;
}
export function fail(error, d) {
  if (!d?.open) {
    notify(error.message, true);
    return;
  }
  let box = d.querySelector(".error");
  if (!box) {
    box = el("p", undefined, { className: "error" });
    box.setAttribute("role", "alert");
    d.append(box);
  }
  box.textContent = error.message;
  if (error.status === 409 && !d.querySelector(".reload")) {
    box.append(
      button(
        "Reload latest data",
        async () => {
          if (await refresh()) d.close();
        },
        "link",
      ),
    );
  }
  box.scrollIntoView({ block: "nearest" });
}
export function field(
  form,
  name,
  title,
  value = "",
  type = "text",
  options = {},
) {
  const label = el("label", title);
  const input = el(
    Array.isArray(type) ? "select" : type === "textarea" ? "textarea" : "input",
  );
  if (Array.isArray(type))
    for (const item of type) {
      const [key, text] = Array.isArray(item) ? item : [item, item];
      input.append(new Option(text, key));
    }
  else if (type !== "textarea") input.type = type;
  Object.assign(input, { name, value: value ?? "" }, options);
  if (type === "checkbox") {
    input.checked = Boolean(value);
    label.className = "check-label";
  }
  label.append(input);
  form.append(label);
  return input;
}
export function form(d) {
  const f = el("form");
  d.append(f);
  return f;
}
export function details(f, title) {
  const node = el("details");
  node.append(el("summary", title));
  f.append(node);
  return node;
}
export const values = (f) => Object.fromEntries(new FormData(f));
export function submit(f, label, save, { after, keep = false } = {}) {
  const b = el("button", label, { className: "primary", type: "submit" });
  f.append(b);
  let busy = false;
  f.onsubmit = async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = b.disabled = true;
    const d = f.closest("dialog");
    d.querySelector(".error")?.remove();
    try {
      const result = await save(values(f));
      if (!keep) d.close();
      if (after) await after(result);
      await refresh();
    } catch (error) {
      fail(error, d);
    } finally {
      busy = b.disabled = false;
    }
  };
  return b;
}
export function menu(title, actions) {
  const d = dialog(title),
    list = el("div", undefined, { className: "menu-list" });
  d.append(list);
  for (const [label, fn] of actions) list.append(button(label, fn, ""));
  return d;
}
export function draft(kind) {
  const key = draftKey(kind);
  return {
    read() {
      try {
        return JSON.parse(localStorage.getItem(key));
      } catch {
        return null;
      }
    },
    store(data) {
      try {
        localStorage.setItem(key, JSON.stringify(data));
      } catch {
        notify(
          "Device storage is full. Keep this editor open until saved.",
          true,
        );
      }
    },
    clear() {
      try {
        localStorage.removeItem(key);
      } catch {
        notify("Unable to remove the draft from this device.", true);
      }
    },
  };
}
export function reloadDraft(d, cache, reopen) {
  if (d.querySelector(".reload")) return;
  d.append(
    button(
      "Discard draft and reload server copy",
      async () => {
        if (!(await refresh()))
          throw Error("Could not reload. Your draft is still here.");
        cache.clear();
        reopen();
      },
      "quiet reload",
    ),
  );
}
export function confirmAction(title, description, label, action) {
  const d = dialog(title);
  d.append(el("p", description));
  const f = form(d);
  submit(f, label, action);
}
