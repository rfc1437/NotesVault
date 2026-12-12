import SwiftUI

/// What the user is asked and told, as an alert: a question before a conflict before a
/// message (`Workspace.asked`). The shell has it, and each sheet that asks while it is
/// shown has it for itself (`Workspace.sheetAsks`): an alert of the shell's would wait
/// until the sheet is gone.
struct Asks: ViewModifier {
    @Bindable var store: Workspace
    /// this is such a sheet, not the shell
    let sheet: Bool

    func body(content: Content) -> some View {
        content.alert(title, isPresented: Binding(get: { store.asked != nil && store.sheetAsks == sheet }, set: { _ in }), presenting: store.asked) { asked in
            switch asked {
            case .question(.createVault), .question(.rename), .question(.property):
                field(tr("Name"), $store.answer)
                Button(tr("OK")) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.remote):
                field(tr("Remote address (https://…)"), $store.answer)
                Button(tr("Set remote")) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.identity):
                field(tr("Your name"), $store.answer)
                field(tr("Your e-mail address"), $store.second)
                    .keyboardType(.emailAddress)
                Button(tr(store.git.merging ? "Save and merge" : "Save and commit")) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.signIn(let host, _, let doing)):
                field(tr("User name (may stay empty with a token)"), $store.answer)
                // (shown as dots, handed to the core, and forgotten with the answer)
                SecureField(tr("Password or token"), text: $store.second)
                Button(tr("Sign in")) { store.answered(true) }
                // (for the open vault alone, where it is its remote that asks: a clone is
                // of another repository, and signs in with what is kept for the host)
                if doing != .clone, store.git.remoteHost != nil, host == nil || host == store.git.remoteHost {
                    Button(tr("Sign in for this vault")) { store.signInForVault() }
                }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.clone):
                field(tr("Remote address (https://…)"), $store.answer)
                field(tr("Name of the new vault folder"), $store.second)
                Button(tr("Clone")) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.abort):
                Button(tr("Abort merge"), role: .destructive) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .question(.trash):
                Button(tr("Delete"), role: .destructive) { store.answered(true) }
                Button(tr("Cancel"), role: .cancel) { store.answered(false) }
            case .conflict(let rel):
                Button(tr("Reload")) { store.answerConflict(rel, reload: true) }
                Button(tr("Overwrite")) { store.answerConflict(rel, reload: false) }
            case .message(let message):
                Button(tr("OK")) { store.acknowledge(message) }
            }
        } message: { asked in
            switch asked {
            case .question(.createVault): Text(tr("Type the name of the vault."))
            case .question(.identity): Text(tr("They are kept in this repository's settings."))
            case .question(.signIn(_, let hint, _)):
                Text((hint.isEmpty ? "" : hint + "\n") + tr("Kept in the system's password store, never in the vault."))
            case .question(.clone): Text(tr("Clone a vault from a git remote."))
            case .question(.abort):
                Text(tr("The files the merge changed go back to the last commit. What you edited in them since, to settle conflicts, is lost."))
            case .question: EmptyView()
            case .conflict(let rel):
                Text(rel + "\n" + tr("Reload takes the version on disk and drops the changes made here. Overwrite keeps the version shown here and drops the outside changes."))
            case .message(let message): Text(message.detail)
            }
        }
    }

    private func field(_ name: String, _ text: Binding<String>) -> some View {
        TextField(name, text: text)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
    }

    private var title: String {
        switch store.asked {
        case .question(.createVault): tr("Create new vault")
        case .question(.rename): tr("Rename…")
        case .question(.trash(let rel)): tr("Move “{}” to the vault's trash?").replacingOccurrences(of: "{}", with: rel)
        case .question(.property): tr("Property name")
        case .question(.remote): tr("Set remote")
        case .question(.identity): tr("Git does not know your name and e-mail address yet: a commit says who made it.")
        case .question(.signIn(let host, _, _)): tr("Sign in to {}").replacingOccurrences(of: "{}", with: host ?? store.git.remoteHost ?? "")
        case .question(.abort): tr("Abort the merge?")
        case .question(.clone): tr("Clone a repository")
        case .conflict: tr("File changed on disk")
        case .message(let message): message.title
        case nil: ""
        }
    }
}

