import SwiftUI

/// The reading view of a note: its blocks as the core read them (`Note.blocks`), drawn one
/// below the other as they come in sight, and under them the notes that link here. What a
/// tap does is the core's: a task is ticked, a fold closed, a link followed.
struct Reading: View {
    let store: Workspace
    let note: Note

    var body: some View {
        // (what a fold hides is not drawn: the lines after its own, up to its end)
        let blocks = note.blocks.filter { block in
            !note.folds.contains { $0.line < block.line && block.line < $0.end }
        }
        ScrollViewReader { proxy in
            ScrollView {
                Blocks {
                    ForEach(blocks, id: \.line) { block in
                        BlockView(
                            store: store, rel: note.rel, block: block,
                            folds: note.foldable.contains(block.line),
                            folded: note.folds.contains { $0.line == block.line })
                    }
                    Backlinks(store: store, note: note)
                }
                .padding()
                .frame(maxWidth: store.prefs.readable ? 700 : .infinity, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .accessibilityIdentifier("reading")
            // (most of the blocks went or came back at once: a scroll view that kept what it
            // knew of their places never came out of laying them out at the next scroll)
            .id(store.refolded)
            // (also the one that was told before this view was there: a link into another note)
            .onChange(of: store.jump, initial: true) { _, jump in
                guard let jump, jump.rel == note.rel, let to = blocks.last(where: { $0.line <= jump.line }) else { return }
                store.jump = nil
                // (once the blocks are laid out as the note is now)
                DispatchQueue.main.async {
                    proxy.scrollTo(to.line, anchor: .top)
                }
            }
        }
        .environment(\.openURL, OpenURLAction(handler: store.tapped))
    }
}

/// The blocks of a note, one below the other: made as they come in sight, and all at once
/// where an assistive technology is on (VoiceOver; a UI test). For those SwiftUI keeps the
/// blocks of a lazy stack that are out of sight below drawn as far as the note goes on
/// from where it is scrolled to, and how long the note is, is its guess from the blocks
/// that are drawn: where the guess was another with those blocks than without them, they
/// came and went without an end, and the app hung in a scroll.
// ponytail: a long note is drawn whole for assistive technology; a list of the system
// (`List`) in place of both stacks if that is slow
struct Blocks<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.accessibilityEnabled) private var assisted

    var body: some View {
        if assisted {
            VStack(alignment: .leading, spacing: 0) { content }
        } else {
            LazyVStack(alignment: .leading, spacing: 0) { content }
        }
    }
}

/// What a tap on drawn text does, where it is the app's to do: written into the text as
/// the address of a link, and read back when the link is taken (`Workspace.tapped`).
enum Tap {
    static let scheme = "notesvault-tap"

    /// follow this (`Command.openLink`)
    static func link(_ target: String) -> URL? {
        url("link", ["target": target])
    }

    /// list the notes that carry this tag
    static func tag(_ tag: String) -> URL? {
        url("tag", ["tag": tag])
    }

    /// show the text of a footnote
    static func footnote(_ number: String, _ text: String) -> URL? {
        url("footnote", ["number": number, "text": text])
    }

    private static func url(_ what: String, _ said: [String: String]) -> URL? {
        var parts = URLComponents()
        parts.scheme = scheme
        parts.host = what
        parts.queryItems = said.map { URLQueryItem(name: $0.key, value: $0.value) }
        return parts.url
    }
}

extension Workspace {
    /// A link of a drawn text was taken: one of the app's own (`Tap`) is the core's to
    /// follow or the app's to show; any other address is the system's to open.
    func tapped(_ url: URL) -> OpenURLAction.Result {
        guard url.scheme == Tap.scheme, let said = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else {
            return .systemAction
        }
        let value = { (name: String) in said.first { $0.name == name }?.value ?? "" }
        if url.host == "link" {
            run(.openLink(target: value("target")))
        } else if url.host == "tag" {
            tagged(value("tag"))
        } else {
            tell(Message(title: tr("Footnote") + " " + value("number"), detail: value("text")))
        }
        return .handled
    }
}

