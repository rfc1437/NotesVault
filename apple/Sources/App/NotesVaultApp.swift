import SwiftUI

@main
struct NotesVaultApp: App {
    /// What git could not set up, if anything. Asked first thing, before any other call
    /// into Rust (`start` of `notes-ios`), and so before the core's thread is started.
    private let problem: String? = start()
    @State private var workspace = Workspace()

    var body: some Scene {
        WindowGroup {
            VStack(spacing: 12) {
                Text(welcome())
                    .font(.largeTitle)
                    .accessibilityIdentifier("welcome")
                if let problem {
                    Text(problem)
                        .accessibilityIdentifier("problem")
                }
                // (the shell of the app is A1 of IPHONEPLAN.md: this shows that a command
                // reaches the core, an effect the listener, and a getter the screen)
                if let vault = workspace.vault {
                    Text(vault)
                        .accessibilityIdentifier("vault")
                    Text(workspace.tab)
                        .accessibilityIdentifier("tab")
                    Text(workspace.opened)
                        .accessibilityIdentifier("opened")
                    // What follows changes the open vault for the tests in the simulator (a
                    // canvas with a card; a repository, a commit, a name to commit with):
                    // only where a UI test launched a debug build on folders of its own,
                    // never on a vault of a user's.
                    if workspace.underTest {
                    // (a document: made by a command, changed by an operation, read by a getter)
                    Button {
                        workspace.newCanvasWithACard()
                    } label: {
                        Image(systemName: "rectangle.on.rectangle")
                    }
                    .accessibilityIdentifier("canvas")
                    if let cards = workspace.cards {
                        Text(cards)
                            .accessibilityIdentifier("cards")
                    }
                    // (git: the vault becomes a repository and is committed, each step
                    // begun when the core tells how the last ended; the history is read
                    // back, and an SSH remote is refused in the core's words)
                    Button {
                        workspace.commitTheVault()
                    } label: {
                        Image(systemName: "arrow.triangle.branch")
                    }
                    .accessibilityIdentifier("git")
                    if let log = workspace.log {
                        Text(log)
                            .accessibilityIdentifier("log")
                    }
                    if let refused = workspace.refused {
                        Text(refused)
                            .accessibilityIdentifier("refused")
                    }
                    // (a file that is no note: an SVG put into the vault comes back from
                    // the core as pixels, its shape and its text drawn)
                    Button {
                        workspace.drawAnSVG()
                    } label: {
                        Image(systemName: "photo")
                    }
                    .accessibilityIdentifier("picture")
                    if let drawn = workspace.drawn {
                        Text(drawn)
                            .accessibilityIdentifier("drawn")
                    }
                    }
                } else {
                    Button {
                        workspace.run(.createVault(name: "Notes"))
                    } label: {
                        Image(systemName: "plus")
                    }
                    .accessibilityIdentifier("create")
                }
                // The Keychain keeps a secret and gives it back, asked through the store
                // a sign-in at a git remote is kept in. Only in a debug build, for the
                // test in the simulator: an entry of the test's own name, removed again.
                #if DEBUG
                if let name = ProcessInfo.processInfo.environment["NOTESVAULT_TEST_FOLDERS"] {
                    Button {
                        workspace.keychain = keychainCheck(name: name, secret: "s3cret of \(name) ✓") ?? "kept"
                    } label: {
                        Image(systemName: "key")
                    }
                    .accessibilityIdentifier("keychain-check")
                    if let keychain = workspace.keychain {
                        Text(keychain)
                            .accessibilityIdentifier("keychain")
                    }
                }
                #endif
            }
            .padding()
        }
    }
}

/// What is shown of the core: asked of it again after each command and whenever it tells
/// of something (`Listener`). Nothing of a vault is decided here.
@MainActor
@Observable
final class Workspace {
    /// the name of the open vault
    private(set) var vault: String?
    /// the title of the tab shown
    private(set) var tab = ""
    /// the note the core said it shows first in the vault it opened (`Effect.opened`)
    private(set) var opened = ""
    /// the cards of the canvas that was made, as the core tells them
    private(set) var cards: String?
    /// the history of the note that was committed, as the core tells it
    private(set) var log: String?
    /// why the core refused a remote
    private(set) var refused: String?
    /// the SVG that was put into the vault, as the core drew it
    private(set) var drawn: String?
    /// the folder the vaults are in
    @ObservationIgnored private let documents: URL
    /// what the Keychain did with a secret of a test's own (`keychainCheck`)
    var keychain: String?
    /// the note whose history is asked for, once it is committed
    @ObservationIgnored private var committed: String?
    /// the vault was made a repository, and is committed once that is read
    @ObservationIgnored private var toCommit = false
    /// the test asked for the vault to be committed (`commitTheVault`): only then does an
    /// outcome of git begin the next step
    @ObservationIgnored private var steps = false
    @ObservationIgnored private let app: NotesApp
    /// a UI test launched this debug build on folders of its own: what the tests drive
    /// (a canvas, a repository, a commit) is offered, and done, there alone
    let underTest: Bool

