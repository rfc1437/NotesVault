import SwiftUI

@main
struct NotesVaultApp: App {
    /// What git could not set up, if anything. Asked first thing, before any other call
    /// into Rust (`start` of `notes-ios`).
    private let problem: String? = start()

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
            }
            .padding()
        }
    }
}
