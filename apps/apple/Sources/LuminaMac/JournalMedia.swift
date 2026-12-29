import ImageIO
import LuminaCore
import SwiftUI
import UniformTypeIdentifiers

extension JournalTextView {
    func receive(_ pasteboard: NSPasteboard) -> Bool {
        guard isEditable, let sheet, let book = sheet.book else { return false }
        if pasteboard.string(forType: blockType) == book.clipToken, !book.clipboard.isEmpty, block.movable {
            sheet.insert(book.clipboard.map { $0.copyBlock() }, after: block.id, replaceEmpty: true)
            return true
        }
        if let url =
            (pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
            as? [URL])?.first
        {
            sheet.loadFile(url, after: block.id)
            return true
        }
        if let data = pasteboard.data(forType: .png)
            ?? pasteboard.data(forType: .tiff).flatMap({
                NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:])
            })
        {
            sheet.upload(data, after: block.id)
            return true
        }
        guard let text = pasteboard.string(forType: .string) else { return false }
        if block.movable && !["code", "image"].contains(block.kind)
            && text.range(of: #"[\n*_~\x60]|^(#|>|- |\+ |\d+\. |\[\])|\]\("#, options: .regularExpression)
                != nil
        {
            let r = selectedRange()
            let id = block.id
            let original = sheet.doc.blocks.find(block.id)?.content
            let left = textStorage?.runs(.init(location: 0, length: r.location)) ?? []
            let right =
                textStorage?.runs(.init(location: NSMaxRange(r), length: string.utf16.count - NSMaxRange(r)))
                ?? []
            book.run { api in
                let doc = try await api.parseJournalMarkdown(.init(markdown: text))
                guard book.api != nil, doc.schema_version == 1, sheet.editable,
                    let b = sheet.doc.blocks.find(id), b.content == original
                else { throw ServiceErrorLocal("The insertion point changed. Paste again.") }
                var items = doc.blocks.map { $0.copyBlock() }
                if items.count == 1 && items[0].kind == "paragraph" {
                    sheet.update(id) { $0.content = left + items[0].content + right }
                    sheet.request(id, r.location + items[0].text.utf16.count)
                } else if !items.isEmpty {
                    let last = items.last!
                    if !right.isEmpty {
                        var tail = Block.make()
                        tail.content = right
                        items.append(tail)
                    }
                    sheet.edit { blocks in
                        blocks.at(id) { list, i in
                            list[i].content = left
                            let replace = left.isEmpty && b.children.isEmpty && b.kind == "paragraph"
                            list.replaceSubrange((replace ? i : i + 1)..<(i + 1), with: items)
                        }
                    }
                    sheet.request(last.id, last.text.utf16.count)
                }
            }
        } else {
            insertText(text, replacementRange: selectedRange())
        }
        return true
    }
}
extension JournalSheet {
    func pickImage(after id: String? = nil, cover: Bool = false) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png, .jpeg, .webP]
        if panel.runModal() == .OK, let url = panel.url { loadFile(url, after: id, cover: cover) }
    }
    func loadFile(_ url: URL, after id: String?, cover: Bool = false) {
        guard editable, url.isFileURL else { return }
        do {
            guard (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0) <= 10 * 1024 * 1024 else {
                throw ServiceErrorLocal("Choose a file up to 10 MB.")
            }
            if !cover && ["md", "markdown", "txt"].contains(url.pathExtension.lowercased()) {
                let text = try String(contentsOf: url, encoding: .utf8)
                book?.run { [self] api in
                    let doc = try await api.parseJournalMarkdown(.init(markdown: text))
                    guard doc.schema_version == 1 else {
                        throw ServiceErrorLocal("Update Lumina to import this page.")
                    }
                    insert(doc.blocks.map { $0.copyBlock() }, after: id, replaceEmpty: true)
                }
            } else {
                upload(try Data(contentsOf: url), after: id, cover: cover)
            }
        } catch { book?.failed(error) }
    }
    func upload(_ data: Data, after id: String?, cover: Bool = false) {
        guard let book, editable else { return }
        guard data.count <= 10 * 1024 * 1024, let source = CGImageSourceCreateWithData(data as CFData, nil),
            let raw = CGImageSourceGetType(source) as String?, let type = UTType(raw),
            [.png, .jpeg, .webP].contains(type), let mime = type.preferredMIMEType
        else {
            book.message = "Choose a PNG, JPEG or WebP up to 10 MB."
            return
        }
        book.run { [self] api in
            let asset = try await api.uploadJournalAsset(data, mime: mime)
            guard book.api != nil, editable else { return }
            if cover {
                self.data.document.cover_id = asset.id
                self.data.document.cover_y = 50
                changed()
            } else {
                var b = Block.make("image")
                b.asset_id = asset.id
                b.width = 100
                b.align = "center"
                insert([b], after: id, replaceEmpty: true)
            }
        }
    }
    func download(_ format: String) {
        guard settled else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = doc.name.replacingOccurrences(of: "/", with: "-") + "." + format
        guard panel.runModal() == .OK, let url = panel.url else { return }
        book?.run { [self] api in
            let bytes = try await api.exportJournalPage(id: id, format: format)
            if book?.api != nil { try bytes.write(to: url, options: .atomic) }
        }
    }
}
extension JournalBook {
    func importPage() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "md") ?? .plainText, .plainText]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { [self] api in
            let text = try String(contentsOf: url, encoding: .utf8)
            let doc = try await api.parseJournalMarkdown(.init(markdown: text))
            if self.api != nil { new(doc) }
        }
    }
}
struct JournalImage: View {
    let book: JournalBook
    let id: String
    var alt = ""
    var coverY: Int?
    @State var image: NSImage?
    @State var failed = false
    @State var attempt = 0
    var body: some View {
        Group {
            if let image = image ?? book.images.object(forKey: id as NSString) {
                if let y = coverY {
                    GeometryReader { g in
                        let scale = max(g.size.width / image.size.width, g.size.height / image.size.height)
                        let h = image.size.height * scale
                        let w = image.size.width * scale
                        Image(nsImage: image).resizable().frame(width: w, height: h)
                            .offset(x: (g.size.width - w) / 2, y: (g.size.height - h) * CGFloat(y) / 100)
                    }.frame(height: 164).clipped().accessibilityLabel("Page cover")
                } else {
                    Image(nsImage: image).resizable().scaledToFit().accessibilityLabel(
                        alt.isEmpty ? "Journal image" : alt)
                }
            } else {
                Group {
                    if failed {
                        Button("Retry image") { attempt += 1 }
                    } else {
                        ProgressView().controlSize(.small)
                    }
                }.frame(maxWidth: .infinity).frame(height: 164).background(Color.tone("sidebar"))
            }
        }.task(id: id + String(attempt)) {
            image = nil
            failed = false
            guard book.images.object(forKey: id as NSString) == nil, let api = book.api else { return }
            do {
                let bytes = try await api.journalAsset(id: id)
                guard !Task.isCancelled, book.api != nil else { return }
                guard let img = NSImage(data: bytes) else {
                    failed = true
                    return
                }
                book.images.setObject(
                    img, forKey: id as NSString, cost: Int(img.size.width * img.size.height * 4))
                image = img
            } catch {
                if !Task.isCancelled {
                    failed = true
                    if (error as? ServiceError)?.status == 401 { book.failed(error) }
                }
            }
        }
    }
}

extension JournalSheet {
    func drop(_ items: [NSItemProvider], after id: String?) -> Bool {
        guard editable, let item = items.first else { return false }
        if item.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            item.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, _ in
                guard let data, let url = URL(dataRepresentation: data, relativeTo: nil) else { return }
                Task { @MainActor in self.loadFile(url, after: id) }
            }
        } else if item.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
            item.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                if let data { Task { @MainActor in self.upload(data, after: id) } }
            }
        } else {
            return false
        }
        return true
    }
}
