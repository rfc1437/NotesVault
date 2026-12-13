import SwiftUI

/// What stands between the text of an editor and the keyboard: what can be completed at
/// the cursor, the find, and the bar of the editor's commands. With a keyboard attached
/// it stands at the foot of the text.
struct EditorBar: View {
    let editor: Editor
    /// Live Preview: the block that is open is left, and drawn again
    var done: (() -> Void)?

    var body: some View {
        VStack(spacing: 0) {
            if let offer = editor.offer {
                Divider()
                Offered(editor: editor, offer: offer)
            }
            if editor.finding != nil {
                Divider()
                FindBar(editor: editor)
            }
            Divider()
            HStack(spacing: 0) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(Array(editor.commands.enumerated()), id: \.offset) { _, command in
                            if command.menu == .edit {
                                let look = Self.look(command.act)
                                Button { editor.run(command.act) } label: {
                                    Label(command.name, systemImage: look.symbol)
                                        .labelStyle(.iconOnly)
                                        .frame(minWidth: 40, minHeight: 40)
                                        .contentShape(.rect)
                                }
                                .accessibilityIdentifier("bar-\(look.id)")
                            }
                        }
                        menu(tr("Format"), .format, "bar-format")
                        menu(tr("Insert"), .insert, "bar-insert")
                    }
                    .padding(.horizontal, 8)
                }
                if let done {
                    Button(tr("Done"), action: done)
                        .bold()
                        .frame(minHeight: 40)
                        .padding(.horizontal, 12)
                        .accessibilityIdentifier("bar-done")
                }
            }
        }
        .background(.bar)
    }

    /// The commands of a menu of the window, to choose from.
    private func menu(_ name: String, _ menu: EditMenu, _ id: String) -> some View {
        Menu(name) {
            ForEach(Array(editor.commands.enumerated()), id: \.offset) { _, command in
                if command.menu == menu {
                    Button(command.name) { editor.run(command.act) }
                }
            }
            // (what the app asks the system for: a file, a picture)
            if menu == .insert {
                Button(tr("Insert Attachment…")) { editor.picks?(false) }
                Button(tr("Insert Photo…")) { editor.picks?(true) }
                Button(tr("Bases: Insert new base")) { editor.inserts?() }
            }
        }
        .frame(minHeight: 40)
        .padding(.horizontal, 6)
        .accessibilityIdentifier(id)
    }

    /// What a command of the Edit menu is found by, and the picture it is shown by.
    private static func look(_ act: EditAct) -> (id: String, symbol: String) {
        switch act {
        case .undo: ("undo", "arrow.uturn.backward")
        case .redo: ("redo", "arrow.uturn.forward")
        case .find: ("find", "doc.text.magnifyingglass")
        case .replace: ("replace", "arrow.2.squarepath")
        case .key(.backTab): ("outdent", "decrease.indent")
        case .key: ("indent", "increase.indent")
        case .op: ("format", "textformat")
        }
    }
}

/// What can be completed at the cursor (`NotesApp.offer`): a tap takes a row. With a
/// keyboard attached the arrows choose one, Return or Tab takes it and Escape closes.
struct Offered: View {
    let editor: Editor
    let offer: Offer

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            // (a few rows as they are; more of them to scroll through)
            if offer.items.count <= 4 {
                rows
            } else {
                ScrollViewReader { proxy in
                    ScrollView { rows }
                        .frame(height: 176)
                        .onChange(of: editor.chosen) { proxy.scrollTo(editor.chosen) }
                }
            }
            Button { editor.closeOffer() } label: {
                Label(tr("Close"), systemImage: "xmark")
                    .labelStyle(.iconOnly)
                    .frame(minWidth: 40, minHeight: 40)
                    .contentShape(.rect)
            }
            .tint(.secondary)
            .accessibilityIdentifier("offer-close")
        }
    }

    private var rows: some View {
        VStack(spacing: 0) {
            ForEach(Array(offer.items.enumerated()), id: \.offset) { index, name in
                Button { editor.take(index) } label: {
                    Text(name)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal)
                        .padding(.vertical, 10)
                        .background(index == editor.chosen ? Color(.secondarySystemFill) : .clear)
                        .contentShape(.rect)
                }
                .tint(.primary)
                .accessibilityAddTraits(index == editor.chosen ? .isSelected : [])
                .accessibilityIdentifier("offer-\(index)")
            }
        }
    }
}

/// The find of an editor: what is looked for, which hit it is at, the steps, and the line
/// to replace with. What it finds and replaces is the core's (`find`, `findReplace`).
struct FindBar: View {
    let editor: Editor
    @FocusState private var typing: Bool

    var body: some View {
        let found = editor.finding ?? Finding()
        VStack(spacing: 6) {
            HStack {
                TextField(tr("Find…"), text: Binding(get: { found.query }, set: { query in
                    guard query != editor.finding?.query else { return }
                    editor.finding?.query = query
                    editor.finding?.at = 0
                    editor.search()
                    editor.step(0)
                }))
                .textFieldStyle(.roundedBorder)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($typing)
                .onSubmit {
                    editor.step(1)
                    typing = true
                }
                .onKeyPress(.escape) {
                    editor.closeFind()
                    return .handled
                }
                .accessibilityIdentifier("find-query")
                Text(count(found))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .accessibilityIdentifier("find-count")
                button(tr("Previous match"), "chevron.up", "find-previous") { editor.step(-1) }
                    .disabled(editor.hits.isEmpty)
                button(tr("Next match"), "chevron.down", "find-next") { editor.step(1) }
                    .disabled(editor.hits.isEmpty)
                button(tr("Replace"), "arrow.2.squarepath", "find-replacing") { editor.finding?.replacing.toggle() }
                    .accessibilityAddTraits(found.replacing ? .isSelected : [])
                button(tr("Close"), "xmark", "find-close") { editor.closeFind() }
            }
            if found.replacing {
                HStack {
                    TextField(tr("Replace with…"), text: Binding(get: { found.with }, set: { editor.finding?.with = $0 }))
                        .textFieldStyle(.roundedBorder)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("find-with")
                    Button(tr("Replace")) { editor.replace(all: false) }
                        .disabled(editor.hits.isEmpty)
                        .accessibilityIdentifier("find-replace")
                    Button(tr("Replace all")) { editor.replace(all: true) }
                        .disabled(editor.hits.isEmpty)
                        .accessibilityIdentifier("find-replace-all")
                }
            }
        }
        .padding(.horizontal)
        .padding(.vertical, 6)
        .onAppear { typing = true }
    }

    /// Which hit the find is at, of how many.
    private func count(_ found: Finding) -> String {
        if found.query.isEmpty { return "" }
        if editor.hits.isEmpty { return tr("No results") }
        var text = tr("{} of {}")
        for part in [found.at + 1, editor.hits.count] {
            if let place = text.range(of: "{}") {
                text.replaceSubrange(place, with: "\(part)")
            }
        }
        return text
    }

    private func button(_ name: String, _ image: String, _ id: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Label(name, systemImage: image)
                .labelStyle(.iconOnly)
                .frame(minWidth: 32, minHeight: 32)
                .contentShape(.rect)
        }
        .accessibilityIdentifier(id)
    }
}