/// The spans of a line as text to draw, in the font of its block; `done`: of a task that
/// is ticked. Links carry what a tap on them does (`Tap`).
func drawn(_ spans: [Span], font: Font = .body, done: Bool = false) -> AttributedString {
    var out = AttributedString()
    for span in spans {
        var piece: AttributedString
        switch span {
        case .text(let text):
            piece = AttributedString(text)
        case .bold(let text):
            piece = AttributedString(text)
            piece.swiftUI.font = font.bold()
        case .italic(let text):
            piece = AttributedString(text)
            piece.swiftUI.font = font.italic()
        case .code(let text):
            piece = AttributedString(text)
            piece.swiftUI.font = font.monospaced()
            piece.swiftUI.backgroundColor = Color(.secondarySystemFill)
        case .strike(let text):
            piece = AttributedString(text)
            piece.swiftUI.strikethroughStyle = .single
            piece.swiftUI.foregroundColor = .secondary
        case .highlight(let text):
            piece = AttributedString(text)
            piece.swiftUI.backgroundColor = .yellow.opacity(0.35)
        case .wiki(let target, let label, let rel):
            piece = AttributedString(label)
            piece.link = Tap.link(target)
            // (a note that is not there yet: following the link makes it)
            if rel == nil {
                piece.swiftUI.foregroundColor = .accentColor.opacity(0.55)
            }
        case .url(let label, let url, let link):
            piece = AttributedString(label)
            piece.link = link.map(Tap.link) ?? URL(string: url)
            piece.swiftUI.underlineStyle = .single
        case .tag(let tag):
            piece = AttributedString(tag)
            piece.link = Tap.tag(tag)
            piece.swiftUI.foregroundColor = .accentColor
            piece.swiftUI.backgroundColor = .accentColor.opacity(0.15)
        case .math(_, let text):
            piece = AttributedString(text)
            piece.swiftUI.font = font.italic()
        case .footnote(let id, let number, let text):
            let label = number > 0 ? String(number) : String(id.prefix(3))
            piece = raised(label, text)
        case .inlineNote(let text, let number):
            piece = raised(String(number), text)
        }
        out.append(piece)
    }
    if done {
        out.swiftUI.strikethroughStyle = .single
        out.swiftUI.foregroundColor = .secondary
    }
    return out
}

/// The mark of a footnote in a line: a tap shows its text.
private func raised(_ label: String, _ text: String?) -> AttributedString {
    var piece = AttributedString("[\(label)]")
    piece.swiftUI.font = .caption
    piece.swiftUI.baselineOffset = 4
    piece.link = text.flatMap { Tap.footnote(label, $0) }
    return piece
}

/// One block of a note, as the reading view draws it. `rel` is the note it is of: the one
/// shown, or one shown inside it (`inner`).
struct BlockView: View {
    let store: Workspace
    let rel: String
    let block: Block
    /// its line folds what is below it (`Note.foldable`), and is folded now
    var folds = false
    var folded = false
    /// drawn inside another note: nothing folds there, and a note embedded in it is named
    var inner = false
    /// Live Preview: a tap on its text opens its lines where it hit: the piece of the text,
    /// as `Block.places` counts them, and how many UTF-16 units into what that shows
    var tap: ((Int, Int) -> Void)?

    var body: some View {
        content.padding(.vertical, 3)
    }

    /// what a test and VoiceOver's rotor find the block by
    private func id(_ kind: String) -> String {
        "\(inner ? "inner-" : "")\(kind)-\(block.line)"
    }

    /// A line of the block's text; in Live Preview one that tells where a tap hit it.
    /// `style`, `bold`: the font of the system it is drawn in. `base`: how many pieces
    /// the block has before those of the line.
    @ViewBuilder private func line(_ spans: [Span], font: Font = .body, style: UIFont.TextStyle = .body, bold: Bool = false, done: Bool = false, base: Int = 0) -> some View {
        let text = Text(drawn(spans, font: font, done: done))
        if let tap {
            TapText(text: text, pieces: { spans.map { (String(drawn([$0]).characters), Self.measured($0, style, bold)) } }) { tap(base + $0, $1) }
        } else {
            text
        }
    }

    /// The font of the system a span is drawn in (`drawn`), to measure it with.
    private static func measured(_ span: Span, _ style: UIFont.TextStyle, _ bold: Bool) -> UIFont {
        let font = UIFont.preferredFont(forTextStyle: style)
        var traits: UIFontDescriptor.SymbolicTraits = bold ? .traitBold : []
        switch span {
        case .bold: traits.insert(.traitBold)
        case .italic, .math: traits.insert(.traitItalic)
        case .code: return .monospacedSystemFont(ofSize: font.pointSize, weight: bold ? .bold : .regular)
        case .footnote, .inlineNote: return .preferredFont(forTextStyle: .caption1)
        default: break
        }
        return font.fontDescriptor.withSymbolicTraits(traits).map { UIFont(descriptor: $0, size: 0) } ?? font
    }