/// How a file differs from the last commit: the letter git marks it with, in the colour
/// of its kind, and said by its name (`gitMark`). Never the colour alone.
struct GitLetter: View {
    let kind: GitKind

    var body: some View {
        let mark = gitMark(kind: kind)
        Text(mark.letter)
            .font(.caption.monospaced().bold())
            .foregroundStyle(Self.color(kind))
            .accessibilityLabel(mark.name)
    }

    static func color(_ kind: GitKind) -> Color {
        switch kind {
        case .added: .green
        case .modified, .renamed: .orange
        case .deleted: .red
        case .conflicted: .purple
        }
    }
}

/// What git is doing and how far it is, with the way to give a transfer up; else how the
/// last thing ended, in the core's words.
struct GitDoingRow: View {
    let store: Workspace

    var body: some View {
        if let busy = store.gitBusy {
            HStack {
                if busy.total > 0 {
                    ProgressView(value: Double(min(busy.objects, busy.total)), total: Double(busy.total)) {
                        Text(busy.text)
                    }
                } else {
                    ProgressView()
                    Text(busy.text)
                    Spacer()
                }
                if busy.remote {
                    Button(tr("Cancel")) { store.run(.gitCancel) }
                        .buttonStyle(.borderless)
                        .disabled(busy.cancelling)
                        .accessibilityIdentifier("git-cancel")
                }
            }
            .accessibilityIdentifier("git-progress")
        } else if !store.gitSaid.isEmpty {
            Text(store.gitSaid)
                .accessibilityIdentifier("git-said")
        }
    }
}

/// The Git panel: where the vault stands, the remote and what can be asked of it, a
/// merge that is going on with its files in conflict, the message of the next commit,
/// and the changed files by their groups (`NotesApp.git`). Every button says a command
/// and returns: what came of it is told (`Workspace.heard`).
struct GitPanel: View {
    @Bindable var store: Workspace

