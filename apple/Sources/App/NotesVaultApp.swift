import PhotosUI
import QuickLook
import SwiftUI

@main
struct NotesVaultApp: App {
    @State private var store = Workspace()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Shell(store: store)
                // (a notesvault:// link: the core opens its vault and its file)
                .onOpenURL { store.follow($0) }
        }
        .onChange(of: phase) { _, phase in
            switch phase {
            case .background: store.background()
            case .active: store.foreground()
            default: break
            }
        }
    }
}

/// The shell of the app: the file tree beside what the tab shows (on an iPhone the tree,
/// and the tab pushed over it), and what is shown over both: sheets, questions, messages.
/// The inspector (`Inspector`) is beside the file where there is room, and a sheet else.
struct Shell: View {
    @Bindable var store: Workspace
    /// the file tree beside the file where there is room (iPad): as it was left
    @State private var visibility: NavigationSplitViewVisibility
    /// what the photo picker gave, until it is taken
    @State private var photos: [PhotosPickerItem] = []
    @Environment(\.horizontalSizeClass) private var width
    #if DEBUG
    /// the height of the panel of the test hooks
    @State private var panel: CGFloat = 0
    #endif

    init(store: Workspace) {
        self.store = store
        _visibility = State(initialValue: store.kept.bool(forKey: "treeHidden") ? .detailOnly : .all)
    }

    var body: some View {
        #if DEBUG
        // (below the app, not laid over it: what stands on the keyboard stays in reach)
        if let hooks = store.hooks {
            shell
                .padding(.bottom, panel)
                .overlay(alignment: .bottom) {
                    HooksPanel(store: store, hooks: hooks)
                        .onGeometryChange(for: CGFloat.self, of: \.size.height) { panel = $0 }
                        .ignoresSafeArea(.keyboard)
                }
        } else {
            shell
        }
        #else
        shell
        #endif
    }

