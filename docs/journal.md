# Journal pages

Each private entry is an editable page. You can create multiple pages per day and record a separate daily mood check-in. The timeline groups pages by date in your profile's time zone. Search across titles, text and tags.

[Web editor in light mode](images/journal-web.png) · [Mac editor in dark mode](images/journal-mac.png)

## Write your first page

1. Open **Journal** and choose **New** or the compose icon. For a starting point, try **Templates** → **Morning intentions**.
2. Give the page a title. Type `##` followed by a space for a heading, or type `/` to browse blocks. Use the arrow keys and Return to pick a command. Escape dismisses it.
3. Select a passage for the formatting toolbar. Drag a block by its handle, or use the handle's menu to change its type. A checkbox stays inside the journal. Choose **Create task** to copy its text to an independent personal task in [Tasks](tasks.md).
4. Type `[[` and choose another entry to link it. The destination shows its incoming links. Back and Forward return to a previous writing position when that block still exists. Use ⌘[ and ⌘] on Mac, or Ctrl+[ and Ctrl+] on Windows and Linux.
5. Use the page menu for layout, history and export. Pick Markdown for readable text or ZIP to include uploaded images. Columns export in reading order. Markdown does not preserve all page styling.

The save indicator distinguishes a local draft from a server save. If two devices make competing edits, keep a separate copy before reloading the other version. Finish saving before signing out. Trash and revision history are retained for 30 days. Permanent deletion cannot be undone.

## Moving from Markdown

Apply the additive migrations before deploying the new API and workers. The backfill converts up to 50 old entries per pass, and opening an unconverted entry converts it immediately. The previous source is kept in original_markdown. Old clients can still read the Markdown list, but a write to an upgraded document returns a conflict. Keep the new server in place when rolling back either client.

The timeline reads a generated title, icon and excerpt without loading full document JSON. The cover and inline images are private assets. Uploads are normalized to PNG, with limits of 10 MiB, 8,192 pixels per side and 16 megapixels. New uploads must be attached to a saved page or template within 24 hours. Removing an image keeps it available to any surviving copy or revision. Once a page is permanently removed, any remaining exclusive image keys are queued for deletion. The storage worker retries failed cleanup.

## Document version 1

The Rust types in `crates/contracts/src/journal.rs` define the wire model. Swift is generated from OpenAPI. A document contains title, optional emoji icon, optional cover_id and vertical position cover_y (0 to 100, default 50), font (serif, sans, mono), text_size (small, normal, large), wide (default false), and ordered blocks. Format version 1 is separate from the page's optimistic concurrency version. A blank title displays as Untitled. The first meaningful edit creates the page.

- Each block has a unique, stable UUID within the page, a kind, content (array of inline runs), and children (array of blocks). Empty arrays are explicit. Never derive identity from position. A move keeps IDs. Duplicate, template insertion and copy assign fresh block IDs recursively.
- A run has text and marks (bold, italic, underline, strike, code). Optional color and highlight use accent, muted, coral, amber, iris or sky from the palette. A run can have one external href (HTTP, HTTPS or mailto) or a page_id. The latter uses the latest matching title from links. Missing references display as unavailable. Never fetch external images from pasted text.
- Text kinds are paragraph, h1, h2, h3, bullet, number, todo (checked), toggle (collapsed), quote, callout (icon and color), and code (language). Code, divider, toc and image have no children. Image asset_id is mandatory, content is the caption, alt is alternative text, width is a percentage and align is left, center or right.
- A table contains row blocks of equal width, each with 1–32 cell blocks with inline content. Use the first row as column headings. A columns block contains 2–4 column blocks, each with ordinary children. Collapse columns into reading order on compact screens. No text on structural containers, divider or toc.
- Limits are 100,000 Unicode characters across title and text, 4,096 blocks including structural blocks, nesting depth 12 and a 500-character title. Unknown format versions must never be replaced by an empty document.

## Operations

All routes below are relative to /api/v1/journal. Use existing session and X-Lumina rules. The complete request and response types are in contracts/openapi.json. Only the owner may access pages, images, revisions, links, templates or exports. An inaccessible ID returns 404.

- GET /pages accepts cursor, q and view (all, favorites, trash). Each page of results contains up to 50 summaries, never full documents. GET /pages/{id} returns a JournalPage including links and backlinks. Use the detail route on selection. A snapshot invalidation must not replace a dirty editor or move the caret.
- PUT /pages/{id} uses a client-created random UUID and JournalWrite. Omit version for creation. Retries use the same UUID. Updates carry the latest version. 409 keeps the local draft and offers reload or save a copy. Locking prevents content edits until explicitly unlocked. Autosave after 900 ms of quiet and at least every ten seconds during continuous editing. Serialize writes per page. Retain private local drafts when offline and remove them on logout or account revocation.
- DELETE /pages/{id}?version= moves to Trash. POST /pages/{id}/restore accepts Version. DELETE /pages/{id}/purge?version= permanently removes a trashed page after confirmation. GET /pages/{id}/history returns revision summaries. GET /pages/{id}/history/{revision} returns a JournalWrite snapshot. POST there with the current Version restores it. Keep recovery points at five-minute intervals during edits and before trash and restore. Trash and revisions expire after 30 days.
- GET /templates includes six built-ins and private templates. PUT /templates/{id} creates or replaces a private template with the same version policy. DELETE /templates/{id}?version= deletes a private template. Applying one copies its content, with fresh block IDs. Built-ins are immutable.
- POST /markdown converts source into a JournalDocument without saving it. Use for import and formatted paste. GET /pages/{id}/export?format=md or zip downloads Markdown or a bundle with assets/{id}.png. POST /assets takes raw PNG, JPEG or WebP, maximum 10 MiB, and returns JournalAsset. GET /assets/{id} returns private PNG bytes. Include authenticated media in the editor via object URLs on web and native image data on Mac.
- The legacy /journal API reads the Markdown projection. Never let legacy writes overwrite an upgraded rich page. Preserve original source, owner, entry ID, dates, tags and version during conversion.

## Shared interaction rules

Use the existing Lumina app sidebar and a collapsible, resizable journal timeline with favorites, search, templates and trash. The writing canvas is the main view. Hide optional controls until hover or keyboard focus, use a selection toolbar and provide a distraction-free mode. New entries and checkboxes are private. **Create task** always creates an unscheduled personal task, even when Tasks is filtered to a shared project.

Support slash commands, recent choices, fuzzy search, Arrow keys, Enter and Escape. Convert #, ##, ###, -, +, *, 1., > (toggle), double quote (quote), [] and - [ ] (todo), triple backtick (code) and --- (divider). Convert bold, italic, strike and inline code markers in place. Double opening brackets open a page picker. Support selection across blocks, drag, keyboard reorder, nesting, split/merge, move to another page, transform, undo and redo. Suspend shortcut handling during IME composition.
