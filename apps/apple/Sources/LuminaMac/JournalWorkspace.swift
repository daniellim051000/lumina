import LuminaCore
import SwiftUI

struct JournalWorkspace: View {
    @Bindable var book: JournalBook
    @Environment(Store.self) var store
    @State var width: CGFloat = 264
    @GestureState var resize: CGFloat = 0
    var body: some View {
        GeometryReader { g in
            let compact = g.size.width < 780
            let show = !book.focusMode && (compact ? book.compactList : !book.hideList)
            HStack(spacing: 0) {
                if show {
                    TimelinePane(book: book, compact: compact)
                        .frame(
                            width: compact
                                ? g.size.width : min(max(width + resize, 230), min(g.size.width - 480, 414)))
                    if !compact {
                        Rectangle().fill(Color.tone("line")).frame(width: 1).overlay {
                            Color.clear.frame(width: 9).contentShape(Rectangle()).onHover { over in
                                if over { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() }
                            }.gesture(
                                DragGesture(coordinateSpace: .global).updating($resize) { v, state, _ in
                                    state = v.translation.width
                                }
                                .onEnded {
                                    width = min(
                                        max(width + $0.translation.width, 230), min(g.size.width - 480, 414))
                                })
                        }.zIndex(1)
                    }
                }
                if !compact || !show {
                    VStack(spacing: 0) {
                        HStack(spacing: 14) {
                            if !book.focusMode {
                                journalButton(show ? "Hide timeline" : "Show timeline", "sidebar.left") {
                                    if compact { book.compactList.toggle() } else { book.hideList.toggle() }
                                }.keyboardShortcut("l", modifiers: [.command, .option])
                                if !show { journalButton("New page", "square.and.pencil") { book.new() } }
                                if !book.back.isEmpty {
                                    journalButton("Previous journal page", "chevron.left") {
                                        Task { await book.travel(backward: true) }
                                    }.keyboardShortcut("[", modifiers: .command)
                                }
                                if !book.forward.isEmpty {
                                    journalButton("Next journal page", "chevron.right") {
                                        Task { await book.travel(backward: false) }
                                    }.keyboardShortcut("]", modifiers: .command)
                                }
                                Label("Private", systemImage: "lock").font(.callout).foregroundStyle(
                                    Color.tone("muted"))
                            }
                            Spacer(minLength: 0)
                            if let sheet = book.current, !book.focusMode {
                                PageControls(sheet: sheet, book: book)
                            }
                            journalButton(
                                book.focusMode ? "Leave focus mode" : "Focus mode",
                                book.focusMode
                                    ? "arrow.down.right.and.arrow.up.left"
                                    : "arrow.up.left.and.arrow.down.right"
                            ) {
                                book.focusMode.toggle()
                            }.keyboardShortcut("f", modifiers: [.command, .option])
                        }.padding(.horizontal, 22).frame(height: 52)
                        if !book.focusMode { Divider() }
                        if let sheet = book.current {
                            JournalPageView(
                                book: book, sheet: sheet, compact: g.size.width - (show ? width : 0) < 620
                            )
                            .id(ObjectIdentifier(sheet))
                        } else if book.loading || book.opening {
                            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                        } else {
                            ContentUnavailableView {
                                Label("Journal", systemImage: "book")
                            } description: {
                                Text("A private space for your thoughts.")
                            } actions: {
                                Button("New page") { book.new() }.buttonStyle(Primary())
                            }
                        }
                    }.frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }.safeAreaInset(edge: .bottom, spacing: 0) {
            if !book.message.isEmpty {
                HStack {
                    Image(systemName: "exclamationmark.circle")
                    Text(book.message)
                    Spacer()
                    Button("Retry") {
                        book.message = ""
                        book.reload += 1
                        book.loadTemplates()
                    }
                    journalButton("Dismiss", "xmark") { book.message = "" }
                }.padding(12).background(Color.tone("selected"))
            }
        }
        .task(id: "\(store.revision)-\(book.reload)-\(book.query)-\(book.filter)") {
            guard book.api != nil else { return }
            if !book.query.isEmpty { try? await Task.sleep(for: .milliseconds(220)) }
            if !Task.isCancelled { await book.refresh() }
        }
        .onAppear { book.loadTemplates() }
        .onChange(of: book.query) { book.resetList() }
        .onChange(of: book.filter) { book.resetList() }
    }
}
func journalButton(_ name: String, _ symbol: String, action: @escaping () -> Void) -> some View {
    Button(action: action) {
        Image(systemName: symbol).frame(width: 22, height: 24).contentShape(Rectangle())
    }
    .buttonStyle(.plain).help(name).accessibilityLabel(name)
}
private struct TimelinePane: View {
    @Bindable var book: JournalBook
    @Environment(Store.self) var s
    let compact: Bool
    @State var mood = false
    @FocusState var searching: Bool
    var visible: [JournalSummary] {
        let drafts = book.pending.values.map(\.data.summary).filter { row in
            book.filter != "trash" && (book.filter == "all" || row.favorite)
                && (book.query.isEmpty
                    || ([row.title] + row.tags
                        + (book.pending[row.id]?.doc.blocks.flattened().map(\.text) ?? [])).joined(
                            separator: " "
                        ).localizedCaseInsensitiveContains(book.query))
        }
        guard !drafts.isEmpty else { return book.rows }
        // Keep server order when editing. Only brand new drafts and recovered
        // pages outside the loaded window need to be inserted into the list.
        let byID = Dictionary(uniqueKeysWithValues: drafts.map { ($0.id, $0) })
        let loaded = Set(book.rows.map(\.id))
        var rows = book.rows.compactMap { book.pending[$0.id] == nil ? $0 : byID[$0.id] }
        for draft in drafts where !loaded.contains(draft.id) {
            let date = instant(draft.created_at) ?? .distantPast
            let index = rows.firstIndex { (instant($0.created_at) ?? .distantPast) <= date } ?? rows.count
            rows.insert(draft, at: index)
        }
        return rows
    }
    func heading(_ date: Date) -> String {
        var cal = Calendar.current
        cal.timeZone = s.zone
        if cal.isDateInToday(date) { return "Today" }
        if cal.isDateInYesterday(date) { return "Yesterday" }
        return date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted, timeZone: s.zone))
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(spacing: 16) {
                HStack {
                    Text("Journal").font(.system(size: 31, weight: .medium, design: .serif)).tracking(-1)
                    Spacer()
                    if compact && book.current != nil {
                        journalButton("Back to page", "chevron.right") { book.compactList = false }
                    }
                    Button {
                        book.new()
                    } label: {
                        Image(systemName: "square.and.pencil").font(.system(size: 15, weight: .medium)).frame(
                            width: 32, height: 32
                        )
                        .foregroundStyle(Color.tone("on_accent")).background(
                            Color.tone("accent"), in: RoundedRectangle(cornerRadius: 9))
                    }.buttonStyle(.plain).help("New page").accessibilityLabel("New page")
                }
                HStack {
                    Image(systemName: "magnifyingglass")
                    TextField("Search pages and tags", text: $book.query).focused($searching).textFieldStyle(
                        .plain)
                    if !book.query.isEmpty {
                        journalButton("Clear search", "xmark.circle.fill") { book.query = "" }
                    }
                }.foregroundStyle(Color.tone("muted")).padding(.horizontal, 10).frame(height: 34)
                    .background(Color.tone("sidebar"), in: RoundedRectangle(cornerRadius: 8))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8).stroke(
                            searching ? Color.tone("accent") : Color.clear))
                HStack(spacing: 4) {
                    ForEach(["all", "favorites", "trash"], id: \.self) { view in
                        Button {
                            book.filter = view
                        } label: {
                            Text(view.capitalized).font(
                                .system(size: 12, weight: view == book.filter ? .semibold : .regular)
                            )
                            .foregroundStyle(Color.tone(view == book.filter ? "accent" : "muted"))
                            .padding(.horizontal, 9).padding(.vertical, 5)
                            .background(view == book.filter ? Color.tone("selected") : .clear, in: Capsule())
                        }.buttonStyle(.plain).accessibilityAddTraits(view == book.filter ? .isSelected : [])
                        if view != "trash" { Spacer(minLength: 0) }
                    }
                }
            }.padding(.horizontal, 18).padding(.top, 22).padding(.bottom, 14)
            Divider().padding(.horizontal, 18)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(book.legacy, id: \.self) { key in
                        Button("Recover older draft as a page") { book.recover(key) }.padding(8)
                    }
                    let rows = visible
                    if rows.isEmpty {
                        Text(
                            book.loading
                                ? "Searching…"
                                : book.filter == "trash"
                                    ? "Trash is empty"
                                    : book.filter == "favorites"
                                        ? "No favorites yet"
                                        : book.query.isEmpty ? "Write your first page" : "No matching pages"
                        )
                        .foregroundStyle(Color.tone("muted")).padding()
                    }
                    ForEach(Array(rows.enumerated()), id: \.element.id) { i, row in
                        let date = instant(row.created_at) ?? .distantPast
                        if i == 0 || s.dayString(date) != s.dayString(instant(rows[i - 1].created_at) ?? date)
                        {
                            Kicker(heading(date)).padding(.leading, 10).padding(.top, 16).padding(.bottom, 4)
                        }
                        TimelineItem(
                            row: row, book: book,
                            time: date.formatted(
                                Date.FormatStyle(date: .omitted, time: .shortened, timeZone: s.zone)))
                    }
                    if book.cursor != nil {
                        Button("Load more") { Task { await book.refresh(more: true) } }.disabled(book.loading)
                            .padding()
                    }
                }.padding(.horizontal, 9).padding(.bottom, 16)
            }
            Divider()
            HStack {
                Menu {
                    TemplateOptions(book: book)
                    Divider()
                    Button("Import Markdown…") { book.importPage() }
                } label: {
                    Label("Templates", systemImage: "square.grid.2x2")
                }.menuStyle(.borderlessButton).fixedSize()
                Spacer()
                journalButton("Daily check-in", "face.smiling") { mood.toggle() }.popover(isPresented: $mood)
                { MoodPicker().environment(s).padding(20).frame(width: 330) }
            }.padding(16).foregroundStyle(Color.tone("muted"))
        }.background(Color.tone("canvas"))
    }
}
private struct TimelineItem: View {
    let row: JournalSummary
    let book: JournalBook
    let time: String
    @State var hover = false
    var body: some View {
        let active = book.current?.id == row.id
        Button {
            book.open(row.id)
        } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 5) {
                    if let icon = row.icon { Text(icon) }
                    Text(row.title.isEmpty ? "Untitled" : row.title).font(
                        .system(size: 14, weight: .semibold)
                    ).lineLimit(1)
                    Spacer(minLength: 2)
                    if row.locked { Image(systemName: "lock").font(.caption) }
                    if row.favorite {
                        Image(systemName: "star.fill").font(.caption).foregroundStyle(Color.tone("amber"))
                    }
                }.foregroundStyle(Color.tone(active ? "soft_ink" : "ink"))
                if !row.excerpt.isEmpty {
                    Text(row.excerpt).lineLimit(2).multilineTextAlignment(.leading).lineSpacing(2)
                }
                HStack(spacing: 8) {
                    Text(time)
                    if let first = row.tags.first {
                        Text("#" + first).foregroundStyle(Color.tone("accent")).lineLimit(1)
                    }
                    if book.pending[row.id] != nil { Text("Draft").fontWeight(.medium) }
                }.font(.caption)
            }.font(.system(size: 12)).foregroundStyle(Color.tone("muted")).padding(11)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    active ? Color.tone("selected") : hover ? Color.tone("sidebar") : .clear,
                    in: RoundedRectangle(cornerRadius: 9)
                )
                .contentShape(Rectangle())
        }.buttonStyle(.plain).onHover { hover = $0 }.accessibilityAddTraits(active ? .isSelected : [])
    }
}
struct TemplateOptions: View {
    let book: JournalBook
    var body: some View {
        if book.templates.isEmpty { Button("Load templates") { book.loadTemplates() } }
        ForEach(book.templates) { item in
            Button((item.document.icon ?? "") + " " + item.name) { book.new(item.document, tags: item.tags) }
        }
        let own = book.templates.filter { !$0.built_in }
        if !own.isEmpty {
            Menu("Delete private template") {
                ForEach(own) { item in Button(item.name, role: .destructive) { book.removeTemplate(item) } }
            }
        }
    }
}

