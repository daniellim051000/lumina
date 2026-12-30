"""Owner-only REST fixtures and interaction checks for the compiled WASM editor."""

from copy import deepcopy
from datetime import datetime, timezone, timedelta
from pathlib import Path
from urllib.parse import urlsplit, parse_qs
from uuid import uuid4
import json
import re
from playwright.sync_api import expect

fixture = json.loads(
    (
        Path(__file__).resolve().parents[3] / "contracts/fixtures/journal-v1.json"
    ).read_text()
)
cover = fixture["cover_id"]
pages = {}
templates = {}
image = None
revisions = {}
writes = []
delayed = []
parsed = []
asset_posts = []


def uid():
    return str(uuid4())


def now():
    return datetime.now(timezone.utc)


def span(text, marks=None, **kw):
    return dict(text=text, marks=marks or [], **kw)


def block(kind, text="", **kw):
    return dict(
        id=uid(), kind=kind, content=[span(text)] if text else [], children=[], **kw
    )


def page(title, icon, tags, text, days):
    stamp = (now() - timedelta(days=days)).replace(hour=0, minute=18).isoformat()
    doc = dict(
        schema_version=1,
        title=title,
        font="serif",
        text_size="normal",
        wide=False,
        cover_y=50,
        icon=icon,
        blocks=[block("paragraph", text)],
    )
    p = dict(
        id=uid(),
        version=1,
        document=doc,
        tags=tags,
        favorite=False,
        locked=False,
        links=[],
        backlinks=[],
        created_at=stamp,
        updated_at=stamp,
    )
    pages[p["id"]] = p
    return p


def ref(p):
    return dict(id=p["id"], title=p["document"]["title"])


first = page(
    "The first ferry home",
    "🌊",
    ["Travel", "Reflection"],
    "The harbour was still blue when we left. A line of gulls followed us out past the breakwater, then turned back all at once.",
    0,
)
second = page(
    "Notes from the sound",
    "🪶",
    ["Field notes"],
    "A list of things I heard from the pier.",
    1,
)
page(
    "A week of small rituals",
    "🌱",
    ["Weekly"],
    "Starting the day before opening my phone.",
    2,
)["favorite"] = True
page(
    "The books by my bed", "📚", ["Reading"], "An atlas and a collection of essays.", 4
)
page("Things to keep", "☀️", ["Gratitude"], "Letters, postcards, the first proof.", 5)
page("A long walk", "🍂", ["Outdoors"], "An hour in the park.", 8)
first["favorite"] = True
first["document"]["cover_id"] = cover
first["document"]["cover_y"] = 52
first["document"]["blocks"].extend(
    [
        block("h2", "What I want to remember"),
        dict(
            block("paragraph"),
            content=[
                span("The light on the water"),
                span(" just before sunrise", ["italic"]),
                span(", the warmth of the paper cup, and a whole hour with "),
                span("nowhere else to be", highlight="amber"),
                span("."),
            ],
        ),
        block("todo", "Print the photograph from the upper deck", checked=False),
        block("todo", "Send the field recording to June", checked=True),
        block(
            "callout", "Take the slow way back more often.", icon="🌿", color="accent"
        ),
        dict(
            block("paragraph"),
            content=[
                span("From yesterday  "),
                span(second["document"]["title"], page_id=second["id"]),
            ],
        ),
        *fixture["blocks"][2:],
    ]
)
first["links"] = [ref(second)]
second["backlinks"] = [ref(first)]
revisions[first["id"]] = dict(
    document=dict(deepcopy(first["document"]), title="Earlier passage"),
    version=1,
    tags=[],
    favorite=False,
    locked=False,
)
for name in [
    "Morning intentions",
    "Evening reflection",
    "Daily gratitude",
    "Weekly review",
    "Brain dump",
    "Meeting notes",
]:
    key = uid()
    templates[key] = dict(
        id=key,
        name=name,
        built_in=True,
        version=1,
        tags=[],
        document=dict(
            deepcopy(second["document"]),
            title=name,
            blocks=[block("todo", "First intention", checked=False)],
        ),
    )


