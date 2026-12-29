import { state, request, refresh } from "./service.js";
import {
  dialog,
  field,
  form,
  el,
  button,
  draft,
  fail,
  reloadDraft,
  confirmAction,
} from "./dialog.js";

export function writeEntry(id) {
  let cache = draft("entry." + (id || "new"));
  const recovered = cache.read();
  const original = state.entries.find((e) => e.id === id);
  let current = recovered || original || { body: "", tags: [] };
  const d = dialog(id ? "Edit journal entry" : "New journal entry"),
    f = form(d);
  const body = field(
    f,
    "body",
    "Private entry · Markdown",
    current.body,
    "textarea",
    { required: true, maxLength: 100000, rows: 10 },
  );
  const tags = field(
    f,
    "tags",
    "Tags, separated by commas",
    current.tags.join(", "),
  );
  const status = el(
    "small",
    recovered
      ? "Recovered draft from this device."
      : "Only you can read this entry.",
  );
  status.setAttribute("role", "status");
  f.append(status);
  let timer,
    revision = 0,
    saving,
    dirty = Boolean(recovered);
  const payload = () => ({
    body: body.value,
    tags: tags.value
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean),
    version: current.version,
  });
  const store = () => cache.store({ ...payload(), id: current.id });
  async function save() {
    while (saving) await saving;
    if (!dirty || !body.value.trim()) return;
    const at = revision;
    status.textContent = "Saving…";
    saving = (async () => {
      try {
        current = await request(
          current.id ? "/journal/" + current.id : "/journal",
          current.id ? "PUT" : "POST",
          payload(),
        );
        if (!id && current.id) {
          const next = draft("entry." + current.id);
          if (revision !== at) next.store({ ...payload(), id: current.id });
          cache.clear();
          cache = next;
          id = current.id;
        }
        if (revision === at) {
          dirty = false;
          cache.clear();
          status.textContent = "Saved";
          d.querySelector(".error")?.remove();
        } else store();
        await refresh();
      } catch (e) {
        if (e.status === 409)
          reloadDraft(d, cache, () => writeEntry(current.id));
        status.textContent = "Draft on this device. Retry when ready.";
        throw e;
      } finally {
        saving = null;
      }
    })();
    await saving;
  }
  f.oninput = () => {
    revision++;
    dirty = true;
    store();
    clearTimeout(timer);
    status.textContent = "Draft on this device";
    timer = setTimeout(() => save().catch((e) => fail(e, d)), 900);
  };
  d.addEventListener("close", () => clearTimeout(timer));
  if (recovered)
    d.append(
      button(
        "Discard local draft",
        () => {
          cache.clear();
          writeEntry(id);
        },
        "link",
      ),
    );
  const actions = el("div", undefined, { className: "actions" });
  f.append(actions);
  actions.append(
    button(
      "Save and close",
      async () => {
        if (!body.value.trim()) throw Error("Write an entry before saving.");
        clearTimeout(timer);
        await save();
        if (!dirty) d.close();
      },
      "primary",
    ),
  );
  if (id)
    actions.append(
      button(
        "Delete entry",
        async () => {
          if (saving) await saving;
          confirmAction(
            "Delete entry?",
            "This will permanently delete this journal entry.",
            "Delete entry",
            async () => {
              await request(
                "/journal/" + current.id + "?version=" + current.version,
                "DELETE",
              );
              cache.clear();
            },
          );
        },
        "quiet danger",
      ),
    );
  f.onsubmit = (e) => {
    e.preventDefault();
    actions.firstChild.click();
  };
  body.focus();
}