    @ViewBuilder private var shell: some View {
        // (the columns are shown one at a time: an iPhone, or a narrow window on an iPad)
        let stacked = width == .compact
        NavigationSplitView(columnVisibility: $visibility, preferredCompactColumn: $store.column) {
            Sidebar(store: store, stacked: stacked)
        } detail: {
            Detail(store: store, stacked: stacked)
        }
        .navigationSplitViewStyle(.balanced)
        .onChange(of: stacked, initial: true) { _, stacked in store.stacked = stacked }
        .onChange(of: visibility) { _, shown in
            // (one column at a time is no choice of the user's)
            if !stacked {
                store.kept.set(shown == .detailOnly, forKey: "treeHidden")
            }
        }
        // (another language: every word is asked for again)
        .id(store.prefs.language)
        .sheet(item: $store.sheet, onDismiss: store.dismissed) { sheet in
            switch sheet {
            case .vaults: VaultList(store: store)
            case .settings: Settings(store: store)
            case .tabs: TabList(store: store)
            case .palette:
                Pick(title: tr("Command palette"), prompt: tr("Select a command…"), beside: true) { query in
                    // (with the keys it is on, where a keyboard is attached)
                    store.app.palette(query: query).map { row in (row.name, row.keys, { store.take(row.act) }) }
                }
            case .switcher:
                // (Return takes the first file, or makes a note of the name typed, as
                // `Command.openLink` does for a link to a note that is not there)
                Pick(title: tr("Quick switcher"), prompt: tr("Find or create a note…")) { query in
                    store.app.candidates(pool: .switcher, query: query).map { file in
                        // (its path tells a note from another of its name in another folder)
                        (file.name, file.rel, { store.leave { store.open(file.rel) } })
                    }
                } orElse: { query in
                    store.leave {
                        store.run(.openLink(target: query))
                        store.column = .detail
                    }
                }
            case .outline:
                Pick(title: tr("Outline"), prompt: tr("Outline")) { query in
                    (store.note?.outline ?? []).filter { query.isEmpty || $0.text.localizedCaseInsensitiveContains(query) }.map { heading in
                        (heading.text, "", { store.leave { store.run(.openAt(rel: store.note?.rel ?? "", line: heading.line, newTab: false)) } })
                    }
                }
            case .search: Search(store: store)
            case .tagged(let tag): Search(store: store, tag: tag)
            case .inspector:
                NavigationStack {
                    Inspector(store: store)
                        .navigationTitle(store.tab?.title ?? "")
                        .navigationBarTitleDisplayMode(.inline)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(tr("Done")) { store.sheet = nil }
                                    .accessibilityIdentifier("inspector-done")
                            }
                        }
                }
            case .templates:
                Pick(title: tr("Insert template"), prompt: tr("Templates"), empty: tr("No templates in folder “{}” — add notes there.").replacingOccurrences(of: "{}", with: store.prefs.templateFolder)) { query in
                    store.app.candidates(pool: .templates, query: query).map { file in
                        (file.name, file.rel, { store.leave { store.run(.insertTemplate(template: file.rel, at: store.cursorLine)) } })
                    }
                }
            case .merge:
                Pick(title: tr("Merge the current file into…"), prompt: tr("Find or create a note…")) { query in
                    store.app.candidates(pool: .notes, query: query).filter { $0.rel != store.tab?.rel }.map { file in
                        (file.name, file.rel, { store.leave { store.run(.mergeInto(target: file.rel)) } })
                    }
                }
            case .recovery(let rel): Recovery(store: store, rel: rel)
            case .git:
                NavigationStack {
                    GitPanel(store: store)
                        .navigationTitle(tr("Git: Show changes"))
                        .navigationBarTitleDisplayMode(.inline)
                        .toolbar {
                            ToolbarItem(placement: .cancellationAction) {
                                Button(tr("Done")) { store.sheet = nil }
                                    .accessibilityIdentifier("git-done")
                            }
                        }
                }
                .modifier(Asks(store: store, sheet: true))
            case .history(let rel): History(store: store, rel: rel)
            case .share(let path):
                ShareSheet(path: path)
                    .presentationDetents([.medium, .large])
            case .move(let rel):
                Pick(title: tr("Move file to…"), prompt: tr("Folder")) { query in
                    store.app.moveTargets(from: rel, query: query).map { folder in
                        (folder.name, "", { store.leave { store.run(.move(from: rel, toFolder: folder.rel)) } })
                    }
                }
            }
        }
        .modifier(Asks(store: store, sheet: false))
        // An attachment for the note shown: a file of the Files app, a picture of the
        // photo library (the picker of the system: the app asks for no access to either).
        .fileImporter(isPresented: $store.importing, allowedContentTypes: [.item], allowsMultipleSelection: true) { chosen in
            if case .success(let files) = chosen {
                store.attach(files, into: store.pickedFor)
            }
        }
        .photosPicker(isPresented: $store.picking, selection: $photos, matching: .images)
        .onChange(of: photos) {
            guard !photos.isEmpty else { return }
            store.picked(photos)
            photos = []
        }
        .quickLookPreview($store.preview)
        // The keys of a keyboard that is attached, as the core lists them
        // (`NotesApp.shortcuts`), each a button that is not seen: the system lists them
        // by their names while ⌘ is held. The editor has its own (`EditorView.keyCommands`).
        .background {
            if store.vault != nil {
                ForEach(store.app.shortcuts(), id: \.name) { key in
                    Button(key.name) { store.take(key.act) }
                        .keyboardShortcut(KeyEquivalent(Character(key.key)), modifiers: key.shift ? [.command, .shift] : .command)
                }
                .opacity(0)
                .accessibilityHidden(true)
            }
        }
    }
}

/// The first column: the bookmarks and the file tree of the open vault, or the greeting
/// where none is open.
struct Sidebar: View {
    let store: Workspace
    let stacked: Bool

