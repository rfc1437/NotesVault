import MapKit
import SwiftUI

/// What is shown over a base: one of the forms of its bar.
enum BasePanel: String, Identifiable {
    case filter, sort, properties, settings

    var id: String { rawValue }
}

/// The names of the layouts, in the order the core has them (`shown::LAYOUTS`).
let baseLayouts: [(BaseLayout, String)] = [(.table, "Table"), (.cards, "Cards"), (.list, "List"), (.kanban, "Kanban"), (.map, "Map")]

extension Workspace {
    /// Do this to the base at `rel`, one thing after the other and off the main actor (the
    /// core reads the rows of the base again for each), and ask again for what is shown.
    func base(_ rel: String, _ ops: [BaseOp]) {
        let (app, before) = (app, basing)
        basing = Task {
            await before?.value
            await Task.detached {
                for op in ops {
                    _ = app.baseDo(rel: rel, op: op)
                }
            }.value
            refresh()
        }
    }

    /// The rows of the base shown as text, in a file of their own for the share sheet.
    func exportBase(markdown: Bool) {
        guard let rel = tab?.rel, tab?.kind == .base else { return }
        let name = ((rel as NSString).lastPathComponent as NSString).deletingPathExtension + (markdown ? ".md" : ".csv")
        let app = app
        Task {
            let file = await Task.detached { () -> String? in
                guard let text = app.baseExport(rel: rel, markdown: markdown) else { return nil }
                let folder = FileManager.default.temporaryDirectory.appendingPathComponent("export")
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let file = folder.appendingPathComponent(name)
                return (try? text.write(to: file, atomically: true, encoding: .utf8)).map { file.path }
            }.value
            if let file {
                leave { [self] in
                    exported = file
                    sheet = .share(file)
                }
            }
        }
    }
}

/// A base in its tab: the bar of its views and what is done to them, and its rows in the
/// layout of the view shown (`BaseRows`). All of it is the core's (`NotesApp.base`), asked
/// for off the main actor whenever the core was asked for what is shown; what is done
/// goes to the core as it is said (`BaseOp`).
struct BasePage: View {
    @Bindable var store: Workspace
    let rel: String
    @State private var view: BaseView?
    /// a cell was tapped: its editor is shown once the core has opened it
    @State private var wants = false
    /// the cell whose editor is shown, and what it holds
    @State private var cell: BaseEditing?
    @State private var typed = ""

