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
                } else {
                    Button {
                        workspace.run(.createVault(name: "Notes"))
                    } label: {
                        Image(systemName: "plus")
                    }
                    .accessibilityIdentifier("create")
                }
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
    @ObservationIgnored private let app: NotesApp

    init() {
        let files = FileManager.default
        var data = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var documents = files.urls(for: .documentDirectory, in: .userDomainMask)[0]
        // A UI test names folders of its own inside the container, new for each run. Only
        // in a debug build: a release build never opens temporary storage.
        #if DEBUG
        if let test = ProcessInfo.processInfo.environment["NOTESVAULT_TEST_FOLDERS"] {
            let root = files.temporaryDirectory.appendingPathComponent(test)
            data = root.appendingPathComponent("data")
            documents = root.appendingPathComponent("Documents")
        }
        #endif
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

    /// What the core told, on the main actor.
    fileprivate func heard(_ effects: [Effect]) {
        for effect in effects {
            if case .opened(let first) = effect {
                opened = first ?? ""
            }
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
