import LuminaCore
import SwiftUI

func journalID() -> String { UUID().uuidString.lowercased() }
extension JournalDocument {
    static func blank() -> Self {
        .init(
            blocks: [.make()], cover_y: 50, font: "serif", schema_version: 1, text_size: "normal", title: "",
            wide: false)
    }
    var name: String { title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Untitled" : title }
    var meaningful: Bool {
        !title.isEmpty || icon != nil || cover_id != nil
            || blocks.contains { $0.kind != "paragraph" || !$0.text.isEmpty || !$0.children.isEmpty }
    }
}
extension JournalPage {
    var input: JournalWrite {
        .init(
            document: document, favorite: favorite, locked: locked, tags: tags,
            version: version == 0 ? nil : version)
    }
    var summary: JournalSummary {
        .init(
            created_at: created_at, deleted_at: deleted_at,
            excerpt: document.blocks.first(where: { !$0.text.isEmpty })?.text ?? "", favorite: favorite,
            icon: document.icon, id: id, locked: locked, tags: tags, title: document.title,
            updated_at: updated_at, version: version)
    }
}

@MainActor @Observable final class JournalBook {
    weak var store: Store?
    var api: API?
    var owner = ""
    var rows: [JournalSummary] = []
    var templates: [JournalTemplate] = []
    var current: JournalSheet?
    struct Visit {
        let id: String
        let caret: JournalFocus?
    }
    private(set) var back: [Visit] = []
    private(set) var forward: [Visit] = []
    var pending: [String: JournalSheet] = [:]
    var legacy: [String] = []
    var query = ""
    var filter = "all"
    var cursor: String?
    var focusMode = false
    var hideList = false
    var compactList = false
    var loading = false
    var message = ""
    var reload = 0
    var recent: [String] = []
    var dragged: [String] = []
    var clipboard: [JournalBlock] = []
    let clipToken = journalID()
    var selectionRequest = UUID()
    private var searchRequest = UUID()
    private var loadedCount = 0
    let images = NSCache<NSString, NSImage>()
    private func directory(_ id: String) -> URL {
        let key = Data(id.utf8).base64EncodedString().replacingOccurrences(of: "/", with: "_")
        return URL.applicationSupportDirectory.appending(
            path: "Lumina/Journal/\(key)", directoryHint: .isDirectory)
    }
    func connect(_ s: Store) {
        guard let id = s.user?.id else { return }
        store = s
        owner = id
        api = s.api
        images.totalCostLimit = 64 * 1024 * 1024
        legacy = (UserDefaults.standard.dictionary(forKey: "drafts." + id) ?? [:]).keys.filter {
            $0.hasPrefix("journal.")
        }
        let dir = directory(id)
        for file in (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil))
            ?? [] where file.pathExtension == "json"
        {
            guard let p = try? JSONDecoder().decode(JournalPage.self, from: Data(contentsOf: file)),
                p.document.schema_version == 1, file.lastPathComponent == p.id + ".json",
                UUID(uuidString: p.id) != nil
            else {
                message = "A saved draft needs a newer version of Lumina."
                continue
            }
            let sheet = JournalSheet(self, p)
            sheet.dirty = true
            sheet.issue = "Recovered draft"
            pending[p.id] = sheet
        }
        current = pending.values.max(by: { $0.data.updated_at < $1.data.updated_at })
    }
    func clear(_ id: String) {
        back.removeAll()
        forward.removeAll()
        api = nil
        store = nil
        selectionRequest = UUID()
        searchRequest = UUID()
        for p in pending.values { p.timer?.cancel() }
        pending = [:]
        current = nil
        clipboard = []
        images.removeAllObjects()
        try? FileManager.default.removeItem(at: directory(id))
    }
    func persist(_ sheet: JournalSheet) {
        guard !owner.isEmpty, api != nil else { return }
        var dir = directory(owner)
        guard UUID(uuidString: sheet.id) != nil else {
            message = "Unable to store a draft with this page ID."
            return
        }
        let path = dir.appendingPathComponent(sheet.id + ".json")
        if sheet.dirty {
            if pending[sheet.id] !== sheet { pending[sheet.id] = sheet }
            do {
                if !FileManager.default.fileExists(atPath: dir.path) {
                    try FileManager.default.createDirectory(
                        at: dir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
                    var flags = URLResourceValues()
                    flags.isExcludedFromBackup = true
                    try dir.setResourceValues(flags)
                }
                try JSONEncoder().encode(sheet.data).write(to: path, options: .atomic)
            } catch { message = "Couldn’t keep a local draft. Leave Lumina open until it saves." }
        } else {
            pending[sheet.id] = nil
            if FileManager.default.fileExists(atPath: path.path) {
                do { try FileManager.default.removeItem(at: path) } catch {
                    message = "Couldn’t remove the local draft."
                }
            }
        }
    }
    func failed(_ error: Error) {
        guard api != nil, !Task.isCancelled else { return }
        if (error as? ServiceError)?.status == 401 {
            store?.handle(error)
        } else {
            message = error.localizedDescription
        }
    }
    func run(_ work: @escaping @MainActor (API) async throws -> Void) {
        guard let api else { return }
        Task {
            guard self.api != nil else { return }
            do { try await work(api) } catch { failed(error) }
        }
    }
    func refresh(more: Bool = false) async {
        guard let api else { return }
        let token = UUID()
        searchRequest = token
        loading = true
        defer { if token == searchRequest { loading = false } }
        let q = query
        let view = filter
        do {
            var next = more ? cursor : nil
            var list = more ? rows : []
            repeat {
                let result = try await api.journalPages(cursor: next, q: q.isEmpty ? nil : q, view: view)
                guard token == searchRequest, !Task.isCancelled, q == query, view == filter else { return }
                let known = Set(list.map(\.id))
                list += result.items.filter { !known.contains($0.id) }
                next = result.next_cursor
            } while !more && next != nil && list.count < loadedCount
            rows = list
            cursor = next
            loadedCount = list.count
            if more { return }
            if let sheet = current {
                if !sheet.dirty && !sheet.marked && !sheet.busy && sheet.data.version > 0 && !sheet.previewing
                {
                    await select(sheet.id, refresh: true)
                }
            } else if let id = list.first?.id {
                await select(id)
            } else if view == "all" && q.isEmpty {
                new()
            }
        } catch { if token == searchRequest { failed(error) } }
    }
    func resetList() {
        loadedCount = 0
        cursor = nil
        rows = []
        searchRequest = UUID()
    }
    func open(_ id: String) {
        compactList = false
        Task { await navigate(to: id) }
    }
    func travel(backward: Bool) async {
        guard let target = backward ? back.last : forward.last else { return }
        await navigate(to: target.id, backward: backward)
    }
    func navigate(to id: String, backward: Bool? = nil) async {
        guard !opening, current?.marked != true, current?.id != id else { return }
        let departure = current.flatMap { page -> Visit? in
            guard page.data.version > 0 || page.dirty else { return nil }
            return Visit(id: page.id, caret: page.active?.caret ?? page.lastPosition)
        }
        await select(id)
        guard let sheet = current, sheet.id == id else { return }
        let destination: Visit?
        switch backward {
        case .some(true):
            destination = back.popLast()
            if let departure { forward.append(departure) }
        case .some(false):
            destination = forward.popLast()
            if let departure { back.append(departure) }
        case .none:
            destination = nil
            forward.removeAll()
            if let departure { back.append(departure) }
        }
        if back.count > 50 { back.removeFirst(back.count - 50) }
        if let position = destination?.caret, sheet.editable,
            sheet.doc.blocks.find(position.id) != nil {
            sheet.request(position.id, position.offset, length: position.length)
        }
    }
    func select(_ id: String, refresh: Bool = false, discard: Bool = false) async {
        guard let api else { return }
        let request = UUID()
        if refresh && opening { return }
        if writingTargets.contains(id) {
            message = "Finishing a block transfer. Open the page again in a moment."
            return
        }
        selectionRequest = request
        opening = !refresh
        defer { if selectionRequest == request { opening = false } }
        if !discard, let draft = pending[id] {
            current = draft
            return
        }
        let previous = current
        let serial = previous?.serial
        do {
            let result = try await api.journalPage(id: id)
            guard request == selectionRequest, !Task.isCancelled, self.api != nil else { return }
            guard result.document.schema_version == 1 else {
                throw ServiceErrorLocal("Update Lumina to open this page.")
            }
            if previous?.id == id
                && (previous?.marked == true || previous?.serial != serial || previous?.saving == true
                    || previous?.busy == true)
            {
                return
            }
            if discard { pending[id]?.forget() }
            if let draft = pending[id] {
                current = draft
                return
            }
            if let sheet = current, sheet.id == id, !discard {
                guard !sheet.dirty, !sheet.previewing, result.version >= sheet.data.version else { return }
                sheet.sourceLocked = result.locked
                if result.version != sheet.data.version {
                    sheet.undo.removeAllActions()
                    sheet.lastTyping = nil
                    sheet.selected = []
                }
                if result.document.blocks.isEmpty {
                    // Empty pages need a stable, editable insertion point between invalidations.
                    var p = result
                    p.document.blocks =
                        sheet.doc.blocks.count == 1 && !sheet.doc.meaningful ? sheet.doc.blocks : [.make()]
                    sheet.data = p
                } else if sheet.data != result {
                    sheet.data = result
                }
            } else {
                current = JournalSheet(self, result)
            }
        } catch {
            if request == selectionRequest {
                if refresh && (error as? ServiceError)?.status == 404 { current = nil }
                failed(error)
            }
        }
    }
    var opening = false
    var writingTargets: Set<String> = []
    func new(_ doc: JournalDocument = .blank(), tags: [String] = [], links: [JournalReference] = []) {
        guard doc.schema_version == 1 else {
            message = "Update Lumina to use this document."
            return
        }
        selectionRequest = UUID()
        opening = false
        compactList = false
        if filter != "all" || !query.isEmpty {
            filter = "all"
            query = ""
        }
        let now = Date().ISO8601Format()
        var doc = doc
        doc.blocks = doc.blocks.isEmpty ? [.make()] : doc.blocks.map { $0.copyBlock() }
        let sheet = JournalSheet(
            self,
            .init(
                backlinks: [], created_at: now, document: doc, favorite: false, id: journalID(), links: links,
                locked: false, tags: tags, updated_at: now, version: 0))
        current = sheet
        if doc.meaningful || !tags.isEmpty { sheet.changed() }
    }
    func recover(_ key: String) {
        guard let draft = store?.draft(key, as: EntryInput.self) else {
            message = "This older draft couldn’t be read."
            return
        }
        run { [self] api in
            let doc = try await api.parseJournalMarkdown(.init(markdown: draft.body))
            guard self.api != nil, doc.schema_version == 1 else { return }
            new(doc, tags: draft.tags)
            if let sheet = current { sheet.legacyKey = key }
        }
    }
    func loadTemplates() {
        run { [self] api in
            let result = try await api.journalTemplates()
            if self.api != nil { templates = result.items }
        }
    }
    func saveTemplate(_ sheet: JournalSheet, replacing item: JournalTemplate? = nil) {
        let doc = sheet.doc
        let tags = sheet.data.tags
        run { [self] api in
            _ = try await api.saveJournalTemplate(
                id: item?.id ?? journalID(),
                .init(document: doc, name: doc.name, tags: tags, version: item?.version))
            loadTemplates()
        }
    }
    func removeTemplate(_ item: JournalTemplate) {
        guard !item.built_in else { return }
        run { [self] api in
            _ = try await api.deleteJournalTemplate(id: item.id, version: item.version)
            loadTemplates()
        }
    }
}

@MainActor @Observable final class JournalSheet {
    weak var book: JournalBook?
    var data: JournalPage
    let id: String
    var doc: JournalDocument { data.document }
    var dirty = false
    var saving = false
    var busy = false
    var conflict = false
    var issue = ""
    var serial = 0
    var preview: JournalRevision?
    var sourceLocked = false
    @ObservationIgnored weak var conflictSource: JournalSheet?
    @ObservationIgnored var conflictSerial: Int?
    var previewing: Bool { preview != nil }
    var revisions: [JournalRevision] = []
    var historyCursor: String?
    var legacyKey: String?
    var marked = false
    var editable: Bool {
        // A slow import or upload must never write through a page object that
        // was replaced by a reload or belongs to a signed-out workspace.
        guard let book, book.current === self || book.pending[id] === self else { return false }
        return !data.locked && !sourceLocked && data.deleted_at == nil && !busy && !previewing
            && data.document.schema_version == 1
    }
    var settled: Bool { !dirty && !saving && !busy && data.version > 0 }
    @ObservationIgnored var timer: Task<Void, Never>?
    @ObservationIgnored var since: ContinuousClock.Instant?
    @ObservationIgnored let undo = UndoManager()
    @ObservationIgnored var lastTyping: (String, Date)?
    var focus: JournalFocus?
    var selected: Set<String> = []
    var anchor: String?
    var scroll: String?
    @ObservationIgnored weak var active: JournalTextView?
    @ObservationIgnored var lastPosition: JournalFocus?
    @ObservationIgnored weak var overlay: JournalOverlay.Layer?
    init(_ book: JournalBook, _ page: JournalPage) {
        self.book = book
        data = page
        id = page.id
        sourceLocked = page.locked
        undo.levelsOfUndo = 100
        if data.document.blocks.isEmpty { data.document.blocks = [.make()] }
    }
    func changed() {
        serial += 1
        if data.version == 0 && !doc.meaningful && data.tags.isEmpty && !saving && !conflict && issue.isEmpty
        {
            forget()
            return
        }
        dirty = true
        book?.persist(self)
        if !conflict { schedule() }
    }
    func schedule() {
        timer?.cancel()
        if since == nil { since = .now }
        let due = min(
            ContinuousClock.now.advanced(by: .milliseconds(900)), (since ?? .now).advanced(by: .seconds(10)))
        timer = Task { [weak self] in
            try? await Task.sleep(until: due, clock: .continuous)
            guard !Task.isCancelled else { return }
            // Once a write begins the next keystroke must not cancel its response.
            self?.timer = nil
            await self?.save()
        }
    }
    func forget() {
        timer?.cancel()
        since = nil
        dirty = false
        issue = ""
        conflict = false
        book?.persist(self)
    }
    func save() async {
        guard let book, let api = book.api, dirty, !conflict, !saving, !busy, !marked, doc.schema_version == 1
        else { return }
        timer?.cancel()
        timer = nil
        if doc.title.unicodeScalars.count > 500 {
            issue = "Keep the title within 500 characters."
            return
        }
        if doc.blocks.flattened().reduce(
            doc.title.unicodeScalars.count, { $0 + $1.text.unicodeScalars.count }) > 100000
        {
            issue = "Keep the page within 100,000 characters."
            return
        }
        since = nil
        saving = true
        issue = ""
        defer { saving = false }
        let input = data.input
        let generation = serial
        do {
            let p = try await api.saveJournalPage(id: id, input)
            guard book.api != nil else { return }
            guard p.document.schema_version == 1 else {
                conflict = true
                issue = "Update Lumina before continuing."
                return
            }
            if let source = conflictSource, source.serial == conflictSerial, source.conflict,
                book.pending[source.id] === source
            {
                source.forget()
            }
            conflictSource = nil
            sourceLocked = p.locked
            data.version = p.version
            data.created_at = p.created_at
            data.updated_at = p.updated_at
            if generation == serial {
                data.links = p.links
            } else {
                // A link inserted while this PUT was in flight is still local.
                let ids = Set(p.links.map(\.id))
                data.links = p.links + data.links.filter { !ids.contains($0.id) }
            }
            data.backlinks = p.backlinks
            if generation == serial {
                forget()
            } else {
                book.persist(self)
                schedule()
            }
            if let legacyKey {
                book.store?.saveDraft(legacyKey, Optional<EntryInput>.none)
                book.legacy.removeAll { $0 == legacyKey }
                self.legacyKey = nil
            }
            book.reload += 1
        } catch {
            guard book.api != nil else { return }
            let status = (error as? ServiceError)?.status
            if status == 401 {
                book.failed(error)
                return
            }
            conflict = status == 409 || status == 404
            issue =
                conflict
                ? "Page changed elsewhere" : (status == nil ? "Offline draft" : error.localizedDescription)
        }
    }
    func duplicate() {
        guard let book else { return }
        var copy = doc
        copy.title = String((doc.name + " · Copy").prefix(500))
        book.new(copy, tags: data.tags, links: data.links)
        if conflict, let created = book.current, created !== self {
            // Retain the original until the server acknowledges its copy.
            created.conflictSource = self
            created.conflictSerial = serial
        }
    }
    func history(more: Bool = false) {
        book?.run { [self] api in
            let result = try await api.journalHistory(id: id, cursor: more ? historyCursor : nil)
            revisions = (more ? revisions : []) + result.items
            historyCursor = result.next_cursor
        }
    }
    func show(_ revision: JournalRevision) {
        guard settled else { return }
        let generation = serial
        book?.run { [self] api in
            let snapshot = try await api.journalRevision(id: id, revision: revision.id)
            guard settled, generation == serial, snapshot.document.schema_version == 1,
                book?.current === self, let book
            else { return }
            var copy = data
            copy.document = snapshot.document
            copy.tags = snapshot.tags
            copy.favorite = snapshot.favorite
            copy.locked = snapshot.locked
            let view = JournalSheet(book, copy)
            view.preview = revision
            view.sourceLocked = data.locked
            book.current = view
        }
    }
    enum Action { case trash, restore, purge, revert }
    func perform(_ action: Action) {
        guard settled, let book, let api = book.api else { return }
        busy = true
        let version = data.version
        Task {
            defer { busy = false }
            do {
                var result: JournalPage?
                switch action {
                case .trash: _ = try await api.trashJournalPage(id: id, version: version)
                case .purge: _ = try await api.purgeJournalPage(id: id, version: version)
                case .restore: result = try await api.restoreJournalPage(id: id, .init(version: version))
                case .revert:
                    guard let revision = preview else { return }
                    result = try await api.restoreJournalRevision(
                        id: id, revision: revision.id, .init(version: version))
                }
                guard book.api != nil else { return }
                if book.current === self {
                    book.current = result.map { JournalSheet(book, $0) }
                    if result != nil { book.filter = "all" }
                }
                book.reload += 1
            } catch { book.failed(error) }
        }
    }
}
