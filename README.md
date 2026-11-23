# Notes Vault

A fast, local-first Markdown notes app in Rust (eframe/egui). A vault is a plain folder of `.md` files.

## Develop

```sh
cargo run              # start the app
cargo test             # unit tests
cargo run -- --screenshot shots/now.png   # render ~120 frames, save a PNG, exit
```

## Release (macOS)

```sh
packaging/release-macos.sh
```

Produces in `dist/`:

| Artifact | What it is |
| --- | --- |
| `NotesVault.app` | app bundle, id `de.rfc1437.notesvault`, icon, version from `Cargo.toml` |
| `NotesVault-<version>.dmg` | compressed disk image with the app and an Applications shortcut |

Options (environment variables):

- `SIGN_IDENTITY="Developer ID Application: … (TEAMID)"` — sign for distribution (default: ad-hoc, fine for this Mac).
- `NOTARY_PROFILE=<profile>` — notarize and staple the DMG (`xcrun notarytool store-credentials` first).
- `UNIVERSAL=1` — build for Apple silicon and Intel and merge (needs `rustup target add x86_64-apple-darwin aarch64-apple-darwin`).

The icon comes from `packaging/icon-source.png` (generated artwork); `python3 packaging/make_icon.py`
turns it into the rounded macOS icon `packaging/AppIcon.png` plus `AppIcon-512.png`, which is
built into the program so the Dock shows it while the app runs (needs Pillow).
