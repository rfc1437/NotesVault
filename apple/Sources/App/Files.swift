import AVFoundation
import PDFKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// A file of the vault that is no note, in its tab: a picture to zoom and pan, a PDF
/// (PDFKit), a sound (AVFoundation), a text or data file as the core formats it
/// (`NotesApp.textFile`); any other file as its name, with the preview of the system (Quick
/// Look) and the share sheet. Which it is says the core (`fileKind`).
struct FileTab: View {
    let store: Workspace
    let rel: String

    var body: some View {
        let kind = fileKind(rel: rel)
        // (its name, with what kind of file it is)
        let name = (rel as NSString).lastPathComponent
        Group {
            switch (kind, store.path) {
            case (.text, _):
                TextTab(store: store, rel: rel)
            case (.picture, let path?), (.pixels, let path?), (.svg, let path?):
                PictureTab(store: store, rel: rel, path: path, kind: kind)
            case (.pdf, let path?):
                PDFTab(path: path)
                    .accessibilityIdentifier("pdf-tab")
            case (.audio, let path?):
                AudioTab(name: name, path: path)
            default:
                ContentUnavailableView {
                    Label(name, systemImage: "doc")
                } description: {
                    // (the folder it is in)
                    if rel != name {
                        Text(rel)
                    }
                } actions: {
                    Button(tr("Quick Look")) { store.quickLook() }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("file-quicklook")
                    Button(tr("Share")) { store.share() }
                        .accessibilityIdentifier("file-share")
                }
            }
        }
        // (another file, or the file of that path in another vault, is another view)
        .id([store.vault?.dir ?? "", rel])
    }
}

/// A picture in its tab: decoded off the main actor as an embedded one is
/// (`PictureView.decode`), with 4096 pixels on its longer side at most, and shown to zoom
/// and pan. An animated picture stands still.
struct PictureTab: View {
    let store: Workspace
    let rel: String
    let path: String
    let kind: FileKind
    @State private var held: PictureView.Held?

    var body: some View {
        Group {
            switch held {
            case .picture(let image, _):
                Zoomed(image: image, name: (rel as NSString).lastPathComponent)
            case .problem(let why):
                ContentUnavailableView(why, systemImage: "photo")
            case nil:
                ProgressView()
            }
        }
        .task {
            let (app, rel, path, kind) = (store.app, rel, path, kind)
            held = await Task.detached { PictureView.decode(app, rel, path, kind, most: 4096) }.value ?? .problem(tr("This picture could not be read."))
        }
    }
}

/// A picture in a scroll view of UIKit: two fingers zoom it, one moves it, two taps zoom
/// in and back out.
struct Zoomed: UIViewRepresentable {
    let image: UIImage
    /// what VoiceOver calls it
    let name: String

    func makeCoordinator() -> Zoom { Zoom() }

    func makeUIView(context: Context) -> UIScrollView {
        let scroll = UIScrollView()
        let picture = UIImageView(image: image)
        picture.contentMode = .scaleAspectFit
        picture.frame = scroll.bounds
        picture.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        picture.isAccessibilityElement = true
        picture.accessibilityTraits = .image
        picture.accessibilityLabel = name
        picture.accessibilityIdentifier = "picture-tab"
        picture.isUserInteractionEnabled = true
        picture.addGestureRecognizer({
            let twice = UITapGestureRecognizer(target: context.coordinator, action: #selector(Zoom.twice))
            twice.numberOfTapsRequired = 2
            return twice
        }())
        scroll.addSubview(picture)
        scroll.maximumZoomScale = 8
        scroll.delegate = context.coordinator
        context.coordinator.picture = picture
        return scroll
    }

    func updateUIView(_ scroll: UIScrollView, context: Context) {
        context.coordinator.picture?.image = image
    }

    final class Zoom: NSObject, UIScrollViewDelegate {
        weak var picture: UIImageView?

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }

        @objc func twice(_ tap: UITapGestureRecognizer) {
            guard let scroll = picture?.superview as? UIScrollView else { return }
            scroll.setZoomScale(scroll.zoomScale > 1 ? 1 : 2.5, animated: true)
        }
    }
}

/// A PDF in its tab (PDFKit): its pages to scroll and zoom, its text to select. A tab of
/// its own, with nothing of SwiftUI scrolling around it (IPHONEPLAN.md, A2).
struct PDFTab: UIViewRepresentable {
    let path: String

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        let url = URL(fileURLWithPath: path)
        // (opened off the main actor: a long one takes a moment)
        Task.detached {
            let document = PDFDocument(url: url)
            await MainActor.run { view.document = document }
        }
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {}
}

