import SwiftUI
import UIKit

/// Live Preview of a note: its blocks drawn as the reading view draws them, and the lines
/// of the block that was tapped as their Markdown in the editor (`EditorText`), in the
/// place of what they draw. Which lines a tap opens, where its cursor lands, what the note
/// is once they are typed into, and where a key at their edge leads are the core's
/// (`liveBlock`, `liveTap`, `liveTyped`, `liveStep`, `liveGrow`); the properties are edited
/// above the text (`Properties`).
struct Live: View {
    let store: Workspace
    let note: Note

    /// What stands in the list: a block as it is drawn, the properties, the editor.
    private enum Row: Identifiable {
        case block(Block, id: Int)
        case properties(Block)
        case editor

        var id: Int {
            switch self {
            case .block(_, let id): id
            case .properties: -1
            case .editor: -2
            }
        }
    }

    /// The blocks that no fold hides and the editor does not hold, and the editor where
    /// its lines are. A block below the editor is known by how far below it stands: it
    /// stays the block it was while lines come and go in the editor.
    private var rows: [Row] {
        let edit = store.live
        var (rows, placed) = ([Row](), false)
        for (index, block) in note.blocks.enumerated() {
            if let edit {
                let (stop, end) = (edit.start + edit.count, index + 1 < note.blocks.count ? note.blocks[index + 1].line : .max)
                let held = block.line < stop && end > edit.start
                if !placed, held || block.line >= stop {
                    rows.append(.editor)
                    placed = true
                }
                if held { continue }
            }
            if note.folds.contains(where: { $0.line < block.line && block.line < $0.end }) { continue }
            if case .frontMatter = block.kind {
                rows.append(.properties(block))
            } else if let edit, block.line >= edit.start + edit.count {
                rows.append(.block(block, id: 1_000_000 + Int(block.line) - Int(edit.start + edit.count)))
            } else {
                rows.append(.block(block, id: Int(block.line)))
            }
        }
        if edit != nil, !placed {
            rows.append(.editor)
        }
        return rows
    }

    var body: some View {
        ScrollViewReader { proxy in
            scroll
                // (a search result, a heading: every block is drawn, and its block comes in sight)
                .onChange(of: store.jump, initial: true) { _, jump in
                    guard let jump, jump.rel == note.rel, let to = note.blocks.last(where: { $0.line <= jump.line }) else { return }
                    store.jump = nil
                    store.leaveBlock()
                    // (the front matter is the row of the properties)
                    var row = Int(to.line)
                    if case .frontMatter = to.kind {
                        row = -1
                    }
                    DispatchQueue.main.async {
                        proxy.scrollTo(row, anchor: .top)
                    }
                }
        }
    }

    private var scroll: some View {
        ScrollView {
            Blocks {
                ForEach(rows) { row in
                    switch row {
                    case .block(let block, _):
                        BlockView(
                            store: store, rel: note.rel, block: block,
                            folds: note.foldable.contains(block.line),
                            folded: note.folds.contains { $0.line == block.line },
                            tap: { span, into in store.tap(block, span: span, into: into) }
                        )
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(.rect)
                        .onTapGesture { store.tap(block) }
                    case .properties(let block):
                        Properties(store: store, note: note, block: block)
                            .padding(.vertical, 3)
                    case .editor:
                        EditorText(editor: store.editor, text: store.liveText, grows: true) { store.blockTyped($0) }
                            .padding(.vertical, 3)
                            .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 4))
                    }
                }
                // (a tap below the text: writing goes on at the end of the note)
                Color.clear
                    .frame(height: 120)
                    .contentShape(.rect)
                    .onTapGesture { store.writeOn() }
                    .accessibilityElement()
                    .accessibilityLabel(tr("Write at the end of the note"))
                    .accessibilityAddTraits(.isButton)
                    .accessibilityIdentifier("live-below")
                Backlinks(store: store, note: note)
            }
            .padding()
            .frame(maxWidth: store.prefs.readable ? 700 : .infinity, alignment: .leading)
            .frame(maxWidth: .infinity)
            // (a tap on nothing of the note: the block that is open is drawn again)
            .contentShape(.rect)
            .onTapGesture { store.leaveBlock() }
        }
        .accessibilityIdentifier("live")
        .scrollDismissesKeyboard(.interactively)
        // (as in the reading view: all folded or unfolded, the blocks are laid out anew)
        .id(store.refolded)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if store.live != nil {
                EditorBar(editor: store.editor) { store.leaveBlock() }
            }
        }
        .environment(\.openURL, OpenURLAction(handler: store.tapped))
    }
}

