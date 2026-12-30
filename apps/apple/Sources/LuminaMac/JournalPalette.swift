import LuminaCore
import SwiftUI

struct JournalChoice: Identifiable {
    var id: String
    var title: String
    var symbol: String
    var page: JournalSummary?
    init(_ id: String, _ title: String, _ symbol: String, _ page: JournalSummary? = nil) {
        self.id = id
        self.title = title
        self.symbol = symbol
        self.page = page
    }
    static let commands: [Self] = [
        .init("paragraph", "Text", "text.alignleft"), .init("h1", "Heading 1", "textformat.size.larger"),
        .init("h2", "Heading 2", "textformat.size"), .init("h3", "Heading 3", "textformat.size.smaller"),
        .init("todo", "To-do list", "checkmark.square"), .init("bullet", "Bulleted list", "list.bullet"),
        .init("number", "Numbered list", "list.number"), .init("toggle", "Toggle list", "chevron.right"),
        .init("quote", "Quote", "text.quote"), .init("callout", "Callout", "lightbulb"),
        .init("divider", "Divider", "minus"), .init("image", "Image", "photo"),
        .init("code", "Code", "chevron.left.forwardslash.chevron.right"),
        .init("table", "Table", "tablecells"), .init("columns", "2 columns", "rectangle.split.2x1"),
        .init("columns3", "3 columns", "rectangle.split.3x1"),
        .init("columns4", "4 columns", "square.split.2x2"),
        .init("toc", "Table of contents", "list.bullet.indent"),
    ]
    func matches(_ query: String) -> Bool {
        var rest = (title + " " + id).lowercased()[...]
        for c in query.lowercased() where !c.isWhitespace {
            guard let i = rest.firstIndex(of: c) else { return false }
            rest = rest[rest.index(after: i)...]
        }
        return true
    }
}

