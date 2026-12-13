import SwiftUI

/// A list to search and take a row of: the command palette, the quick switcher, the
/// folders a file can go into. What it lists for what is typed is the core's to say.
struct Pick: View {
    let title: String
    let prompt: String
    /// what is said where there is nothing to list at all
    var empty: String?
    /// what tells a row from another stands beside its name, not below it (the keys of a command)
    var beside = false
    /// the rows for what is typed: the name shown, what tells it from another of that
    /// name (a file's path; may be empty), and what taking it does
    let rows: (String) -> [(name: String, detail: String, take: () -> Void)]
    /// Return, where nothing is listed for what is typed
    var orElse: ((String) -> Void)?
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let found = rows(query)
        NavigationStack {
            List(Array(found.enumerated()), id: \.offset) { _, row in
                Button(action: row.take) {
                    if beside {
                        LabeledContent(row.name, value: row.detail)
                    } else {
                        VStack(alignment: .leading) {
                            Text(row.name)
                            if !row.detail.isEmpty {
                                Text(row.detail)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .tint(.primary)
                .hoverEffect()
                    .accessibilityIdentifier("pick-\(row.name)")
            }
            .overlay {
                if let empty, found.isEmpty, query.isEmpty {
                    ContentUnavailableView(empty, systemImage: "doc")
                }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: prompt)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .onSubmit(of: .search) {
                if let first = found.first {
                    first.take()
                } else if !query.isEmpty {
                    orElse?(query)
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Cancel")) { dismiss() }
                }
            }
        }
    }
}

/// The vaults: the known ones, to switch to and to forget, and the folders in Documents
/// that are none yet (copied in with the Files app, or forgotten), to open as one.
struct VaultList: View {
    let store: Workspace
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section(tr("Switch vault")) {
                    ForEach(store.vaults.filter(\.known), id: \.dir) { vault in
                        Button { open(vault) } label: {
                            HStack {
                                Text(vault.name)
                                Spacer()
                                if vault.open {
                                    Image(systemName: "checkmark")
                                        .accessibilityLabel(tr("Current vault"))
                                }
                            }
                        }
                        .tint(.primary)
                        .accessibilityIdentifier("vault-\(vault.dir)")
                        .swipeActions {
                            // (the open vault stays in the list)
                            if !vault.open {
                                Button(tr("Forget")) { store.run(.forgetVault(dir: vault.dir)) }
                            }
                        }
                    }
                }
                // (a clone that is going on, and how it ended)
                if store.gitBusy?.doing == .clone || !store.gitSaid.isEmpty {
                    Section {
                        GitDoingRow(store: store)
                    }
                }
                let folders = store.vaults.filter { !$0.known }
                if !folders.isEmpty {
                    Section(tr("Open folder as vault")) {
                        ForEach(folders, id: \.dir) { folder in
                            Button(folder.name) { open(folder) }
                                .tint(.primary)
                                .accessibilityIdentifier("folder-\(folder.dir)")
                        }
                    }
                }
            }
            .navigationTitle(tr("Manage vaults"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Done")) { dismiss() }
                }
                ToolbarItemGroup(placement: .primaryAction) {
                    Button { store.ask(.clone) } label: {
                        Label(tr("Clone a repository"), systemImage: "square.and.arrow.down.on.square")
                    }
                    .accessibilityIdentifier("clone")
                    Button { store.leave { store.ask(.createVault) } } label: {
                        Label(tr("Create new vault"), systemImage: "plus")
                    }
                    .accessibilityIdentifier("create-vault")
                }
            }
        }
        .modifier(Asks(store: store, sheet: true))
    }

    private func open(_ vault: VaultRow) {
        store.leave {
            store.run(.switchVault(dir: vault.dir))
            store.column = .sidebar
        }
    }
}

/// The tabs as a list, where there is no room for them above the file (iPhone).
struct TabList: View {
    let store: Workspace
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(Array(store.tabs.tabs.enumerated()), id: \.element.id) { index, tab in
                TabLine(store: store, index: index, tab: tab)
                    .listRowBackground(index == Int(store.tabs.active) ? Color.accentColor.opacity(0.15) : nil)
            }
            .navigationTitle(tr("Tabs"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Done")) { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    NewTab(store: store)
                }
            }
        }
    }
}

