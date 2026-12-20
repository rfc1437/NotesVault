# Install and run

Notes Vault runs on macOS, Windows and Linux. It comes as two programs that share the same
core, settings and vault list:

| Program | What it is |
| --- | --- |
| `notes-vault` | the window |
| `notes-vault-tui` | the same app in a terminal, see [The terminal app](../advanced/terminal.md) |

## Get the app

- **macOS:** open `NotesVault-<version>.dmg` and drag the app to Applications.
- **Windows:** unpack `NotesVault-<version>-windows-<arch>.7z` anywhere and start
  `notes-vault.exe`. Keep the files of the folder together.
- **Linux:** unpack `NotesVault-<version>-linux-<arch>.tar.gz` and run `./install.sh` in the
  folder. It puts the programs into `~/.local/bin` and adds **Notes Vault** to the app launcher
  (`~/.local/share/applications`, icon in `~/.local/share/icons`); nothing needs root. Run the
  `install.sh` of a newer archive to update. `PREFIX=<folder> ./install.sh` installs below
  another folder than `~/.local`. Without installing, start `./notes-vault` in the folder.
- **From source (all systems):** with a recent Rust toolchain, run `cargo run --release` in the
  project folder. The [README](../../README.md#build-and-run) lists what Linux needs to build
  and how the release packages are made.

### Install from the project folder (macOS)

```sh
packaging/install-macos.sh
```

This builds the app as `release-macos.sh` does (after it nothing is compiled again) and puts
`NotesVault.app` into `~/Applications`, in place of an older one there. No disk image is made.
The app gets an ad-hoc signature, so nothing waits for Apple's notary service, and it runs on
this Mac only. Run it again after changes to update. Option (environment variable):

- `INSTALL_DIR=<folder>`: install into another folder than `~/Applications`.

### Install from the project folder (Windows)

```powershell
.\packaging\install-windows.ps1
```

This takes the programs from the release build (it makes the build when there is none; after
`release-windows.ps1` nothing is compiled again) and puts them into
`%LOCALAPPDATA%\Programs\NotesVault`, with a **Notes Vault** shortcut in the Start menu. Run it
again to update; close Notes Vault first. The folder and the shortcut stay where they are, so
pins keep working. Options:

- `-Destination <folder>`: install somewhere else.
- `-NoShortcut`: leave the Start menu alone.
- `-Target <triple>`, `-KeepSymbols`: as for the release script.

### Install from the project folder (Linux)

```sh
packaging/install-linux.sh
```

This runs `cargo build --release` (after `release-linux.sh` nothing is compiled again) and
copies the programs, the launcher entry and the icon below `~/.local`, as the `install.sh` of
the archive does. Run it again after changes to update. Options (environment variables):

- `PREFIX=<folder>`: install below another folder than `~/.local`.
- `KEEP_SYMBOLS=1`: as for the release script.

## First start

Without a vault, Notes Vault shows the vault screen. Create a vault or open a folder you already
have: [Create a vault](create-a-vault.md).

To look around first, choose **Help → Open Sandbox Vault**. It opens a sample vault in the
temporary folder of your system, with notes, a canvas and two bases to try things on.

## Command line

```sh
notes-vault                        # the window, with the vault that was open last
notes-vault "notesvault://open?vault=My%20Notes&file=Plan"   # follow a NotesVault URL
notes-vault --tui [VAULT_DIR]      # the terminal app
notes-vault --version
```

See [NotesVault URL](../advanced/notesvault-url.md) for the links.