    var body: some View {
        Group {
            if store.vault == nil {
                VStack(spacing: 12) {
                    Text(tr("Welcome"))
                        .font(.largeTitle)
                        .accessibilityIdentifier("welcome")
                    Text(tr("No vault is open."))
                        .foregroundStyle(.secondary)
                    Button(tr("Create new vault")) { store.ask(.createVault) }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("create-vault")
                }
                .padding()
            } else {
                List {
                    if !store.bookmarks.isEmpty {
                        Section(tr("Bookmarks")) {
                            ForEach(store.bookmarks, id: \.rel) { file in
                                Button { store.open(file.rel) } label: {
                                    Label(file.name, systemImage: "bookmark")
                                }
                                .hoverEffect()
                                .tint(.primary)
                                .accessibilityIdentifier("bookmark-\(file.rel)")
                                .swipeActions {
                                    Button(tr("Remove bookmark")) { store.run(.toggleBookmark(rel: file.rel)) }
                                }
                            }
                        }
                    }
                    Section(tr("Files")) {
                        ForEach(store.tree, id: \.rel) { row in
                            TreeLine(store: store, row: row)
                        }
                    }
                }
                .listStyle(.sidebar)
            }
        }
        .navigationTitle(store.vault?.name ?? tr("Vault"))
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button { store.sheet = .vaults } label: {
                    Label(tr("Manage vaults"), systemImage: "archivebox")
                }
                .accessibilityIdentifier("vaults")
            }
            if store.vault != nil {
                ToolbarItemGroup(placement: .primaryAction) {
                    // (beside the tab where both columns are in sight: `Detail`)
                    if stacked {
                        Button { store.showGit() } label: {
                            Label(tr("Git: Show changes"), systemImage: "arrow.triangle.branch")
                        }
                        .accessibilityIdentifier("git-panel")
                    }
                    Button { store.run(.newFolder(parent: "")) } label: {
                        Label(tr("New folder"), systemImage: "folder.badge.plus")
                    }
                    .accessibilityIdentifier("new-folder")
                    Button {
                        store.run(.newNote(folder: ""))
                        store.column = .detail
                    } label: {
                        Label(tr("New note"), systemImage: "square.and.pencil")
                    }
                    .accessibilityIdentifier("new-note")
                }
            }
            ToolbarItemGroup(placement: .bottomBar) {
                Button { store.sheet = .settings } label: {
                    Label(tr("Settings"), systemImage: "gearshape")
                }
                .accessibilityIdentifier("settings")
                Spacer()
                // (beside the tab where both columns are in sight: `Detail`)
                if stacked, store.vault != nil {
                    Finders(store: store)
                }
            }
        }
    }
}

/// A row of the file tree: a folder opens and closes, a file is shown. What else can be
/// done to it is in its menu (a long press).
struct TreeLine: View {
    let store: Workspace
    let row: TreeRow

    var body: some View {
        Button {
            if row.folder {
                store.app.toggleFolder(rel: row.rel)
                store.refresh()
            } else {
                store.open(row.rel)
            }
        } label: {
            HStack {
                Label(row.name, systemImage: row.folder ? (row.open ? "folder" : "folder.fill") : "doc")
                Spacer()
                Text(row.badge)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                // (how it differs from the last commit: a letter in the colour of its
                // kind; a folder with such a file in it, a dot)
                if let change = row.change {
                    GitLetter(kind: change)
                        .accessibilityIdentifier("change-\(row.rel)")
                } else if row.changed {
                    Image(systemName: "circle.fill")
                        .imageScale(.small)
                        .font(.caption2)
                        .foregroundStyle(GitLetter.color(.modified))
                        .accessibilityLabel(tr("Changes"))
                }
            }
            // (a step for each folder it is inside)
            .padding(.leading, CGFloat(row.depth) * 16)
        }
        .tint(.primary)
        .hoverEffect()
        .listRowBackground(row.rel == store.tab?.rel ? Color.accentColor.opacity(0.15) : nil)
        .accessibilityIdentifier("tree-\(row.rel)")
        .contextMenu {
            if row.folder {
                Button(tr("New note")) {
                    store.run(.newNote(folder: row.rel))
                    store.column = .detail
                }
                Button(tr("New folder")) { store.run(.newFolder(parent: row.rel)) }
                Button(tr("New base")) {
                    store.run(.newBase(folder: row.rel))
                    store.column = .detail
                }
            } else {
                Button(tr("Open in new tab")) { store.open(row.rel, newTab: true) }
                Button(tr(store.bookmarks.contains { $0.rel == row.rel } ? "Remove bookmark" : "Bookmark")) {
                    store.run(.toggleBookmark(rel: row.rel))
                }
                Button(tr("Copy NotesVault URL")) { store.copyLink(row.rel) }
            }
            Button(tr("Rename…")) { store.ask(.rename(row.rel), answer: row.name) }
            Button(tr("Move file to…")) { store.sheet = .move(row.rel) }
            Button(tr("Delete"), role: .destructive) { store.ask(.trash(row.rel)) }
        }
    }
}

/// The search, the quick switcher and the command palette (their keys: the core's list, in `Shell`).
struct Finders: View {
    let store: Workspace