/// A sound in its tab (AVFoundation): played and paused, and moved through by its slider.
struct AudioTab: View {
    let name: String
    @State private var player: AVPlayer
    @State private var playing = false
    /// where it is, and how long it is, in seconds
    @State private var at = 0.0
    @State private var length = 0.0

    init(name: String, path: String) {
        self.name = name
        _player = State(initialValue: AVPlayer(url: URL(fileURLWithPath: path)))
    }

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "waveform")
                .font(.system(size: 56))
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text(name)
                .font(.headline)
            Slider(value: Binding(get: { at }, set: { to in
                at = to
                player.seek(to: CMTime(seconds: to, preferredTimescale: 600))
            }), in: 0...max(length, 0.01))
                .accessibilityLabel(name)
                .accessibilityValue(Self.time(at))
                .accessibilityIdentifier("audio-position")
            HStack {
                Text(Self.time(at))
                Spacer()
                Text(Self.time(length))
                    .accessibilityIdentifier("audio-length")
            }
            .font(.footnote.monospacedDigit())
            .foregroundStyle(.secondary)
            Button {
                if playing {
                    player.pause()
                } else {
                    player.play()
                }
                playing.toggle()
            } label: {
                Label(tr(playing ? "Pause" : "Play"), systemImage: playing ? "pause.circle.fill" : "play.circle.fill")
                    .labelStyle(.iconOnly)
                    .font(.system(size: 56))
            }
            .accessibilityIdentifier("audio-play")
        }
        .padding()
        .frame(maxWidth: 500)
        .task {
            length = (try? await player.currentItem?.asset.load(.duration).seconds).flatMap { $0.isFinite ? $0 : nil } ?? 0
        }
        .onReceive(Timer.publish(every: 0.25, on: .main, in: .common).autoconnect()) { _ in
            if playing {
                at = min(player.currentTime().seconds, length)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .AVPlayerItemDidPlayToEndTime)) { ended in
            // (this sound's end, not another's)
            guard ended.object as? AVPlayerItem === player.currentItem else { return }
            (playing, at) = (false, 0)
            player.seek(to: .zero)
        }
        .onDisappear {
            player.pause()
            playing = false
        }
    }

    private static func time(_ seconds: Double) -> String {
        Duration.seconds(seconds.isFinite ? seconds : 0).formatted(.time(pattern: .minuteSecond))
    }
}

/// A text or data file in its tab, as the core reads it (`NotesApp.textFile`): its text
/// with the colours of what it is written in, formatted where it has such a view, or its
/// rows as a table; of a long file its first megabytes (`Pref.viewTextMb`), and all of it
/// when that is asked for. Read off the main actor.
struct TextTab: View {
    let store: Workspace
    let rel: String
    @State private var formatted = true
    @State private var file: TextFile?
    /// the text as it is shown, with its colours
    @State private var page: NSAttributedString?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let whole = store.whole != nil && store.whole == store.shownIn
        VStack(spacing: 0) {
            switch file {
            case .text(let doc):
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(doc.summary)
                            .accessibilityIdentifier("text-summary")
                        Spacer()
                        if doc.views != .one {
                            Picker(tr("View"), selection: $formatted) {
                                Text(tr(doc.views == .table ? "Table" : "Formatted")).tag(true)
                                Text(tr("As in file")).tag(false)
                            }
                            .pickerStyle(.segmented)
                            .fixedSize()
                            .accessibilityIdentifier("text-view")
                        }
                    }
                    ForEach(doc.notices, id: \.self) { notice in
                        Text(notice)
                            .accessibilityIdentifier("text-notice")
                    }
                    if doc.more {
                        Button(tr("Load the whole file")) { store.whole = store.shownIn }
                            .accessibilityIdentifier("text-whole")
                    }
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
                .padding(.horizontal)
                .padding(.vertical, 8)
                Divider()
                if let table = doc.table {
                    TableRows(table: table)
                } else if let page {
                    TextPage(text: page)
                }
            case .unreadable(let why):
                ContentUnavailableView(why, systemImage: "doc")
            case nil:
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .task(id: [rel, String(formatted), String(whole), String(describing: size)]) {
            let (app, rel, formatted) = (store.app, rel, formatted)
            (file, page) = await Task.detached {
                let file = app.textFile(rel: rel, formatted: formatted, whole: whole) ?? .unreadable(why: tr("The file could not be read."))
                guard case .text(let doc) = file, doc.table == nil else { return (file, nil) }
                return (file, Self.coloured(doc))
            }.value
        }
    }