    init() {
        let files = FileManager.default
        var data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var documents = files.urls(for: .documentDirectory, in: .userDomainMask)[0]
        // A UI test names folders of its own inside the container, new for each run. Only
        // in a debug build: a release build never opens temporary storage.
        var underTest = false
        #if DEBUG
        if let test = ProcessInfo.processInfo.environment["NOTESVAULT_TEST_FOLDERS"] {
            let root = files.temporaryDirectory.appendingPathComponent(test)
            data = root.appendingPathComponent("data")
            documents = root.appendingPathComponent("Documents")
            underTest = true
        }
        #endif
        self.underTest = underTest
        self.documents = documents
        try? files.createDirectory(at: documents, withIntermediateDirectories: true)
        let ears = Ears()
        app = NotesApp(dataDir: data.path, documentsDir: documents.path, listener: ears)
        ears.workspace = self
        refresh()
    }

    func run(_ command: Command) {
        app.run(command: command)
        refresh()
    }

    /// A new canvas in the vault, with one card: the command, the operation and the getter
    /// of a document, each of the core.
    func newCanvasWithACard() {
        guard underTest else { return }
        app.run(command: .newCanvas)
        let tabs = app.tabs()
        guard tabs.tabs.indices.contains(Int(tabs.active)), let rel = tabs.tabs[Int(tabs.active)].rel else { return }
        _ = app.canvasDo(rel: rel, op: .add(card: .text(text: "Card 😀"), center: Point(x: 0, y: 0)))
        cards = app.canvas(rel: rel, zoom: 1)?.cards.map { card in
            if case .text(let text) = card.card { return text }
            return ""
        }.joined(separator: ", ")
        refresh()
    }

    /// An SVG is put into the open vault and asked back as pixels: the core says what kind
    /// of file it is and where it is, and draws its shape and its text at the size asked
    /// for (`fileKind`, `NotesApp.filePath`, `NotesApp.picture`).
    func drawAnSVG() {
        guard underTest, let vault = app.vaults().first(where: \.open) else { return }
        let svg = """
            <svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">
            <rect width="20" height="40" fill="#ff0000"/>
            <text x="24" y="32" font-size="32" font-family="sans-serif">Hi</text>
            </svg>
            """
        let file = documents.appendingPathComponent(vault.dir).appendingPathComponent("draw.svg")
        try? svg.write(to: file, atomically: true, encoding: .utf8)
        guard fileKind(rel: "draw.svg") == .svg, app.filePath(rel: "draw.svg") != nil, app.filePath(rel: "../draw.svg") == nil else {
            drawn = "not a file of the vault"
            return
        }
        switch app.picture(rel: "draw.svg", maxPx: 160) {
        case .pixels(let width, let height, let naturalWidth, let naturalHeight, let rgba):
            // (the pixel in the middle of the bar, and whether the text beside it left ink)
            let at = (Int(height) / 2 * Int(width) + 20) * 4
            let bar = rgba[rgba.startIndex + at..<rgba.startIndex + at + 4].map(String.init).joined(separator: ",")
            let ink = (0..<Int(width * height)).contains { i in
                i % Int(width) >= Int(width) / 2 && rgba[rgba.startIndex + i * 4 + 3] > 0
            }
            drawn = "\(width)×\(height) of \(naturalWidth)×\(naturalHeight), \(bar), \(ink ? "text drawn" : "no text")"
        case .unreadable(let why):
            drawn = why
        case nil:
            drawn = "no picture"
        }
    }

    /// The vault becomes a git repository and is committed. Nothing waits for git here:
    /// each step is begun when the core tells how the one before ended (`heard`).
    func commitTheVault() {
        guard underTest else { return }
        steps = true
        app.run(command: .gitInit)
    }

    /// What the core told, on the main actor.
    fileprivate func heard(_ effects: [Effect]) {
        for effect in effects {
            switch effect {
            case .opened(let first):
                opened = first ?? ""
            case .gitOutcome(let outcome, _) where steps:
                switch outcome {
                case .initialised:
                    toCommit = true
                case .needsIdentity:
                    app.run(command: .gitIdentity(name: "Test", email: "test@example.invalid"))
                case .committed:
                    committed = opened
                    app.run(command: .gitSetRemote(url: "git@example.invalid:notes.git"))
                default:
                    break
                }
            case .gitProblem(_, let detail) where steps:
                refused = detail
            default:
                break
            }
        }
        // (a commit is of a repository that was read: the core says when it is)
        if toCommit, app.git().status == .repo {
            toCommit = false
            app.run(command: .gitCommit(message: "Erste Fassung ✓"))
        }
        // (asked again whenever git tells of something: read where it is due)
        if let committed, let history = app.gitLog(rel: committed), !history.reading {
            log = history.commits.map(\.summary).joined(separator: ", ")
        }
        refresh()
    }

    private func refresh() {
        vault = app.vaults().first(where: \.open)?.name
        let tabs = app.tabs()
        tab = tabs.tabs.indices.contains(Int(tabs.active)) ? tabs.tabs[Int(tabs.active)].title : ""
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