    var body: some View {
        Button { store.sheet = .search } label: {
            Label(tr("Search in all files"), systemImage: "text.magnifyingglass")
        }
        .accessibilityIdentifier("search")
        Button { store.sheet = .switcher } label: {
            Label(tr("Quick switcher"), systemImage: "magnifyingglass")
        }
        .accessibilityIdentifier("switcher")
        Button { store.sheet = .palette } label: {
            Label(tr("Command palette"), systemImage: "command")
        }
        .accessibilityIdentifier("palette")
    }
}

/// The second column: what the tab shows, with the tabs above it where there is room (on
/// an iPhone they are a sheet, behind the button that counts them).
struct Detail: View {
    let store: Workspace
    let stacked: Bool

    var body: some View {
        VStack(spacing: 0) {
            if !stacked, store.vault != nil {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(Array(store.tabs.tabs.enumerated()), id: \.element.id) { index, tab in
                            TabLine(store: store, index: index, tab: tab)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(index == Int(store.tabs.active) ? Color(.secondarySystemFill) : .clear, in: .capsule)
                                .hoverEffect()
                        }
                        NewTab(store: store)
                    }
                    .padding(.horizontal)
                    .padding(.vertical, 6)
                }
                Divider()
            }
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .navigationTitle(store.tab?.title ?? "")
        .navigationBarTitleDisplayMode(.inline)
        // (beside the file where there is room; over it, a sheet of the shell's)
        .inspector(isPresented: Binding(get: { store.inspecting && !stacked }, set: { store.inspecting = $0 })) {
            Inspector(store: store)
                .inspectorColumnWidth(min: 240, ideal: 300, max: 380)
        }
        .toolbar {
            if store.vault != nil {
                ToolbarItemGroup(placement: .primaryAction) {
                    if store.tab?.kind == .note {
                        let reading = store.tab?.mode == .reading
                        // (the headings of the note, to go to: the reading view scrolls there)
                        if reading, let note = store.note, !note.outline.isEmpty {
                            Menu {
                                ForEach(note.outline, id: \.line) { heading in
                                    Button(String(repeating: "    ", count: Int(heading.level) - 1) + heading.text) {
                                        store.run(.openAt(rel: note.rel, line: heading.line, newTab: false))
                                    }
                                    .accessibilityIdentifier("outline-\(heading.line)")
                                }
                            } label: {
                                Label(tr("Outline"), systemImage: "list.bullet.indent")
                            }
                            .accessibilityIdentifier("outline")
                        }
                        Button { store.run(.toggleReading) } label: {
                            Label(tr(reading ? "Switch to editing view" : "Switch to reading view"), systemImage: reading ? "pencil" : "book")
                        }
                        .accessibilityIdentifier("reading")
                        // (the two ways to edit: the note as it is drawn, or its Markdown)
                        if !reading {
                            let source = store.tab?.mode == .source
                            Button { store.run(.toggleLiveSource) } label: {
                                Label(tr("Source mode"), systemImage: "chevron.left.forwardslash.chevron.right")
                            }
                            .tint(source ? .accentColor : .secondary)
                            .accessibilityValue(source ? "1" : "0")
                            .accessibilityAddTraits(source ? .isSelected : [])
                            .accessibilityIdentifier("source")
                        }
                        Button { store.inspect() } label: {
                            Label(tr("Toggle right sidebar"), systemImage: "sidebar.right")
                        }
                        .accessibilityIdentifier("inspector-toggle")
                    }
                    // (on an iPhone it is beside the buttons of the file tree: `Sidebar`)
                    if !stacked {
                        Button { store.showGit() } label: {
                            Label(tr("Git: Show changes"), systemImage: "arrow.triangle.branch")
                        }
                        .accessibilityIdentifier("git-panel")
                    }
                    if store.path != nil {
                        Button { store.share() } label: {
                            Label(tr("Share"), systemImage: "square.and.arrow.up")
                        }
                        .accessibilityIdentifier("share")
                    }
                    let marked = store.bookmarks.contains { $0.rel == store.tab?.rel }
                    Button { store.run(.toggleBookmark(rel: nil)) } label: {
                        Label(tr(marked ? "Remove bookmark" : "Bookmark"), systemImage: marked ? "bookmark.fill" : "bookmark")
                    }
                    .disabled(store.tab?.rel == nil)
                    .accessibilityIdentifier("bookmark")
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    Button { store.run(.back) } label: {
                        Label(tr("Navigate back"), systemImage: "chevron.backward")
                    }
                    .disabled(!store.tabs.canBack)
                    .accessibilityIdentifier("back")
                    Button { store.run(.forward) } label: {
                        Label(tr("Navigate forward"), systemImage: "chevron.forward")
                    }
                    .disabled(!store.tabs.canForward)
                    .accessibilityIdentifier("forward")
                    Spacer()
                    if stacked {
                        Button { store.sheet = .tabs } label: {
                            Label(tr("Tabs"), systemImage: "\(min(store.tabs.tabs.count, 50)).square")
                        }
                        .accessibilityValue("\(store.tabs.tabs.count)")
                        .accessibilityIdentifier("tabs")
                    }
                    Finders(store: store)
                }
            }
        }
    }

    @ViewBuilder private var content: some View {
        if store.vault == nil {
            ContentUnavailableView(tr("No vault is open."), systemImage: "archivebox")
        } else {
            switch store.tab?.kind {
            case .note?:
                NoteText(store: store)
            case .empty?, nil:
                ContentUnavailableView(tr("No file is open"), systemImage: "doc")
            case .diff?:
                if let rel = store.tab?.rel {
                    DiffView(store: store, rel: rel, rev: store.tab?.rev)
                        .id([rel, store.tab?.rev ?? ""])
                }
            case .file?:
                if let rel = store.tab?.rel {
                    FileTab(store: store, rel: rel)
                }
            case .base?:
                if let rel = store.tab?.rel {
                    BasePage(store: store, rel: rel)
                        // (another base, or the one of that path in another vault)
                        .id([store.vault?.dir ?? "", rel])
                }
            case .canvas?:
                if let rel = store.tab?.rel {
                    CanvasPage(store: store, rel: rel)
                        // (another canvas, or the one of that path in another vault)
                        .id([store.vault?.dir ?? "", rel])
                }
            case .graph?:
                GraphPage(store: store)
                    .id(store.vault?.dir ?? "")
            case .other?:
                ContentUnavailableView(store.tab?.title ?? "", systemImage: "doc.richtext")
            }
        }
    }
}