private struct PageControls: View {
    let sheet: JournalSheet
    let book: JournalBook
    @State var purge = false
    @State var history = false
    @State var mood = false
    var body: some View {
        if let rev = sheet.preview {
            Text("Version \(rev.version)").foregroundStyle(Color.tone("muted"))
            Button("Back") { Task { await book.select(sheet.id, discard: true) } }
            Button("Restore") { sheet.perform(.revert) }.disabled(sheet.sourceLocked || sheet.busy)
        } else if sheet.data.deleted_at != nil {
            Button("Restore") { sheet.perform(.restore) }
            Button("Delete forever", role: .destructive) { purge = true }
                .confirmationDialog("Permanently delete this page and its history?", isPresented: $purge) {
                    Button("Delete permanently", role: .destructive) { sheet.perform(.purge) }
                }
        } else {
            Text(
                sheet.saving
                    ? "Saving…"
                    : sheet.dirty ? "Draft on Mac" : sheet.data.version == 0 ? "New page" : "Saved"
            )
            .font(.caption).foregroundStyle(Color.tone("muted"))
            if sheet.data.locked {
                Button("Unlock") {
                    sheet.data.locked = false
                    sheet.changed()
                    Task { await sheet.save() }
                }.disabled(!sheet.settled)
            }
            journalButton(
                sheet.data.favorite ? "Remove favorite" : "Add favorite",
                sheet.data.favorite ? "star.fill" : "star"
            ) {
                sheet.data.favorite.toggle()
                sheet.changed()
            }.foregroundStyle(Color.tone(sheet.data.favorite ? "amber" : "muted")).disabled(
                !sheet.editable || (!sheet.doc.meaningful && sheet.data.version == 0))
            Menu {
                if sheet.editable {
                    Picker("Font", selection: sheet.bind(\.font)) {
                        ForEach(["serif", "sans", "mono"], id: \.self) { Text($0.capitalized) }
                    }
                    Picker("Text size", selection: sheet.bind(\.text_size)) {
                        ForEach(["small", "normal", "large"], id: \.self) { Text($0.capitalized) }
                    }
                    Toggle("Full width", isOn: sheet.bind(\.wide))
                    Button("Lock page") {
                        sheet.data.locked = true
                        sheet.changed()
                        Task { await sheet.save() }
                    }.disabled(!sheet.settled)
                    Divider()
                    Button("Save now") { Task { await sheet.save() } }.disabled(
                        !sheet.dirty || sheet.conflict)
                    Button("Add or change cover…") { sheet.pickImage(cover: true) }
                    Button("Insert image…") { sheet.pickImage(after: sheet.doc.blocks.last?.id) }
                    Button("Add icon") {
                        sheet.data.document.icon = "📖"
                        sheet.changed()
                    }.disabled(sheet.doc.icon != nil)
                }
                Button("Duplicate page") { sheet.duplicate() }
                Menu("New from template") { TemplateOptions(book: book) }
                Button("Save as private template") { book.saveTemplate(sheet) }.disabled(
                    !sheet.doc.meaningful)
                let own = book.templates.filter { !$0.built_in }
                if !own.isEmpty {
                    Menu("Update template from page") {
                        ForEach(own) { item in Button(item.name) { book.saveTemplate(sheet, replacing: item) }
                        }
                    }
                }
                Divider()
                Button("Daily check-in") { mood = true }
                Button("Import Markdown…") { book.importPage() }
                Menu("Export") {
                    Button("Markdown…") { sheet.download("md") }
                    Button("ZIP with images…") { sheet.download("zip") }
                }.disabled(!sheet.settled)
                Button("Version history") {
                    sheet.history()
                    history = true
                }.disabled(!sheet.settled)
                Divider()
                Button("Move to Trash", role: .destructive) { sheet.perform(.trash) }.disabled(
                    !sheet.settled || sheet.data.locked)
            } label: {
                Image(systemName: "ellipsis").frame(width: 22, height: 22)
            }
            .menuIndicator(.hidden).menuStyle(.borderlessButton).fixedSize().accessibilityLabel(
                "Page options"
            )
            .popover(isPresented: $mood) { MoodPicker().padding(20).frame(width: 330) }
            .popover(isPresented: $history) {
                VStack(alignment: .leading, spacing: 12) {
                    Kicker("Version history · 30 days")
                    if sheet.revisions.isEmpty { Text("No earlier versions") }
                    ScrollView {
                        ForEach(sheet.revisions) { rev in
                            Button {
                                history = false
                                sheet.show(rev)
                            } label: {
                                HStack {
                                    Text("v\(rev.version)").font(.caption.monospacedDigit())
                                    Text(rev.title.isEmpty ? "Untitled" : rev.title).lineLimit(1)
                                    Spacer()
                                    Text(
                                        instant(rev.created_at)?.formatted(
                                            date: .abbreviated, time: .shortened) ?? ""
                                    ).font(.caption)
                                }.padding(.vertical, 6).contentShape(Rectangle())
                            }.buttonStyle(.plain)
                        }
                        if sheet.historyCursor != nil { Button("Load more") { sheet.history(more: true) } }
                    }
                }.padding().frame(width: 368, height: 288)
            }
        }
    }
}