    /// The text of the file in the fixed-width font of the system, at the text size of the
    /// system, each part in the colour of what it is.
    private nonisolated static func coloured(_ doc: TextDoc) -> NSAttributedString {
        let font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .monospacedSystemFont(ofSize: 13, weight: .regular))
        let text = NSMutableAttributedString(string: doc.text, attributes: [.font: font, .foregroundColor: UIColor.label])
        for mark in doc.marks where mark.end <= text.length && mark.start < mark.end {
            let colour: UIColor =
                switch mark.token {
                case .keyword: .systemPurple
                case .string: .systemRed
                case .number: .systemBlue
                case .comment: .secondaryLabel
                case .name: .systemTeal
                case .meta: .systemBrown
                }
            text.addAttribute(.foregroundColor, value: colour, range: NSRange(location: Int(mark.start), length: Int(mark.end - mark.start)))
        }
        return text
    }
}

/// The text of a file: a text view of UIKit that lays out what is in sight, to read,
/// select and copy.
struct TextPage: UIViewRepresentable {
    let text: NSAttributedString

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView(usingTextLayoutManager: true)
        view.isEditable = false
        view.backgroundColor = .clear
        view.textContainerInset = UIEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)
        view.accessibilityIdentifier = "text-page"
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        if view.attributedText !== text {
            view.attributedText = text
        }
    }
}

/// The rows of a CSV or TSV file: a list, which makes the rows in sight alone, as wide as
/// its columns are and moved sideways where that is wider than the tab. A row is one
/// element for VoiceOver, its cells read in their order.
struct TableRows: View {
    let table: TextTable
    /// how wide a column is, with the text size of the system
    @ScaledMetric(relativeTo: .footnote) private var wide: CGFloat = 130

    var body: some View {
        GeometryReader { room in
            ScrollView(.horizontal) {
                List {
                    Section {
                        ForEach(table.rows.indices, id: \.self) { index in
                            line(table.rows[index])
                                .accessibilityIdentifier("row-\(index)")
                        }
                    } header: {
                        line(table.head)
                            .bold()
                            .foregroundStyle(.primary)
                            .accessibilityIdentifier("table-head")
                    }
                }
                .listStyle(.plain)
                .frame(width: max(room.size.width, CGFloat(table.cols) * wide + 40))
            }
        }
        .accessibilityIdentifier("table")
    }

    /// The cells of a row: one it has not is empty.
    private func line(_ cells: [String]) -> some View {
        HStack(spacing: 0) {
            ForEach(0..<Int(table.cols), id: \.self) { column in
                Text(column < cells.count ? cells[column] : "")
                    .lineLimit(1)
                    .padding(.trailing, 12)
                    .frame(width: wide, alignment: .leading)
            }
        }
        .font(.footnote)
        .accessibilityElement(children: .combine)
    }
}

/// The share sheet of the system for a file of the vault.
struct ShareSheet: UIViewControllerRepresentable {
    let path: String

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [URL(fileURLWithPath: path)], applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

/// A picture the photo picker hands over: a file, with the name the system gives it,
/// copied to a temporary place while it is there.
struct Picked: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            Picked(url: try Workspace.borrowed(received.file))
        }
    }
}

extension Workspace {
    /// A copy of a file that is handed over for a moment (a picker, a drop), under its
    /// name in a temporary folder of its own: what the core copies into the vault.
    nonisolated static func borrowed(_ file: URL) throws -> URL {
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent("attach-\(UUID().uuidString)")
        try files.createDirectory(at: folder, withIntermediateDirectories: true)
        let copy = folder.appendingPathComponent(file.lastPathComponent)
        do {
            try files.copyItem(at: file, to: copy)
        } catch {
            discard(copy)
            throw error
        }
        return copy
    }

    /// The note an attachment is meant for: the one shown when the user began (chose a
    /// picture, said Paste, let go of a drop), in its vault.
    struct Target {
        let vault: String
        let rel: String
    }

    var target: Target? {
        guard tab?.kind == .note, let rel = tab?.rel, let vault = vault?.dir else { return nil }
        return Target(vault: vault, rel: rel)
    }

    /// Tell that this could not be added as an attachment, and why.
    func lost(_ name: String?, _ why: Error? = nil) {
        tell(Message(title: tr("“{}” could not be added as an attachment.").replacingOccurrences(of: "{}", with: name ?? tr("Attachment")), detail: why?.localizedDescription ?? ""))
    }

    /// Remove a copy of the app's own (`borrowed`), with its folder.
    nonisolated static func discard(_ copy: URL) {
        try? FileManager.default.removeItem(at: copy.deletingLastPathComponent())
    }