extension Workspace {
    /// A tap on a block as it is drawn opens its lines in the editor. `span`: the piece of
    /// its text that was hit, as `Block.places` counts them, `into`: how many UTF-16 units
    /// into what that shows; none: no text was hit, and the cursor goes to the end.
    func tap(_ block: Block, span: Int? = nil, into: Int = 0) {
        let opened = liveBlock(text: text, line: block.line)
        guard let span else { return openBlock(opened, at: .end) }
        let lens = Self.shown(block).map { UInt32($0.utf16.count) }
        openBlock(opened, at: .at(Int(liveTap(places: block.places, lens: lens, span: UInt32(span), into: UInt32(into), start: opened.start, end: opened.end))))
    }

    /// What each place of a block shows (`Block.places`), in their order.
    private static func shown(_ block: Block) -> [String] {
        let of = { (spans: [Span]) in spans.map { String(drawn([$0]).characters) } }
        switch block.kind {
        case .heading(_, let spans), .footnote(_, _, let spans), .quote(let spans), .item(_, _, let spans), .text(let spans): return of(spans)
        case .callout(_, let title, _, let lines): return of(title + lines.flatMap { $0 })
        case .table(let rows): return of(rows.flatMap { $0.flatMap { $0 } })
        case .code(_, let text): return [text]
        default: return []
        }
    }

    /// These lines of the note shown are in the editor from now on, the cursor at `place`.
    func openBlock(_ block: LiveBlock, at place: Place) {
        (live, liveText, liveOf) = (block.edit, block.text, [vault?.dir ?? "", tab?.rel ?? ""])
        editor.open(block.text, at: place)
    }

    /// Nothing is in the editor: every block is drawn.
    func leaveBlock() {
        guard live != nil else { return }
        (live, liveText) = (nil, "")
        editor.blur()
    }

    /// The editor holds this now: the note with it in place of the editor's lines is told
    /// to the core, and what the core reads in it is drawn.
    // ponytail: the whole note is read again after each keystroke (`reread`); the blocks
    // below the editor alone, a moment after the last one, if a long note types slowly
    func blockTyped(_ new: String) {
        guard let edit = live, let rel = tab?.rel, new != liveText else { return }
        let typed = liveTyped(text: text, edit: edit, buf: new, gone: false)
        (live, liveText) = (typed.edit, new)
        self.typed(typed.text, in: rel)
        reread()
    }

    /// The text of the note, which was `old`, is another one, and not by the editor: its
    /// lines are where they went, or it shows what stands in their place.
    func follow(_ old: String) {
        guard let edit = live else { return }
        switch liveFollow(edit: edit, buf: liveText, old: old, text: text) {
        case .moved(let edit): live = edit
        case .shows(let text): liveText = text
        case .gone: leaveBlock()
        }
    }

    /// A tap below the text: its last line opens, a new one where that is not blank.
    func writeOn() {
        guard let rel = tab?.rel else { return }
        if liveBelow(text: text) == nil {
            typed(liveAppend(text: text).text, in: rel)
            reread()
        }
        if let last = liveBelow(text: text) {
            openBlock(last, at: .end)
        }
    }

