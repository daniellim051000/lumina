import LuminaCore
import SwiftUI
import UniformTypeIdentifiers

private let blockDrag = UTType(exportedAs: "app.lumina.journal.block", conformingTo: .data)

struct JournalStack: View {
    let sheet: JournalSheet
    let blocks: [Block]
    let compact: Bool
    var body: some View {
        Group {
            if blocks.count > 100 {
                LazyVStack(alignment: .leading, spacing: 4) { rows }
            } else {
                VStack(alignment: .leading, spacing: 4) { rows }
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    var rows: some View {
        let numbers = blocks.reduce(into: [Int]()) { numbers, b in
            numbers.append(b.kind == "number" ? (numbers.last ?? 0) + 1 : 0)
        }
        return ForEach(Array(blocks.enumerated()), id: \.element.id) { index, b in
            JournalRow(sheet: sheet, b: b, compact: compact, number: numbers[index]).id(b.id)
        }
    }
}
struct JournalRow: View {
    let sheet: JournalSheet
    let b: Block
    let compact: Bool
    let number: Int
    @State var hover = false
    @State var targeted = false
    @State var dropBefore = false
    @State var options = false
    @State var destination = false
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            content
                .padding(.vertical, 2)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    sheet.selected.contains(b.id) ? Color.tone("selected") : .clear,
                    in: RoundedRectangle(cornerRadius: 5)
                )
                .overlay(alignment: .topLeading) {
                    if sheet.editable {
                        gutter.offset(x: -43, y: 1).opacity(
                            hover || options || sheet.selected.contains(b.id) ? 1 : 0)
                    }
                }
                .padding(.leading, 43).contentShape(Rectangle()).onHover { hover = $0 }.padding(.leading, -43)
                .overlay(alignment: dropBefore ? .top : .bottom) {
                    if targeted { Rectangle().fill(Color.tone("accent")).frame(height: 2) }
                }
                .onDrop(
                    of: [blockDrag, .fileURL, .image],
                    delegate: BlockDrop(sheet: sheet, id: b.id, targeted: $targeted, before: $dropBefore)
                )
                .contextMenu { if sheet.editable { actions } }
            if b.acceptsChildren && (b.kind != "toggle" || b.collapsed != true) {
                if !b.children.isEmpty {
                    AnyView(JournalStack(sheet: sheet, blocks: b.children, compact: compact)).padding(
                        .leading, 22)
                } else if b.kind == "toggle" && sheet.editable {
                    Button("Add nested block") { addChild() }.buttonStyle(.plain).foregroundStyle(
                        Color.tone("muted")
                    ).padding(.leading, 24)
                }
            }
        }.padding(.top, ["h1", "h2", "h3"].contains(b.kind) ? 11 : 0)
            .popover(isPresented: $destination) { DestinationPicker(sheet: sheet, id: b.id) }
    }
    @ViewBuilder var content: some View {
        switch b.kind {
        case "divider": Divider().padding(.vertical, 10)
        case "table": table
        case "columns":
            let layout =
                compact
                ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
                : AnyLayout(HStackLayout(alignment: .top, spacing: 25))
            layout {
                ForEach(b.children) { column in
                    VStack(alignment: .leading, spacing: 4) {
                        AnyView(JournalStack(sheet: sheet, blocks: column.children, compact: true))
                        if column.children.isEmpty && sheet.editable {
                            Button("Add text") {
                                let item = Block.make()
                                sheet.update(column.id) { $0.children.append(item) }
                                sheet.request(item.id)
                            }
                        }
                    }.frame(maxWidth: .infinity)
                }
            }
        case "toc":
            VStack(alignment: .leading, spacing: 7) {
                Kicker("Contents")
                let headings = sheet.doc.blocks.flattened(visible: true).filter {
                    ["h1", "h2", "h3"].contains($0.kind)
                }
                if headings.isEmpty { Text("Headings will appear here").foregroundStyle(Color.tone("muted")) }
                ForEach(headings) { h in
                    Button(h.text.isEmpty ? "Untitled" : h.text) { sheet.scroll = h.id }
                        .buttonStyle(.plain).foregroundStyle(Color.tone("accent")).padding(
                            .leading, h.kind == "h1" ? 0 : h.kind == "h2" ? 12 : 24)
                }
            }.padding(.vertical, 8)
        case "image":
            if let id = b.asset_id, let book = sheet.book {
                VStack {
                    ImagePlacement(percent: b.width ?? 100, alignment: b.align ?? "center") {
                        JournalImage(book: book, id: id, alt: b.alt ?? "")
                    }
                    JournalText(sheet: sheet, block: b)
                    if sheet.editable { imageControls }
                }
            }
        case "code":
            VStack(alignment: .leading, spacing: 6) {
                TextField(
                    "Language",
                    text: Binding(
                        get: { b.language ?? "" },
                        set: { value in sheet.update(b.id) { $0.language = value } })
                )
                .textFieldStyle(.plain).font(.caption).foregroundStyle(Color.tone("muted")).disabled(
                    !sheet.editable)
                JournalText(sheet: sheet, block: b)
            }.padding(13).background(Color.tone("sidebar"), in: RoundedRectangle(cornerRadius: 9))
        case "callout":
            HStack(alignment: .top, spacing: 9) {
                TextField(
                    "💡",
                    text: Binding(
                        get: { b.icon ?? "" },
                        set: { value in sheet.update(b.id) { $0.icon = String(value.prefix(1)) } })
                )
                .font(.system(size: 19)).textFieldStyle(.plain).frame(width: 27).disabled(!sheet.editable)
                JournalText(sheet: sheet, block: b)
            }.padding(14).background(
                Color.tone(journalColors.contains(b.color ?? "") ? b.color! : "accent").opacity(0.1),
                in: RoundedRectangle(cornerRadius: 9))
        case "quote":
            JournalText(sheet: sheet, block: b).padding(.leading, 16)
                .overlay(alignment: .leading) { Capsule().fill(Color.tone("accent")).frame(width: 3) }
                .padding(.vertical, 4)
        default:
            HStack(alignment: .top, spacing: 6) {
                switch b.kind {
                case "todo":
                    JournalCheck(checked: b.checked == true, enabled: sheet.editable) {
                        sheet.update(b.id) { $0.checked = !($0.checked ?? false) }
                    }.frame(width: 22, height: 24)
                case "toggle":
                    journalButton(
                        b.collapsed == true ? "Expand" : "Collapse",
                        b.collapsed == true ? "chevron.right" : "chevron.down"
                    ) {
                        sheet.update(b.id) { $0.collapsed = !($0.collapsed ?? false) }
                    }.font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.tone("accent"))
                        .disabled(!sheet.editable)
                case "bullet":
                    Text("•").font(.system(size: 20)).frame(width: 20, height: 23).foregroundStyle(
                        Color.tone("accent"))
                case "number":
                    Text("\(number).").font(.system(size: 15, weight: .medium)).frame(
                        minWidth: 20, minHeight: 23
                    ).foregroundStyle(Color.tone("accent"))
                default: EmptyView()
                }
                JournalText(sheet: sheet, block: b)
            }
        }
    }
    var imageControls: some View {
        HStack {
            TextField(
                "Alternative text",
                text: Binding(get: { b.alt ?? "" }, set: { value in sheet.update(b.id) { $0.alt = value } })
            ).textFieldStyle(.plain)
            Slider(
                value: Binding(
                    get: { Double(b.width ?? 100) }, set: { v in sheet.update(b.id) { $0.width = Int(v) } }),
                in: 1...100
            )
            .frame(maxWidth: 115).accessibilityLabel("Image width")
            Picker(
                "Alignment",
                selection: Binding(
                    get: { b.align ?? "center" }, set: { v in sheet.update(b.id) { $0.align = v } })
            ) {
                ForEach(["left", "center", "right"], id: \.self) {
                    Image(systemName: "text.align" + $0).accessibilityLabel($0)
                }
            }.labelsHidden().pickerStyle(.segmented).fixedSize()
        }.controlSize(.small).foregroundStyle(Color.tone("muted"))
    }
    var table: some View {
        VStack(alignment: .leading, spacing: 6) {
            ScrollView(.horizontal) {
                Grid(horizontalSpacing: 1, verticalSpacing: 1) {
                    ForEach(b.children) { row in
                        GridRow {
                            ForEach(row.children) { cell in
                                JournalText(sheet: sheet, block: cell, header: row.id == b.children.first?.id)
                                    .padding(8).frame(width: compact ? 148 : 182).frame(
                                        maxHeight: .infinity, alignment: .top
                                    )
                                    .background(
                                        Color.tone(row.id == b.children.first?.id ? "sidebar" : "canvas")
                                    )
                                    .id(cell.id)
                            }
                        }
                    }
                }.padding(1).background(Color.tone("line")).clipShape(RoundedRectangle(cornerRadius: 5))
            }
            if sheet.editable {
                HStack {
                    Button("+ Row") {
                        sheet.update(b.id) { table in
                            let cells = table.children.first?.children.map { _ in Block.make("cell") } ?? []
                            table.children.append(.make("row", children: cells))
                        }
                    }
                    Button("+ Column") {
                        sheet.update(b.id) { table in
                            for i in table.children.indices {
                                table.children[i].children.append(.make("cell"))
                            }
                        }
                    }
                    .disabled((b.children.first?.children.count ?? 0) >= 32)
                    Menu("Remove") {
                        Button("Last row") { sheet.update(b.id) { $0.children.removeLast() } }.disabled(
                            b.children.count <= 1)
                        Button("Last column") {
                            sheet.update(b.id) { table in
                                for i in table.children.indices { table.children[i].children.removeLast() }
                            }
                        }.disabled((b.children.first?.children.count ?? 0) <= 1)
                    }.fixedSize()
                }.controlSize(.small)
            }
        }
    }
    func addChild() {
        let item = Block.make()
        sheet.update(b.id) {
            if $0.kind == "toggle" { $0.collapsed = false }
            $0.children.append(item)
        }
        sheet.request(item.id)
    }
    var gutter: some View {
        HStack(spacing: 0) {
            Menu {
                ForEach(JournalChoice.commands) { cmd in
                    Button {
                        if cmd.id == "image" {
                            sheet.pickImage(after: b.id)
                        } else {
                            sheet.insert([.make(cmd.id)], after: b.id)
                        }
                    } label: {
                        Label(cmd.title, systemImage: cmd.symbol)
                    }
                }
            } label: {
                Image(systemName: "plus").frame(width: 19, height: 22)
            }
            .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help("Insert below")
            .accessibilityLabel("Insert below")
            Button {
                let flags = NSEvent.modifierFlags
                sheet.select(b.id, extend: flags.contains(.shift), toggle: flags.contains(.command))
                if !flags.contains(.shift) && !flags.contains(.command) { options = true }
            } label: {
                Grid(horizontalSpacing: 2, verticalSpacing: 2) {
                    ForEach(0..<3, id: \.self) { _ in
                        GridRow {
                            Circle().frame(width: 3, height: 3)
                            Circle().frame(width: 3, height: 3)
                        }
                    }
                }
                .frame(width: 20, height: 23).contentShape(Rectangle())
            }.buttonStyle(.plain).help("Drag to move · Shift-click to select a range").accessibilityLabel(
                "Block actions"
            )
            .onDrag {
                sheet.book?.dragged = Array(sheet.selection(b.id))
                let item = NSItemProvider()
                item.registerDataRepresentation(
                    forTypeIdentifier: blockDrag.identifier, visibility: .ownProcess
                ) { reply in
                    reply(Data(), nil)
                    return nil
                }
                return item
            }
            .popover(isPresented: $options) {
                VStack(alignment: .leading, spacing: 10) { actions }.padding().frame(width: 214)
            }
        }.foregroundStyle(Color.tone("muted"))
    }
    @ViewBuilder var actions: some View {
        if b.kind == "todo" && !b.text.isEmpty {
            Button("Create task in Inbox") {
                options = false
                sheet.book?.run { api in
                    _ = try await api.addTask(
                        .init(
                            completed: false, labels: [], notes: "", priority: 0, recurrence: "none",
                            title: b.text))
                    sheet.book?.store?.notice = "Task created in Inbox."
                    await sheet.book?.store?.refresh()
                }
            }
        }
        if b.kind == "callout" {
            Menu("Callout color") {
                ForEach(journalColors, id: \.self) { c in
                    Button(c.capitalized) { sheet.update(b.id) { $0.color = c } }
                }
            }
        }
        if b.hasText && b.kind != "image" {
            Menu("Turn into") {
                ForEach(
                    JournalChoice.commands.filter {
                        !["columns", "columns3", "columns4", "toc", "image", "divider", "table"].contains(
                            $0.id)
                    }
                ) { cmd in
                    Button(cmd.title) {
                        options = false
                        sheet.transform(b.id, cmd.id)
                    }
                }
            }
        }
        if b.acceptsChildren {
            Button("Add nested block") {
                options = false
                addChild()
            }
        }
        Button("Move up") {
            options = false
            sheet.reorder(b.id, -1)
        }
        Button("Move down") {
            options = false
            sheet.reorder(b.id, 1)
        }
        Button("Duplicate") {
            options = false
            sheet.insert(sheet.group(b.id).map { $0.copyBlock() }, after: b.id)
        }
        Button("Copy blocks") {
            options = false
            sheet.copyBlocks(b.id)
        }
        Button("Move or copy to page…") {
            options = false
            destination = true
        }
        Button("Delete", role: .destructive) {
            options = false
            sheet.delete(b.id)
        }
    }
}
private struct DestinationPicker: View {
    let sheet: JournalSheet
    let id: String
    @Environment(\.dismiss) var dismiss
    @State var q = ""
    @State var results: [JournalSummary] = []
    var body: some View {
        VStack {
            TextField("Find a page", text: $q)
            ScrollView {
                ForEach(results) { page in
                    HStack {
                        Text(page.title.isEmpty ? "Untitled" : page.title).lineLimit(1)
                        Spacer()
                        Button("Copy") {
                            sheet.transfer(id, to: page.id, moving: false)
                            dismiss()
                        }
                        Button("Move") {
                            sheet.transfer(id, to: page.id, moving: true)
                            dismiss()
                        }
                    }
                }
            }
        }.padding().frame(width: 380, height: 280).task(id: q) {
            do {
                try await Task.sleep(for: .milliseconds(160))
                let response = try await sheet.book?.api?.journalPages(q: q.isEmpty ? nil : q, view: "all")
                if !Task.isCancelled {
                    results = response?.items.filter { $0.id != sheet.id && !$0.locked } ?? []
                }
            } catch { sheet.book?.failed(error) }
        }
    }
}