    var body: some View {
        VStack(spacing: 0) {
            if let view {
                BaseBar(store: store, view: view, act: act)
                    .disabled(view.unreadable)
                Divider()
                if let search = view.search {
                    BaseSearchField(held: search) { act(.search(text: $0)) }
                }
                if let draft = view.draft {
                    HStack {
                        Text(tr("The cell being edited is no longer shown. What was typed for “{key}” of “{note}” was not saved:").replacingOccurrences(of: "{key}", with: draft.key).replacingOccurrences(of: "{note}", with: draft.note) + " " + draft.text)
                            .font(.footnote)
                        Button(tr("Dismiss")) { act(.dismissDraft) }
                    }
                    .padding(8)
                }
                BaseRows(store: store, view: view, act: view.unreadable ? nil : act, edit: view.unreadable ? nil : edit)
            } else {
                ProgressView()
                    .frame(maxHeight: .infinity)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("base-tab")
        // (off the main actor: the core runs the filters over every file of the vault. What
        // comes for a tab that is gone is dropped with its task.)
        .task(id: store.stamp) {
            let (app, rel) = (store.app, rel)
            let shown = await Task.detached { app.base(rel: rel) }.value
            guard !Task.isCancelled else { return }
            view = shown
            if wants, let editing = shown?.editing {
                wants = false
                typed = editing.text
                cell = editing
            }
        }
        .sheet(item: $store.basePanel) { panel in
            if let view {
                NavigationStack {
                    Group {
                        switch panel {
                        case .filter: BaseFilterForm(view: view, act: act)
                        case .sort: BaseSortForm(view: view, act: act)
                        case .properties: BasePropertiesForm(view: view, act: act)
                        case .settings: BaseSettingsForm(view: view, act: act)
                        }
                    }
                    .navigationBarTitleDisplayMode(.inline)
                }
            }
        }
        // (left without Save: the core lets go of its editor, and nothing is changed; after
        // Save there is none any more to let go of)
        .sheet(item: $cell, onDismiss: { act(.cancel) }) { cell in
            BaseCellForm(view: view, cell: cell, text: $typed) { save in
                if save {
                    store.base(rel, [.editText(text: typed), .commit])
                }
                self.cell = nil
            }
        }
    }

    private func act(_ op: BaseOp) {
        store.base(rel, [op])
    }

    /// Open the editor of a cell: the core's, which says what text the cell is edited as.
    private func edit(_ group: Int, _ row: Int, _ column: Int) {
        wants = true
        act(.edit(group: UInt32(group), row: UInt32(row), column: UInt32(column)))
    }
}

/// The search of a base: what the core looks for (`BaseView.search`) when the field comes
/// in sight, and what is typed once the typing rests, so that a long base is not read
/// again for every key.
struct BaseSearchField: View {
    /// what the core looks for
    let held: String
    let send: (String) -> Void
    @State private var query = ""

    var body: some View {
        TextField(tr("Search…"), text: $query)
            .textFieldStyle(.roundedBorder)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .padding(8)
            .accessibilityIdentifier("base-search-text")
            .onAppear { query = held }
            .task(id: query) {
                try? await Task.sleep(for: .milliseconds(150))
                if !Task.isCancelled, query != held {
                    send(query)
                }
            }
    }
}

/// The bar of a base: its views, the layout, and the forms and commands of the window's
/// toolbar. Each is a row of the palette too (`palette` of the core).
struct BaseBar: View {
    let store: Workspace
    let view: BaseView
    let act: (BaseOp) -> Void

    var body: some View {
        let setup = view.setup
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 16) {
                Menu {
                    ForEach(Array(view.views.enumerated()), id: \.offset) { at, tab in
                        Button { act(.show(view: UInt32(at))) } label: {
                            if at == Int(view.view) {
                                Label(tab.name, systemImage: "checkmark")
                            } else {
                                Text(tab.name)
                            }
                        }
                        .accessibilityIdentifier("base-view-\(at)")
                    }
                    Divider()
                    Menu(tr("Add view")) {
                        ForEach(baseLayouts, id: \.1) { layout, name in
                            Button(tr(name)) { act(.addView(layout: layout)) }
                        }
                    }
                    Button(tr("View settings")) { store.basePanel = .settings }
                    Button(tr("Delete view"), role: .destructive) { act(.deleteView) }
                        .disabled(view.views.count < 2)
                } label: {
                    Label(view.views.indices.contains(Int(view.view)) ? view.views[Int(view.view)].name : tr("Views"), systemImage: "rectangle.stack")
                        .labelStyle(.titleAndIcon)
                }
                .accessibilityIdentifier("base-views")
                Menu {
                    ForEach(baseLayouts, id: \.1) { layout, name in
                        Button { act(.layout(layout: layout)) } label: {
                            if layout == view.layout {
                                Label(tr(name), systemImage: "checkmark")
                            } else {
                                Text(tr(name))
                            }
                        }
                    }
                } label: {
                    Label(tr("Layout"), systemImage: "square.grid.2x2")
                }
                .accessibilityIdentifier("base-layout")
                button("Sort", "arrow.up.arrow.down", "base-sort", on: !setup.sort.isEmpty) { store.basePanel = .sort }
                button("Group by", "rectangle.3.group", "base-group", on: setup.group != nil) { store.basePanel = .sort }
                button("Filter", "line.3.horizontal.decrease.circle", "base-filter", on: !setup.filterAll.isEmpty || !setup.filterView.isEmpty) { store.basePanel = .filter }
                button("Properties", "tablecells", "base-properties") { store.basePanel = .properties }
                button("Search…", "magnifyingglass", "base-search", on: view.search != nil) { act(.search(text: view.search == nil ? "" : nil)) }
                button("Undo", "arrow.uturn.backward", "base-undo") { act(.undo(redo: false)) }
                    .disabled(!view.canUndo)
                button("Redo", "arrow.uturn.forward", "base-redo") { act(.undo(redo: true)) }
                    .disabled(!view.canRedo)
                Menu {
                    Button(tr("Export CSV")) { store.exportBase(markdown: false) }
                    Button(tr("Export Markdown")) { store.exportBase(markdown: true) }
                } label: {
                    Label(tr("Share"), systemImage: "square.and.arrow.up.on.square")
                }
                .accessibilityIdentifier("base-export")
                button("New note", "plus", "base-new") { act(.newNote) }
                Text("\(view.total) \(tr("results"))")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("base-total")
            }
            .padding(.horizontal)
            .frame(minHeight: 44)
        }
        .accessibilityIdentifier("base-bar")
    }

    /// A button of the bar: its picture, named for VoiceOver; `on`: what it sets is set.
    private func button(_ name: String, _ image: String, _ id: String, on: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(tr(name), systemImage: image)
        }
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}

