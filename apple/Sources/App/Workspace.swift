import SwiftUI

/// A text of the interface in its language: the core's word for it (`tr` of `notes-ios`,
/// `notes_core::i18n::tr`). Every word the app shows that is no name of the user's goes
/// through here.
func tr(_ text: String) -> String {
    tr(text: text)
}

/// Something the user is told: an error of the core's, or what git could not do.
struct Message: Equatable {
    var title: String
    var detail = ""
    /// the file whose save failed: the message is over once it is written
    var file: String?
    /// the settings could not be written: over once they are
    var settings = false
}

/// What is shown over the app, one at a time.
enum Sheet: Hashable, Identifiable {
    case vaults, settings, palette, switcher, tabs
    /// the search in all files
    case search
    /// the notes that carry this tag
    case tagged(String)
    /// what is beside the note, where there is no room beside it (iPhone)
    case inspector
    /// the templates, to put one into the note shown; the notes, to merge it into one
    case templates, merge
    /// the snapshots of the note
    case recovery(String)
    /// the headings of the note shown, to go to one
    case outline
    /// the folders the file or folder can go into
    case move(String)

    var id: Self { self }
}

/// What the user is asked before a command is said.
enum Question: Equatable {
    /// the name of a new vault
    case createVault
    /// a new name for the file or folder
    case rename(String)
    /// whether the file or folder goes to the trash
    case trash(String)
    /// the name of a property to add to the note
    case property(String)
}

/// What an alert shows: one at a time, a question before a conflict before a message.
enum Asked: Equatable {
    case question(Question)
    /// the file changed on disk and here at once (`Effect.conflict`)
    case conflict(String)
    case message(Message)
}

/// A line of a note that is to be brought in sight (`Effect.showLine`): each is another,
/// also where the line is the same again.
struct Jump: Equatable {
    var rel: String
    var line: UInt32
    var count: Int
}

/// What is shown of the core: asked of it again after each command and whenever it tells
/// of something (`Listener`). Nothing of a vault is decided here.
@MainActor
@Observable
final class Workspace {
    private(set) var vaults: [VaultRow] = []
    private(set) var tree: [TreeRow] = []
    private(set) var tabs = Tabs(tabs: [], active: 0, canBack: false, canForward: false)
    private(set) var bookmarks: [Candidate] = []
    private(set) var prefs: Prefs
    /// the text of the note the tab shows, as the core holds it
    private(set) var text = ""
    /// the note the tab shows, as the core gives it: its blocks, folds, outline, backlinks
    private(set) var note: Note?
    /// Live Preview: the lines of the note shown that are open in the editor, the text the
    /// editor holds, and the vault and note they are of (`Live.swift`)
    var live: LiveEdit?
    var liveText = ""
    @ObservationIgnored var liveOf: [String] = []
    /// the value of a property as it is typed, not told to the core yet (`PropertyLine`)
    @ObservationIgnored var unsent: Command?
    /// counted up each time the core was asked again: what asks the core for more than
    /// is held here (a note inside another) asks again with it
    private(set) var stamp = 0
    /// the line the reading view scrolls to next, and forgets once it did
    var jump: Jump?
    /// counted up when all of a note was folded or unfolded: the reading view lays its
    /// blocks out anew
    private(set) var refolded = 0
    /// the files that wait for an answer (`NotesApp.conflicts`)
    private(set) var conflicts: [String] = []
    private(set) var messages: [Message] = []
    private(set) var question: Question?
    /// what is typed into a question
    var answer = ""
    var sheet: Sheet?
    /// what is searched for in all files (`Search`)
    var query = ""
    /// the inspector is shown beside the file, where there is room for it (iPad)
    var inspecting = false
    /// the columns are shown one at a time (iPhone): the inspector is a sheet
    @ObservationIgnored var stacked = false
    /// the column on top where the columns are shown one at a time (iPhone)
    var column: NavigationSplitViewColumn = .sidebar
    /// what is done once the sheet is gone: an alert or another sheet cannot be shown before
    @ObservationIgnored private var after: (() -> Void)?
    @ObservationIgnored let app: NotesApp
    /// the editor of the note the tab shows: what the bar, the palette and the keys act on
    @ObservationIgnored let editor: Editor
    #if DEBUG
    /// what the tests of the core drive (`Hooks`): only where a UI test asked for it
    private(set) var hooks: Hooks?
    #endif