def route_journal(route, path, verb, v, conflict, reply):
    parts = urlsplit(path)
    args = {k: values[0] for k, values in parse_qs(parts.query).items()}
    pieces = parts.path.strip("/").split("/")
    if parts.path == "/journal/pages":
        items = []
        for p in pages.values():
            d = p["document"]
            text = " ".join(s["text"] for b in d["blocks"] for s in b["content"])
            if (
                args.get("q", "").lower()
                not in (" ".join([d["title"], text, *p["tags"]])).lower()
            ):
                continue
            if (args.get("view") == "trash") != bool(p.get("deleted_at")):
                continue
            if args.get("view") == "favorites" and not p["favorite"]:
                continue
            items.append(
                dict(
                    {
                        k: val
                        for k, val in p.items()
                        if k not in ("document", "links", "backlinks")
                    },
                    title=d["title"],
                    icon=d.get("icon"),
                    excerpt=text[:100],
                )
            )
        items.sort(key=lambda i: i["created_at"], reverse=True)
        at = int(args.get("cursor", 0))
        return reply(
            dict(
                items=items[at : at + 5],
                next_cursor=str(at + 5) if len(items) > at + 5 else None,
            )
        )
    if pieces[1] == "assets":
        if verb == "POST":
            assert route.request.headers["content-type"] == "image/png"
            asset_posts.append(route.request.post_data_buffer)
            return reply(dict(id=cover, width=900, height=500))
        return route.fulfill(body=image, content_type="image/png")
    if pieces[1] == "templates":
        if verb == "GET":
            return reply(dict(items=list(templates.values())))
        key = pieces[2]
        if verb == "PUT":
            assert v.get("version") == templates.get(key, {}).get("version")
            templates[key] = dict(
                v, id=key, version=v.get("version", 0) + 1, built_in=False
            )
            return reply(templates[key])
        assert int(args["version"]) == templates[key]["version"]
        del templates[key]
        return reply(dict(ok=True))
    if pieces[1] == "markdown":
        parsed.append(v["markdown"])
        return reply(
            dict(
                fixture,
                cover_id=None,
                blocks=[
                    block("h2", "From the Markdown parser"),
                    block("paragraph", "Converted body"),
                ],
            )
        )
    assert pieces[1] == "pages"
    key = pieces[2]
    p = pages.get(key)
    if verb == "PUT":
        writes.append(deepcopy(v))
        if conflict or (p and v.get("version") != p["version"]):
            return reply(dict(code="conflict", message="Edited elsewhere."), 409)
        if not p:
            assert "version" not in v
            p = pages[key] = dict(
                id=key, links=[], backlinks=[], created_at=now().isoformat(), version=0
            )
        v["version"] = p["version"] + 1
        p.update(v, updated_at=now().isoformat())
        ids = []

        def check(blocks):
            for b in blocks:
                assert b["id"] not in ids
                ids.append(b["id"])
                check(b["children"])

        check(p["document"]["blocks"])
        if p["document"]["title"] == "Held write":
            delayed.append((reply, deepcopy(p)))
            return
        return reply(p)
    if not p:
        return reply(dict(code="not_found", message="Unavailable"), 404)
    if parts.path.endswith("/export"):
        return route.fulfill(body=b"journal", content_type="application/octet-stream")
    if parts.path.endswith("/history"):
        return reply(
            dict(
                items=[
                    dict(
                        id="past",
                        title="Earlier passage",
                        version=1,
                        created_at=now().isoformat(),
                    )
                ]
            )
        )
    if parts.path.endswith("/past"):
        if verb == "GET":
            return reply(revisions[key])
        assert v["version"] == p["version"]
        p["document"] = deepcopy(revisions[key]["document"])
        p["version"] += 1
    if verb == "DELETE":
        assert int(args["version"]) == p["version"]
        if parts.path.endswith("/purge"):
            del pages[key]
        else:
            p["deleted_at"] = now().isoformat()
            p["version"] += 1
        return reply(dict(ok=True))
    if parts.path.endswith("/restore"):
        assert v["version"] == p["version"]
        p["deleted_at"] = None
        p["version"] += 1
    return reply(p)