/// The rows of a view of a base in its layout: in the tab of the base and inside a note.
/// It draws what the core gives and decides nothing of it. `act`, `edit`: what is done to
/// the base, and the cell whose editor is asked for; none where nothing is changed (inside
/// a note; a file that is no base).
///
/// Every layout is a list of the system (`List`), which makes the rows in sight alone and
/// is laid out by UIKit: a lazy stack in a scroll view can hang under an assistive
/// technology (`Blocks`). A table is one list as wide as its columns in a sideways scroll
/// view, under its heads.
// ponytail: a table is laid out as wide as all its columns: every cell of a row in sight
// is made, also those out of sight sideways. A grid of UIKit if a base of many columns is slow.
struct BaseRows: View {
    let store: Workspace
    let view: BaseView
    var act: ((BaseOp) -> Void)?
    var edit: ((Int, Int, Int) -> Void)?
    /// the rows of a table are all in sight (a few, inside a note): they do not scroll by
    /// themselves, and a swipe over them moves the note
    var still = false
    /// how wide a column of a table and of a kanban is, with the text size of the system
    @ScaledMetric(relativeTo: .footnote) private var wide: CGFloat = 150

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(view.errors.enumerated()), id: \.offset) { _, error in
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .padding(8)
                    .accessibilityIdentifier("base-error")
            }
            if view.unreadable {
                Spacer()
            } else if view.layout == .map, let map = view.map {
                if view.setup.options.coordinates == nil {
                    Text(tr("Choose a marker coordinates property in the view settings (a list “lat, lng” or two numbers)."))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .padding(8)
                }
                BaseMapView(map: map) { store.open($0) }
            } else if view.total == 0, view.layout != .kanban {
                ContentUnavailableView(tr("No results"), systemImage: "tray")
                    .accessibilityIdentifier("base-empty")
            } else {
                switch view.layout {
                case .table: table
                case .cards: cards
                case .list: list
                case .kanban: kanban
                case .map: EmptyView()
                }
            }
        }
        .buttonStyle(.borderless)
    }

    /// The groups of the view, each under its head; one that is folded shows none of its
    /// rows. A view that is not grouped has its rows alone.
    private func groups<Rows: View>(@ViewBuilder rows: @escaping (Int, BaseGroup) -> Rows) -> some View {
        ForEach(Array(view.groups.enumerated()), id: \.offset) { at, group in
            if let label = group.label {
                Section {
                    if !group.folded {
                        rows(at, group)
                    }
                } header: {
                    HStack {
                        Button { act?(.fold(value: group.value)) } label: {
                            Label(tr(group.folded ? "Unfold" : "Fold"), systemImage: group.folded ? "chevron.right" : "chevron.down")
                                .labelStyle(.iconOnly)
                        }
                        .disabled(act == nil)
                        Text(label.isEmpty ? tr("None") : label)
                            .bold()
                            .foregroundStyle(.primary)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("base-group-\(at)")
                        Text("\(group.rows.count)")
                    }
                }
            } else {
                rows(at, group)
            }
        }
    }

    // ---------- the table ----------

    private var table: some View {
        GeometryReader { room in
            ScrollView(.horizontal) {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 0) {
                        ForEach(Array(view.columns.enumerated()), id: \.offset) { at, column in
                            head(at, column)
                                .frame(width: wide, alignment: .leading)
                        }
                    }
                    .font(.footnote.bold())
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    Divider()
                    List {
                        groups { at, group in
                            ForEach(Array(group.rows.enumerated()), id: \.offset) { index, row in
                                HStack(spacing: 0) {
                                    ForEach(row.cells.indices, id: \.self) { column in
                                        cell(at, index, column, row)
                                            .frame(width: wide, alignment: .leading)
                                    }
                                }
                                .accessibilityElement(children: .contain)
                                .accessibilityIdentifier("base-row-\(at)-\(index)")
                            }
                            if group.summaries.contains(where: { $0 != nil }) {
                                HStack(spacing: 0) {
                                    ForEach(Array(group.summaries.enumerated()), id: \.offset) { column, summary in
                                        Text(summary ?? "")
                                            .accessibilityLabel(summary.map { "\(view.columns.indices.contains(column) ? view.columns[column].summary ?? "" : ""): \($0)" } ?? "")
                                            .frame(width: wide, alignment: .leading)
                                    }
                                }
                                .foregroundStyle(.secondary)
                                .accessibilityIdentifier("base-summary-\(at)")
                            }
                        }
                        .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
                    }
                    .listStyle(.plain)
                    .scrollDisabled(still)
                    .font(.footnote)
                }
                .frame(width: max(room.size.width, CGFloat(view.columns.count) * wide + 32))
            }
            .scrollDisabled(false)
        }
        .accessibilityIdentifier("base-table")
    }

    /// The head of a column: its name, with what the view is sorted by; its menu sorts,
    /// summarizes and hides it.
    @ViewBuilder private func head(_ at: Int, _ column: BaseColumn) -> some View {
        let name = column.label + (column.sorted.map { $0 ? " ↓" : " ↑" } ?? "")
        if let act {
            Menu {
                Button(tr("Sort A → Z")) { act(.sortBy(prop: column.prop, desc: false)) }
                Button(tr("Sort Z → A")) { act(.sortBy(prop: column.prop, desc: true)) }
                Menu(tr("Summarize…")) {
                    Button(tr("None")) { act(.summary(prop: column.prop, name: nil)) }
                    ForEach(view.setup.summaries, id: \.self) { summary in
                        Button(tr(summary)) { act(.summary(prop: column.prop, name: summary)) }
                    }
                }
                Button(tr("Hide column")) { act(.hideColumn(prop: column.prop)) }
            } label: {
                Text(name).lineLimit(1)
            }
            .tint(.primary)
            .accessibilityIdentifier("base-head-\(at)")
        } else {
            Text(name).lineLimit(1)
        }
    }

    /// How many lines a cell of the table has, by the row height of the view.
    private var lines: Int {
        ["short": 1, "medium": 2, "tall": 3, "extra-tall": 4][view.setup.options.rowHeight] ?? 1
    }

    /// A cell: a checkbox is ticked, a name and a link open their file, a web address is
    /// the system's; any other cell of a property of a note opens its editor.
    @ViewBuilder private func cell(_ group: Int, _ index: Int, _ column: Int, _ row: BaseRow) -> some View {
        let cell = row.cells[column]
        let label = view.columns.indices.contains(column) ? view.columns[column].label : ""
        let id = "base-cell-\(group)-\(index)-\(column)"
        switch cell.look {
        case .check(let on):
            Button { act?(.check(group: UInt32(group), row: UInt32(index), column: UInt32(column))) } label: {
                Image(systemName: on ? "checkmark.square.fill" : "square")
                    .imageScale(.large)
            }
            .disabled(act == nil || cell.key == nil)
            .accessibilityLabel(label)
            .accessibilityValue(on ? "1" : "0")
            .accessibilityAddTraits(.isToggle)
            .accessibilityIdentifier(id)
        case .name:
            Button(cell.text) { store.open(row.rel) }
                .lineLimit(lines)
                .multilineTextAlignment(.leading)
                .accessibilityIdentifier(id)
        case .link where cell.open != nil:
            Button(cell.text) { store.open(cell.open ?? "") }
                .lineLimit(lines)
                .accessibilityLabel("\(label): \(cell.text)")
                .accessibilityIdentifier(id)
        default:
            if case .url = cell.look, let url = URL(string: cell.text) {
                Link(cell.text, destination: url)
                    .lineLimit(lines)
                    .accessibilityIdentifier(id)
            // (the core has an editor for the cells of a table alone: `Shown.settle`)
            } else if cell.key != nil, view.layout == .table, let edit {
                Button { edit(group, index, column) } label: {
                    Text(cell.text)
                        .lineLimit(lines)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, minHeight: 24, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .tint(.primary)
                .accessibilityLabel("\(label): \(cell.text)")
                .accessibilityHint(tr("Edit"))
                .accessibilityIdentifier(id)
            } else {
                Text(cell.text)
                    .lineLimit(lines)
                    .accessibilityLabel("\(label): \(cell.text)")
                    .accessibilityIdentifier(id)
            }
        }
    }

    /// The cells of a row but its name, each behind the name of its column: what a card
    /// and an item of a list show under their title.
    private func properties(_ group: Int, _ index: Int, _ row: BaseRow, from: Int = 0) -> some View {
        ForEach(row.cells.indices.dropFirst(from), id: \.self) { column in
            let cell = row.cells[column]
            if cell.look != .name, !cell.text.isEmpty {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(view.columns.indices.contains(column) ? view.columns[column].label : "")
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    self.cell(group, index, column, row)
                }
                .font(.footnote)
            }
        }
    }

    // ---------- the cards ----------

    private var cards: some View {
        GeometryReader { room in
            // (as many beside each other as fit; a card may be a quarter narrower than
            // the view says, so that a narrow screen has two)
            let per = max(1, Int(room.size.width / CGFloat(view.setup.options.cardSize * 0.75)))
            List {
                groups { at, group in
                    ForEach(Array(stride(from: 0, to: group.rows.count, by: per)), id: \.self) { first in
                        HStack(alignment: .top, spacing: 12) {
                            ForEach(first..<first + per, id: \.self) { index in
                                if index < group.rows.count {
                                    card(at, index, group.rows[index])
                                } else {
                                    Color.clear.frame(maxWidth: .infinity, maxHeight: 1)
                                }
                            }
                        }
                        .listRowSeparator(.hidden)
                    }
                }
            }
            .listStyle(.plain)
        }
        .accessibilityIdentifier("base-cards")
    }

    private func card(_ group: Int, _ index: Int, _ row: BaseRow) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            cover(row)
            Button(row.name) { store.open(row.rel) }
                .font(.headline)
                .multilineTextAlignment(.leading)
                .accessibilityIdentifier("base-card-\(group)-\(index)")
            properties(group, index, row)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 10))
        .accessibilityElement(children: .contain)
    }

    /// What a card shows above its text, as high for its width as the view says.
    @ViewBuilder private func cover(_ row: BaseRow) -> some View {
        let shape = 1 / CGFloat(view.setup.options.imageRatio)
        switch row.cover {
        case .color(let color)?:
            Color(red: Double(color.r) / 255, green: Double(color.g) / 255, blue: Double(color.b) / 255)
                .aspectRatio(shape, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 6))
                .accessibilityHidden(true)
        case .file(let rel)?:
            PictureView(store: store, rel: rel, name: row.name, kind: fileKind(rel: rel), width: nil)
        case .url(let url)?:
            AsyncImage(url: URL(string: url)) { picture in
                picture.resizable().aspectRatio(contentMode: view.setup.options.imageFit == "contain" ? .fit : .fill)
            } placeholder: {
                Color(.secondarySystemFill)
            }
            .aspectRatio(shape, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 6))
            .accessibilityHidden(true)
        case .blank?:
            Color(.secondarySystemFill)
                .aspectRatio(shape, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 6))
                .accessibilityHidden(true)
        case nil:
            EmptyView()
        }
    }

    // ---------- the list ----------

    private var list: some View {
        let options = view.setup.options
        return List {
            groups { at, group in
                ForEach(Array(group.rows.enumerated()), id: \.offset) { index, row in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        if options.markers != "none" {
                            Text(options.markers == "number" ? "\(index + 1)." : "•")
                                .foregroundStyle(.secondary)
                                .monospacedDigit()
                                .accessibilityHidden(true)
                        }
                        VStack(alignment: .leading, spacing: 4) {
                            // (the first property of the view is the item; the name of
                            // the file where the view shows none)
                            if row.cells.isEmpty {
                                Button(row.name) { store.open(row.rel) }
                                    .multilineTextAlignment(.leading)
                                    .accessibilityIdentifier("base-cell-\(at)-\(index)-0")
                            } else {
                                cell(at, index, 0, row)
                            }
                            // (the other properties: below the item one by one, or
                            // behind it as the core joins them)
                            if options.indentProperties {
                                properties(at, index, row, from: 1)
                            } else if !row.rest.isEmpty {
                                Text(row.rest)
                                    .font(.footnote)
                                    .foregroundStyle(.secondary)
                                    .accessibilityIdentifier("base-rest-\(at)-\(index)")
                            }
                        }
                    }
                }
            }
        }
        .listStyle(.plain)
        .accessibilityIdentifier("base-list")
    }

    // ---------- the kanban ----------

    private var kanban: some View {
        ScrollView(.horizontal) {
            HStack(alignment: .top, spacing: 12) {
                ForEach(Array(view.groups.enumerated()), id: \.offset) { at, group in
                    VStack(alignment: .leading, spacing: 0) {
                        HStack {
                            Text(group.label.map { $0.isEmpty ? tr("None") : $0 } ?? tr("None"))
                                .font(.headline)
                                .accessibilityAddTraits(.isHeader)
                                .accessibilityIdentifier("base-column-\(at)")
                            Text("\(group.rows.count)")
                                .foregroundStyle(.secondary)
                            Spacer()
                            if let act, view.columnKey != nil {
                                Button(tr("+ Card")) { act(.newCard(column: group.value)) }
                                    .font(.footnote)
                                    .accessibilityIdentifier("base-new-card-\(at)")
                            }
                        }
                        .padding(10)
                        List {
                            ForEach(Array(group.rows.enumerated()), id: \.offset) { index, row in
                                VStack(alignment: .leading, spacing: 6) {
                                    card(at, index, row)
                                    if let act, view.columnKey != nil {
                                        // (to another column: its note gets that value)
                                        Menu(tr("Move to")) {
                                            ForEach(Array(view.groups.enumerated()), id: \.offset) { other, to in
                                                if other != at {
                                                    Button(to.label.map { $0.isEmpty ? tr("None") : $0 } ?? tr("None")) {
                                                        act(.moveCard(group: UInt32(at), row: UInt32(index), to: to.value))
                                                    }
                                                }
                                            }
                                        }
                                        .font(.footnote)
                                        .accessibilityIdentifier("base-move-\(at)-\(index)")
                                    }
                                }
                                .listRowSeparator(.hidden)
                                .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8))
                            }
                        }
                        .listStyle(.plain)
                    }
                    .frame(width: wide * 1.8)
                    .background(Color(.systemGroupedBackground), in: .rect(cornerRadius: 10))
                }
            }
            .padding(10)
        }
        .accessibilityIdentifier("base-kanban")
    }
}