/// The settings: the preferences of the core (`NotesApp.prefs`), each changed by its
/// command and kept at once (`Command.setPref`); of git, how a comparison is laid
/// out and the sign-ins that are kept.
struct Settings: View {
    let store: Workspace
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let prefs = store.prefs
        let set = { (pref: Pref) in store.run(.setPref(pref: pref)) }
        NavigationStack {
            Form {
                Section {
                    Picker(tr("Language"), selection: Binding(get: { prefs.language }, set: { set(.language(index: $0)) })) {
                        ForEach(Array(prefs.languages.enumerated()), id: \.offset) { index, name in
                            Text(name).tag(UInt32(index))
                        }
                    }
                    .accessibilityIdentifier("pref-language")
                    Picker(tr("Default view for new tabs"), selection: Binding(get: { prefs.reading }, set: { set(.reading(on: $0)) })) {
                        Text(tr("Editing view")).tag(false)
                        Text(tr("Reading view")).tag(true)
                    }
                    Picker(tr("Default editing mode"), selection: Binding(get: { prefs.sourceMode }, set: { set(.sourceMode(on: $0)) })) {
                        Text(tr("Live Preview")).tag(false)
                        Text(tr("Source mode")).tag(true)
                    }
                    Toggle(tr("Readable line length"), isOn: Binding(get: { prefs.readable }, set: { set(.readable(on: $0)) }))
                    Toggle(tr("Smart quotes"), isOn: Binding(get: { prefs.smartQuotes }, set: { set(.smartQuotes(on: $0)) }))
                        .accessibilityIdentifier("pref-smart-quotes")
                    Toggle(tr("Smart dashes"), isOn: Binding(get: { prefs.smartDashes }, set: { set(.smartDashes(on: $0)) }))
                    Toggle(tr("Text Replacement"), isOn: Binding(get: { prefs.textReplace }, set: { set(.textReplace(on: $0)) }))
                    Stepper("\(tr("Text files: megabytes shown")): \(prefs.viewTextMb)", value: Binding(get: { prefs.viewTextMb }, set: { set(.viewTextMb(megabytes: $0)) }), in: 0...64)
                }
                // (the folders and the snapshots are the open vault's own)
                if store.vault != nil {
                    Section(tr("Vault")) {
                        FolderField(name: tr("Template folder location"), folder: prefs.templateFolder) { set(.templateFolder(folder: $0)) }
                        FolderField(name: tr("Default location for new attachments"), folder: prefs.attachmentFolder) { set(.attachmentFolder(folder: $0)) }
                        FolderField(name: tr("Folder for unique notes"), folder: prefs.uniqueFolder) { set(.uniqueFolder(folder: $0)) }
                    }
                    Section(tr("Git")) {
                        Toggle(tr("Show changes side by side"), isOn: Binding(get: { prefs.diffSplit }, set: { set(.diffSplit(on: $0)) }))
                            .accessibilityIdentifier("pref-diff-split")
                    }
                    SignIns(store: store)
                    Section(tr("File recovery")) {
                        Stepper("\(tr("Snapshot interval (minutes)")): \(prefs.snapshotMinutes)", value: Binding(get: { prefs.snapshotMinutes }, set: { set(.snapshotMinutes(minutes: $0)) }), in: 1...120)
                        Stepper("\(tr("Keep for (days)")): \(prefs.snapshotDays)", value: Binding(get: { prefs.snapshotDays }, set: { set(.snapshotDays(days: $0)) }), in: 1...365)
                    }
                }
            }
            .navigationTitle(tr("Settings"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(tr("Done")) { dismiss() }
                        .accessibilityIdentifier("settings-done")
                }
            }
        }
        .modifier(Asks(store: store, sheet: true))
    }
}

/// A folder of the vault, typed: told to the core as it is typed, so nothing of it is lost
/// when the app is left with the settings open.
struct FolderField: View {
    let name: String
    let set: (String) -> Void
    @State private var folder: String

    init(name: String, folder: String, set: @escaping (String) -> Void) {
        self.name = name
        self.set = set
        _folder = State(initialValue: folder)
    }

    var body: some View {
        LabeledContent(name) {
            TextField(tr("Folder"), text: $folder)
                .multilineTextAlignment(.trailing)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .onChange(of: folder) { _, typed in set(typed) }
        }
    }
}
