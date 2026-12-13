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
    /// the Git panel
    case git
    /// the commits that changed this file
    case history(String)
    /// the share sheet of the system, for the file at this path
    case share(String)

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
    /// the address of the vault's remote
    case remote
    /// who makes the commits: a name and an e-mail address
    case identity
    /// what signs in at this host (none: the one of the vault's remote), what the core
    /// says of signing in there, and what waits for it (none: the user asked to sign in)
    case signIn(host: String?, hint: String, doing: GitDoing?)
    /// whether the merge is given up, where the repository stood as this was asked
    case abort(GitStanding?)
    /// the address of a repository to clone, and the name of its folder
    case clone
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
    /// what is typed into a question, and into its second field (an e-mail address, a
    /// folder's name, what signs in: forgotten with the answer)
    var answer = ""
    var second = ""
    /// the repository the vault is in, what git is doing, the merge that is going on
    private(set) var git: GitView
    private(set) var gitBusy: GitProgress?
    private(set) var merge: GitConflicts?
    /// how the last thing ended that git did, in the core's words
    private(set) var gitSaid = ""
    /// the message of the next commit, as it is typed
    var commitMessage = ""
    /// the background task a transfer runs in, so that it goes on while the app is left
    @ObservationIgnored private var transfer = UIBackgroundTaskIdentifier.invalid
    var sheet: Sheet?
    /// where the file the tab shows is, for the views of the system that read it
    /// themselves (`NotesApp.filePath`): asked again with everything else
    private(set) var path: String?
    /// the file the preview of the system shows (Quick Look)
    var preview: URL?
    /// the text file that is shown whole, not its first megabytes alone: in this tab of
    /// this vault (`shownIn`), so no other file of its name is, and none in a tab made later
    var whole: [String]?
    /// the rows of a base written for the share sheet: removed when the sheet is gone
    @ObservationIgnored var exported: String?
    /// the form of the bar of the base shown that is over it (`BasePage`)
    var basePanel: BasePanel?
    /// what the palette asked of the canvas shown, until its tab takes it (`CanvasPage`)
    var canvasWish: CanvasAct?
    /// where the graph is looked at, as the window keeps it: moved from its middle, and how large
    var graphPan = CGSize.zero
    var graphZoom: CGFloat = 1
    /// what is being done to a base: the next thing waits for it (`base`)
    @ObservationIgnored var basing: Task<Void, Never>?
    /// the photo picker and the document picker are shown, for an attachment
    var picking = false
    var importing = false
    /// the note an attachment was asked for, when its picker was opened (`pick`)
    @ObservationIgnored var pickedFor: Target?
    /// what is searched for in all files (`Search`)
    var query = ""
    /// the inspector is shown beside the file, where there is room for it (iPad): as it
    /// was left
    var inspecting = false {
        didSet { kept.set(inspecting, forKey: "inspecting") }
    }
    /// what the app keeps of how it is laid out (no word of a vault): the system's
    /// defaults, a test's own under folders of its own
    @ObservationIgnored let kept: UserDefaults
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
        var kept = UserDefaults.standard
        var data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var documents = files.urls(for: .documentDirectory, in: .userDomainMask)[0]
        // A UI test names folders of its own inside the container. Only in a debug build:
        // a release build never opens temporary storage.
        #if DEBUG
        let environment = ProcessInfo.processInfo.environment
        if let test = environment["NOTESVAULT_TEST_FOLDERS"] {
            let root = files.temporaryDirectory.appendingPathComponent(test)
            kept = UserDefaults(suiteName: test) ?? kept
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
        git = app.git()
        self.kept = kept
        inspecting = kept.bool(forKey: "inspecting")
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
        editor.pasted = { [weak self] in self?.paste($0) }
        editor.picks = { [weak self] photo in
            self?.pick(photo: photo)
        }
        editor.inserts = { [weak self] in
            guard let self else { return }
            run(.insertBase(at: cursorLine))
        }
        refresh()
        // (the app starts where it was left: in the file its tab shows)
        if tab?.rel != nil || tab?.kind == .graph {
            column = .detail
        }
    }

    /// the open vault
    var vault: VaultRow? { vaults.first(where: \.open) }

    /// the tab shown
    var tab: TabRow? { tabs.tabs.indices.contains(Int(tabs.active)) ? tabs.tabs[Int(tabs.active)] : nil }

    /// The file shown, in its tab and its vault: what a view keeps for it alone is kept by this.
    var shownIn: [String]? {
        guard let tab, let rel = tab.rel, let vault = vault?.dir else { return nil }
        return [vault, String(tab.id), rel]
    }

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
        // (what signed in is not kept here)
        defer { second = "" }
        guard yes else {
            // (what waited for the sign-in is given up with it: a clone would else be
            // made when somebody signs in at that host later)
            if case .signIn(_, _, .some) = question {
                run(.gitCancel)
            }
            return
        }
        switch question {
        case .remote:
            run(.gitSetRemote(url: answer))
        case .identity:
            run(.gitIdentity(name: answer, email: second))
        case .signIn(let host, _, _):
            run(.gitSignIn(host: host, user: answer, secret: second))
        case .abort(let standing):
            run(.gitAbortMerge(expect: standing))
        case .clone:
            run(.gitClone(url: answer, name: second))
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

    /// What was typed signs in for the open vault alone (`Command.vaultSignIn`).
    func signInForVault() {
        guard case .signIn = question, let dir = vault?.dir else { return }
        question = nil
        run(.vaultSignIn(dir: dir, user: answer, secret: second))
        second = ""
    }

    /// The Git panel, over the app.
    func showGit() {
        refresh()
        if sheet != .git {
            leave { [self] in sheet = .git }
        }
    }

    /// Ask what signs in at the vault's remote.
    func askSignIn() {
        if git.remoteHost == nil {
            tell(Message(title: tr("This vault has no remote to sign in at (only https:// remotes are signed in at).")))
        } else {
            ask(.signIn(host: nil, hint: "", doing: nil))
        }
    }

    /// The share sheet for the file shown.
    func share() {
        guard let path else { return }
        leave { [self] in sheet = .share(path) }
    }

    /// The preview of the system for the file shown (Quick Look).
    func quickLook() {
        preview = path.map { URL(fileURLWithPath: $0) }
    }

    /// A sheet that asks and tells by itself (`Asks`): the shell's alert would wait for it
    /// to go.
    var sheetAsks: Bool {
        sheet == .git || sheet == .vaults || sheet == .settings
    }

    /// A transfer goes on inside a background task, so that it is not cut off where the
    /// app is left for a moment; where the system's patience ends, it is given up.
    private func hold() {
        // (not for one that is being given up: its time was up, or the user said so)
        let remote = gitBusy?.remote == true && gitBusy?.cancelling != true
        if remote, transfer == .invalid {
            transfer = UIApplication.shared.beginBackgroundTask { [weak self] in
                Task { @MainActor in
                    self?.app.run(command: .gitCancel)
                    self?.letGo()
                }
            }
        } else if !remote {
            letGo()
        }
    }

    private func letGo() {
        guard transfer != .invalid else { return }
        UIApplication.shared.endBackgroundTask(transfer)
        transfer = .invalid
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
        if let exported {
            try? FileManager.default.removeItem(atPath: exported)
            self.exported = nil
        }
        then?()
    }

    /// Take a row of the palette, or a key of the keyboard: run its command, or ask what
    /// the app asks first.
    func take(_ act: PaletteAct) {
        leave { [self] in
            switch act {
            case .run(let command):
                run(command)
                column = .detail
            case .edit(let act):
                editor.run(act)
            case .base(let op):
                if let rel = tab?.rel, tab?.kind == .base {
                    base(rel, [op])
                }
            case .canvas(let act):
                if tab?.kind == .canvas {
                    canvasWish = act
                }
            case .ask(let ask):
                let rel = tab?.rel
                switch ask {
                case .switcher: sheet = .switcher
                case .palette: sheet = .palette
                case .copyLink:
                    if let rel {
                        copyLink(rel)
                    }
                case .settings: sheet = .settings
                case .vaults: sheet = .vaults
                case .outline: sheet = .outline
                case .search: sheet = .search
                case .inspector: inspect()
                case .template: sheet = .templates
                case .merge: sheet = .merge
                case .extract: extract()
                case .git: showGit()
                case .gitRemote: self.ask(.remote, answer: git.remote ?? "")
                case .gitAbort: self.ask(.abort(merge?.standing))
                case .gitSignIn: askSignIn()
                case .gitClone: self.ask(.clone)
                case .attach: pick(photo: false)
                case .photo: pick(photo: true)
                case .share: share()
                case .quickLook: quickLook()
                case .loadWhole: whole = shownIn
                case .baseFilter: basePanel = .filter
                case .baseSort: basePanel = .sort
                case .baseProperties: basePanel = .properties
                case .baseSettings: basePanel = .settings
                case .baseExport: exportBase(markdown: false)
                case .baseExportMarkdown: exportBase(markdown: true)
                case .gitHistory:
                    if let rel {
                        sheet = .history(rel)
                    }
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

    /// The link that opens the file from anywhere, on the pasteboard (`Core::uri_for`).
    func copyLink(_ rel: String) {
        UIPasteboard.general.string = app.uriFor(rel: rel)
    }

    /// A `notesvault://` link the system handed over: the core opens its vault and its
    /// file, as the window does; what a link searches for is shown in the search.
    func follow(_ link: URL) {
        leave { [self] in
            let search = app.followLink(uri: link.absoluteString)
            refresh()
            if let search {
                query = search
                sheet = .search
            } else if tab?.rel != nil {
                column = .detail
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
            // (another vault: what git said last was said of the one before)
            if case .opened = effect {
                gitSaid = ""
                commitMessage = ""
                // (and the graph is another: where the old one was looked at says nothing)
                graphPan = .zero
                graphZoom = 1
                // (nor is anything asked or listed of the vault before: a yes would be
                // said of a file of this one. The vaults, the settings and the Git panel
                // show what is open now.)
                question = nil
                if sheet != nil, !sheetAsks {
                    sheet = nil
                }
            }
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
                changed = true
            case .gitOutcome(let outcome, let text):
                gitSaid = text
                changed = true
                switch outcome {
                case .needsIdentity(let name, let email):
                    ask(.identity, answer: name)
                    second = email
                case .needsSignIn(let doing, let host, _, let hint):
                    ask(.signIn(host: host, hint: hint, doing: doing))
                case .committed:
                    commitMessage = ""
                // (the clone is the open vault: its files are shown)
                case .cloned:
                    leave { [self] in column = .sidebar }
                default:
                    break
                }
            // (a merge stopped: the panel lists the files in conflict)
            case .gitConflicts:
                showGit()
                changed = true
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
        let repository = app.git()
        if repository != git {
            git = repository
        }
        gitBusy = app.gitProgress()
        merge = app.gitConflicts()
        hold()
        let at = tab?.rel.flatMap { app.filePath(rel: $0) }
        if at != path {
            path = at
        }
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