/// The note the tab shows: in the reading view as the core reads it (`Reading`), in Live
/// Preview the same with the block that was tapped as its Markdown (`Live`), in Source mode
/// all of its Markdown in an editor (`EditorText`) with the bar of its commands below it.
struct NoteText: View {
    let store: Workspace

    var body: some View {
        // (a file or a picture dropped on the note becomes an attachment of the vault)
        text.onDrop(of: [.item], isTargeted: nil) { store.dropped($0) }
    }

    @ViewBuilder private var text: some View {
        if store.tab?.mode == .reading, let note = store.note {
            Reading(store: store, note: note)
        } else if store.tab?.mode == .live, let note = store.note {
            Live(store: store, note: note)
                .id([store.vault?.dir ?? "", note.rel])
        } else if let rel = store.tab?.rel {
            VStack(spacing: 0) {
                EditorText(editor: store.editor, text: store.text) { store.typed($0, in: rel) }
                    .frame(maxWidth: store.prefs.readable ? 700 : .infinity)
                    .padding(.horizontal)
                EditorBar(editor: store.editor)
            }
            // (another note, or the note of that path in another vault, is another text:
            // nothing of the last one is taken back in it)
            .id([store.vault?.dir ?? "", rel])
        }
    }
}

/// A tab, in the strip and in the list: shown when it is taken, and closed by its cross.
struct TabLine: View {
    let store: Workspace
    let index: Int
    let tab: TabRow

    var body: some View {
        HStack {
            Button(tab.title) {
                store.leave {
                    store.run(.selectTab(index: UInt32(index)))
                    store.column = .detail
                }
            }
            .tint(.primary)
            .accessibilityAddTraits(index == Int(store.tabs.active) ? .isSelected : [])
            .accessibilityIdentifier("tab-\(index)")
            Button { store.run(.closeTab(index: UInt32(index))) } label: {
                Label(tr("Close tab"), systemImage: "xmark")
                    .labelStyle(.iconOnly)
                    .imageScale(.small)
            }
            .tint(.secondary)
            .accessibilityIdentifier("tab-close-\(index)")
        }
        // (two buttons in a row of a list: each takes its own taps)
        .buttonStyle(.borderless)
    }
}

struct NewTab: View {
    let store: Workspace

    var body: some View {
        Button { store.run(.newTab) } label: {
            Label(tr("New tab"), systemImage: "plus")
                .labelStyle(.iconOnly)
        }
        .accessibilityIdentifier("new-tab")
    }
}