    @ViewBuilder private var content: some View {
        switch block.kind {
        case .frontMatter(let rows):
            VStack(alignment: .leading, spacing: 4) {
                Text(tr("Properties"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 4) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            Text(row.key).foregroundStyle(.secondary)
                            Text(row.value)
                        }
                    }
                }
                .font(.subheadline)
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color(.separator)))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier(id("properties"))
        case .code(let lang, let text):
            code(lang, text)
        case .base(let source):
            BaseInNote(store: store, note: rel, source: source, tap: tap)
                .accessibilityIdentifier(id("base"))
        case .mermaid(let source):
            MermaidView(source: source)
                .accessibilityIdentifier(id("mermaid"))
        case .math(_, let text):
            Text(text)
                .font(.title3.italic())
                .frame(maxWidth: .infinity)
                .accessibilityIdentifier(id("math"))
        case .heading(let level, let spans):
            let at = min(max(Int(level), 1), 6) - 1
            let font = [Font.largeTitle, .title, .title2, .title3, .headline, .subheadline][at].bold()
            HStack(alignment: .firstTextBaseline) {
                line(spans, font: font, style: [.largeTitle, .title1, .title2, .title3, .headline, .subheadline][at], bold: true)
                    .font(font)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier(id("heading"))
                if folds {
                    fold(folded)
                }
            }
            .padding(.top, 6)
        case .rule:
            Divider().padding(.vertical, 8)
        case .footnote(let name, let number, let spans):
            HStack(alignment: .firstTextBaseline) {
                Text((number > 0 ? String(number) : name) + ".")
                    .foregroundStyle(.secondary)
                line(spans, font: .footnote, style: .footnote)
            }
            .font(.footnote)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier(id("footnote"))
        case .embed(let target, let shows, let file, let kind, let fragment, let width):
            EmbedView(store: store, note: rel, target: target, shows: shows, rel: file, kind: kind, fragment: fragment, width: width, inner: inner)
                .accessibilityIdentifier(id("embed"))
        case .table(let rows):
            ScrollView(.horizontal) {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 16, verticalSpacing: 8) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                        GridRow {
                            ForEach(Array(row.enumerated()), id: \.offset) { _, cell in
                                Text(drawn(cell, font: at == 0 ? .body.bold() : .body))
                                    .font(at == 0 ? .body.bold() : .body)
                            }
                        }
                        if at == 0 {
                            Divider()
                        }
                    }
                }
                .padding(10)
            }
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color(.separator)))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier(id("table"))
        case .callout(_, let title, let closed, let lines):
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .firstTextBaseline) {
                    line(title, font: .body.bold(), bold: true)
                        .font(.body.bold())
                        .foregroundStyle(.tint)
                    if !lines.isEmpty, !inner {
                        fold(closed)
                    }
                }
                if !closed {
                    ForEach(Array(lines.enumerated()), id: \.offset) { at, spans in
                        line(spans, base: title.count + lines[..<at].reduce(0) { $0 + $1.count })
                    }
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.accentColor.opacity(0.12), in: .rect(cornerRadius: 6))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier(id("callout"))
        case .quote(let spans):
            line(spans)
                .accessibilityIdentifier(id("quote"))
                .padding(.vertical, 3)
                .padding(.leading, 14)
                .overlay(alignment: .leading) {
                    Rectangle().fill(.tint).frame(width: 2)
                }
                // (the lines of a quote are blocks of their own: their bars meet)
                .padding(.vertical, -3)
        case .item(let level, let marker, let spans):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                switch marker {
                case .bullet:
                    Text("•").foregroundStyle(.secondary)
                case .ordered(let label):
                    Text(label).foregroundStyle(.secondary).monospacedDigit()
                case .task(let done):
                    Button { store.run(.toggleTask(rel: rel, line: block.line)) } label: {
                        Image(systemName: done ? "checkmark.square.fill" : "square")
                    }
                    .accessibilityLabel(tr("Task"))
                    .accessibilityValue(done ? "1" : "0")
                    .accessibilityAddTraits(.isToggle)
                    .accessibilityIdentifier(id("task"))
                }
                line(spans, done: marker == .task(done: true))
                    .accessibilityIdentifier(id("item"))
                if folds {
                    fold(folded)
                }
            }
            // (a step for each list it is inside)
            .padding(.leading, CGFloat(level) * 22)
        case .blank:
            Color.clear.frame(height: 6)
        case .text(let spans):
            line(spans)
                .accessibilityIdentifier(id("text"))
        }
    }

    /// Code in its box, with the language it is written in above it.
    private func code(_ lang: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if !lang.isEmpty {
                Text(lang)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Group {
                if let tap {
                    TapText(text: Text(text), pieces: { [(text, .monospacedSystemFont(ofSize: UIFont.preferredFont(forTextStyle: .callout).pointSize, weight: .regular))] }) { tap(0, $1) }
                } else {
                    Text(text)
                }
            }
            .font(.callout.monospaced())
            .accessibilityIdentifier(id("code"))
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 6))
    }

    /// The arrow that closes what is below the block, or shows it again.
    private func fold(_ closed: Bool) -> some View {
        Button {
            store.app.toggleFold(rel: rel, line: block.line)
            store.refresh()
        } label: {
            Label(tr(closed ? "Unfold" : "Fold"), systemImage: closed ? "chevron.right" : "chevron.down")
                .labelStyle(.iconOnly)
                .imageScale(.small)
        }
        .tint(.secondary)
        .accessibilityIdentifier(id("fold"))
    }
}

