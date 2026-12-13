#if DEBUG
import SwiftUI

/// What the tests of the core drive in the simulator (`CoreTests`): a canvas with a card,
/// a repository and a commit, an SVG as pixels, a file written behind the app's back, a
/// secret in the Keychain, somebody else who pushes to the same remote. Only in a debug build, and only where a UI test launched it on
/// folders of its own and asked for it (`NOTESVAULT_TEST_FOLDERS`, `NOTESVAULT_TEST_HOOKS`):
/// never on a vault of a user's.
@MainActor
@Observable
final class Hooks {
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
    /// what the Keychain did with a secret of the test's own (`keychainCheck`)
    private(set) var keychain: String?
    /// what the file of the note shown holds, once all is saved
    private(set) var disk: String?
    /// where the remote of the test is: a repository without files in the test's folder,
    /// reached by its path
    private(set) var remote: String?
    /// what the other side did last (`otherSide`)
    private(set) var other: String?
    /// what is on the pasteboard, as text
    var pasteboard: String?
    /// somebody else with a clone of their own: a second app on folders of its own
    @ObservationIgnored private var side: NotesApp?
    /// what the other side still does, one command after the other
    @ObservationIgnored private var plan: [Command] = []
    /// the other side waits for how git ended
    @ObservationIgnored private var waits = false
    /// how often the other side pushed a change
    @ObservationIgnored private var turns = 0
    /// the note whose history is asked for, once it is committed
    @ObservationIgnored private var committed: String?
    /// the vault was made a repository, and is committed once that is read
    @ObservationIgnored private var toCommit = false
    /// the test asked for the vault to be committed (`commitTheVault`): only then does an
    /// outcome of git begin the next step
    @ObservationIgnored private var steps = false
    @ObservationIgnored private let app: NotesApp
    /// the folder the vaults are in
    @ObservationIgnored private let documents: URL
    /// the name of the test's folders: the Keychain entry is named by it
    @ObservationIgnored private let name: String

    init(app: NotesApp, documents: URL, name: String) {
        self.app = app
        self.documents = documents
        self.name = name
    }

    /// The file of the open vault at `rel`, where a vault is open.
    private func file(_ rel: String) -> URL? {
        app.vaults().first(where: \.open).map { documents.appendingPathComponent($0.dir).appendingPathComponent(rel) }
    }

    /// A new canvas in the vault, with one card: the command, the operation and the getter
    /// of a document, each of the core.
    func newCanvasWithACard() {
        app.run(command: .newCanvas)
        let tabs = app.tabs()
        guard tabs.tabs.indices.contains(Int(tabs.active)), let rel = tabs.tabs[Int(tabs.active)].rel else { return }
        _ = app.canvasDo(rel: rel, op: .add(card: .text(text: "Card 😀"), center: Point(x: 0, y: 0)))
        cards = app.canvas(rel: rel, zoom: 1)?.cards.map { card in
            if case .text(let text) = card.card { return text }
            return ""
        }.joined(separator: ", ")
    }

    /// An SVG is put into the open vault and asked back as pixels: the core says what kind
    /// of file it is and where it is, and draws its shape and its text at the size asked
    /// for (`fileKind`, `NotesApp.filePath`, `NotesApp.picture`).
    func drawAnSVG() {
        guard let file = file("draw.svg") else { return }
        let svg = """
            <svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">
            <rect width="20" height="40" fill="#ff0000"/>
            <text x="24" y="32" font-size="32" font-family="sans-serif">Hi</text>
            </svg>
            """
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
        steps = true
        app.run(command: .gitInit)
    }

    /// The note shown is typed into, and its file is written by something else before the
    /// core saved it: the next save finds both (`Effect.conflict`), as it would after
    /// another program wrote the file. Asked for at once (`NotesApp.background`).
    func writeElsewhere() {
        let tabs = app.tabs()
        guard tabs.tabs.indices.contains(Int(tabs.active)), let rel = tabs.tabs[Int(tabs.active)].rel, let file = file(rel) else { return }
        app.run(command: .setText(rel: rel, text: "typed here\n"))
        try? "written elsewhere\n".write(to: file, atomically: true, encoding: .utf8)
        app.background()
    }