@MainActor @Observable final class JournalPalette {
    weak var host: JournalTextView?
    var range = NSRange()
    var open = false
    var editingLink = false
    var choices: [JournalChoice] = []
    var index = 0
    var label = ""
    var lookup: Task<Void, Never>?
    func handle(_ code: UInt16) -> Bool {
        switch code {
        case 53: host?.dismissTools()
        case 36, 76, 48: if choices.indices.contains(index) { choose(choices[index]) }
        case 125, 126:
            if !choices.isEmpty { index = (index + choices.count + (code == 125 ? 1 : -1)) % choices.count }
        default: return false
        }
        return true
    }
    func choose(_ item: JournalChoice) {
        guard let host, let sheet = host.sheet, let book = sheet.book, sheet.editable,
            let store = host.textStorage, NSMaxRange(range) <= store.length
        else { return }
        let text = NSMutableAttributedString(attributedString: store)
        host.dismissTools()
        if let page = item.page {
            let span = Span(marks: [], page_id: page.id, text: page.title.isEmpty ? "Untitled" : page.title)
            sheet.data.links.removeAll { $0.id == page.id }
            sheet.data.links.append(.init(icon: page.icon, id: page.id, title: page.title))
            host.links = sheet.data.links
            let link = NSMutableAttributedString(string: span.text, attributes: host.attributes(span))
            link.append(
                NSAttributedString(string: " ", attributes: host.attributes(.init(marks: [], text: ""))))
            text.replaceCharacters(in: range, with: link)
            host.replace(
                text, ranges: [NSValue(range: NSRange(location: range.location + link.length, length: 0))])
            host.sync(typing: false)
        } else {
            text.deleteCharacters(in: range)
            book.recent = [item.id] + book.recent.filter { $0 != item.id }.prefix(3)
            if item.id == "image" {
                sheet.update(host.block.id) { $0.content = text.runs() }
                sheet.pickImage(after: host.block.id)
            } else {
                sheet.transform(host.block.id, item.id, content: text.runs())
            }
        }
    }
}
extension JournalTextView {
    func dismissTools() {
        tools?.removeFromSuperview()
        tools = nil
        palette.lookup?.cancel()
        palette.open = false
        palette.editingLink = false
    }
    func offerCommands() {
        guard let book = sheet?.book, block.kind != "code", selectedRange().length == 0, !hasMarkedText()
        else { return }
        let prefix = (string as NSString).substring(to: selectedRange().location)
        guard
            let match = prefix.range(
                of: #"(\[\[[^\[\]\n]*|(?:^|(?<=\s))/[^/\n]*)$"#, options: .regularExpression)
        else {
            dismissTools()
            return
        }
        let raw = String(prefix[match])
        let isLink = raw.hasPrefix("[[")
        if !isLink && (!block.movable || block.kind == "image") { return }
        let q = String(raw.dropFirst(isLink ? 2 : 1))
        palette.host = self
        palette.range = NSRange(match, in: prefix)
        palette.index = 0
        palette.open = true
        palette.lookup?.cancel()
        if isLink {
            palette.label = "Link to page"
            palette.choices = []
            palette.lookup = Task { [weak self] in
                do {
                    try await Task.sleep(for: .milliseconds(130))
                    guard let api = book.api else { return }
                    let results = try await api.journalPages(q: q.isEmpty ? nil : q, view: "all")
                    guard let self, !Task.isCancelled, palette.open else { return }
                    palette.choices = results.items.filter { $0.id != self.sheet?.id }.map {
                        JournalChoice($0.id, $0.title.isEmpty ? "Untitled" : $0.title, "doc.text", $0)
                    }
                } catch { if !Task.isCancelled { book.failed(error) } }
            }
        } else {
            palette.label = book.recent.isEmpty || !q.isEmpty ? "Blocks" : "Recent & all blocks"
            let all = JournalChoice.commands
            let recent = book.recent.compactMap { key in all.first { $0.id == key } }
            palette.choices = (recent + all.filter { !book.recent.contains($0.id) }).filter { $0.matches(q) }
        }
        present(ChoiceList(model: palette), size: .init(width: 260, height: 264), above: false)
    }
    func showFormatting(link: Bool = false) {
        guard selectedRange().length > 0 else { return }
        palette.host = self
        palette.open = false
        palette.editingLink = link
        present(MarkTools(model: palette, showURL: link), size: .init(width: 326, height: 48), above: true)
    }
    // Keep the NSTextView as first responder while browsing commands.
    func present<V: View>(_ view: V, size: NSSize, above: Bool) {
        guard let root = sheet?.overlay, let window else { return }
        tools?.removeFromSuperview()
        let host = NSHostingView(
            rootView: view.environment(\.colorScheme, dark ? .dark : .light)
                .foregroundStyle(Color.tone("ink")).tint(Color.tone("accent"))
                .frame(width: size.width - 12, height: size.height - 12).background(
                    Color.tone("raised"), in: RoundedRectangle(cornerRadius: 9)
                )
                .overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.tone("line")))
                .shadow(color: .black.opacity(0.14), radius: 5, y: 2).padding(6))
        let rect = root.convert(
            window.convertFromScreen(firstRect(forCharacterRange: selectedRange(), actualRange: nil)),
            from: nil)
        var y = above ? rect.maxY : rect.minY - size.height
        if y < 0 { y = rect.maxY }
        if y + size.height > root.bounds.height { y = rect.minY - size.height }
        let x = min(max(0, rect.minX - 10), root.bounds.width - size.width)
        host.frame = NSRect(origin: NSPoint(x: x, y: max(0, y)), size: size)
        root.addSubview(host)
        tools = host
    }
}
private struct ChoiceList: View {
    let model: JournalPalette
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Kicker(model.label).padding(.horizontal, 10)
            ScrollViewReader { proxy in
                ScrollView {
                    if model.choices.isEmpty {
                        Text("No matches").foregroundStyle(Color.tone("muted")).padding()
                    }
                    VStack(spacing: 1) {
                        ForEach(Array(model.choices.enumerated()), id: \.element.id) { i, item in
                            Button {
                                model.choose(item)
                            } label: {
                                HStack {
                                    Image(systemName: item.symbol).frame(width: 22)
                                    Text(item.title).lineLimit(1)
                                    Spacer()
                                    if i == model.index { Image(systemName: "return").font(.caption) }
                                }.padding(7).background(
                                    i == model.index ? Color.tone("selected") : .clear,
                                    in: RoundedRectangle(cornerRadius: 6))
                            }.buttonStyle(.plain).id(i)
                        }
                    }
                }.onChange(of: model.index) { proxy.scrollTo(model.index) }
            }
        }.padding(8)
    }
}
private struct MarkTools: View {
    let model: JournalPalette
    @State var showURL = false
    @State var url = ""
    var body: some View {
        HStack(spacing: 6) {
            ForEach(journalMarks, id: \.self) { mark in
                Button {
                    model.host?.toggle(mark)
                } label: {
                    Image(
                        systemName: mark == "strike"
                            ? "strikethrough"
                            : mark == "code" ? "chevron.left.forwardslash.chevron.right" : mark
                    ).frame(width: 24, height: 26)
                }.help(mark.capitalized).accessibilityLabel(mark)
            }
            Divider().frame(height: 18)
            Menu {
                Button("Default") { model.host?.format { $0.color = nil } }
                ForEach(journalColors, id: \.self) { c in
                    Button(c.capitalized) { model.host?.format { $0.color = c } }
                }
            } label: {
                Image(systemName: "textformat")
            }.help("Text color")
            Menu {
                Button("None") { model.host?.format { $0.highlight = nil } }
                ForEach(journalColors, id: \.self) { c in
                    Button(c.capitalized) { model.host?.format { $0.highlight = c } }
                }
            } label: {
                Image(systemName: "highlighter")
            }.help("Highlight")
            Button {
                model.editingLink = true
                showURL.toggle()
            } label: {
                Image(systemName: "link")
            }.help("Edit link").popover(isPresented: $showURL) {
                HStack {
                    TextField("https:// or mailto:", text: $url).frame(width: 215)
                    Button("Remove") {
                        model.host?.format {
                            $0.href = nil
                            $0.page_id = nil
                        }
                        showURL = false
                    }
                    Button("Apply") {
                        model.host?.format {
                            $0.href = url
                            $0.page_id = nil
                        }
                        showURL = false
                    }.disabled(journalURL(url) == nil)
                }.padding().onAppear {
                    if let v = model.host { url = v.textStorage?.runs(v.selectedRange()).first?.href ?? "" }
                }.onDisappear {
                    model.editingLink = false
                    if let v = model.host, v.window?.firstResponder !== v { v.window?.makeFirstResponder(v) }
                }
            }
        }.buttonStyle(.plain).menuStyle(.borderlessButton).fixedSize()
    }
}

// The layer belongs to SwiftUI. Only the actual command or formatting controls
// participate in hit testing, so the editor keeps its selection and responder.
struct JournalOverlay: NSViewRepresentable {
    let sheet: JournalSheet
    final class Layer: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? {
            let target = super.hitTest(point)
            return target === self ? nil : target
        }
    }
    func makeNSView(context: Context) -> Layer {
        let layer = Layer()
        sheet.overlay = layer
        return layer
    }
    func updateNSView(_ view: Layer, context: Context) { sheet.overlay = view }
}