/// What an embed shows: a picture, the first page of a PDF, a sound, a note or a base in
/// place; any other file as its name, to open in its tab (`FileTab`).
struct EmbedView: View {
    let store: Workspace
    /// the note the embed is in
    let note: String
    let target: String
    let shows: Embedded
    let rel: String?
    let kind: FileKind?
    let fragment: String?
    let width: Float?
    let inner: Bool

    var body: some View {
        switch (shows, rel) {
        case (.image, let rel?):
            PictureView(store: store, rel: rel, name: target, kind: kind, width: width)
        // (its first page; all of it in its tab: `PDFTab`)
        case (.pdf, let rel?):
            Button { store.open(rel) } label: {
                PictureView(store: store, rel: rel, name: target, kind: .pdf, width: width)
                    .overlay(RoundedRectangle(cornerRadius: 4).stroke(Color(.separator)))
            }
            .buttonStyle(.plain)
        case (.audio, let rel?):
            if let path = store.app.filePath(rel: rel) {
                Sound(name: target, path: path)
            } else {
                missing
            }
        // (the view the embed names behind `#`, else its first)
        case (.base, let rel?):
            BaseInNote(store: store, note: note, file: rel, named: fragment)
        case (.note, let rel?) where !inner:
            NoteInPlace(store: store, rel: rel, target: target, fragment: fragment)
        case (.missing, _), (_, nil):
            missing
        case (_, let rel?):
            Button { store.open(rel) } label: {
                Label(target, systemImage: "doc")
            }
        }
    }

    private var missing: some View {
        Text(tr("“{}” could not be found.").replacingOccurrences(of: "{}", with: target))
            .italic()
            .foregroundStyle(.secondary)
    }
}

/// A note shown inside another: its name, to go there, and its blocks or those of the
/// section the embed names (`NotesApp.noteEmbed`).
struct NoteInPlace: View {
    let store: Workspace
    let rel: String
    let target: String
    let fragment: String?
    @State private var embed: NoteEmbed?

    var body: some View {
        // ponytail: drawn whole, not as it comes in sight; a lazy stack inside the
        // lazy stack of the note if a long note embedded in another is slow
        VStack(alignment: .leading, spacing: 0) {
            if let embed {
                Button(embed.title) { store.run(.openLink(target: target)) }
                    .font(.headline)
                    .padding(.vertical, 3)
                ForEach(embed.blocks, id: \.line) { block in
                    BlockView(store: store, rel: rel, block: block, inner: true)
                }
            }
        }
        .padding(.leading, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .leading) {
            Rectangle().fill(.tint).frame(width: 2)
        }
        .accessibilityElement(children: .contain)
        // (asked of the core off the main actor, and again whenever the core was asked
        // for what is shown: the note may hold another text now)
        .task(id: [rel, fragment ?? "", String(store.stamp)]) {
            let (app, rel, fragment) = (store.app, rel, fragment)
            embed = await Task.detached { app.noteEmbed(rel: rel, fragment: fragment) }.value
        }
    }
}

/// "Backlinks in document": the notes that link to the note, each with its lines that do.
struct Backlinks: View {
    let store: Workspace
    let note: Note

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Divider().padding(.vertical, 12)
            Text(tr("Linked mentions  {}").replacingOccurrences(of: "{}", with: String(note.backlinks.count)))
                .font(.headline)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("backlinks")
            if note.backlinks.isEmpty {
                Text(tr("No backlinks found."))
                    .foregroundStyle(.secondary)
            }
            ForEach(note.backlinks, id: \.rel) { from in
                Button(from.name) { store.open(from.rel) }
                    .accessibilityIdentifier("backlink-\(from.rel)")
                ForEach(Array(from.lines.prefix(3).enumerated()), id: \.offset) { _, line in
                    Text(line.trimmingCharacters(in: .whitespaces))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 6))
                }
            }
        }
        .padding(.bottom, 40)
    }
}