def check_editor(p, click, screenshot, state):
    global image
    art = p.context.browser.new_page()
    art.set_viewport_size(dict(width=1000, height=586))
    art.goto((Path(__file__).resolve().parents[1] / "assets/dawn.svg").as_uri())
    image = art.screenshot()
    art.close()
    p.emulate_media(color_scheme="light")
    click("[data-nav=Journal]")
    title = p.locator(".j-title")
    expect(title).to_have_text("The first ferry home")
    expect(p.locator("#j-cover img")).to_have_attribute("src", re.compile("^blob:"))
    screenshot("journal-light")
    # The icon overlaps the bottom of the cover. A real pointer must still
    # reach the controls on the right without hitting the page header.
    p.locator("#j-cover img").hover()
    p.locator('[data-act="reposition"]').click(trial=True)
    p.mouse.move(2, 2)
    p.emulate_media(color_scheme="dark")
    screenshot("journal-dark")
    p.set_viewport_size(dict(width=375, height=812))
    screenshot("journal-narrow")
    assert p.evaluate("document.documentElement.scrollWidth<=innerWidth")
    click("[data-act=timeline]")
    expect(p.locator("#j-list")).to_be_visible()
    p.mouse.click(350, 330)
    p.set_viewport_size(dict(width=1280, height=840))
    p.emulate_media(color_scheme="light")

    def act(a):
        click(f'[data-act="{a}"]')

    def saved():
        expect(p.locator("#j-state")).to_have_text("Saved")

    def press(k):
        p.keyboard.press(k)

    def type_text(text):
        p.keyboard.type(text)

    # A clean page reflects a native edit, but a focused text editor is never
    # unmounted from under a cursor, even before the first local keystroke.
    first["document"]["title"] = "Ferry log"
    first["version"] += 1
    p.evaluate("window.dispatchEvent(new Event('online'))")
    expect(title).to_have_text("Ferry log")
    title.focus()
    first["document"]["title"] = "The first ferry home"
    first["version"] += 1
    p.evaluate("window.dispatchEvent(new Event('online'))")
    expect(p.locator("#j-warning")).to_contain_text("changed elsewhere")
    expect(title).to_have_text("Ferry log")
    expect(title).to_be_focused()
    act("reload")
    expect(title).to_have_text("The first ferry home")

    # Follow a page link and revisit the link's original text block.
    click("[data-ref]")
    expect(title).to_have_text("Notes from the sound")
    act("back")
    expect(title).to_have_text("The first ferry home")
    expect(p.locator(".j-text").filter(has=p.locator("[data-ref]"))).to_be_focused()
    act("forward")
    expect(title).to_have_text("Notes from the sound")
    act("back")
    expect(title).to_have_text("The first ferry home")

    act("timeline")
    act("more")
    expect(p.locator(".j-item")).to_have_count(6)
    act("favorites")
    expect(p.locator(".j-item")).to_have_count(2)
    act("all")
    search = p.locator("#j-search")
    search.fill("atlas")
    expect(p.locator(".j-item")).to_have_count(1)
    search.fill("")
    expect(p.locator(".j-item")).to_have_count(5)
    act("new")
    title.fill("A quiet morning")
    press("Enter")
    type_text("# Dawn")
    press("Enter")
    type_text("A **quiet** morning.")
    expect(p.locator(".j-text .bold")).to_have_text("quiet")
    expect(p.locator("[data-kind=h1]")).to_contain_text("Dawn")
    press("Enter")
    type_text("/td")
    screenshot("journal-palette")
    press("Enter")
    type_text("Walk by the water")
    expect(p.locator(".j-check")).to_have_count(1)
    click(".j-check")
    saved()
    act("tags")
    p.locator("#j-value").fill("morning, private")
    press("Enter")
    saved()
    assert writes[-1]["tags"] == ["morning", "private"]
    assert writes[-1]["document"]["blocks"][-1]["checked"]
    assert not p.locator("dialog").count()

    # The body survives unrelated planner refreshes and a save acknowledgement.
    body = p.locator("[data-kind=paragraph] .j-text").first
    body.click()
    press("End")
    p.evaluate("window.probe=document.activeElement")
    type_text(" End")
    state["days"][0]["mood"] = 6
    p.evaluate("window.dispatchEvent(new Event('online'))")
    saved()
    assert p.evaluate(
        "window.probe===document.activeElement && getSelection().isCollapsed"
    )
    press("Shift+ArrowLeft")
    press("Shift+ArrowLeft")
    press("Shift+ArrowLeft")
    act("italic")
    expect(body.locator(".italic")).to_have_text("End")
    press("Control+z")
    expect(body.locator(".italic")).to_have_count(0)
    press("Control+Shift+z")
    expect(body.locator(".italic")).to_have_count(1)
    press("ArrowRight")
    press("Enter")
    type_text("Child")
    press("Tab")
    expect(p.locator("[data-kind=paragraph] .j-kids .j-text")).to_have_text("Child")
    press("Shift+Tab")
    press("Alt+ArrowUp")
    expect(p.locator("#j-blocks>.j-block").nth(1)).to_contain_text("Child")
    press("Home")
    press("Backspace")
    expect(p.locator("[data-kind=h1]")).to_contain_text("DawnChild")
    press("Control+z")
    grip = p.locator("[data-act=grip]")
    target = p.locator("[data-kind=h1] .j-text")
    grip.nth(1).drag_to(target, target_position=dict(x=5, y=2))
    expect(p.locator("#j-blocks>.j-block").first).to_contain_text("Child")
    grip.first.click()
    grip.nth(1).click(modifiers=["Shift"])
    expect(p.locator(".picked")).to_have_count(2)
    act("duplicate")
    expect(p.locator("#j-blocks>.j-block")).to_have_count(6)
    act("options")
    act("undo")
    click("[data-kind=todo] [data-act=grip]")
    act("inbox")
    expect(p.locator("#status")).to_contain_text("personal task")
    task = state["tasks"][-1]
    assert (
        task["title"] == "Walk by the water"
        and not task["project_id"]
        and not task["scheduled_on"]
        and not task["due_on"]
        and not task["notes"]
    )
    act("append")
    press("Control+b")
    type_text("Bold")
    press("Control+b")
    type_text(" and plain")
    expect(p.locator(".j-text").last.locator(".bold")).to_have_text("Bold")
    act("append")
    type_text("/tab")
    press("ArrowDown")
    press("ArrowUp")
    press("Enter")
    cells = p.locator("[data-kind=cell] .j-text")
    cells.first.fill("From")
    press("Tab")
    type_text("To")
    act("row+")
    act("col+")
    expect(cells).to_have_count(16)
    expect(cells.nth(1)).to_have_text("To")
    act("append")
    type_text("/2")
    click('[data-act=choice][data-id="2"]')
    expect(p.locator("[data-kind=column]")).to_have_count(2)
    type_text("Left")
    act("append")
    type_text("> Details")
    press("Enter")
    type_text("Nested")
    act("toggle")
    expect(p.get_by_text("Nested", exact=True)).to_have_count(0)
    act("toggle")
    expect(p.get_by_text("Nested", exact=True)).to_have_count(1)
    act("append")
    type_text("[[ferry")
    expect(p.locator("#j-choices button")).to_have_count(1)
    press("Enter")
    expect(p.locator("[data-ref]")).to_have_text("The first ferry home")
    act("append")
    last = p.locator(".j-text").last
    last.evaluate("""el => {
        el.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}))
        el.textContent='# '
        el.dispatchEvent(new InputEvent('input',{bubbles:true,isComposing:true}))
        el.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,isComposing:true}))
        el.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true}))
    }""")
    assert last.evaluate("el=>el.closest('[data-kind]').dataset.kind") == "paragraph"
    act("append")
    last.evaluate(
        """el=>{const d=new DataTransfer();d.setData('text/plain','## A title\\nBody');d.setData('text/html','<img src="https://invalid.tld"/>');el.dispatchEvent(new ClipboardEvent('paste',{clipboardData:d,bubbles:true,cancelable:true}))}"""
    )
    expect(p.get_by_text("Converted body", exact=True)).to_be_visible()
    assert parsed[-1].startswith("## A title") and not p.locator("#j-paper img").count()
    act("append")
    type_text("/img")
    with p.expect_file_chooser() as chooser:
        press("Enter")
    chooser.value.set_files(dict(name="test.png", mimeType="image/png", buffer=image))
    expect(p.locator(".j-image")).to_be_visible()
    expect(p.locator(".j-image")).to_have_attribute("src", re.compile("^blob:"))
    assert asset_posts[-1] == image
    type_text("Caption")
    click("[data-kind=image] [data-act=grip]")
    act("alt")
    p.locator("#j-value").fill("A private view")
    press("Enter")
    expect(p.locator(".j-image")).to_have_attribute("alt", "A private view")
    # Exercise paste/drop uploads as well as picker input. Use a small local PNG.
    for event in ["paste", "drop"]:
        last.evaluate(
            """(el,kind) => {
            const data=new DataTransfer()
            const binary=atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
            data.items.add(new File([Uint8Array.from(binary,c=>c.charCodeAt(0))],"image.png",{type:"image/png"}))
            const init={bubbles:true,cancelable:true,dataTransfer:data,clipboardData:data}
            el.dispatchEvent(kind==="paste"?new ClipboardEvent(kind,init):new DragEvent(kind,init))
        }""",
            event,
        )
        expect(p.locator(".j-image")).to_have_count(2 if event == "paste" else 3)
    assert len(asset_posts) == 3
    # Copy a block to a different page without reusing its identity.
    original_id = p.locator("#j-blocks > .j-block").first.get_attribute("data-block")
    grip.first.click()
    act("copy")
    p.locator("#j-filter").fill("list of things")
    expect(p.locator("#j-choices button")).to_have_count(1)
    with p.expect_response(
        lambda response: (
            response.request.method == "PUT"
            and response.url.endswith("/journal/pages/" + second["id"])
        )
    ) as destination:
        press("Enter")
    assert destination.value.ok
    assert second["document"]["blocks"][-1]["id"] != original_id
    assert second["document"]["blocks"][-1]["content"][0]["text"] == "Child"
    act("options")
    act("wide")
    expect(p.locator("#j-paper")).to_have_class("wide")
    act("zen")
    expect(p.locator("#journal")).to_have_class(re.compile("zen"))
    act("zen")
    act("options")
    act("lock")
    expect(p.locator(".j-text").first).to_have_attribute("contenteditable", "false")
    act("unlock")
    saved()
    act("templates")
    expect(p.locator(".j-template")).to_have_count(6)
    act("save-template")
    p.locator("#j-value").fill("Boat notes")
    press("Enter")
    expect(p.locator(".j-template")).to_have_count(7)
    act("use-template")
    expect(title).to_have_text("Morning intentions")
    saved()
    assert (
        writes[-1]["document"]["blocks"][0]["id"]
        != next(iter(templates.values()))["document"]["blocks"][0]["id"]
    )
    # Failed writes keep the original draft and optimistic version.
    state["conflict"] = True
    title.fill("Keep my draft")
    expect(p.locator("#j-state")).to_have_text("Changed")
    state["conflict"] = False
    act("copy-page")
    saved()
    assert "version" not in writes[-1]
    assert any(i["document"]["title"] == "Morning intentions" for i in pages.values())
    state["offline"] = True
    title.fill("Offline recovery")
    expect(p.locator("#j-state")).to_have_text("Draft")
    state["offline"] = False
    p.evaluate(
        """localStorage.setItem('lumina.draft.me.entry.new',JSON.stringify({id:null,body:'Legacy text',tags:['Recovered'],version:null}))"""
    )
    p.reload()
    click("[data-nav=Journal]")
    expect(title).to_have_text("Offline recovery")
    act("retry")
    saved()
    for ext in ["md", "zip"]:
        act("options")
        with p.expect_download() as info:
            act(ext)
        assert info.value.suggested_filename == f"journal.{ext}"
    act("options")
    act("remove")
    expect(title).not_to_have_text("Offline recovery")
    act("trash")
    item = p.locator(".j-item").filter(has_text="Offline recovery")
    item.click()
    act("restore")
    expect(item).to_have_count(0)
    act("options")
    act("remove")
    item.click()
    p.once("dialog", lambda d: d.accept())
    act("purge")
    expect(item).to_have_count(0)
    act("all")
    p.locator(".j-item").get_by_text("The first ferry home", exact=True).click()
    expect(title).to_have_text("The first ferry home")
    act("options")
    act("history")
    act("preview")
    expect(title).to_have_text("Earlier passage")
    p.once("dialog", lambda d: d.accept())
    act("restore-revision")
    expect(p.locator("[data-act=cancel-preview]")).to_have_count(0)
    expect(title).to_have_text("Earlier passage")
    act("legacy")
    expect(p.locator("#j-blocks")).to_contain_text("Converted body")
    saved()
    assert parsed[-1] == "Legacy text" and writes[-1]["tags"] == ["Recovered"]
    assert not p.evaluate("localStorage.getItem('lumina.draft.me.entry.new')")
    act("options")
    with p.expect_file_chooser() as chooser:
        act("import")
    chooser.value.set_files(
        dict(name="notes.md", mimeType="text/markdown", buffer=b"## Notes")
    )
    expect(
        p.locator("#j-blocks").get_by_text("Converted body", exact=True)
    ).to_have_count(2)
    assert parsed[-1] == "## Notes"
    saved()
    # Editing during a slow acknowledgement must not race a second PUT.
    before = len(writes)
    with p.expect_request(
        lambda req: req.method == "PUT" and "/journal/pages/" in req.url
    ):
        title.fill("Held write")
    title.fill("Edited while saving")
    p.wait_for_timeout(1050)
    assert len(delayed) == 1 and len(writes) == before + 1
    complete, response = delayed.pop()
    complete(response)
    saved()
    assert writes[-1]["version"] == response["version"]
    assert writes[-1]["document"]["title"] == "Edited while saving"
    expect(title).to_have_text("Edited while saving")

    # Open, edit and autosave a page at the documented 100,000 character limit.
    # Keep the first 999 blocks intact when the user edits the last paragraph.
    large = page("Long field recording", "📖", [], "", 7)
    blocks = [block("paragraph", "水" * 100) for _ in range(999)]
    blocks.append(block("paragraph", "海" * (99 - len(large["document"]["title"]))))
    large["document"]["blocks"] = blocks
    search.fill("Long field recording")
    p.locator(".j-item").filter(has_text="Long field recording").click()
    expect(p.locator("#j-blocks > .j-block")).to_have_count(1000)
    last = p.locator("#j-blocks .j-text").last
    last.click()
    # End stops at a visual line break in a wrapped contenteditable. Place
    # the caret at the actual paragraph end before inserting through the IME.
    last.evaluate("""el => {
        const range = document.createRange();
        range.selectNodeContents(el);
        range.collapse(false);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
    }""")
    p.keyboard.insert_text("岸")
    expect(p.locator("#j-foot")).to_contain_text("100000 characters")
    saved()
    updated = writes[-1]["document"]["blocks"]
    assert len(updated) == 1000
    assert updated[0]["id"] == blocks[0]["id"]
    assert updated[-1]["content"][-1]["text"].endswith("岸")
