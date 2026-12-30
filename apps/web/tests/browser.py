"""Run after trunk build --release with Playwright Chromium installed."""

import os
import journal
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
    ("127.0.0.1", 0),
    partial(Static, directory=os.getenv("LUMINA_WEB_DIST", str(root / "dist"))),
)
Thread(target=server.serve_forever, daemon=True).start()


def now():
    return datetime.now(timezone.utc)


today = now().astimezone(ZoneInfo("Asia/Kuala_Lumpur")).date().isoformat()


def on_day(offset):
    return (datetime.fromisoformat(today).date() + timedelta(days=offset)).isoformat()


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
projects[0]["members"].append(dict(id="sam", name="Sam Field"))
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
        ("Organize the reference library", 4, "2", ["Research"]),
        ("Book a studio visit", 0, "0", ["Design"]),
        ("Water the balcony herbs", 0, "1", ["Garden"]),
    ]
):
    tasks.append(
        dict(
            id=str(i),
            title=title,
            notes="",
            created_by="me",
            completed=i in (5, 6),
            in_progress=i in (0, 3, 7),
            created_at=(now() - timedelta(days=10 - i)).isoformat(),
            project_id=project,
            labels=labels,
            priority=priority,
            scheduled_on=today,
            recurrence="none",
            version=1,
        )
    )
tasks[0].update(
    due_on=on_day(2),
    assignee_id="sam",
    reminder_at="2027-01-24T15:00:00Z",
    notes="Nursery",
)
tasks[1].update(scheduled_on=on_day(-1), assignee_id="me")
tasks[7].update(scheduled_on=on_day(1))
tasks[8].update(scheduled_on=None)
tasks[9].update(scheduled_on=on_day(3))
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
signed = False
conflict = False
offline = False
calls = []
comments = []
invitations = []
starts = []
fail_start = False


