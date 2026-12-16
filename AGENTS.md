This project must carry compatibility with Obsidian formats forward, so that it can interact with vaults managed by Obsidian without breaking it and can handle all data formats the same way.

- Be compact and concise in your communication.
- if you have questions for the user, actually stop and wait for the answer, using question toolings of the agent
- written code must follow Rust best practices
- keep proper separation of code to the different crates and keep UI and core code properly separated, using a command interface to hand over between those
- the command pallette must be always integrated, so if there is a command the user could execute directly, create an entry for the command pallette with the needed integrations for both TUI and GUI
- TUI and GUI should have feature parity, where this can't be achieved, document the gap in TUIGAP.md
- keep README.md current with regards to features and UI (this includes updating screenshots) so users can actually understand the apps base usage from it
- commit gate: whenever the user asks to commit, first format the sources with `cargo fmt --all` (the formatted files are part of the commit), then run `cargo clippy --workspace --all-targets --locked -- -D warnings`; commit only when it passes. The gate is for commits that change code (Rust sources, manifests, build scripts): a commit of Markdown or other documentation alone needs no clippy run. Clippy warnings are errors: fix the finding, don't silence it (an `#[allow]` only with the user's consent). Do not install git hooks for this.
- keep documentation in the docs/ folder and keep it updated on feature implementation and reference from README to the documentation instead of duplicating text