    /// The editor takes in the block above its lines, the one below, or all of the note:
    /// what is selected runs on into them.
    func grow(_ reach: Reach) {
        guard let edit = live,
            let grown = liveGrow(text: text, edit: edit, up: reach == .above, down: reach == .below, all: reach == .all, folds: note?.folds.map(\.line) ?? [])
        else { return }
        (live, liveText) = (grown.edit, grown.text)
        editor.grown(grown.text, shift: Int(grown.shift))
    }

    /// A key of a keyboard that is attached went down in the editor of a block. At an edge
    /// of its text an arrow leads into the block beside it, with ⇧ it takes that block in;
    /// ⌘↑ and ⌘↓ lead to the first and the last line of the note; Escape leaves the block.
    /// True where the key was acted on here.
    func blockKey(_ code: UIKeyboardHIDUsage, _ flags: UIKeyModifierFlags) -> Bool {
        guard let edit = live else { return false }
        let flags = flags.intersection([.shift, .command, .alternate, .control])
        if code == .keyboardEscape, flags.isEmpty {
            leaveBlock()
            return true
        }
        let (up, down, left, right) = (code == .keyboardUpArrow, code == .keyboardDownArrow, code == .keyboardLeftArrow, code == .keyboardRightArrow)
        guard up || down || left || right, let caret = editor.caret(atEnd: down || right) else { return false }
        let edge = liveEdge(buf: liveText, cursor: UInt32(down || right ? NSMaxRange(caret.selected) : caret.selected.location))
        let above = (up && edge.top && caret.first) || (left && edge.start)
        let below = (down && edge.bottom && caret.last) || (right && edge.end)
        var to: LiveTo
        var place: Place
        if flags == .shift {
            // (and the key goes on to the text view, which selects into what came)
            if above || below {
                grow(above ? .above : .below)
            }
            return false
        } else if flags == .command, up || down {
            (to, place) = up ? (.first, .start) : (.last, .end)
        } else if flags.isEmpty, caret.selected.length == 0, above {
            (to, place) = (.above, up ? .row(x: caret.x, first: false) : .end)
        } else if flags.isEmpty, caret.selected.length == 0, below {
            (to, place) = (.below, down ? .row(x: caret.x, first: true) : .start)
        } else {
            return false
        }
        guard let next = liveStep(text: text, edit: edit, to: to, folds: note?.folds.map(\.line) ?? []) else { return false }
        openBlock(next, at: place)
        return true
    }
}

/// A text of a block that a tap opens at the place it hit (Live Preview). SwiftUI does not
/// tell which character of a `Text` is at a point: the text is laid out once more for the
/// tap, by TextKit, in the fonts of the system it is drawn in and in its width.
struct TapText: View {
    let text: Text
    /// what each piece of the text shows, and the font it is drawn in
    let pieces: () -> [(String, UIFont)]
    /// the piece that was hit, and how many UTF-16 units into it
    let hit: (Int, Int) -> Void
    @State private var width: CGFloat = 0

    var body: some View {
        text
            .onGeometryChange(for: CGFloat.self, of: \.size.width) { width = $0 }
            .onTapGesture { point in
                let found = Self.place(pieces(), width, point)
                hit(found.piece, found.into)
            }
    }

    private static func place(_ pieces: [(String, UIFont)], _ width: CGFloat, _ point: CGPoint) -> (piece: Int, into: Int) {
        let whole = NSTextStorage()
        var ends: [Int] = []
        for (shown, font) in pieces {
            whole.append(NSAttributedString(string: shown, attributes: [.font: font]))
            ends.append(whole.length)
        }
        guard whole.length > 0 else { return (0, 0) }
        let (layout, box) = (NSLayoutManager(), NSTextContainer(size: CGSize(width: width, height: .greatestFiniteMagnitude)))
        box.lineFragmentPadding = 0
        layout.addTextContainer(box)
        whole.addLayoutManager(layout)
        var part: CGFloat = 0
        var at = layout.characterIndexForGlyph(at: layout.glyphIndex(for: point, in: box, fractionOfDistanceThroughGlyph: &part))
        // (the right half of a character: the cursor goes behind it, all of it)
        if part > 0.5 {
            at = NSMaxRange((whole.string as NSString).rangeOfComposedCharacterSequence(at: at))
        }
        let piece = ends.firstIndex { at < $0 } ?? ends.count - 1
        return (piece, at - (piece > 0 ? ends[piece - 1] : 0))
    }
}