private struct JournalPageView: View {
    let book: JournalBook
    let sheet: JournalSheet
    let compact: Bool
    @Environment(Store.self) var store
    @State private var tagsText = ""
    @State private var reposition = false
    @State private var hover = false
    @FocusState var editingTags: Bool
    @FocusState var editingTitle: Bool
    var body: some View {
        VStack(spacing: 0) {
            if !sheet.issue.isEmpty {
                HStack {
                    Text(sheet.issue).lineLimit(2)
                    Spacer()
                    if sheet.conflict {
                        Button("Reload latest") { Task { await book.select(sheet.id, discard: true) } }
                        Button("Save a copy") { sheet.duplicate() }
                    } else {
                        Button("Save now") { Task { await sheet.save() } }
                    }
                }.padding(12).background(Color.tone("selected"))
            }
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(spacing: 0) {
                        if let cover = sheet.doc.cover_id { coverView(cover) }
                        VStack(alignment: .leading, spacing: 0) {
                            title
                            JournalStack(sheet: sheet, blocks: sheet.doc.blocks, compact: compact)
                            if sheet.editable {
                                Color.clear.frame(height: 44).contentShape(Rectangle()).onTapGesture {
                                    if let last = sheet.doc.blocks.last, last.kind == "paragraph",
                                        last.text.isEmpty
                                    {
                                        sheet.request(last.id)
                                    } else {
                                        sheet.insert([.make()], after: nil)
                                    }
                                }
                            }
                            if !sheet.data.backlinks.isEmpty {
                                Divider().padding(.bottom, 12)
                                Kicker("Linked from").padding(.bottom, 8)
                                ForEach(sheet.data.backlinks) { ref in
                                    Button {
                                        book.open(ref.id)
                                    } label: {
                                        Label(
                                            ref.title.isEmpty ? "Untitled" : ref.title,
                                            systemImage: "arrow.turn.down.right")
                                    }
                                    .buttonStyle(.plain).foregroundStyle(Color.tone("accent")).padding(
                                        .vertical, 4)
                                }
                            }
                            Text(sheet.doc.readingStats)
                            .font(.caption).foregroundStyle(Color.tone("muted")).padding(.vertical, 24)
                        }.padding(.horizontal, compact ? 46 : 64).frame(
                            maxWidth: sheet.doc.wide ? .infinity : 820)
                    }.frame(maxWidth: .infinity)
                }.onChange(of: sheet.scroll, initial: true) {
                    if let id = sheet.scroll {
                        proxy.scrollTo(id)
                        sheet.scroll = nil
                    }
                }
            }
        }.overlay { JournalOverlay(sheet: sheet) }.onAppear {
            tagsText = sheet.data.tags.joined(separator: ", ")
            if sheet.data.version == 0 && !sheet.doc.meaningful { editingTitle = true }
        }.onChange(of: sheet.data.tags) {
            if !editingTags { tagsText = sheet.data.tags.joined(separator: ", ") }
        }
        .onDrop(of: [.fileURL, .image], isTargeted: nil) { items in
            sheet.drop(items, after: sheet.doc.blocks.last?.id)
        }
    }
    func coverView(_ cover: String) -> some View {
        JournalImage(book: book, id: cover, coverY: sheet.doc.cover_y)
            .overlay(alignment: .bottomTrailing) {
                if sheet.editable && (hover || reposition) {
                    HStack {
                        if reposition {
                            Slider(
                                value: Binding(
                                    get: { Double(sheet.doc.cover_y) },
                                    set: {
                                        sheet.data.document.cover_y = Int($0)
                                        sheet.changed()
                                    }), in: 0...100
                            ).frame(width: 120).accessibilityLabel("Vertical position")
                        }
                        Button(reposition ? "Done" : "Reposition") { reposition.toggle() }
                        Button("Change") { sheet.pickImage(cover: true) }
                        journalButton("Remove cover", "xmark") {
                            sheet.data.document.cover_id = nil
                            sheet.changed()
                        }
                    }.buttonStyle(.plain).padding(8).background(
                        Color.tone("canvas"), in: RoundedRectangle(cornerRadius: 8)
                    ).padding(12)
                }
            }.onHover { hover = $0 }
    }
    var title: some View {
        VStack(alignment: .leading, spacing: 12) {
            if sheet.doc.icon != nil {
                TextField(
                    "📖",
                    text: Binding(
                        get: { sheet.doc.icon ?? "" },
                        set: {
                            sheet.data.document.icon = $0.isEmpty ? nil : String($0.prefix(1))
                            sheet.changed()
                        })
                )
                .textFieldStyle(.plain).font(.system(size: 44)).frame(width: 72).accessibilityLabel(
                    "Page icon"
                ).disabled(!sheet.editable)
            }
            TextField("Untitled", text: sheet.bind(\.title), axis: .vertical)
                .font(.system(size: compact ? 34 : 41, weight: .semibold, design: .serif)).tracking(-1.2)
                .textFieldStyle(.plain).disabled(!sheet.editable).focused($editingTitle)
                .onKeyPress(.return) {
                    if let first = sheet.doc.blocks.first, first.hasText {
                        sheet.request(first.id)
                    } else {
                        let item = Block.make()
                        sheet.edit { $0.insert(item, at: 0) }
                        sheet.request(item.id)
                    }
                    return .handled
                }
            HStack(spacing: 8) {
                Image(systemName: "calendar")
                if let date = instant(sheet.data.created_at) {
                    Text(
                        date.formatted(
                            Date.FormatStyle(date: .abbreviated, time: .shortened, timeZone: store.zone))
                    ).fixedSize()
                }
                Text("·")
                Image(systemName: "tag")
                TextField(
                    "Add tags",
                    text: Binding(
                        get: { tagsText },
                        set: {
                            tagsText = $0
                            sheet.data.tags = tags($0)
                            sheet.changed()
                        })
                )
                .textFieldStyle(.plain).disabled(!sheet.editable).focused($editingTags).help(
                    "Separate tags with commas"
                )
                .foregroundStyle(Color.tone("accent"))
            }.font(.system(size: 12)).foregroundStyle(Color.tone("muted"))
            Divider().padding(.top, 9)
        }.padding(.top, sheet.doc.cover_id == nil ? 44 : 24).padding(.bottom, 18)
    }
}
