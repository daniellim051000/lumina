import LuminaCore
import SwiftUI

let journalColors = ["accent", "muted", "coral", "amber", "iris", "sky"]
let journalMarks = ["bold", "italic", "underline", "strike", "code"]
private let runKey = NSAttributedString.Key("LuminaJournalRun")
let blockType = NSPasteboard.PasteboardType("app.lumina.private-blocks")

func journalURL(_ value: String) -> URL? {
    guard value.utf8.count <= 2048, value.rangeOfCharacter(from: .controlCharacters) == nil,
        let parts = URLComponents(string: value), let scheme = parts.scheme?.lowercased(),
        parts.user == nil, parts.password == nil
    else { return nil }
    // URL.path can be empty for non-hierarchical URLs on older macOS versions.
    if scheme == "mailto" {
        guard parts.host == nil, !parts.path.isEmpty else { return nil }
    } else {
        guard ["http", "https"].contains(scheme), parts.host?.isEmpty == false else { return nil }
    }
    return parts.url
}

extension NSAttributedString {
    func runs(_ range: NSRange? = nil) -> [Span] {
        var items: [Span] = []
        enumerateAttribute(runKey, in: range ?? NSRange(location: 0, length: length)) { value, part, _ in
            var span =
                (value as? Data).flatMap { try? JSONDecoder().decode(Span.self, from: $0) }
                ?? Span(marks: [], text: "")
            span.text = (string as NSString).substring(with: part)
            items.append(span)
        }
        return items
    }
}
struct JournalText: NSViewRepresentable {
    let sheet: JournalSheet
    let block: Block
    var header = false
    @Environment(\.colorScheme) var scheme
    func makeNSView(context: Context) -> JournalTextView {
        let v = JournalTextView(frame: .zero)
        v.isRichText = true
        v.importsGraphics = false
        v.isAutomaticLinkDetectionEnabled = false
        v.isAutomaticDataDetectionEnabled = false
        v.isAutomaticTextReplacementEnabled = false
        v.isAutomaticQuoteSubstitutionEnabled = false
        v.isAutomaticDashSubstitutionEnabled = false
        v.isAutomaticSpellingCorrectionEnabled = false
        v.isContinuousSpellCheckingEnabled = false
        v.isGrammarCheckingEnabled = false
        if #available(macOS 15.0, *) { v.writingToolsBehavior = .none }
        v.drawsBackground = false
        v.textContainerInset = .zero
        v.textContainer?.lineFragmentPadding = 0
        v.isHorizontallyResizable = false
        v.isVerticallyResizable = false
        v.textContainer?.widthTracksTextView = true
        v.delegate = v
        v.allowsUndo = false
        v.registerForDraggedTypes([.fileURL, .png, .tiff, .string])
        v.insertionPointColor = NSColor(Color.tone("accent"))
        return v
    }
    func updateNSView(_ v: JournalTextView, context: Context) {
        v.sheet = sheet
        v.isEditable = sheet.editable
        v.isSelectable = true
        v.configure(block, header: header, dark: scheme == .dark)
        if let focus = sheet.focus, focus.id == block.id, v.handled != focus.request {
            v.handled = focus.request
            DispatchQueue.main.async { [weak v, weak sheet] in
                guard let v, let sheet, sheet.focus == focus, !v.hasMarkedText(), let window = v.window else {
                    return
                }
                window.makeFirstResponder(v)
                let start = min(focus.offset, v.string.utf16.count)
                v.setSelectedRange(
                    NSRange(location: start, length: min(focus.length, v.string.utf16.count - start)))
                v.scrollRangeToVisible(v.selectedRange())
                sheet.focus = nil
            }
        }
    }
    func sizeThatFits(_ proposal: ProposedViewSize, nsView v: JournalTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0, width.isFinite, let container = v.textContainer,
            let manager = v.layoutManager
        else { return nil }
        container.containerSize = CGSize(width: width, height: CGFloat.greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        let height = max(manager.usedRect(for: container).height, manager.extraLineFragmentRect.maxY)
        return CGSize(width: width, height: ceil(max(height, manager.defaultLineHeight(for: v.baseFont))) + 3)
    }
    static func dismantleNSView(_ v: JournalTextView, coordinator: ()) {
        v.dismissTools()
        v.delegate = nil
    }
}

final class JournalTextView: NSTextView, NSTextViewDelegate {
    weak var sheet: JournalSheet?
    var block = Block.make()
    var handled: UUID?
    var changing = false
    var header = false
    var dark = false
    var face = "", size = ""
    var links: [JournalReference] = []
    var before: JournalFocus?
    var baseFont = NSFont.systemFont(ofSize: 17)
    var palette = JournalPalette()
    var tools: NSView?
    var caret: JournalFocus {
        JournalFocus(id: block.id, offset: selectedRange().location, length: selectedRange().length)
    }
    override var undoManager: UndoManager? { sheet?.undo }
    func configure(_ b: Block, header: Bool, dark: Bool) {
        guard let sheet, !hasMarkedText() else { return }
        let doc = sheet.doc
        let links = sheet.data.links
        guard
            block.id != b.id || block.content != b.content || block.kind != b.kind
                || block.checked != b.checked || self.header != header || self.dark != dark
                || face != doc.font || size != doc.text_size || self.links != links
        else { return }
        self.header = header
        self.dark = dark
        face = doc.font
        size = doc.text_size
        self.links = links
        block = b
        setAccessibilityLabel(b.kind == "image" ? "Image caption" : b.kind.capitalized)
        let scale: CGFloat = size == "small" ? 0.88 : size == "large" ? 1.18 : 1
        let points: CGFloat =
            (["h1": 30, "h2": 24, "h3": 20, "code": 14, "cell": 15, "image": 14][b.kind] ?? 17) * scale
        let strong = header || ["h1", "h2", "h3"].contains(b.kind)
        let system = NSFont.systemFont(ofSize: points, weight: strong ? .semibold : .regular)
        if face == "mono" || b.kind == "code" {
            baseFont = .monospacedSystemFont(ofSize: points, weight: strong ? .semibold : .regular)
        } else if face == "serif" && !["cell", "image"].contains(b.kind),
            let d = system.fontDescriptor.withDesign(.serif)
        {
            baseFont = NSFont(descriptor: d, size: points) ?? system
        } else {
            baseFont = system
        }
        let text = NSMutableAttributedString()
        for var item in b.content {
            if let id = item.page_id {
                if let ref = links.first(where: { $0.id == id }) {
                    item.text = ref.title.isEmpty ? "Untitled" : ref.title
                } else {
                    item.text = "Unavailable page"
                }
            }
            text.append(NSAttributedString(string: item.text, attributes: attributes(item)))
        }
        if !attributedString().isEqual(to: text) { replace(text, ranges: selectedRanges) }
        if text.length == 0 { typingAttributes = attributes(.init(marks: [], text: "")) }
        needsDisplay = true
    }
    func attributes(_ span: Span) -> [NSAttributedString.Key: Any] {
        var style = span
        style.text = ""
        var font = baseFont
        let marks = style.marks
        if marks.contains("code") {
            font = .monospacedSystemFont(ofSize: font.pointSize * 0.91, weight: .regular)
        }
        if marks.contains("bold") { font = NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask) }
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineHeightMultiple = 1.18
        let link = style.page_id != nil || style.href != nil
        let muted =
            block.checked == true || block.kind == "image"
            || (style.page_id != nil && !links.contains { $0.id == style.page_id })
        let color = muted ? "muted" : link ? "accent" : style.color ?? "ink"
        func tone(_ key: String) -> NSColor {
            NSColor(Color(hex: Palette.values[dark ? "dark" : "light"]?[key] ?? "#586968"))
        }
        var attrs: [NSAttributedString.Key: Any] = [
            .font: font, .foregroundColor: tone(color), .paragraphStyle: paragraph,
        ]
        attrs[runKey] = try? JSONEncoder().encode(style)
        if marks.contains("italic") || block.kind == "quote" {
            let italic = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask)
            if italic == font { attrs[.obliqueness] = 0.2 } else { attrs[.font] = italic }
        }
        if marks.contains("strike") || block.checked == true { attrs[.strikethroughStyle] = 1 }
        if marks.contains("underline") || link { attrs[.underlineStyle] = 1 }
        if let highlight = style.highlight {
            attrs[.backgroundColor] = tone(highlight).withAlphaComponent(dark ? 0.25 : 0.16)
        } else if marks.contains("code") {
            attrs[.backgroundColor] = tone("line")
        }
        return attrs
    }
    func replace(_ text: NSAttributedString, ranges: [NSValue]) {
        changing = true
        textStorage?.setAttributedString(text)
        let safe = ranges.filter { NSMaxRange($0.rangeValue) <= text.length }
        selectedRanges = safe.isEmpty ? [NSValue(range: NSRange(location: text.length, length: 0))] : safe
        changing = false
        invalidateIntrinsicContentSize()
    }
    func format(_ transform: (inout Span) -> Void) {
        guard isEditable, !hasMarkedText(), let store = textStorage else { return }
        let ranges = selectedRanges
        if ranges.allSatisfy({ $0.rangeValue.length == 0 }) {
            var style =
                (typingAttributes[runKey] as? Data).flatMap { try? JSONDecoder().decode(Span.self, from: $0) }
                ?? .init(marks: [], text: "")
            transform(&style)
            typingAttributes = attributes(style)
            return
        }
        let text = NSMutableAttributedString(attributedString: store)
        for value in ranges {
            store.enumerateAttribute(runKey, in: value.rangeValue) { _, range, _ in
                guard var span = store.runs(range).first else { return }
                transform(&span)
                text.setAttributes(attributes(span), range: range)
            }
        }
        replace(text, ranges: ranges)
        sync(typing: false)
    }
    func toggle(_ mark: String) {
        format {
            if $0.marks.contains(mark) { $0.marks.removeAll { $0 == mark } } else { $0.marks.append(mark) }
        }
    }
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if window?.firstResponder === self && isEditable && !hasMarkedText()
            && event.modifierFlags.contains(.command)
            && !event.modifierFlags.contains(.option)
            && ["b", "i", "u", "k", "d", "z", "s"].contains(
                event.charactersIgnoringModifiers?.lowercased() ?? "")
        {
            keyDown(with: event)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
    override func becomeFirstResponder() -> Bool {
        let result = super.becomeFirstResponder()
        if result { sheet?.active = self }
        return result
    }
    override func resignFirstResponder() -> Bool {
        if !hasMarkedText() { sheet?.lastPosition = caret }
        let result = super.resignFirstResponder()
        if result && !palette.editingLink {
            dismissTools()
            if sheet?.active === self { sheet?.active = nil }
            sheet?.lastTyping = nil
        }
        return result
    }
    override func shouldChangeText(in affectedCharRange: NSRange, replacementString: String?) -> Bool {
        if !hasMarkedText() {
            before = caret
            if replacementString?.isEmpty == false, let run = typingAttributes[runKey] as? Data,
                var style = try? JSONDecoder().decode(Span.self, from: run),
                style.page_id != nil || style.href != nil
            {
                style.page_id = nil
                style.href = nil
                typingAttributes = attributes(style)
            }
        }
        return isEditable
            && super.shouldChangeText(in: affectedCharRange, replacementString: replacementString)
    }
    override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        sheet?.marked = true
        dismissTools()
        super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
    }
    override func unmarkText() {
        super.unmarkText()
        if sheet?.marked == true {
            sheet?.marked = false
            sync(typing: true)
            if sheet?.dirty == true { sheet?.schedule() }
        }
    }
    func textDidChange(_ notification: Notification) {
        guard !changing, !hasMarkedText(), isEditable else { return }
        let composition = sheet?.marked == true
        sheet?.marked = false
        sheet?.selected = []
        if !composition && shortcuts() { return }
        sync(typing: true)
        if !composition { offerCommands() }
    }
    func sync(typing: Bool) {
        guard let sheet, let textStorage else { return }
        // TextKit inherits attributes from either side of an insertion. An
        // edited page label becomes ordinary text instead of swallowing input
        // when the linked title is resolved on the next layout pass.
        let content = textStorage.runs().map { source in
            var span = source
            if let id = span.page_id {
                let title =
                    sheet.data.links.first { $0.id == id }.map { $0.title.isEmpty ? "Untitled" : $0.title }
                    ?? "Unavailable page"
                if span.text != title { span.page_id = nil }
            }
            return span
        }
        sheet.edit(typing: typing ? block.id : nil, before: before) { blocks in
            blocks.at(block.id) { list, i in list[i].content = content }
        }
        before = nil
        invalidateIntrinsicContentSize()
    }
    func shortcuts() -> Bool {
        guard let sheet, block.movable, block.kind != "image", block.kind != "code",
            selectedRanges.count == 1, selectedRange().length == 0, let storage = textStorage
        else { return false }
        let pos = selectedRange().location
        let prefix = (string as NSString).substring(to: pos)
        let kinds = [
            "# ": "h1", "## ": "h2", "### ": "h3", "- ": "bullet", "+ ": "bullet", "* ": "bullet",
            "1. ": "number", "> ": "toggle", "\" ": "quote", "“ ": "quote", "[] ": "todo", "[]": "todo",
            "- [ ] ": "todo", "\u{60}\u{60}\u{60}": "code", "---": "divider",
        ]
        if let kind = kinds[prefix] ?? (block.kind == "bullet" && prefix == "[ ]" ? "todo" : nil) {
            sheet.transform(
                block.id, kind, content: storage.runs(NSRange(location: pos, length: storage.length - pos)))
            dismissTools()
            return true
        }
        guard let last = prefix.last, ["*", "_", "~", "\u{60}"].contains(last) else { return false }
        for (token, mark) in [
            ("**", "bold"), ("__", "bold"), ("~~", "strike"), ("\u{60}", "code"), ("*", "italic"),
            ("_", "italic"),
        ] where prefix.hasSuffix(token) {
            let head = prefix.dropLast(token.count)
            guard let found = head.range(of: token, options: .backwards), found.upperBound != head.endIndex,
                !head[found.upperBound...].contains("\n"), !head[found.upperBound...].hasPrefix(token),
                token.count > 1 || !head[..<found.lowerBound].hasSuffix(token)
            else { continue }
            let start = head[..<found.lowerBound].utf16.count
            let length = pos - start - 2 * token.utf16.count
            guard length > 0 else { continue }
            let text = NSMutableAttributedString(attributedString: storage)
            let part = NSRange(location: start + token.count, length: length)
            storage.enumerateAttribute(runKey, in: part) { _, range, _ in
                guard var span = storage.runs(range).first else { return }
                if !span.marks.contains(mark) { span.marks.append(mark) }
                text.setAttributes(attributes(span), range: range)
            }
            text.deleteCharacters(in: NSRange(location: pos - token.count, length: token.count))
            text.deleteCharacters(in: NSRange(location: start, length: token.count))
            replace(text, ranges: [NSValue(range: NSRange(location: start + length, length: 0))])
            typingAttributes = attributes(.init(marks: [], text: ""))
            sync(typing: false)
            return true
        }
        return false
    }
    func textViewDidChangeSelection(_ notification: Notification) {
        guard !changing, window?.firstResponder === self, !hasMarkedText() else { return }
        if selectedRange().length > 0 && isEditable {
            showFormatting()
        } else if !palette.open || selectedRange().location != NSMaxRange(palette.range) {
            dismissTools()
        }
    }
    override func mouseDown(with event: NSEvent) {
        if event.modifierFlags.contains(.shift), let sheet, let anchor = sheet.anchor, anchor != block.id,
            !sheet.selected.isEmpty
        {
            sheet.select(block.id, extend: true)
            return
        }
        sheet?.selected = []
        let index = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
        if index < string.utf16.count,
            let span = textStorage?.runs(NSRange(location: index, length: 1)).first,
            !event.modifierFlags.contains(.option)
        {
            if let id = span.page_id, links.contains(where: { $0.id == id }) {
                if sheet?.active == nil {
                    sheet?.lastPosition = JournalFocus(id: block.id, offset: index)
                }
                sheet?.book?.open(id)
                return
            }
            if let href = span.href, let url = journalURL(href) {
                NSWorkspace.shared.open(url)
                return
            }
        }
        super.mouseDown(with: event)
    }
    override func keyDown(with event: NSEvent) {
        guard !hasMarkedText(), let sheet, isEditable else {
            super.keyDown(with: event)
            return
        }
        let code = event.keyCode
        let flags = event.modifierFlags
        let cmd = flags.contains(.command)
        let shift = flags.contains(.shift)
        let key = event.charactersIgnoringModifiers?.lowercased()
        if palette.open && palette.handle(code) { return }
        if cmd {
            switch key {
            case "z":
                if shift { sheet.undo.redo() } else { sheet.undo.undo() }
                return
            case "b":
                toggle("bold")
                return
            case "i":
                toggle("italic")
                return
            case "u":
                toggle("underline")
                return
            case "k":
                showFormatting(link: true)
                return
            case "d" where block.movable:
                sheet.insert(sheet.group(block.id).map { $0.copyBlock() }, after: block.id)
                return
            case "s":
                Task { await sheet.save() }
                return
            default: break
            }
        }
        if code == 53 {
            dismissTools()
            if !sheet.selected.isEmpty {
                sheet.selected = []
            } else if block.movable {
                sheet.select(block.id)
            }
            return
        }
        if code == 126 || code == 125 {
            let step = code == 126 ? -1 : 1
            if cmd && shift && block.movable {
                sheet.reorder(block.id, step)
                return
            }
            if shift && block.movable
                && (flags.contains(.option) || !sheet.selected.isEmpty
                    || (step < 0
                        ? selectedRange().location == 0 : NSMaxRange(selectedRange()) == string.utf16.count))
            {
                let list = sheet.doc.blocks.flattened(visible: true).filter(\.movable)
                if sheet.selected.isEmpty { sheet.select(block.id) }
                let indices = list.indices.filter { sheet.selected.contains(list[$0].id) }
                if let i = step < 0 ? indices.first : indices.last, list.indices.contains(i + step) {
                    sheet.select(list[i + step].id, extend: true)
                }
                return
            }
        }
        if (code == 51 || code == 117) && sheet.selected.contains(block.id) {
            sheet.delete(block.id)
            return
        }
        if code == 48 && block.kind != "code" {
            if block.kind == "cell" {
                sheet.navigate(block.id, shift ? -1 : 1)
            } else {
                sheet.indent(block.id, out: shift)
            }
            return
        }
        if selectedRanges.count == 1, let storage = textStorage {
            let r = selectedRange()
            if (code == 36 || code == 76) && !shift && (block.kind != "code" || cmd) {
                if cmd && block.kind == "todo" {
                    sheet.update(block.id) { $0.checked = !($0.checked ?? false) }
                    return
                }
                sheet.split(
                    block, left: storage.runs(NSRange(location: 0, length: r.location)),
                    right: storage.runs(
                        NSRange(location: NSMaxRange(r), length: storage.length - NSMaxRange(r))),
                    child: block.kind == "toggle" && block.collapsed != true)
                return
            }
            if !cmd && !shift && r.length == 0 {
                if code == 51 && r.location == 0 {
                    sheet.merge(block)
                    return
                }
                if code == 123 && r.location == 0 {
                    sheet.navigate(block.id, -1)
                    return
                }
                if code == 124 && r.location == storage.length {
                    sheet.navigate(block.id, 1)
                    return
                }
                if code == 125 || code == 126, let manager = layoutManager {
                    var line = NSRange()
                    if storage.length > 0 {
                        let glyph = manager.glyphIndexForCharacter(at: min(r.location, storage.length - 1))
                        _ = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &line)
                    }
                    if code == 126 && line.location == 0 {
                        sheet.navigate(block.id, -1)
                        return
                    }
                    if code == 125 && NSMaxRange(line) == manager.numberOfGlyphs {
                        sheet.navigate(block.id, 1)
                        return
                    }
                }
            }
        }
        super.keyDown(with: event)
    }
    override func copy(_ sender: Any?) {
        if let sheet, sheet.selected.contains(block.id) {
            sheet.copyBlocks(block.id)
            return
        }
        guard selectedRange().length > 0 else { return }
        let pb = NSPasteboard.general
        pb.prepareForNewContents(with: .currentHostOnly)
        pb.setString(
            selectedRanges.map { (string as NSString).substring(with: $0.rangeValue) }.joined(
                separator: "\n"), forType: .string)
    }
    override func cut(_ sender: Any?) {
        if let sheet, sheet.selected.contains(block.id), isEditable {
            sheet.copyBlocks(block.id)
            sheet.delete(block.id)
        } else if isEditable {
            copy(sender)
            delete(sender)
        }
    }
    override func paste(_ sender: Any?) { _ = receive(.general) }
    override func pasteAsRichText(_ sender: Any?) { _ = receive(.general) }
    override func pasteAsPlainText(_ sender: Any?) {
        if let text = NSPasteboard.general.string(forType: .string) {
            insertText(text, replacementRange: selectedRange())
        }
    }
    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        receive(sender.draggingPasteboard)
    }
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, let sheet, sheet.editable else { return }
        let hint =
            block.kind == "image"
            ? "Add a caption…"
            : (sheet.doc.blocks.count == 1 && block.kind == "paragraph"
                ? "Start writing, or type / for commands" : "")
        (hint as NSString).draw(
            at: NSPoint(x: 0, y: 2),
            withAttributes: [
                .font: baseFont, .foregroundColor: NSColor(Color.tone("muted")).withAlphaComponent(0.65),
            ])
    }
}
extension JournalSheet {
    func copyBlocks(_ id: String) {
        guard let book else { return }
        book.clipboard = group(id)
        let pb = NSPasteboard.general
        pb.prepareForNewContents(with: .currentHostOnly)
        pb.setString(book.clipboard.flattened().map(\.text).joined(separator: "\n"), forType: .string)
        pb.setString(book.clipToken, forType: blockType)
    }
}