    /// All that was typed is saved (`NotesApp.background`), and the file of the note shown
    /// is read as it is on disk.
    func readTheFile() {
        app.background()
        let tabs = app.tabs()
        guard tabs.tabs.indices.contains(Int(tabs.active)), let rel = tabs.tabs[Int(tabs.active)].rel, let file = file(rel) else { return }
        disk = try? String(contentsOf: file, encoding: .utf8)
    }

    /// What the tests of the attachments need: the folder for new attachments is
    /// `assets`, a megabyte of a text file is shown, and a table of more than that is in
    /// the vault (`big.csv`).
    func setUpFiles() {
        app.run(command: .setPref(pref: .attachmentFolder(folder: "assets")))
        app.run(command: .setPref(pref: .viewTextMb(megabytes: 1)))
        let rows = (1...60_000).map { "\($0),row \($0),some text to fill the line" }
        try? ("n,name,text\n" + rows.joined(separator: "\n") + "\n").write(to: file("big.csv") ?? documents, atomically: true, encoding: .utf8)
        app.run(command: .reload)
    }

    /// A picture outside the vault, as a picker or a drop hands one over: `Photo.png` in
    /// a temporary folder.
    func aPicture() -> [URL] {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("attach-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("Photo.png")
        try? Self.picture.pngData()?.write(to: file)
        return [file]
    }

    static var picture: UIImage {
        UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).image { context in
            UIColor.systemOrange.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
        }
    }

    /// The Keychain keeps a secret and gives it back, asked through the store a sign-in
    /// at a git remote is kept in: an entry of the test's own name, removed again.
    func checkTheKeychain() {
        keychain = keychainCheck(name: name, secret: "s3cret of \(name) ✓") ?? "kept"
    }

    /// Somebody else works on the same repository, through the core alone. The first
    /// time: a remote is made in the test's folder (a repository without files, by its
    /// path: no network), and a second app with folders of its own clones it, puts a
    /// note into the clone, commits and pushes. Each time after: it pulls, writes the note anew, commits
    /// and pushes. `other` tells when it has pushed.
    func otherSide() {
        let root = documents.deletingLastPathComponent()
        let files = FileManager.default
        if side == nil {
            let bare = root.appendingPathComponent("remote.git")
            for folder in ["objects/pack", "objects/info", "refs/heads"] {
                try? files.createDirectory(at: bare.appendingPathComponent(folder), withIntermediateDirectories: true)
            }
            try? "ref: refs/heads/main\n".write(to: bare.appendingPathComponent("HEAD"), atomically: true, encoding: .utf8)
            try? "[core]\n\trepositoryformatversion = 0\n\tbare = true\n".write(to: bare.appendingPathComponent("config"), atomically: true, encoding: .utf8)
            remote = bare.path
            let home = root.appendingPathComponent("other")
            try? files.createDirectory(at: home.appendingPathComponent("Documents"), withIntermediateDirectories: true)
            let ears = OtherEars()
            ears.hooks = self
            side = NotesApp(dataDir: home.appendingPathComponent("data").path, documentsDir: home.appendingPathComponent("Documents").path, listener: ears)
            // (a remote that is a folder is cloned from: none is set as one by hand)
            plan = [.gitClone(url: bare.path, name: "Other"), .reload, .gitCommit(message: "first"), .gitPush]
        } else {
            turns += 1
            plan = [.gitPull, .open(rel: "Welcome.md", newTab: false), .setText(rel: "Welcome.md", text: "from the other side \(turns)\n"), .gitCommit(message: "theirs \(turns)"), .gitPush]
        }
        other = "working"
        waits = false
        step()
    }

    /// The other side does what is next, up to something of git's, whose end it waits for.
    private func step() {
        guard let side else { return }
        while let next = plan.first {
            // (a commit is of a repository that was read: asked again when git tells more)
            if case .gitCommit = next, side.git().status != .repo { return }
            // (the first note of the clone of nothing, written as the Files app would)
            if case .reload = next {
                try? "# Welcome\n\nShared notes.\n".write(to: documents.deletingLastPathComponent().appendingPathComponent("other/Documents/Other/Welcome.md"), atomically: true, encoding: .utf8)
            }
            plan.removeFirst()
            side.run(command: next)
            switch next {
            case .gitClone, .gitCommit, .gitPush, .gitPull:
                waits = true
                return
            default:
                break
            }
        }
    }