def api(route):
    global signed, conflict
    req = route.request
    path = req.url.split("/api/v1")[-1]
    verb = req.method
    if verb != "GET":
        assert req.headers.get("x-lumina") == "1"
    v = (
        req.post_data_json
        if "application/json" in req.headers.get("content-type", "")
        else {}
    )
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
    if path == "/invitations/accept":
        assert v["token"] == "invite-studio"
        return reply(projects[0])
    if path == "/projects/new/invitations":
        invite = dict(
            id="sent",
            project_id="new",
            project_name=projects[-1]["name"],
            email=v["email"],
            expires_at=now().isoformat(),
        )
        invitations.append(invite)
        return reply(invite)
    if path == "/invitations":
        return reply(dict(items=invitations))
    if path == "/invitations/sent" and verb == "DELETE":
        invitations.clear()
        return reply(dict(ok=True))
    if path == "/projects/new" and verb == "PUT":
        projects[-1].update(v)
        projects[-1]["version"] += 1
        return reply(projects[-1])
    if path.startswith("/projects/new?") and verb == "DELETE":
        projects.pop()
        return reply(dict(ok=True))
    if path == "/tasks/bulk":
        for item in v["tasks"]:
            t = tasks[int(item["id"])]
            assert t["version"] == item["version"]
            t["completed"] = v["completed"]
            t["in_progress"] = False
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
        assert t["project_id"] == v["project_id"]
        assert v["version"] == t["version"]
        assert not (v["in_progress"] and v["completed"])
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
        return journal.route_journal(route, path, verb, v, conflict, reply)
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
        p.screenshot(
            path=str(out / (name + ".png")), full_page=name.startswith("tasks-calendar")
        )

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
    scope = p.get_by_label("Project scope")
    completed = p.get_by_label("Show completed", exact=True)
    search = p.locator("#search")

    def layout(name):
        click(f'[data-layout="{name}"]')

    def capture_layouts():
        for name in ["List", "Board", "Calendar"]:
            layout(name)
            for theme in ["light", "dark"]:
                p.emulate_media(color_scheme=theme)
                screenshot("tasks-" + name.lower() + "-" + theme)
            for width in [900, 375, 320]:
                p.set_viewport_size({"width": width, "height": 812})
                assert p.evaluate("document.documentElement.scrollWidth<=innerWidth"), (
                    name,
                    width,
                )
                if width == 375:
                    screenshot("tasks-" + name.lower() + "-narrow")
            p.set_viewport_size({"width": 1280, "height": 840})
        layout("List")

    expect(p.locator("[data-nav]")).to_have_count(4)
    expect(p.locator(".task")).to_have_count(8)
    expect(p.locator(".group h3")).to_have_count(4)
    expect(p.locator(".daily")).to_be_hidden()
    capture_layouts()
    scope.select_option("accept")
    expect(p.locator("dialog")).to_contain_text("Project invitation code")
    p.keyboard.press("Escape")
    expect(scope).to_have_value("")
    for name in ["Calendar", "Board"]:
        layout(name)
        click("[data-do=daily]")
        expect(p.locator(".daily")).to_be_visible()
        p.keyboard.press("Escape")
        expect(p.locator(".daily")).to_be_hidden()
    layout("List")

    def filter_by(label, value):
        click("[data-do=filter]")
        p.locator(".filters").get_by_label(label, exact=True).select_option(value)
        click(".filters .primary")

    def reset():
        click("[data-do=reset]")

    def day(offset):
        return p.locator(f'[data-day="{on_day(offset)}"]')

    def card(index):
        return p.locator(f'.task[data-task="{index}"]')

    scope.select_option("0")
    search.fill("nURsery")
    expect(card(0)).to_be_visible()
    expect(p.locator(".task")).to_have_count(1)
    search.fill("garden")
    expect(p.locator(".task")).to_have_count(0)
    search.fill("DESIGN")
    expect(p.locator(".task")).to_have_count(2)
    p.get_by_label("Group", exact=True).select_option("Assignee")
    p.get_by_label("Sort", exact=True).select_option("Priority")
    click(".group h3 button")
    click("[data-do=bulk]")
    expect(p.locator("dialog input")).to_have_count(1)
    p.keyboard.press("Escape")
    layout("Board")
    expect(p.get_by_label("Group", exact=True)).to_be_hidden()
    expect(p.locator(".task")).to_have_count(2)
    click("[data-nav=Insights]")
    click("[data-nav=Tasks]")
    expect(p.locator(".board")).to_be_visible()
    expect(scope).to_have_value("0")
    expect(search).to_have_value("DESIGN")
    layout("List")
    expect(p.get_by_label("Group", exact=True)).to_have_value("Assignee")
    expect(p.get_by_label("Sort", exact=True)).to_have_value("Priority")
    expect(p.locator(".task")).to_have_count(1)
    reset()
    expect(scope).to_have_value("")
    expect(search).to_have_value("")
    for group in ["None", "Project", "Priority", "Status", "Date"]:
        p.get_by_label("Group", exact=True).select_option(group)
        expect(p.locator(".task")).to_have_count(8)
    filter_by("Assignee", "self")
    expect(card(1)).to_be_visible()
    expect(p.locator(".task")).to_have_count(1)
    filter_by("Assignee", "sam")
    filter_by("Status", "In progress")
    filter_by("Priority", "Urgent")
    click("[data-do=filter]")
    p.locator(".filters").get_by_label("Date", exact=True).select_option("Custom range")
    expect(p.get_by_label("From", exact=True)).to_have_value(today)
    expect(p.get_by_label("Through", exact=True)).to_have_value(today)
    p.get_by_label("Through", exact=True).fill(on_day(-1))
    expect(p.locator(".filters .late")).to_be_visible()
    p.get_by_label("From", exact=True).fill(today)
    p.get_by_label("Through", exact=True).fill(today)
    p.get_by_label("Design", exact=True).check()
    p.get_by_label("Draft", exact=True).check()
    screenshot("tasks-filters")
    click(".filters .primary")
    expect(p.locator(".task")).to_have_count(1)
    expect(card(0)).to_be_visible()
    click("[data-do=daily]")
    expect(p.locator(".progress")).to_contain_text("2 / 7")
    screenshot("tasks-daily")
    p.set_viewport_size({"width": 375, "height": 812})
    screenshot("tasks-daily-narrow")
    p.keyboard.press("Escape")
    expect(p.locator(".daily")).to_be_hidden()
    p.set_viewport_size({"width": 1280, "height": 840})
    reset()
    for date_filter, size in [
        ("No date", 1),
        ("Tomorrow", 1),
        ("Overdue", 1),
        ("Today", 4),
        ("Upcoming", 2),
    ]:
        filter_by("Date", date_filter)
        expect(p.locator(".task")).to_have_count(size)
    reset()
    filter_by("Priority", "None")
    filter_by("Assignee", "unassigned")
    expect(p.locator(".task")).to_have_count(4)
    reset()
    filter_by("Status", "Done")
    expect(completed).to_be_checked()
    expect(p.locator(".task")).to_have_count(2)
    completed.uncheck()
    expect(p.locator(".task")).to_have_count(8)

    def lane(name):
        return p.locator(f'[data-lane="{name}"]')

    layout("Board")
    card(1).drag_to(lane("In progress"), target_position={"x": 12, "y": 12})
    expect(lane("In progress").locator('[data-task="1"]')).to_be_visible()
    assert tasks[1]["in_progress"] and not tasks[1]["completed"]
    card(1).drag_to(lane("Done"), target_position={"x": 12, "y": 12})
    expect(card(1)).to_have_count(0)
    assert not tasks[1]["in_progress"] and tasks[1]["completed"]
    click(".reveal")
    expect(lane("Done").locator(".task")).to_have_count(3)
    status_menu = card(1).locator("select")
    status_menu.focus()
    expect(status_menu).to_have_value("Done")
    status_menu.press("i")
    expect(lane("In progress").locator('[data-task="1"]')).to_be_visible()
    card(1).locator(".task-body").click()
    expect(p.locator("dialog [name=status]")).to_have_value("In progress")
    p.locator("dialog [name=status]").select_option("To do")
    click("dialog .primary")
    expect(lane("To do").locator('[data-task="1"]')).to_be_visible()
    conflict = True
    status_menu.select_option("Done")
    expect(p.locator("#status")).to_contain_text("another device")
    expect(status_menu).to_have_value("To do")
    conflict = False
    offline = True
    status_menu.select_option("In progress")
    expect(p.locator("#status")).to_contain_text("Connection")
    expect(status_menu).to_have_value("To do")
    offline = False
    expect(p.locator("#status")).to_be_empty(timeout=7000)
    reset()
    layout("Calendar")
    expect(p.locator(".weekday").first).to_have_text("Mon")
    expect(day(0).locator("summary")).to_be_visible()
    p.set_viewport_size({"width": 375, "height": 812})
    day(0).locator(".day-count").click()
    expect(p.locator("dialog .task")).to_have_count(4)
    p.keyboard.press("Escape")
    p.set_viewport_size({"width": 1280, "height": 840})
    day(0).locator("summary").click()
    expect(day(0).locator(".calendar-task").last).to_be_visible()
    click("[aria-label='Previous period']")
    expect(p.locator(".calendar-nav h2")).not_to_have_text(
        datetime.fromisoformat(today).strftime("%B %Y")
    )
    click("[aria-label='Next period']")
    p.get_by_role("button", name="Today", exact=True).click()
    p.get_by_role("button", name="Week", exact=True).click()
    expect(p.locator(".day")).to_have_count(7)
    click("[data-do=drawer]")
    screenshot("tasks-week")
    expect(day(0).locator(".calendar-task")).to_have_count(4)
    p.set_viewport_size({"width": 375, "height": 812})
    screenshot("tasks-week-narrow")
    p.set_viewport_size({"width": 1280, "height": 840})
    p.locator(".undated button").drag_to(day(0))
    expect(day(0).locator('[data-id="8"]')).to_be_visible()
    assert tasks[8]["scheduled_on"] == today
    p.get_by_role("button", name="Month", exact=True).click()
    day(0).locator("summary").click()
    target_offset = 1 if day(3).count() else -1
    day(0).scroll_into_view_if_needed()
    day(0).locator('[data-id="0"]').drag_to(
        day(target_offset), target_position={"x": 12, "y": 12}
    )
    expect(day(target_offset).locator('[data-id="0"]')).to_be_visible()
    assert (
        tasks[0]["due_on"] == on_day(2)
        and tasks[0]["reminder_at"] == "2027-01-24T15:00:00Z"
    )
    if not day(3).count():
        # Simulate a nearer deadline when the current month ends this week.
        tasks[0]["due_on"] = tasks[0]["scheduled_on"]
        p.evaluate("window.dispatchEvent(new Event('online'))")
        expect(day(target_offset).locator('[data-id="0"] small')).to_have_count(0)
    before = calls.count(("PUT", "/tasks/0"))
    day(target_offset).locator('[data-id="0"]').drag_to(
        day(3) if day(3).count() else day(target_offset + 1),
        target_position={"x": 12, "y": 12},
    )
    expect(p.locator(".error")).to_contain_text("deadline")
    assert before == calls.count(("PUT", "/tasks/0"))
    p.keyboard.press("Escape")
    day(target_offset).locator('[data-id="0"]').click()
    expect(p.locator("dialog [name=scheduled_on]")).to_have_value(on_day(target_offset))
    p.keyboard.press("Escape")
    scope.select_option("2")
    day(0).locator(".day-number").click()
    expect(p.locator("dialog [name=project_id]")).to_have_value("2")
    expect(p.locator("dialog [name=scheduled_on]")).to_have_value(today)
    p.locator("dialog [name=title]").fill("Calendar appointment")
    click("dialog .primary")
    expect(day(0).get_by_text("Calendar appointment")).to_be_visible()
    assert tasks[-1]["project_id"] == "2" and tasks[-1]["scheduled_on"] == today
    reset()

    p.emulate_media(color_scheme="light", reduced_motion="reduce")
    # Reopen drafts from each old page under another active scope.
    old = {
        "Today": ("", today),
        "Inbox": ("", ""),
        "Upcoming": ("", on_day(1)),
        "0": ("0", ""),
    }
    p.evaluate(
        """keys => keys.forEach(key=>localStorage.setItem('lumina.draft.me.quick.'+key, JSON.stringify('Legacy '+key)))""",
        list(old),
    )
    profile["week_start"] = 0
    p.reload()
    expect(p.locator(".recovery button")).to_have_count(4)
    scope.select_option("1")
    layout("Calendar")
    expect(p.locator(".weekday").first).to_have_text("Sun")
    for name, (project, scheduled) in old.items():
        label = "Studio" if project else name
        p.get_by_text("Recover · " + label, exact=True).click()
        expect(p.locator("dialog [name=title]")).to_have_value("Legacy " + name)
        expect(p.locator("dialog [name=project_id]")).to_have_value(project)
        expect(p.locator("dialog [name=scheduled_on]")).to_have_value(scheduled)
        p.keyboard.press("Escape")
    p.get_by_text("Recover · Inbox", exact=True).click()
    click("dialog .primary")
    expect(p.locator(".recovery button")).to_have_count(3)
    assert not tasks[-1]["project_id"] and not tasks[-1]["scheduled_on"]
    profile["week_start"] = 1
    reset()
    p.locator("#quick-title").fill("Personal note")
    scope.select_option("0")
    expect(p.locator("#quick-title")).to_have_value("")
    p.locator("#quick-title").fill("Studio note")
    scope.select_option("personal")
    expect(p.locator("#quick-title")).to_have_value("Personal note")
    reset()
    p.locator("#quick-add input").fill("Send the outline")
    p.locator("#quick-add input").press("Enter")
    expect(p.get_by_text("Send the outline")).to_be_visible()
    p.get_by_text("Send the outline", exact=True).click()
    expect(p.locator("dialog [name=title]")).to_have_value("Send the outline")
    expect(p.locator("dialog").get_by_text("Comments", exact=True)).to_have_count(0)
    p.keyboard.press("Escape")
    completed.check()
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
    click("[data-do=daily]")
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
    journal.check_editor(p, click, screenshot, globals())
    click("[data-nav=Insights]")
    expect(p.get_by_text("Last 30 days")).to_be_visible()
    click("[data-nav=Tasks]")
    click(".profile")
    p.get_by_role("button", name="Accept invitation", exact=True).click()
    p.locator("dialog [name=token]").fill("invite-studio")
    click("dialog .primary")
    expect(scope).to_have_value("0")
    expect(p.locator("#quick-title")).to_have_value("Studio note")
    scope.select_option("create")
    p.locator("dialog [name=name]").fill("The new team")
    click("dialog .primary")
    expect(scope).to_have_value("new")
    expect(p.locator(".empty")).to_be_visible()

    def manage(action):
        click("[data-do=project]")
        p.locator("dialog").get_by_text(action, exact=True).click()

    manage("Edit project")
    p.locator("dialog [name=name]").fill("Editorial team")
    click("dialog .primary")
    expect(scope.locator("option:checked")).to_have_text("Editorial team")
    manage("Invite a member")
    p.locator("dialog [name=email]").fill("sam@lumina.test")
    click("dialog .primary")
    expect(p.locator("dialog")).to_have_count(0)
    manage("Sent invitations")
    expect(p.locator("dialog")).to_contain_text("sam@lumina.test")
    p.get_by_text("Revoke", exact=True).click()
    click("dialog .primary")
    expect(p.locator("dialog")).to_have_count(0)
    assert not invitations
    manage("Members (2)")
    p.get_by_text("Transfer ownership", exact=True).click()
    expect(p.locator("dialog")).to_contain_text("Sam Field")
    p.keyboard.press("Escape")
    p.keyboard.press("c")
    expect(p.locator("dialog [name=project_id]")).to_have_value("")
    expect(p.locator("dialog [name=scheduled_on]")).to_have_value("")
    p.keyboard.press("Escape")
    click("[data-do=create]")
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
    manage("Delete project")
    click("dialog .primary")
    expect(scope).to_have_value("")
    expect(p.locator("#quick-title")).to_have_value("")
    expect(p.get_by_text("Shared task", exact=True)).to_have_count(0)
    # Lose access while composing. A stale request must never target Personal.
    scope.select_option("2")
    click("[data-do=create]")
    p.locator("dialog [name=title]").fill("Only for Writing")
    projects.pop()
    p.evaluate("window.dispatchEvent(new Event('online'))")
    expect(scope).to_have_value("")
    before = calls.count(("POST", "/tasks"))
    click("dialog .primary")
    expect(p.locator(".error")).to_contain_text("Project unavailable")
    assert calls.count(("POST", "/tasks")) == before
    p.keyboard.press("Escape")
    click("[data-do=create]")
    expect(p.locator("dialog [name=title]")).to_have_value("")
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