/// The map of a view: Apple's (MapKit), with a marker for each row that has a place. A
/// marker that is taken opens its note.
struct BaseMapView: View {
    let map: BaseMap
    let open: (String) -> Void
    @State private var chosen: Int?

    var body: some View {
        Map(initialPosition: start, selection: $chosen) {
            ForEach(Array(map.pins.enumerated()), id: \.offset) { at, pin in
                Marker(pin.name, coordinate: CLLocationCoordinate2D(latitude: pin.lat, longitude: pin.lon))
                    .tint(pin.color.map { Color(red: Double($0.r) / 255, green: Double($0.g) / 255, blue: Double($0.b) / 255) } ?? .red)
                    .tag(at)
            }
        }
        .onChange(of: chosen) {
            if let chosen, map.pins.indices.contains(chosen) {
                open(map.pins[chosen].rel)
            }
            chosen = nil
        }
        .accessibilityIdentifier("base-map")
    }

    /// Where the map opens: where the view says (a zoom level is a width in degrees that
    /// halves with each step), else around its markers.
    private var start: MapCameraPosition {
        guard let center = map.center else { return .automatic }
        let span = 360 / pow(2, map.zoom ?? 10)
        return .region(MKCoordinateRegion(center: CLLocationCoordinate2D(latitude: center.lat, longitude: center.lon), span: MKCoordinateSpan(latitudeDelta: span, longitudeDelta: span)))
    }
}