@MainActor private struct BlockDrop: DropDelegate {
    let sheet: JournalSheet
    let id: String
    @Binding var targeted: Bool
    @Binding var before: Bool
    func validateDrop(info: DropInfo) -> Bool {
        sheet.editable && info.hasItemsConforming(to: [blockDrag, .image, .fileURL])
    }
    func dropEntered(info: DropInfo) {
        targeted = true
        before = info.location.y < 12
    }
    func dropExited(info: DropInfo) { targeted = false }
    func dropUpdated(info: DropInfo) -> DropProposal? {
        before = info.location.y < 12
        return .init(operation: info.hasItemsConforming(to: [blockDrag]) ? .move : .copy)
    }
    func performDrop(info: DropInfo) -> Bool {
        targeted = false
        if info.hasItemsConforming(to: [blockDrag]) {
            guard let book = sheet.book, !book.dragged.isEmpty else { return false }
            let ids = Set(book.dragged)
            book.dragged = []
            sheet.move(ids, to: id, after: !before)
            return true
        }
        return sheet.drop(info.itemProviders(for: [.fileURL, .image]), after: id)
    }
}
private struct ImagePlacement: Layout {
    var percent: Int
    var alignment: String
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 320
        let size = subviews.first?.sizeThatFits(.init(width: w * CGFloat(percent) / 100, height: nil))
        return .init(width: w, height: size?.height ?? 0)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let width = bounds.width * CGFloat(percent) / 100
        let space = bounds.width - width
        let x = alignment == "left" ? 0 : alignment == "right" ? space : space / 2
        subviews.first?.place(
            at: CGPoint(x: bounds.minX + x, y: bounds.minY), anchor: .topLeading,
            proposal: .init(width: width, height: bounds.height))
    }
}

struct JournalCheck: NSViewRepresentable {
    let checked: Bool
    let enabled: Bool
    let action: () -> Void
    final class Button: NSButton {
        var change: (() -> Void)?
        @objc func clicked() { change?() }
    }
    func makeNSView(context: Context) -> Button {
        let button = Button(frame: .zero)
        button.title = ""
        button.isBordered = false
        button.imagePosition = .imageOnly
        button.target = button
        button.action = #selector(Button.clicked)
        button.setAccessibilityRole(.checkBox)
        return button
    }
    func updateNSView(_ button: Button, context: Context) {
        button.change = action
        button.isEnabled = enabled
        let label = checked ? "Mark incomplete" : "Mark complete"
        button.image = NSImage(
            systemSymbolName: checked ? "checkmark.square.fill" : "square", accessibilityDescription: label)?
            .withSymbolConfiguration(.init(pointSize: 17, weight: .regular))
        button.contentTintColor = NSColor(Color.tone("accent"))
        button.setAccessibilityLabel(label)
        button.setAccessibilityValue(checked ? 1 : 0)
    }
}