/// The properties of a note, to edit (Live Preview): each with its type and its value as
/// the core tells them (`Note.properties`), each change a command of the core's.
struct Properties: View {
    let store: Workspace
    let note: Note
    /// the front matter as it is written: what a property shows that has no form here
    let block: Block

    var body: some View {
        let shown = note.properties.filter { !$0.key.isEmpty }
        VStack(alignment: .leading, spacing: 6) {
            Text(tr("Properties"))
                .font(.caption)
                .foregroundStyle(.secondary)
            if shown.isEmpty, !note.properties.isEmpty {
                Text(tr("The properties of this note are not valid YAML. They are kept as they are."))
                    .foregroundStyle(.secondary)
            }
            ForEach(shown, id: \.key) { property in
                PropertyLine(store: store, rel: note.rel, property: property, written: written(property.key))
            }
            Button(tr("+  Add property")) { store.ask(.property(note.rel)) }
                .accessibilityIdentifier("property-add")
        }
        .font(.subheadline)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color(.separator)))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("properties")
    }

    private func written(_ key: String) -> String {
        guard case .frontMatter(let rows) = block.kind else { return "" }
        return rows.first { $0.key == key }?.value ?? ""
    }
}

/// One property: its name, behind which are its types to choose from and its removal, and
/// its value in the form of its type.
struct PropertyLine: View {
    let store: Workspace
    let rel: String
    let property: Property
    let written: String
    @State private var draft = ""
    @FocusState private var typing: Bool

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Menu {
                Picker(tr("Property type"), selection: Binding(get: { property.kind }, set: { store.run(.retypeProperty(rel: rel, key: property.key, to: $0)) })) {
                    ForEach(propertyKinds(), id: \.kind) { type in
                        Text(type.name).tag(type.kind)
                    }
                }
                Button(tr("Remove property"), role: .destructive) { store.run(.setProperty(rel: rel, key: property.key, text: nil)) }
            } label: {
                Text(property.key)
                    .foregroundStyle(.secondary)
            }
            .accessibilityIdentifier("property-key-\(property.key)")
            switch property.kind {
            case .checkbox:
                Toggle(property.key, isOn: Binding(get: { property.text == "true" }, set: { set($0 ? "true" : "false") }))
                    .labelsHidden()
                    .accessibilityIdentifier("property-\(property.key)")
            case .raw:
                Text(written)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            default:
                TextField(tr("Empty"), text: $draft)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(property.kind == .number ? .numbersAndPunctuation : .default)
                    .focused($typing)
                    .onSubmit { set(draft) }
                    .onChange(of: typing) { _, typing in
                        if !typing { set(draft) }
                    }
                    .onChange(of: property.text, initial: true) { _, text in draft = text ?? "" }
                    // (kept for the moment the app is left before it is told: `background`)
                    .onChange(of: draft) { _, draft in
                        guard typing else { return }
                        store.unsent = draft == property.text ?? "" ? nil : .setProperty(rel: rel, key: property.key, text: draft)
                    }
                    .accessibilityLabel(property.key)
                    .accessibilityIdentifier("property-\(property.key)")
            }
        }
    }

    /// The property is what `text` says, typed as its type takes it (`Command.setProperty`).
    private func set(_ text: String) {
        store.unsent = nil
        guard text != property.text else { return }
        store.run(.setProperty(rel: rel, key: property.key, text: text))
    }
}