/// A base inside a note: a ```` ```base ```` block (`source`) or an embedded base file
/// (`file`, with the view the embed names), drawn as its tab draws it, in a height of its
/// own with its own scrolling. Nothing is edited here; its files open.
struct BaseInNote: View {
    let store: Workspace
    /// the note it is in: `this` of its filters
    let note: String
    var source: String?
    var file: String?
    var named: String?
    /// Live Preview: a tap on its head opens the lines of the block
    var tap: ((Int, Int) -> Void)?
    @State private var view: BaseView?
    /// how high a row of a list is, with the text size of the system
    @ScaledMetric(relativeTo: .footnote) private var rowHigh: CGFloat = 48

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let file {
                Button { store.open(file) } label: {
                    Label((file as NSString).lastPathComponent, systemImage: "tablecells")
                }
                .font(.footnote)
                .accessibilityIdentifier("base-open")
            } else if let tap {
                TapText(text: Text("base"), pieces: { [("base", .preferredFont(forTextStyle: .caption1))] }) { tap(0, $1) }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("base-source")
            } else {
                Text("base")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let view {
                let few = few(view)
                BaseRows(store: store, view: view, still: few != nil)
                    .frame(height: few.map { CGFloat($0) * rowHigh + 70 } ?? height(view))
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color(.separator)))
        .accessibilityElement(children: .contain)
        .task(id: [note, source ?? "", file ?? "", named ?? "", String(store.stamp)]) {
            let (app, note, source, file, named) = (store.app, note, source, file, named)
            let shown = await Task.detached { () -> BaseView? in
                guard let text = source ?? file.flatMap({ app.docText(rel: $0) }) else { return nil }
                return app.embeddedBase(note: note, source: text, view: named, search: "")
            }.value
            guard !Task.isCancelled else { return }
            view = shown
        }
    }

    /// How many rows a table draws, where they are so few that all are in sight at once:
    /// heads of groups and summaries count as rows. Only where a row is one line high: the
    /// height is counted from that, and any other view keeps its own scrolling.
    private func few(_ view: BaseView) -> Int? {
        guard view.layout == .table, view.setup.options.rowHeight == "short", view.errors.isEmpty else { return nil }
        let rows = view.groups.reduce(0) { $0 + ($1.folded ? 0 : $1.rows.count) + ($1.label == nil ? 0 : 1) + 1 }
        return rows <= 8 ? rows : nil
    }

    /// How high it is in the note: as the view says for a map, and no higher than a
    /// screen has room for beside the text of the note.
    private func height(_ view: BaseView) -> CGFloat {
        if let map = view.map {
            return min(CGFloat(map.height), 400)
        }
        guard view.layout == .list else { return 360 }
        // (a short list is no higher than it may need; it scrolls where that is too little)
        let rows = view.groups.reduce(0) { $0 + $1.rows.count + ($1.label == nil ? 0 : 1) }
        let lines = view.setup.options.indentProperties ? max(view.columns.count, 1) : 2
        return min(CGFloat(rows * lines) * rowHigh / 2 + 24, 360)
    }
}