    init() {
        let files = FileManager.default
        var data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var documents = files.urls(for: .documentDirectory, in: .userDomainMask)[0]
        // A UI test names folders of its own inside the container. Only in a debug build:
        // a release build never opens temporary storage.
        #if DEBUG
        let environment = ProcessInfo.processInfo.environment
        if let test = environment["NOTESVAULT_TEST_FOLDERS"] {
            let root = files.temporaryDirectory.appendingPathComponent(test)
            data = root.appendingPathComponent("data")
            documents = root.appendingPathComponent("Documents")
            // The files the test puts into Documents before the app looks there, as the
            // Files app would: each by its path, with its text, or its bytes in Base64
            // after `base64:`. One that is there is left (the app is started again).
            let seed = environment["NOTESVAULT_TEST_FILES"].flatMap { try? JSONDecoder().decode([String: String].self, from: Data($0.utf8)) }
            for (rel, text) in seed ?? [:] where !files.fileExists(atPath: documents.appendingPathComponent(rel).path) {
                let file = documents.appendingPathComponent(rel)
                try? files.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
                let bytes = text.hasPrefix("base64:") ? Data(base64Encoded: String(text.dropFirst(7))) : Data(text.utf8)
                try? bytes?.write(to: file)
            }
        }
        #endif
        try? files.createDirectory(at: documents, withIntermediateDirectories: true)
        // (what git could not set up, asked before the core's thread is started)
        let problem = start()
        let ears = Ears()
        app = NotesApp(dataDir: data.path, documentsDir: documents.path, listener: ears)
        editor = Editor(app: app)
        prefs = app.prefs()
        if let problem {
            messages.append(Message(title: problem))
        }
        #if DEBUG
        if let test = environment["NOTESVAULT_TEST_FOLDERS"], environment["NOTESVAULT_TEST_HOOKS"] != nil {
            hooks = Hooks(app: app, documents: documents, name: test)
        }
        #endif
        ears.workspace = self
        editor.key = { [weak self] in self?.blockKey($0, $1) ?? false }
        editor.reach = { [weak self] in self?.grow($0) }
        refresh()
        // (the app starts where it was left: in the file its tab shows)
        if tab?.rel != nil {
            column = .detail
        }
    }

    /// the open vault
    var vault: VaultRow? { vaults.first(where: \.open) }

    /// the tab shown
    var tab: TabRow? { tabs.tabs.indices.contains(Int(tabs.active)) ? tabs.tabs[Int(tabs.active)] : nil }

    var asked: Asked? {
        question.map(Asked.question) ?? conflicts.first.map(Asked.conflict) ?? messages.first.map(Asked.message)
    }

    func run(_ command: Command) {
        app.run(command: command)
        refresh()
    }

    /// Show a file, and the column it is shown in.
    func open(_ rel: String, newTab: Bool = false) {
        run(.open(rel: rel, newTab: newTab))
        column = .detail
    }

    /// The note `rel` holds this text now: told to the core as it is typed, which saves it
    /// shortly after (IPHONEPLAN.md, section 6). The editor that typed it shows it already.
    func typed(_ new: String, in rel: String) {
        if tab?.rel == rel {
            guard new != text else { return }
            text = new
        }
        app.run(command: .setText(rel: rel, text: new))
    }

    func ask(_ question: Question, answer: String = "") {
        self.answer = answer
        self.question = question
    }

    /// The answer to the question that is asked: none, where it was cancelled.
    func answered(_ yes: Bool) {
        guard let question else { return }
        self.question = nil
        guard yes else { return }
        switch question {
        case .createVault:
            run(.createVault(name: answer))
            column = .sidebar
        case .rename(let rel):
            run(.rename(rel: rel, name: answer))
        case .trash(let rel):
            run(.trash(rel: rel))
        case .property(let rel):
            run(.addProperty(rel: rel, key: answer))
        }
    }

    func answerConflict(_ rel: String, reload: Bool) {
        app.answerConflict(rel: rel, reload: reload)
        refresh()
    }

    /// Say this to the user (the text of a footnote).
    func tell(_ message: Message) {
        messages.append(message)
    }

    func acknowledge(_ message: Message) {
        messages.removeAll { $0 == message }
    }

    /// Close the sheet, and do this once it is gone (at once where none is shown).
    func leave(then: @escaping () -> Void) {
        guard sheet != nil else { return then() }
        after = then
        sheet = nil
    }

    /// The sheet is gone.
    func dismissed() {
        let then = after
        after = nil
        then?()
    }

    /// Take a row of the palette: run its command, or ask what the app asks first.
    func take(_ row: PaletteRow) {
        leave { [self] in
            switch row.act {
            case .run(let command):
                run(command)
                column = .detail
            case .edit(let act):
                editor.run(act)
            case .ask(let ask):
                let rel = tab?.rel
                switch ask {
                case .switcher: sheet = .switcher
                case .settings: sheet = .settings
                case .vaults: sheet = .vaults
                case .outline: sheet = .outline
                case .search: sheet = .search
                case .inspector: inspect()
                case .template: sheet = .templates
                case .merge: sheet = .merge
                case .extract: extract()
                case .recovery:
                    if let rel {
                        sheet = .recovery(rel)
                    }
                case .foldAll, .unfoldAll:
                    if let rel {
                        app.foldAll(rel: rel, folded: ask == .foldAll)
                        refolded += 1
                        refresh()
                    }
                case .addProperty:
                    if let rel {
                        self.ask(.property(rel))
                    }
                case .rename:
                    if let rel {
                        self.ask(.rename(rel), answer: tree.first { $0.rel == rel }?.name ?? tab?.title ?? "")
                    }
                case .move:
                    if let rel {
                        sheet = .move(rel)
                    }
                case .trash:
                    if let rel {
                        self.ask(.trash(rel))
                    }
                }
            }
        }
    }