    /// These files become attachments of the vault, and their embeds go into the note
    /// they are meant for (`target`; none: the note shown now), at the cursor where that
    /// note is being edited, else at its end, also where another note is shown by now:
    /// where each goes, what it is named and how the note names it are the core's
    /// (`NotesApp.attach`, `docs/editing/attachments.md`). Where another vault is open by
    /// now, nothing is added and the user is told. Copied off the main actor. `pasted`: a
    /// PNG from the pasteboard. `borrowed`: copies of the app's own (`borrowed`), removed
    /// whatever comes of them. A file another app holds (the document picker) is read
    /// while that app lets us; nothing of it is kept but the copy in the vault.
    func attach(_ files: [URL], pasted: Bool = false, borrowed: Bool = false, into target: Target? = nil) {
        guard let target = target ?? self.target else {
            if borrowed {
                files.forEach(Self.discard)
            }
            return
        }
        let app = app
        Task {
            var embeds: [String] = []
            for file in files {
                // (asked before each copy: the core copies into the vault that is open)
                guard vault?.dir == target.vault else {
                    if borrowed {
                        Self.discard(file)
                    }
                    lost(file.lastPathComponent)
                    continue
                }
                let embed = await Task.detached { () -> String? in
                    let scoped = file.startAccessingSecurityScopedResource()
                    defer {
                        if scoped {
                            file.stopAccessingSecurityScopedResource()
                        }
                        if borrowed {
                            Self.discard(file)
                        }
                    }
                    return app.attach(path: file.path, pasted: pasted)
                }.value
                if let embed {
                    embeds.append(embed)
                }
            }
            refresh()
            guard !embeds.isEmpty, vault?.dir == target.vault else { return }
            let embed = embeds.joined(separator: "\n")
            if tab?.rel == target.rel, tab?.mode == .source || live != nil {
                editor.run(.op(op: .insert(text: embed)))
            } else {
                // (not edited, or not shown any more: at its end, by the core)
                run(.insertText(rel: target.rel, at: nil, text: embed))
            }
        }
    }

    /// A picture from the pasteboard becomes an attachment: written as a PNG off the main
    /// actor, and named by the core as a pasted picture.
    func paste(_ image: UIImage) {
        let target = target
        Task {
            let written = await Task.detached { () -> Result<URL, Error> in
                let files = FileManager.default
                let folder = files.temporaryDirectory.appendingPathComponent("attach-\(UUID().uuidString)")
                let file = folder.appendingPathComponent("pasted.png")
                do {
                    try files.createDirectory(at: folder, withIntermediateDirectories: true)
                    guard let png = image.pngData() else { throw CocoaError(.fileWriteUnknown) }
                    try png.write(to: file)
                    return .success(file)
                } catch {
                    Self.discard(file)
                    return .failure(error)
                }
            }.value
            switch written {
            case .success(let file): attach([file], pasted: true, borrowed: true, into: target)
            case .failure(let why): tell(Message(title: tr("The pasted picture could not be saved."), detail: why.localizedDescription))
            }
        }
    }

    /// Show the photo picker or the document picker, for an attachment of the note shown
    /// now: what it gives goes to that note, whatever is shown by then.
    func pick(photo: Bool) {
        pickedFor = target
        if photo {
            picking = true
        } else {
            importing = true
        }
    }

    /// The pictures the photo picker gave.
    func picked(_ photos: [PhotosPickerItem]) {
        let target = pickedFor
        Task {
            var files: [URL] = []
            for photo in photos {
                do {
                    guard let file = try await photo.loadTransferable(type: Picked.self) else { throw CocoaError(.fileReadUnknown) }
                    files.append(file.url)
                } catch {
                    lost(nil, error)
                }
            }
            attach(files, borrowed: true, into: target)
        }
    }

    /// Files and pictures that were dropped on the note. Not a text that was dragged, and
    /// nothing that offers an address (a link, a picture of a web page with its link):
    /// those are no files.
    func dropped(_ items: [NSItemProvider]) -> Bool {
        let target = target
        let files = items.compactMap { item -> (NSItemProvider, String)? in
            let types = item.registeredTypeIdentifiers.compactMap { UTType($0) }
            if types.contains(where: { $0.conforms(to: .url) && !$0.conforms(to: .fileURL) }) { return nil }
            guard let type = types.first(where: { !$0.conforms(to: .url) }) else { return nil }
            if item.suggestedName == nil, type.conforms(to: .text) { return nil }
            return (item, type.identifier)
        }
        for (item, type) in files {
            _ = item.loadFileRepresentation(forTypeIdentifier: type) { file, why in
                // (the file is there until this returns)
                let copy = Result { () -> URL in
                    guard let file else { throw why ?? CocoaError(.fileReadUnknown) }
                    return try Workspace.borrowed(file)
                }
                Task { @MainActor in
                    switch copy {
                    case .success(let copy): self.attach([copy], borrowed: true, into: target)
                    case .failure(let why): self.lost(item.suggestedName, why)
                    }
                }
            }
        }
        return !files.isEmpty
    }
}