    var body: some View {
        let git = store.git
        let idle = store.gitBusy == nil
        List {
            Section {
                ForEach(Array(git.summary.enumerated()), id: \.offset) { _, line in
                    switch line.tone {
                    case .title: Text(line.text).font(.headline)
                    case .muted: Text(line.text).foregroundStyle(.secondary)
                    case .warn: Label(line.text, systemImage: "exclamationmark.triangle")
                    }
                }
                .accessibilityIdentifier("git-summary")
                if git.status == .noRepo {
                    Button(tr("Initialise repository")) { store.run(.gitInit) }
                        .disabled(!idle)
                        .accessibilityIdentifier("git-init")
                }
            }
            if git.status == .repo {
                if git.merging {
                    Section(tr("Merge conflicts")) {
                        if let merge = store.merge {
                            Text(merge.said)
                                .font(.caption)
                            ForEach(merge.files + merge.yours, id: \.self) { rel in
                                HStack {
                                    Button(rel) { store.leave { store.open(rel) } }
                                        .tint(.primary)
                                        .accessibilityIdentifier("git-conflict-\(rel)")
                                    Spacer()
                                    Button(tr("Mark resolved")) { store.run(.gitResolve(rel: rel, anyway: false)) }
                                        .disabled(!idle)
                                        .accessibilityIdentifier("git-resolve-\(rel)")
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                        Button(tr("Abort merge"), role: .destructive) { store.ask(.abort(store.merge?.standing)) }
                            .disabled(!idle)
                            .accessibilityIdentifier("git-abort")
                    }
                }
                Section {
                    Text(git.remote ?? tr("No remote is set."))
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("git-remote")
                    HStack {
                        Button(tr("Fetch")) { store.run(.gitFetch) }
                            .disabled(!idle || git.remote == nil)
                            .accessibilityIdentifier("git-fetch")
                        Spacer()
                        Button(counted("Pull", "↓", git.upstream?.behind)) { store.run(.gitPull) }
                            .disabled(!idle || !git.canPull)
                            .accessibilityIdentifier("git-pull")
                        Spacer()
                        Button(counted("Push", "↑", git.upstream?.ahead)) { store.run(.gitPush) }
                            .disabled(!idle || !git.canPush)
                            .accessibilityIdentifier("git-push")
                    }
                    .buttonStyle(.borderless)
                    if let rejected = git.pushRejected {
                        Label(rejected, systemImage: "exclamationmark.triangle")
                    }
                    ForEach(git.hints, id: \.self) { hint in
                        Text(hint)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Button(tr("Set remote…")) { store.ask(.remote, answer: git.remote ?? "") }
                        .accessibilityIdentifier("git-set-remote")
                    if git.remoteHost != nil {
                        Button(tr("Sign in…")) { store.askSignIn() }
                            .accessibilityIdentifier("git-sign-in")
                    }
                }
                Section {
                    TextField(tr("Commit message"), text: $store.commitMessage, axis: .vertical)
                        .accessibilityIdentifier("git-message")
                    Button(tr("Commit")) { store.run(.gitCommit(message: store.commitMessage)) }
                        .disabled(!idle)
                        .accessibilityIdentifier("git-commit")
                }
                ForEach(git.groups, id: \.title) { group in
                    Section(group.title) {
                        ForEach(group.changes, id: \.rel) { change in
                            // (what changed in it since the last commit, in a tab)
                            Button {
                                store.leave {
                                    store.run(.gitChanges(rel: change.rel))
                                    store.column = .detail
                                }
                            } label: {
                                HStack {
                                    GitLetter(kind: change.kind)
                                    Text(change.rel)
                                }
                            }
                            .tint(.primary)
                            .accessibilityIdentifier("git-change-\(change.rel)")
                        }
                    }
                }
                if let rel = store.tab?.rel {
                    Section {
                        Button(tr("Git: Show file history")) { store.leave { store.sheet = .history(rel) } }
                            .accessibilityIdentifier("git-history")
                    }
                }
            }
        }
        .accessibilityIdentifier("git")
        .scrollDismissesKeyboard(.immediately)
        // (what git is doing and how it ended stays in sight above the list, also while
        // the keyboard is up for the message)
        .safeAreaInset(edge: .top, spacing: 0) {
            if store.gitBusy != nil || !store.gitSaid.isEmpty {
                GitDoingRow(store: store)
                    .font(.footnote)
                    .padding(.horizontal)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.bar)
            }
        }
    }

    /// The name of a transfer with how many commits it would bring or send.
    private func counted(_ name: String, _ arrow: String, _ count: UInt32?) -> String {
        count.map { $0 > 0 ? "\(tr(name)) \(arrow)\($0)" : tr(name) } ?? tr(name)
    }
}

/// The commits that changed a file, the newest first (`NotesApp.gitLog`): one shows what
/// it changed, in a tab (`Command.showDiff`). Asked again whenever the core told of
/// something, a page at a time (`Command.gitLogMore`).
struct History: View {
    let store: Workspace
    let rel: String
    @State private var log: GitLog?

    var body: some View {
        NavigationStack {
            List {
                if let kind = log?.uncommitted {
                    Button { show(.gitChanges(rel: rel)) } label: {
                        HStack {
                            GitLetter(kind: kind)
                            Text(tr("Uncommitted changes"))
                        }
                    }
                    .accessibilityIdentifier("history-uncommitted")
                }
                ForEach(Array((log?.commits ?? []).enumerated()), id: \.element.id) { index, commit in
                    Button { show(.showDiff(rel: rel, rev: commit.id, newTab: true)) } label: {
                        VStack(alignment: .leading) {
                            Text(commit.summary)
                            Text("\(commit.short) · \(commit.author) · \(commit.date)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .accessibilityIdentifier("commit-\(index)")
                }
                if let log {
                    if log.reading {
                        Text(tr("Reading the history…"))
                            .foregroundStyle(.secondary)
                    } else if let problem = log.problem {
                        Label(problem, systemImage: "exclamationmark.triangle")
                    } else if log.more {
                        Button(tr("Show more")) { store.run(.gitLogMore) }
                            .accessibilityIdentifier("history-more")
                    } else if log.commits.isEmpty {
                        Text(tr("This file is not committed yet."))
                            .foregroundStyle(.secondary)
                    }
                } else {
                    Text(tr("This vault is not a git repository."))
                        .foregroundStyle(.secondary)
                }
            }
            .tint(.primary)
            .navigationTitle(rel)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Done")) { store.sheet = nil }
                        .accessibilityIdentifier("history-done")
                }
            }
        }
        .onChange(of: store.stamp, initial: true) { log = store.app.gitLog(rel: rel) }
    }

    private func show(_ command: Command) {
        store.leave {
            store.run(command)
            store.column = .detail
        }
    }
}

/// What changed in a file (`NotesApp.gitDiff`): in one column, or what was beside what
/// is on an iPad where the tab is wide enough and the settings say so (`Prefs.diffSplit`). The rows
/// and what stands beside what are the core's; a line says by a sign and by its name
/// whether it was added or removed, not by its colour alone.
struct DiffView: View {
    let store: Workspace
    let rel: String
    let rev: String?
    @State private var diff: GitDiff?
    /// the width a digit of a line number takes
    @ScaledMetric(relativeTo: .footnote) private var digit: CGFloat = 8.5

    var body: some View {
        GeometryReader { room in
            // (an iPhone shows one column, however it is held)
            let wide = room.size.width >= 600 && UIDevice.current.userInterfaceIdiom == .pad
            let split = wide && store.prefs.diffSplit
            VStack(spacing: 0) {
                HStack {
                    if let kind = diff?.kind {
                        GitLetter(kind: kind)
                    }
                    Text(rel)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    Spacer()
                    if wide {
                        Button(tr(split ? "One column" : "Side by side")) { store.run(.setPref(pref: .diffSplit(on: !split))) }
                            .accessibilityIdentifier("diff-layout")
                    }
                    Button(tr("Open file")) { store.open(rel) }
                        .accessibilityIdentifier("diff-open")
                }
                .padding(.horizontal)
                .padding(.vertical, 6)
                Divider()
                if let diff {
                    lines(diff, split: split)
                } else {
                    ContentUnavailableView(tr("This vault is not a git repository."), systemImage: "arrow.triangle.branch")
                }
            }
        }
        .onChange(of: store.stamp, initial: true) { diff = store.app.gitDiff(rel: rel, rev: rev) }
    }

    @ViewBuilder private func lines(_ diff: GitDiff, split: Bool) -> some View {
        let numbers = CGFloat(String(diff.numbers).count) * digit
        List {
            if let problem = diff.problem {
                Label(problem, systemImage: "exclamationmark.triangle")
            } else if let note = diff.note {
                Text(note)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("diff-note")
            } else if diff.reading, diff.lines.isEmpty {
                Text(tr("Reading the changes…"))
                    .foregroundStyle(.secondary)
            }
            if split {
                ForEach(Array(diff.split.enumerated()), id: \.offset) { _, pair in
                    Group {
                        switch pair {
                        case .hunk(let header): hunk(diff, header)
                        case .lines(let was, let `is`):
                            HStack(alignment: .top, spacing: 0) {
                                half(was.map { diff.lines[Int($0)] }, old: true, numbers)
                                half(`is`.map { diff.lines[Int($0)] }, old: false, numbers)
                            }
                        case .noNewline(let was, let `is`):
                            HStack(spacing: 0) {
                                remark(was ? diff.noNewline : "")
                                remark(`is` ? diff.noNewline : "")
                            }
                        }
                    }
                    .listRowInsets(EdgeInsets())
                    .listRowSeparator(.hidden)
                }
            } else {
                ForEach(Array(diff.unified.enumerated()), id: \.offset) { _, row in
                    Group {
                        switch row {
                        case .hunk(let header): hunk(diff, header)
                        case .line(let at):
                            let line = diff.lines[Int(at)]
                            HStack(alignment: .firstTextBaseline, spacing: 6) {
                                number(line.old, numbers)
                                number(line.new, numbers)
                                text(line)
                            }
                            .padding(.horizontal, 8)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Self.tint(line.side))
                            .said(line)
                        case .noNewline: remark(diff.noNewline)
                        }
                    }
                    .listRowInsets(EdgeInsets())
                    .listRowSeparator(.hidden)
                }
            }
        }
        .listStyle(.plain)
        .font(.footnote.monospaced())
        .accessibilityIdentifier("diff")
    }

    private func hunk(_ diff: GitDiff, _ header: UInt32) -> some View {
        Text(diff.headers[Int(header)])
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(.secondarySystemFill))
    }

    private func remark(_ text: String) -> some View {
        Text(text)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func number(_ number: UInt32?, _ width: CGFloat) -> some View {
        Text(number.map(String.init) ?? "")
            .foregroundStyle(.secondary)
            .frame(width: width, alignment: .trailing)
    }

    /// The line with the sign of its side before it.
    private func text(_ line: GitDiffLine) -> some View {
        Text((line.side == .added ? "+ " : line.side == .removed ? "− " : "  ") + line.text)
    }

    /// One side of a row side by side: the line as it was, or as it is, or nothing.
    @ViewBuilder private func half(_ line: GitDiffLine?, old: Bool, _ numbers: CGFloat) -> some View {
        if let line {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                number(old ? line.old : line.new, numbers)
                text(line)
            }
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Self.tint(line.side))
            .said(line)
        } else {
            Color(.secondarySystemFill)
                .opacity(0.4)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityHidden(true)
        }
    }

    static func tint(_ side: GitSide) -> Color {
        switch side {
        case .context: .clear
        case .added: .green.opacity(0.18)
        case .removed: .red.opacity(0.18)
        }
    }
}

private extension View {
    /// A line of a comparison as one element that says its side by name.
    func said(_ line: GitDiffLine) -> some View {
        let (id, name): (String, String?) = switch line.side {
        case .context: ("diff-context", nil)
        case .added: ("diff-added", tr("Added"))
        case .removed: ("diff-removed", tr("Deleted"))
        }
        return accessibilityElement(children: .ignore)
            .accessibilityLabel(name.map { "\($0): \(line.text)" } ?? line.text)
            .accessibilityIdentifier(id)
    }
}

/// The sign-ins that are kept, by their hosts and for single vaults (`NotesApp.gitSignins`:
/// never what signs in), each with the way to forget it.
struct SignIns: View {
    let store: Workspace

    var body: some View {
        // (asked again whenever the core told of something)
        let _ = store.stamp
        let kept = store.app.gitSignins()
        Section(tr("Stored sign-ins")) {
            if kept.isEmpty {
                Text(tr("No sign-in is kept."))
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(kept.enumerated()), id: \.offset) { _, kept in
                HStack {
                    VStack(alignment: .leading) {
                        Text(kept.host)
                        if let vault = kept.vault {
                            Text(vault)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        if kept.refused {
                            Text(tr("not accepted when last offered"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Button(tr("Forget")) {
                        store.run(kept.vault.map { .vaultSignOut(dir: $0) } ?? .gitSignOut(host: kept.host))
                    }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("forget-\(kept.host)")
                }
            }
            if !store.gitSaid.isEmpty {
                Text(store.gitSaid)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }
}