    /// Show what is beside the file, or put it away: beside it where there is room, over
    /// it else.
    func inspect() {
        // (what was typed into the source since the note was last asked for is in it)
        refresh()
        if stacked {
            sheet = .inspector
        } else {
            inspecting.toggle()
        }
    }

    /// The inspector is in sight: what it lists follows what is typed, once that is saved.
    private var inspected: Bool {
        sheet == .inspector || (inspecting && !stacked)
    }

    /// List the notes that carry this tag (one that was tapped).
    func tagged(_ tag: String) {
        leave { [self] in sheet = .tagged(tag) }
    }

    /// Show the note at its line: a search result, a heading of the outline.
    func go(_ rel: String, line: UInt32) {
        leave { [self] in
            run(.openAt(rel: rel, line: line, newTab: false))
            column = .detail
        }
    }

    /// The line a template goes in at: the one the cursor is in, in the editor of the
    /// note or of its open block; none (the end of the note) where nothing is edited.
    var cursorLine: UInt32? {
        editor.line.map { UInt32($0) + (live?.start ?? 0) }
    }

    /// What is selected in the editor becomes a note of its own, linked from where it was
    /// (`Command.extract`); nothing where nothing is selected.
    func extract() {
        guard let rel = tab?.rel, let selected = editor.selected, selected.length > 0 else { return }
        // (the editor of a block holds its lines alone: where the first of them begins in
        // the note, whatever block that line is of by now)
        let from = live.map { Int(liveAt(text: text, edit: $0)) } ?? 0
        run(.extract(rel: rel, start: UInt32(from + selected.location), end: UInt32(from + NSMaxRange(selected))))
    }

    /// The app leaves the foreground, and may be ended without another word: the core
    /// saves everything at once, inside a background task.
    func background() {
        let task = UIApplication.shared.beginBackgroundTask()
        if let unsent {
            self.unsent = nil
            run(unsent)
        }
        app.background()
        UIApplication.shared.endBackgroundTask(task)
    }

    func foreground() {
        app.foreground()
        refresh()
    }

    /// What the core told, on the main actor.
    fileprivate func heard(_ effects: [Effect]) {
        var changed = false
        for effect in effects {
            switch effect {
            case .error(let message, let file):
                messages.append(Message(title: message, file: file))
            case .written(let rel):
                messages.removeAll { $0.file == rel }
            case .settingsError(let message):
                messages.append(Message(title: message, settings: true))
            case .settingsWritten:
                messages.removeAll(where: \.settings)
            case .gitProblem(let title, let detail):
                messages.append(Message(title: title, detail: detail))
            // (another tab, another file: nothing is typed into what was shown)
            case .stopEditing:
                leaveBlock()
                changed = true
            case .showLine(let rel, let line):
                jump = Jump(rel: rel, line: line, count: (jump?.count ?? 0) + 1)
                changed = true
            // (the files may be others now: the pictures are read again)
            case .rescanned, .opened, .fileChanged, .moved, .trashed:
                PictureView.kept.removeAllObjects()
                changed = true
            // (a save of what was typed: nothing that is shown is another thing for it,
            // but what the inspector lists of the note)
            case .noteSaved:
                changed = changed || inspected
            // all else may have changed what is shown: `rescanned`, `noteReloaded` and
            // `docReloaded` among them
            default:
                changed = true
            }
        }
        #if DEBUG
        hooks?.heard(effects)
        #endif
        if changed {
            refresh()
        }
    }

    /// Ask the core again for all that is shown.
    func refresh() {
        vaults = app.vaults()
        tree = app.tree()
        tabs = app.tabs()
        bookmarks = app.bookmarks()
        prefs = app.prefs()
        editor.speaks(prefs.language)
        conflicts = app.conflicts()
        var shown: Note?
        if let tab, tab.kind == .note, let rel = tab.rel {
            shown = app.note(rel: rel)
        }
        if shown != note {
            note = shown
        }
        if live != nil, tab?.mode != .live || liveOf != [vault?.dir ?? "", tab?.rel ?? ""] {
            leaveBlock()
        }
        if shown?.text ?? "" != text {
            let old = text
            text = shown?.text ?? ""
            // (read again, or changed by a command: the editor of a block goes with its lines)
            follow(old)
        }
        stamp += 1
    }

    /// Ask the core again for the note shown alone: its text is another one, as it was typed.
    func reread() {
        guard let rel = tab?.rel else { return }
        // (the notes that link to it are what they were: not looked for at each keystroke)
        var shown = app.noteTyped(rel: rel)
        shown?.backlinks = note?.backlinks ?? []
        if shown != note {
            note = shown
        }
    }
}

/// The listener of the core: called on the core's thread, it hands what it hears to the
/// main actor and returns.
private final class Ears: Listener, @unchecked Sendable {
    /// set once, on the main actor, before anything is heard there
    weak var workspace: Workspace?

    func effects(effects: [Effect]) {
        Task { @MainActor in
            self.workspace?.heard(effects)
        }
    }
}