    /// What the core of the other side told, on the main actor.
    fileprivate func otherHeard(_ effects: [Effect]) {
        for effect in effects {
            switch effect {
            case .gitOutcome(let outcome, let text):
                switch outcome {
                case .needsIdentity:
                    side?.run(command: .gitIdentity(name: "Other", email: "other@example.invalid"))
                case .failed, .needsSignIn, .pushRejected, .conflicts, .cancelled:
                    plan = []
                    // (why was told before it, where git said why)
                    if other?.hasPrefix("failed") != true {
                        other = "failed: \(text)"
                    }
                case .pushed:
                    waits = false
                    // (the remote names the branch that was pushed as its first)
                    if turns == 0, let remote, let branch = side?.git().branch {
                        try? "ref: refs/heads/\(branch)\n".write(to: URL(fileURLWithPath: remote).appendingPathComponent("HEAD"), atomically: true, encoding: .utf8)
                    }
                    other = "pushed \(turns)"
                default:
                    waits = false
                }
            case .gitProblem(let title, let detail):
                plan = []
                other = "failed: \(title) \(detail)"
            case .error(let message, _):
                plan = []
                other = "failed: \(message)"
            default:
                break
            }
        }
        if !waits {
            step()
        }
    }

    /// What the core told, on the main actor.
    func heard(_ effects: [Effect]) {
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
    }
}

/// The listener of the other side's core (`Hooks.otherSide`).
private final class OtherEars: Listener, @unchecked Sendable {
    weak var hooks: Hooks?

    func effects(effects: [Effect]) {
        Task { @MainActor in
            self.hooks?.otherHeard(effects)
        }
    }
}

/// The buttons of the hooks and what they told, below the app.
struct HooksPanel: View {
    let store: Workspace
    let hooks: Hooks

    var body: some View {
        VStack(spacing: 2) {
            // (the tests of the attachments have buttons of their own: a row is as wide as
            // an iPhone)
            if ProcessInfo.processInfo.environment["NOTESVAULT_TEST_HOOKS"] == "files" {
                HStack(spacing: 0) {
                    button("files-setup", "gearshape.2", hooks.setUpFiles)
                    // (the way of the pickers and of a drop: `Workspace.attach`)
                    button("attach", "paperclip") { store.attach(hooks.aPicture(), borrowed: true) }
                    // (a picture on the pasteboard, and Paste of the text view)
                    button("paste", "doc.on.clipboard") {
                        UIPasteboard.general.image = Hooks.picture
                        store.editor.paste()
                    }
                }
            } else {
            HStack(spacing: 0) {
                button("canvas", "rectangle.on.rectangle", hooks.newCanvasWithACard)
                button("git", "arrow.triangle.branch", hooks.commitTheVault)
                button("picture", "photo", hooks.drawAnSVG)
                button("elsewhere", "square.and.arrow.down", hooks.writeElsewhere)
                button("keychain-check", "key", hooks.checkTheKeychain)
                button("disk", "internaldrive", hooks.readTheFile)
                button("other-side", "person.2", hooks.otherSide)
                // (what the app put on the pasteboard: its own, so nobody is asked)
                button("pasteboard", "doc.on.clipboard") { hooks.pasteboard = UIPasteboard.general.string }
            }
            }
            text("vault", store.vault?.name)
            text("tab", store.tab?.title)
            text("opened", hooks.opened)
            text("cards", hooks.cards)
            text("log", hooks.log)
            text("refused", hooks.refused)
            text("drawn", hooks.drawn)
            text("keychain", hooks.keychain)
            text("disk", hooks.disk)
            text("remote", hooks.remote)
            text("other", hooks.other)
            text("pasteboard-text", hooks.pasteboard)
        }
        .font(.caption)
        .frame(maxWidth: .infinity)
        .background(.bar)
    }

    private func button(_ id: String, _ image: String, _ act: @escaping () -> Void) -> some View {
        Button {
            act()
            store.refresh()
        } label: {
            // (a target a tap finds, also while the rest of the screen still settles)
            Image(systemName: image)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(.rect)
        }
        .accessibilityIdentifier(id)
    }

    @ViewBuilder private func text(_ id: String, _ text: String?) -> some View {
        if let text {
            Text(text)
                .lineLimit(1)
                .accessibilityIdentifier(id)
        }
    }
}
#endif