// ---------- the forms of the bar ----------

/// Done, above a form of the bar.
private struct BaseDone: ViewModifier {
    let title: String
    @Environment(\.dismiss) private var dismiss

    func body(content: Content) -> some View {
        content
            .navigationTitle(title)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("Done")) { dismiss() }
                        .accessibilityIdentifier("base-done")
                }
            }
    }
}

/// What the view is sorted and grouped by.
struct BaseSortForm: View {
    let view: BaseView
    let act: (BaseOp) -> Void

    var body: some View {
        let setup = view.setup
        Form {
            Section(tr("Sort")) {
                if setup.sort.isEmpty {
                    Text(tr("No sort; files keep vault order."))
                        .foregroundStyle(.secondary)
                }
                ForEach(Array(setup.sort.enumerated()), id: \.offset) { at, sort in
                    HStack {
                        Text(sort.label)
                        Spacer()
                        Button(tr(sort.desc ? "Sort Z → A" : "Sort A → Z")) { act(.flipSort(index: UInt32(at))) }
                            .accessibilityIdentifier("base-sort-flip-\(at)")
                        Button(tr("Remove"), role: .destructive) { act(.removeSort(index: UInt32(at))) }
                            .accessibilityIdentifier("base-sort-remove-\(at)")
                    }
                    .buttonStyle(.borderless)
                }
                Menu(tr("+  Add sort")) {
                    ForEach(setup.props, id: \.prop) { prop in
                        Button(prop.label) { act(.addSort(prop: prop.prop)) }
                    }
                }
                .accessibilityIdentifier("base-sort-add")
            }
            Section(tr("Group by")) {
                Picker(tr("Group by"), selection: Binding(get: { setup.group?.prop ?? "" }, set: { act(.group(prop: $0.isEmpty ? nil : $0)) })) {
                    Text(tr("None")).tag("")
                    ForEach(setup.props, id: \.prop) { prop in
                        Text(prop.label).tag(prop.prop)
                    }
                }
                .accessibilityIdentifier("base-group-by")
                if let group = setup.group {
                    Button(tr(group.desc ? "Sort Z → A" : "Sort A → Z")) { act(.flipGroup) }
                        .accessibilityIdentifier("base-group-flip")
                }
            }
        }
        .modifier(BaseDone(title: tr("Sort")))
    }
}

/// The filters of the base: of the view shown, or of all its views. The rows are the
/// core's (`BaseFilterRow`), each one deeper than the group it is in; what they mean and
/// how they are written is the core's too (`BaseOp.filter`).
struct BaseFilterForm: View {
    let view: BaseView
    let act: (BaseOp) -> Void
    @State private var all = false
    @State private var rows: [BaseFilterRow] = []
    @Environment(\.dismiss) private var dismiss
    private let ops = baseFilterOps()

