import LuminaCore
import SwiftUI

extension JournalDocument {
    // Count Unicode scalar values like the Rust service, without synthetic separators.
    var readingStats: String {
        let text = [title] + blocks.flattened().map(\.text)
        let words = text.reduce(0) { $0 + $1.split(whereSeparator: \.isWhitespace).count }
        let chars = text.reduce(0) { $0 + $1.unicodeScalars.count }
        let count = "\(words) \(words == 1 ? "word" : "words")   ·   \(chars) \(chars == 1 ? "character" : "characters")"
        return "\(count)   ·   \(max(1, (words + 219) / 220)) min read"
    }
}

typealias Block = JournalBlock
typealias Span = JournalSpan

extension Block {
    static func make(_ kind: String = "paragraph", _ text: String = "", children: [Block] = []) -> Self {
        var b = Self(
            children: children, content: text.isEmpty ? [] : [.init(marks: [], text: text)], id: journalID(),
            kind: kind)
        switch kind {
        case "todo": b.checked = false
        case "toggle": b.collapsed = false
        case "callout":
            b.icon = "💡"
            b.color = "accent"
        case "table":
            b.children = (0..<3).map { _ in .make("row", children: [.make("cell"), .make("cell")]) }
        case "columns", "columns3", "columns4":
            b.kind = "columns"
            b.children = (0..<(Int(kind.suffix(1)) ?? 2)).map { _ in .make("column", children: [.make()]) }
        default: break
        }
        return b
    }
    var text: String { content.map(\.text).joined() }
    var acceptsChildren: Bool {
        !["code", "divider", "image", "toc", "cell", "columns", "table", "row"].contains(kind)
    }
    var hasText: Bool { !["divider", "toc", "columns", "column", "table", "row"].contains(kind) }
    var movable: Bool { !["column", "row", "cell"].contains(kind) }
    func copyBlock() -> Self {
        var b = self
        b.id = journalID()
        b.children = children.map { $0.copyBlock() }
        return b
    }
}
extension Array where Element == Block {
    func flattened(visible: Bool = false) -> [Block] {
        flatMap {
            [$0]
                + (visible && $0.kind == "toggle" && $0.collapsed == true
                    ? [] : $0.children.flattened(visible: visible))
        }
    }
    func find(_ id: String) -> Block? {
        for b in self {
            if b.id == id { return b }
            if let result = b.children.find(id) { return result }
        }
        return nil
    }
    func parent(_ id: String) -> Block? {
        for b in self {
            if b.children.contains(where: { $0.id == id }) { return b }
            if let found = b.children.parent(id) { return found }
        }
        return nil
    }
    @discardableResult mutating func at(_ id: String, _ change: (inout [Block], Int) -> Void) -> Bool {
        if let i = firstIndex(where: { $0.id == id }) {
            change(&self, i)
            return true
        }
        for i in indices where !self[i].children.isEmpty {
            if self[i].children.at(id, change) { return true }
        }
        return false
    }
    mutating func take(_ ids: Set<String>) -> [Block] {
        var result: [Block] = []
        for i in indices {
            if ids.contains(self[i].id) {
                result.append(self[i])
            } else if !self[i].children.isEmpty {
                result += self[i].children.take(ids)
            }
        }
        removeAll { ids.contains($0.id) }
        return result
    }
    func depth() -> Int { map { 1 + $0.children.depth() }.max() ?? 0 }
}
struct JournalFocus: Equatable {
    var id: String
    var offset: Int
    var length = 0
    var request = UUID()
}
extension JournalSheet {
    func request(_ id: String, _ offset: Int = 0, length: Int = 0) {
        focus = JournalFocus(id: id, offset: offset, length: length)
        scroll = id
    }
    private func register(_ blocks: [Block], _ caret: JournalFocus?) {
        undo.registerUndo(withTarget: self) { sheet in
            MainActor.assumeIsolated {
                guard sheet.editable else { return }
                sheet.register(sheet.doc.blocks, sheet.active?.caret)
                sheet.lastTyping = nil
                sheet.data.document.blocks = blocks
                sheet.selected = []
                if let caret { sheet.request(caret.id, caret.offset, length: caret.length) }
                sheet.changed()
            }
        }
        undo.setActionName("Journal edit")
    }
    func edit(typing: String? = nil, before: JournalFocus? = nil, _ change: (inout [Block]) -> Void) {
        guard editable else { return }
        let old = doc.blocks
        var blocks = old
        change(&blocks)
        if blocks.isEmpty { blocks = [.make()] }
        guard blocks != old else { return }
        if typing == nil && (blocks.depth() > 12 || blocks.flattened().count > 4096) {
            book?.message = "Use up to 4,096 blocks and 12 levels."
            return
        }
        if typing == nil || typing != lastTyping?.0 || (lastTyping?.1.timeIntervalSinceNow ?? -2) < -0.65 {
            register(old, before ?? active?.caret)
        }
        lastTyping = typing.map { ($0, Date()) }
        data.document.blocks = blocks
        changed()
    }
    func update(_ id: String, _ change: (inout Block) -> Void) {
        edit { blocks in blocks.at(id) { list, i in change(&list[i]) } }
    }
    func bind<T>(_ path: WritableKeyPath<JournalDocument, T>) -> Binding<T> {
        .init(
            get: { self.doc[keyPath: path] },
            set: { v in
                guard self.editable else { return }
                self.data.document[keyPath: path] = v
                self.changed()
            })
    }
    func insert(_ items: [Block], after id: String?, replaceEmpty: Bool = false) {
        guard let first = items.first else { return }
        edit { blocks in
            if let id {
                blocks.at(id) { list, i in
                    guard list[i].movable else { return }
                    let replace =
                        replaceEmpty && list[i].kind == "paragraph" && list[i].text.isEmpty
                        && list[i].children.isEmpty
                    list.replaceSubrange((replace ? i : i + 1)..<(i + 1), with: items)
                }
            } else {
                blocks += items
            }
        }
        if let target = items.flattened().first(where: { $0.hasText }) {
            request(target.id, target.text.utf16.count)
        } else {
            scroll = first.id
        }
    }
    func transform(_ id: String, _ kind: String, content: [Span]? = nil) {
        guard let b = doc.blocks.find(id), b.movable else { return }
        var next = Block.make(kind)
        if !next.hasText || !b.hasText || b.kind == "image" {
            if let content { update(id) { $0.content = content } }
            insert(
                [next] + (next.hasText || !next.children.isEmpty ? [] : [.make()]), after: id,
                replaceEmpty: true)
            return
        }
        next.id = id
        next.content = content ?? b.content
        edit { blocks in
            blocks.at(id) { list, i in
                if next.acceptsChildren {
                    next.children = list[i].children
                } else {
                    let children = list[i].children
                    list.insert(contentsOf: children, at: i + 1)
                }
                list[i] = next
            }
        }
        request(id, next.text.utf16.count)
    }
    func split(_ b: Block, left: [Span], right: [Span], child: Bool = false) {
        if b.kind == "cell" {
            navigate(b.id, 1)
            return
        }
        if b.text.isEmpty && b.kind != "paragraph" && b.kind != "image" {
            transform(b.id, "paragraph")
            return
        }
        var next = Block.make(["todo", "bullet", "number"].contains(b.kind) ? b.kind : "paragraph")
        next.content = right
        edit { blocks in
            blocks.at(b.id) { list, i in
                list[i].content = left
                if child && b.acceptsChildren {
                    if b.kind == "toggle" { list[i].collapsed = false }
                    list[i].children.insert(next, at: 0)
                } else {
                    list.insert(next, at: i + 1)
                }
            }
        }
        request(next.id)
    }
    func merge(_ b: Block) {
        guard b.movable else { return }
        if b.kind != "paragraph" && b.kind != "image" {
            transform(b.id, "paragraph")
            return
        }
        if let parent = doc.blocks.parent(b.id), parent.kind != "column", parent.children.first?.id == b.id {
            indent(b.id, out: true)
            return
        }
        var target: JournalFocus?
        edit { blocks in
            blocks.at(b.id) { list, i in
                guard i > 0 else { return }
                let prev = list[i - 1]
                if b.kind == "paragraph" && prev.hasText && prev.kind != "image"
                    && (prev.acceptsChildren || b.children.isEmpty)
                {
                    target = JournalFocus(id: prev.id, offset: prev.text.utf16.count)
                    list[i - 1].content += b.content
                    list[i - 1].children += b.children
                    list.remove(at: i)
                } else if prev.text.isEmpty && prev.children.isEmpty && prev.kind == "paragraph" {
                    list.remove(at: i - 1)
                } else if b.text.isEmpty && b.children.isEmpty && b.kind == "paragraph" {
                    list.remove(at: i)
                    target = JournalFocus(id: prev.id, offset: prev.text.utf16.count)
                }
            }
        }
        if let target { request(target.id, target.offset) }
    }
    func indent(_ id: String, out: Bool) {
        guard let b = doc.blocks.find(id), b.movable else { return }
        let offset = active?.selectedRange().location ?? 0
        edit { blocks in
            if out {
                guard let p = blocks.parent(id), p.movable else { return }
                blocks.at(p.id) { list, i in
                    list[i].children.removeAll { $0.id == id }
                    list.insert(b, at: i + 1)
                }
            } else {
                blocks.at(id) { list, i in
                    guard i > 0, list[i - 1].acceptsChildren else { return }
                    list.remove(at: i)
                    if list[i - 1].kind == "toggle" { list[i - 1].collapsed = false }
                    list[i - 1].children.append(b)
                }
            }
        }
        request(id, offset)
    }
    func navigate(_ id: String, _ step: Int) {
        let all = doc.blocks.flattened(visible: true).filter(\.hasText)
        guard let i = all.firstIndex(where: { $0.id == id }), all.indices.contains(i + step) else { return }
        let b = all[i + step]
        request(b.id, step < 0 ? b.text.utf16.count : 0)
    }
    func select(_ id: String, extend: Bool = false, toggle: Bool = false) {
        let ids = doc.blocks.flattened(visible: true).filter(\.movable).map(\.id)
        if extend, let anchor, let a = ids.firstIndex(of: anchor), let b = ids.firstIndex(of: id) {
            selected = Set(ids[min(a, b)...max(a, b)])
        } else {
            anchor = id
            if toggle { if !selected.insert(id).inserted { selected.remove(id) } } else { selected = [id] }
        }
    }
    func selection(_ id: String) -> Set<String> { selected.contains(id) ? selected : [id] }
    func group(_ id: String) -> [Block] {
        var blocks = doc.blocks
        return blocks.take(selection(id))
    }
    func move(_ ids: Set<String>, to id: String, after: Bool) {
        guard !ids.contains(id) else { return }
        edit { blocks in
            var trial = blocks
            let group = trial.take(ids)
            if trial.at(id, { list, i in list.insert(contentsOf: group, at: i + (after ? 1 : 0)) }) {
                blocks = trial
            }
        }
    }
    func reorder(_ id: String, _ step: Int) {
        let ids = selection(id)
        edit { blocks in
            blocks.at(id) { list, _ in
                let indices = list.indices.filter { ids.contains(list[$0].id) }
                guard let first = indices.first, let last = indices.last, indices.count == ids.count,
                    list.indices.contains((step < 0 ? first : last) + step)
                else { return }
                let items = list.filter { ids.contains($0.id) }
                list.removeAll { ids.contains($0.id) }
                list.insert(contentsOf: items, at: step < 0 ? first - 1 : last - items.count + 2)
            }
        }
        scroll = id
    }
    func delete(_ id: String) {
        let ids = selection(id)
        edit { blocks in _ = blocks.take(ids) }
        selected = []
        if let first = doc.blocks.first, first.text.isEmpty { request(first.id) }
    }
    func transfer(_ id: String, to target: String, moving: Bool) {
        guard let book, target != self.id else { return }
        guard book.pending[target] == nil, book.writingTargets.insert(target).inserted else {
            book.message = "Save the destination page before transferring blocks."
            return
        }
        let items = group(id)
        let generation = serial
        let ids = selection(id)
        book.run { [self] api in
            defer { book.writingTargets.remove(target) }
            let other = try await api.journalPage(id: target)
            guard book.current?.id != target, other.document.schema_version == 1, !other.locked,
                other.deleted_at == nil, book.api != nil, book.pending[target] == nil
            else { throw ServiceErrorLocal("Open and save the destination page first.") }
            var input = other.input
            input.document.blocks += moving ? items : items.map { $0.copyBlock() }
            _ = try await api.saveJournalPage(id: target, input)
            guard book.api != nil else { return }
            if moving && generation == serial && editable {
                edit { _ = $0.take(ids) }
                selected = []
            } else if moving {
                book.message = "Copied to the destination. The original changed and was kept."
            }
            book.reload += 1
        }
    }
}
