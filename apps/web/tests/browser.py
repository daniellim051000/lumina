"""Run after trunk build --release with Playwright Chromium installed."""

import os
from datetime import datetime, timezone, timedelta
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread
from pathlib import Path
from zoneinfo import ZoneInfo
from functools import partial
from playwright.sync_api import sync_playwright, expect

root = Path(__file__).resolve().parents[1]
out = Path(os.getenv("LUMINA_REVIEW_DIR", "/tmp/lumina-web-review"))
out.mkdir(parents=True, exist_ok=True)


class Static(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


server = ThreadingHTTPServer(
    ("127.0.0.1", 0), partial(Static, directory=os.getenv("LUMINA_WEB_DIST", str(root / "dist")))
)
Thread(target=server.serve_forever, daemon=True).start()
now = lambda: datetime.now(timezone.utc)
today = now().astimezone(ZoneInfo("Asia/Kuala_Lumpur")).date().isoformat()
profile = dict(
    id="me",
    email="demo@lumina.test",
    name="Avery Chen",
    timezone="Asia/Kuala_Lumpur",
    theme="system",
    week_start=1,
    notifications=False,
    onboarded=True,
    version=1,
)
projects = [
    dict(
        id=str(i),
        name=name,
        color=color,
        owner_id="me",
        members=[dict(id="me", name=profile["name"])],
        version=1,
    )
    for i, (name, color) in enumerate(
        [("Studio", "#478c81"), ("Home", "#c18b54"), ("Writing", "#9b79b6")]
    )
]
tasks = []
for i, (title, priority, project, labels) in enumerate(
    [
        ("Review the spring campaign brief", 1, "0", ["Design"]),
        ("Send revised timeline to Maya", 2, "0", []),
        ("Take a walk by the waterfront", 0, None, ["Wellbeing"]),
        ("Outline the next newsletter", 3, "2", ["Draft"]),
        ("Pick up sourdough and fruit", 0, "1", []),
        ("Morning pages", 0, None, []),
        ("Confirm the print samples", 0, "0", []),
    ]
):
    tasks.append(
        dict(
            id=str(i),
            title=title,
            notes="",
            created_by="me",
            completed=i >= 5,
            project_id=project,
            labels=labels,
            priority=priority,
            scheduled_on=today,
            recurrence="none",
            version=1,
        )
    )
focus = dict(
    settings=dict(
        selected=0,
        version=1,
        presets=[
            dict(
                name="Classic",
                work_seconds=1500,
                short_seconds=300,
                long_seconds=900,
                interval=4,
            )
        ],
    ),
    cycle=0,
)
days = [dict(date=today, completed=2, focus_seconds=1500, sessions=1, mood=8)]
entries = []
signed = False
conflict = False
offline = False
calls = []
comments = []
starts = []
fail_start = False


def api(route):
    global signed, conflict
    req = route.request
    path = req.url.split("/api/v1")[-1]
    verb = req.method
    if verb != "GET":
        assert req.headers.get("x-lumina") == "1"
    v = req.post_data_json if req.post_data else {}
    calls.append((verb, path))

    def reply(data, code=200):
        route.fulfill(json=data, status=code)

    if offline:
        return route.abort("internetdisconnected")
    if path in ("/auth/register", "/auth/verify", "/auth/forgot", "/auth/reset"):
        return reply(dict(ok=True))
    if path == "/auth/login":
        signed = True
        return reply(dict(user=profile))
    if path == "/auth/logout":
        signed = False
        return reply(dict(ok=True))
    if not signed:
        return reply(dict(code="unauthorized", message="Sign in"), 401)
    if path == "/events":
        return route.fulfill(content_type="text/event-stream", body=": ready\n\n")
    if path == "/me":
        if verb == "PUT":
            profile.update(v)
        return reply(profile)
    if path == "/projects":
        if verb == "POST":
            pr = dict(
                v, id="new", owner_id="me", version=1, members=projects[0]["members"]
            )
            projects.append(pr)
            return reply(pr)
        return reply(dict(items=projects, invites_left=4))
    if path == "/tasks/bulk":
        for item in v["tasks"]:
            t = tasks[int(item["id"])]
            assert t["version"] == item["version"]
            t["completed"] = v["completed"]
            t["version"] += 1
        return reply(dict(ok=True))
    if path == "/me/email":
        assert set(v) == {"email", "password"}
        assert v["email"] == "new@lumina.test"
        if v["password"] != "test-only":
            return reply(
                dict(code="incorrect_password", message="Incorrect current password."),
                422,
            )
        return reply(dict(ok=True))
    if path == "/me/delete":
        return reply(
            dict(
                code="owner_transfer_required",
                message="Transfer ownership of your shared projects first.",
            ),
            409,
        )
    if path == "/me/devices":
        return reply(
            dict(
                items=[
                    dict(
                        id="here",
                        name="Browser",
                        current=True,
                        last_seen_at=now().isoformat(),
                        created_at=now().isoformat(),
                    )
                ]
            )
        )
    if path.endswith("/comments"):
        if verb == "POST":
            comment = dict(
                id="note",
                author=projects[0]["members"][0],
                body=v["body"],
                created_at=now().isoformat(),
            )
            comments.append(comment)
            return reply(comment)
        return reply(dict(items=comments))
    if path == "/tasks":
        if verb == "POST":
            t = dict(v, id=str(len(tasks)), created_by="me", version=1)
            tasks.append(t)
            return reply(t)
        return reply(dict(items=tasks))
    if path.startswith("/tasks/") and verb == "PUT":
        if conflict:
            return reply(dict(code="conflict", message="version conflict"), 409)
        t = tasks[int(path.split("/")[-1])]
        t.update(v)
        t["version"] += 1
        return reply(t)
    if path == "/focus/history":
        return reply(dict(items=[]))
    if path == "/focus/settings":
        assert v["version"] == focus["settings"]["version"]
        focus["settings"] = v
        focus["settings"]["version"] += 1
        return reply(focus)
    if path.startswith("/focus"):
        focus["server_time"] = now().isoformat()
        if verb == "POST":
            if path == "/focus":
                starts.append(v["request_id"])
                if fail_start:
                    return route.abort("internetdisconnected")
                focus["session"] = dict(
                    id="session",
                    task_id=v.get("task_id"),
                    kind=v["kind"],
                    status="active",
                    duration_seconds=1500,
                    remaining_seconds=1500,
                    started_at=now().isoformat(),
                    ends_at=(now() + timedelta(seconds=1500)).isoformat(),
                    version=1,
                )
            else:
                focus["session"]["status"] = dict(
                    pause="paused", resume="active", cancel="cancelled", skip="skipped"
                )[v["action"]]
                focus["session"]["version"] += 1
        return reply(focus)
    if path == "/insights":
        return reply(dict(days=days))
    if path == "/mood":
        days[0]["mood"] = v["score"]
        return reply(v)
    if path.startswith("/journal"):
        if verb == "POST":
            entry = dict(
                v,
                id="entry",
                created_at=now().isoformat(),
                updated_at=now().isoformat(),
                version=1,
            )
            entries.append(entry)
            return reply(entry)
        if verb == "PUT":
            entries[0].update(v)
            return reply(entries[0])
        return reply(dict(items=entries))
    raise AssertionError(path)


with sync_playwright() as pw:
    browser = pw.chromium.launch(channel=os.getenv("LUMINA_BROWSER", "chrome"))
    p = browser.new_page(viewport={"width": 1280, "height": 840}, color_scheme="light")
    errors = []
    p.on("pageerror", lambda e: errors.append(str(e)))
    p.route("**/api/v1/**", api)
    p.set_default_timeout(5000)
    p.goto(f"http://127.0.0.1:{server.server_port}/")
    p.wait_for_timeout(450)

    def screenshot(name):
        p.wait_for_timeout(250)
        p.screenshot(path=str(out / (name + ".png")))

    def click(selector):
        p.locator(selector).first.click()

    def signin():
        p.locator("[name=email]").fill("demo@lumina.test")
        p.locator("[name=password]").fill("test-only")
        click(".auth-submit")
        p.locator(".agenda").wait_for()

    for theme in ["light", "dark"]:
        p.locator("#auth-theme").select_option(theme)
        screenshot("login-" + theme)
    p.set_viewport_size({"width": 375, "height": 812})
    screenshot("login-narrow")
    p.reload()
    expect(p.locator("#auth-theme")).to_have_value("dark")
    expect(p.locator("html")).to_have_attribute("data-theme", "dark")
    assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
    p.set_viewport_size({"width": 1280, "height": 840})
    p.emulate_media(color_scheme="light")
    signin()
    screenshot("today-light")
    p.emulate_media(color_scheme="dark")
    screenshot("today-dark")
    p.set_viewport_size({"width": 375, "height": 812})
    screenshot("today-narrow")
    assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
    p.set_viewport_size({"width": 1280, "height": 840})
    p.locator("#quick-add input").fill("Send the outline")
    p.locator("#quick-add input").press("Enter")
    expect(p.get_by_text("Send the outline")).to_be_visible()
    click(".complete")
    expect(p.locator(".done")).to_have_count(3)
    p.keyboard.press("c")
    p.locator("dialog[open] [name=title]").fill("New test task")
    screenshot("task-editor")
    p.keyboard.press("Enter")
    expect(p.get_by_text("New test task")).to_be_visible()
    p.keyboard.press("/")
    p.locator("#search").fill("sourdough")
    expect(p.locator(".task")).to_have_count(1)
    p.keyboard.press("Escape")
    conflict = True
    click(".task-body")
    p.locator("dialog[open] [name=title]").fill("Retained draft")
    click("dialog .primary")
    expect(p.locator(".error")).to_contain_text("another device")
    expect(p.locator("dialog[open] [name=title]")).to_have_value("Retained draft")
    conflict = False
    click(".reload")
    expect(p.locator("dialog[open] [name=title]")).not_to_have_value("Retained draft")
    p.keyboard.press("Escape")
    p.keyboard.press("c")
    p.locator("dialog[open] [name=title]").fill("Offline draft")
    offline = True
    click("dialog .primary")
    expect(p.locator(".error")).to_contain_text("Connection")
    p.keyboard.press("Escape")
    offline = False
    p.keyboard.press("c")
    expect(p.locator("dialog[open] [name=title]")).to_have_value("Offline draft")
    click("dialog .primary")
    expect(p.get_by_text("Offline draft")).to_be_visible()
    click("[data-do=bulk]")
    p.locator("dialog input").first.check()
    click("dialog .primary")
    expect(p.locator(".done")).to_have_count(4)
    fail_start = True
    click("[data-do=start]")
    expect(p.locator("#status")).to_contain_text("Connection unavailable")
    fail_start = False
    click("[data-do=start]")
    expect(p.locator("[data-do=pause]")).to_be_visible()
    expect(p.locator("lumina-timer")).not_to_have_text("25:00", timeout=3000)
    assert starts[0] == starts[1]
    click("[data-do=pause]")
    click("[data-do=resume]")
    click("[data-do=cancel]")
    click('[data-do=mood][data-id="7"]')
    expect(p.locator('[data-do=mood][data-id="7"]')).to_have_attribute(
        "aria-pressed", "true"
    )
    click("[data-do=focus-setup]")
    p.locator("dialog [name=task]").select_option(index=1)
    p.locator("dialog [name=kind]").select_option("short_break")
    click("dialog .primary")
    expect(p.locator(".linked")).to_be_visible()
    assert focus["session"]["kind"] == "short_break"
    click("[data-do=skip]")
    expect(p.locator("[data-do=start]")).to_be_visible()
    click("[data-nav=Focus]")
    click("[data-do=presets]")
    p.locator("dialog [name=selected]").select_option(index=1)
    p.locator("dialog [name=name]").fill("Writing")
    p.locator("dialog [name=work_seconds]").fill("40")
    click("dialog .primary")
    expect(p.locator("lumina-timer")).to_have_text("40:00")
    click("[data-nav=Journal]")
    click("[data-do=new-entry]")
    p.locator("[name=body]").fill("A **quiet** morning. <script>alert(1)</script>")
    expect(p.locator("dialog small")).to_have_text("Saved")
    click("dialog .primary")
    expect(p.locator(".markdown strong")).to_have_text("quiet")
    assert not p.locator(".markdown script").count()
    click("[data-do=entry]")
    p.locator("dialog [name=tags]").fill("morning, private")
    p.locator("dialog [name=body]").fill("An updated note")
    click("dialog .primary")
    expect(p.locator(".markdown")).to_contain_text("An updated note")
    assert len(entries) == 1 and entries[0]["tags"] == ["morning", "private"]
    click("[data-nav=Insights]")
    expect(p.get_by_text("Last 30 days")).to_be_visible()
    click("[data-do=new-project]")
    p.locator("dialog [name=name]").fill("The new team")
    click("dialog .primary")
    expect(p.locator(".page-head h1")).to_have_text("The new team")
    expect(p.locator(".empty")).to_be_visible()
    p.keyboard.press("c")
    p.locator("dialog [name=title]").fill("Shared task")
    click("dialog summary")
    expect(p.locator("dialog [name=project_id]")).to_have_value("new")
    p.locator("dialog [name=assignee_id]").select_option("me")
    p.locator("dialog [name=labels]").fill("review,team")
    p.locator("dialog [name=recurrence]").select_option("weekly")
    p.locator("dialog [name=priority]").select_option("2")
    click("dialog .primary")
    expect(p.locator(".task")).to_have_count(1)
    assert tasks[-1]["project_id"] == "new" and tasks[-1]["assignee_id"] == "me"
    assert tasks[-1]["recurrence"] == "weekly" and tasks[-1]["priority"] == 2
    click(".task-body")
    p.get_by_text("Comments", exact=True).click()
    p.locator("dialog [name=body]").fill("Please review")
    click("dialog .primary")
    expect(p.locator("dialog")).to_contain_text("Please review")
    p.keyboard.press("Escape")
    click(".task-body")
    p.get_by_text("Add subtask", exact=True).click()
    p.locator("dialog [name=title]").fill("Check links")
    click("dialog .primary")
    expect(p.locator(".task")).to_have_count(2)
    assert tasks[-1]["parent_id"] == tasks[-2]["id"]
    assert tasks[-1]["project_id"] == "new"
    click(".profile")
    p.locator("dialog").get_by_text("Preferences", exact=True).click()
    p.locator("dialog [name=theme]").select_option("light")
    expect(p.locator("html")).to_have_attribute("data-theme", "light")
    p.keyboard.press("Escape")
    expect(p.locator("html")).to_have_attribute("data-theme", "system")
    click(".profile")
    p.get_by_text("Security & devices", exact=True).click()
    p.get_by_text("Signed-in devices", exact=True).click()
    expect(p.get_by_text("This device")).to_be_visible()
    p.keyboard.press("Escape")
    click(".profile")
    p.keyboard.press("Escape")
    p.locator("#quick-add input").fill("Unsent team task")
    click(".profile")
    p.get_by_text("Security & devices", exact=True).click()
    p.get_by_text("Change email", exact=True).click()
    p.locator("dialog [name=email]").fill("new@lumina.test")
    p.locator("dialog [name=password]").fill("bad-test-value")
    click("dialog .primary")
    expect(p.locator(".error")).to_have_text("Incorrect current password.")
    expect(p.locator("#quick-add input")).to_have_value("Unsent team task")
    assert signed and p.evaluate(
        "Object.keys(localStorage).some(k=>k.startsWith('lumina.draft.'))"
    )
    p.locator("dialog [name=password]").fill("test-only")
    click("dialog .primary")
    expect(p.locator("dialog h2")).to_have_text("Verify email")
    p.keyboard.press("Escape")
    click(".profile")
    p.get_by_text("Delete account", exact=True).click()
    p.locator("dialog [name=password]").fill("test-only")
    click("dialog .primary")
    expect(p.locator(".error")).to_have_text(
        "Transfer ownership of your shared projects first."
    )
    assert signed and not p.locator(".reload").count()
    p.keyboard.press("Escape")
    click(".profile")
    p.get_by_text("Sign out", exact=True).click()
    p.locator("#auth-theme").wait_for()
    p.goto(f"http://127.0.0.1:{server.server_port}/#reset=qa-code")
    expect(p.locator("input[name=token]")).to_have_value("qa-code")
    assert "#" not in p.url
    p.locator("input[name=password]").fill("test-only")
    click(".auth-submit")
    expect(p.locator("input[name=email]")).to_be_visible()
    p.goto(f"http://127.0.0.1:{server.server_port}/#invite=qa-invite")
    expect(p.locator("input[name=token]")).to_have_value("qa-invite")
    p.locator("input[name=name]").fill("Test")
    p.locator("input[name=email]").fill("demo@lumina.test")
    p.locator("input[name=password]").fill("test-only")
    click(".auth-submit")
    expect(p.locator("form[data-mode=verify]")).to_be_visible()
    p.locator("input[name=token]").fill("qa-verify")
    click(".auth-submit")
    expect(p.locator("form[data-mode=login]")).to_be_visible()
    p.goto(f"http://127.0.0.1:{server.server_port}/")
    profile["onboarded"] = False
    signin()
    expect(p.locator("dialog h2")).to_have_text("Make Lumina yours")
    p.locator("dialog [name=theme]").select_option("light")
    click("dialog .primary")
    expect(p.locator("dialog")).to_have_count(0)
    assert profile["onboarded"] and profile["theme"] == "light"
    p.locator("#quick-add input").fill("Private unsent draft")
    p.reload()
    expect(p.locator("#quick-add input")).to_have_value("Private unsent draft")
    signed = False
    p.evaluate("window.dispatchEvent(new Event('online'))")
    p.locator("#auth-form").wait_for()
    assert p.evaluate(
        "Object.keys(localStorage).every(k=>!k.startsWith('lumina.draft.'))"
    )
    assert not errors, errors
    print("Browser interactions passed", len(calls), "requests")
    browser.close()
server.shutdown()