    var body: some View {
        Form {
            Picker(tr("Filter"), selection: $all) {
                Text(tr("This view")).tag(false)
                Text(tr("All views")).tag(true)
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("base-filter-scope")
            Section {
                ForEach(rows.indices, id: \.self) { at in
                    line(at)
                        .padding(.leading, CGFloat(rows[at].depth) * 16)
                }
                // (a group goes with what is in it, as in the window)
                .onDelete { gone in
                    for at in gone.reversed() {
                        let inside = rows[(at + 1)...].prefix { $0.depth > rows[at].depth }.count
                        rows.removeSubrange(at...at + inside)
                    }
                }
                Button(tr("+  Add filter")) {
                    add(.condition(prop: view.setup.props.first?.prop ?? "file.name", op: ops.first?.name ?? "", value: "", source: ""))
                }
                .accessibilityIdentifier("base-filter-add")
                Button(tr("Formula…")) { add(.formula(source: "")) }
                    .accessibilityIdentifier("base-filter-formula")
            } footer: {
                Text(tr("“Formula…” adds a condition in the formula syntax, e.g. price / pages > 0.05."))
            }
        }
        .navigationTitle(tr("Filter"))
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(tr("Cancel")) { dismiss() }
            }
            ToolbarItem(placement: .confirmationAction) {
                Button(tr("Save")) {
                    act(.filter(allViews: all, rows: rows))
                    dismiss()
                }
                .accessibilityIdentifier("base-filter-save")
            }
        }
        .onChange(of: all, initial: true) {
            rows = all ? view.setup.filterAll : view.setup.filterView
        }
    }

    /// A new row: inside the group the filter is, where it is one.
    private func add(_ kind: BaseFilterKind) {
        let inside: Bool
        switch rows.first?.kind {
        case .allOf?, .anyOf?, .noneOf?: inside = true
        default: inside = false
        }
        rows.append(BaseFilterRow(depth: inside ? 1 : 0, kind: kind))
    }

    @ViewBuilder private func line(_ at: Int) -> some View {
        switch rows[at].kind {
        case .allOf, .anyOf, .noneOf:
            Picker(tr("Group"), selection: Binding(get: { rows[at].kind }, set: { rows[at].kind = $0 })) {
                Text(tr("All the following are true")).tag(BaseFilterKind.allOf)
                Text(tr("Any of the following are true")).tag(BaseFilterKind.anyOf)
                Text(tr("None of the following are true")).tag(BaseFilterKind.noneOf)
            }
            .labelsHidden()
        case .condition(let prop, let op, let value, let source):
            let set = { (prop: String, op: String, value: String) in
                rows[at].kind = .condition(prop: prop, op: op, value: value, source: source)
            }
            Group {
                // (a menu, as every list of properties here: as a list of its own
                // (`.navigationLink`) it took the whole form away with it)
                Picker(tr("Properties"), selection: Binding(get: { prop }, set: { set($0, op, value) })) {
                    // (a property no file has any more is still what the filter names)
                    if !view.setup.props.contains(where: { $0.prop == prop }) {
                        Text(prop).tag(prop)
                    }
                    ForEach(view.setup.props, id: \.prop) { known in
                        Text(known.label).tag(known.prop)
                    }
                }
                .accessibilityIdentifier("base-filter-prop-\(at)")
                Picker(tr("Filter"), selection: Binding(get: { op }, set: { set(prop, $0, value) })) {
                    if !ops.contains(where: { $0.name == op }) {
                        Text(op).tag(op)
                    }
                    ForEach(ops, id: \.name) { known in
                        Text(tr(known.name)).tag(known.name)
                    }
                }
                .accessibilityIdentifier("base-filter-op-\(at)")
                if ops.first(where: { $0.name == op })?.needsValue ?? true {
                    TextField(tr("value"), text: Binding(get: { value }, set: { set(prop, op, $0) }))
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .accessibilityIdentifier("base-filter-value-\(at)")
                }
            }
        case .formula(let source):
            TextField(tr("Formula…"), text: Binding(get: { source }, set: { rows[at].kind = .formula(source: $0) }))
                .font(.callout.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .accessibilityIdentifier("base-filter-source-\(at)")
        case .unreadable:
            Image(systemName: "questionmark.circle")
                .foregroundStyle(.secondary)
        }
    }
}

/// The properties the view shows, in their order, and those it could show.
struct BasePropertiesForm: View {
    let view: BaseView
    let act: (BaseOp) -> Void

    var body: some View {
        List {
            Section(tr("Properties")) {
                ForEach(Array(view.columns.enumerated()), id: \.offset) { at, column in
                    Text(column.label)
                        .accessibilityIdentifier("base-shown-\(at)")
                }
                // (the core lets two properties change places: a move is that, step by step)
                .onMove { from, to in
                    guard let from = from.first else { return }
                    let to = to > from ? to - 1 : to
                    for step in stride(from: from, to: to, by: to > from ? 1 : -1) {
                        act(.moveProp(from: UInt32(step), to: UInt32(to > from ? step + 1 : step - 1)))
                    }
                }
                .onDelete { gone in
                    for at in gone.reversed() {
                        act(.hideProp(index: UInt32(at)))
                    }
                }
            }
            Section {
                ForEach(view.setup.props.filter { prop in !view.columns.contains { $0.prop == prop.prop } }, id: \.prop) { prop in
                    Button { act(.showProp(prop: prop.prop)) } label: {
                        Label(prop.label, systemImage: "plus.circle")
                    }
                    .accessibilityIdentifier("base-show-\(prop.prop)")
                }
            }
        }
        .environment(\.editMode, .constant(.active))
        .modifier(BaseDone(title: tr("Properties")))
    }
}

/// The name, the layout and the options of the view shown.
struct BaseSettingsForm: View {
    let view: BaseView
    let act: (BaseOp) -> Void
    @State private var name = ""
    @State private var limit = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let options = view.setup.options
        Form {
            Section {
                TextField(tr("Name"), text: $name)
                    .accessibilityIdentifier("base-view-name")
                    .onSubmit(rename)
                Picker(tr("Layout"), selection: Binding(get: { view.layout }, set: { act(.layout(layout: $0)) })) {
                    ForEach(baseLayouts, id: \.1) { layout, name in
                        Text(tr(name)).tag(layout)
                    }
                }
            }
            Section {
                switch view.layout {
                case .table:
                    option("Row height", "rowHeight", options.rowHeight, [("short", "Short"), ("medium", "Medium"), ("tall", "Tall"), ("extra-tall", "Extra tall")])
                case .list:
                    option("Markers", "markers", options.markers, [("bullet", "Bullets"), ("number", "Numbers"), ("none", "None")])
                case .cards, .kanban:
                    property("Image property", "image", options.image)
                case .map:
                    property("Marker coordinates", "coordinates", options.coordinates)
                    property("Marker color", "markerColor", options.markerColor)
                }
            }
            Section {
                TextField(tr("Limit"), text: $limit)
                    .keyboardType(.numberPad)
                    .accessibilityIdentifier("base-limit")
            } header: {
                Text(tr("Limit"))
            } footer: {
                Text(tr("0 = no limit"))
            }
            Section {
                Button(tr("Delete view"), role: .destructive) {
                    act(.deleteView)
                    dismiss()
                }
                .disabled(view.views.count < 2)
            }
        }
        .navigationTitle(tr("View settings"))
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(tr("Done")) {
                    rename()
                    if let rows = UInt32(limit), rows != view.setup.limit {
                        act(.limit(rows: rows))
                    }
                    dismiss()
                }
                .accessibilityIdentifier("base-done")
            }
        }
        .onAppear {
            name = view.views.indices.contains(Int(view.view)) ? view.views[Int(view.view)].name : ""
            limit = String(view.setup.limit)
        }
    }

    private func rename() {
        if !name.isEmpty, view.views.indices.contains(Int(view.view)), view.views[Int(view.view)].name != name {
            act(.renameView(name: name))
        }
    }

    /// A setting of the view that is one of a few words.
    private func option(_ title: String, _ key: String, _ value: String, _ values: [(String, String)]) -> some View {
        Picker(tr(title), selection: Binding(get: { value }, set: { act(.opt(key: key, value: $0)) })) {
            ForEach(values, id: \.0) { value, name in
                Text(tr(name)).tag(value)
            }
        }
    }

    /// A setting of the view that is a property, or none.
    private func property(_ title: String, _ key: String, _ value: String?) -> some View {
        Picker(tr(title), selection: Binding(get: { value ?? "" }, set: { act(.opt(key: key, value: $0.isEmpty ? nil : $0)) })) {
            Text(tr("None")).tag("")
            if let value, !view.setup.props.contains(where: { $0.prop == value }) {
                Text(value).tag(value)
            }
            ForEach(view.setup.props, id: \.prop) { prop in
                Text(prop.label).tag(prop.prop)
            }
        }
        .accessibilityIdentifier("base-option-\(key)")
    }
}

extension BaseEditing: Identifiable {
    public var id: [UInt32] { [group, row, column] }
}

/// The editor of a cell: the text the core edits it as (`BaseEditing.text`), for a date
/// with the picker of the system beside it. What the text means is the core's
/// (`BaseOp.commit`); an empty one removes the property.
struct BaseCellForm: View {
    let view: BaseView?
    let cell: BaseEditing
    @Binding var text: String
    /// Save (true), or leave it as it was
    let done: (Bool) -> Void

    /// the cell as it is shown, where it still is
    private var shown: BaseCell? {
        guard let view, view.groups.indices.contains(Int(cell.group)) else { return nil }
        let rows = view.groups[Int(cell.group)].rows
        guard rows.indices.contains(Int(cell.row)), rows[Int(cell.row)].cells.indices.contains(Int(cell.column)) else { return nil }
        return rows[Int(cell.row)].cells[Int(cell.column)]
    }

    /// How a date is written in a note, without and with its time.
    private static func dates(_ time: Bool) -> DateFormatter {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = time ? "yyyy-MM-dd'T'HH:mm:ss" : "yyyy-MM-dd"
        return format
    }

    var body: some View {
        let label = view.flatMap { $0.columns.indices.contains(Int(cell.column)) ? $0.columns[Int(cell.column)].label : nil } ?? ""
        let kind = shown?.kind
        NavigationStack {
            Form {
                if kind == .date || kind == .dateTime {
                    let format = Self.dates(kind == .dateTime)
                    DatePicker(
                        tr("Date"), selection: Binding(get: { format.date(from: text) ?? Date() }, set: { text = format.string(from: $0) }),
                        displayedComponents: kind == .dateTime ? [.date, .hourAndMinute] : [.date])
                        .accessibilityIdentifier("base-cell-date")
                }
                TextField(label, text: $text)
                    .keyboardType(kind == .number ? .numbersAndPunctuation : .default)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .accessibilityIdentifier("base-cell-text")
            }
            .navigationTitle(label)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Cancel")) { done(false) }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("Save")) { done(true) }
                        .accessibilityIdentifier("base-cell-save")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
