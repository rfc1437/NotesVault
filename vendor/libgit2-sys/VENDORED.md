# libgit2-sys, vendored and patched

This is [libgit2-sys](https://github.com/rust-lang/git2-rs) **0.18.8+1.9.7** (crates.io),
MIT or Apache-2.0 licensed (`LICENSE-MIT`, `LICENSE-APACHE`), with the source of libgit2
1.9.7 it ships (`libgit2/`, GPL-2.0 with linking exception, `libgit2/COPYING`). NotesVault's
git crate (`crates/notes-git`) uses it through `git2` and `[patch.crates-io]` in the
workspace's `Cargo.toml`; `git2` stays pinned to `=0.21.0` there. It is not a workspace
member (`exclude`).

The crate is kept as published, with three changes.

## What is changed

`build.rs`, where the HTTPS backend for Windows is chosen: `GIT_SCHANNEL` in place of
`GIT_WINHTTP` (marked "NotesVault"). libgit2 then speaks HTTP with its own client, as on
every other system, and uses Windows' Schannel for TLS (`USE_HTTPS=Schannel` in libgit2's
own CMake build, there since libgit2 1.7).

`lib.rs`: `GIT_REBASE_NO_OPERATION` is `usize::MAX` in place of the deprecated
`usize::max_value()` (marked "NotesVault"), the same value. A crate taken from a path is
compiled with its warnings shown, so every build of NotesVault warned about it.

`Cargo.toml` and `lib.rs`: no `openssl-sys` on Apple systems (marked "NotesVault"). The
crate asks for it on every unix and calls its `init`, though libgit2 is built there with
SecureTransport and CommonCrypto and uses no OpenSSL. On macOS that linked the OpenSSL of
Homebrew as a dylib, and the app started only on a Mac that had it installed.

## Why

With WinHTTP, libgit2 cannot sign in at a repository of a GitHub enterprise with managed
users: GitHub asks to sign in with
`WWW-Authenticate: Basic realm="GitHub" enterprise_hint="…" domain_hint="…"`, WinHTTP cannot
read that (`WinHttpQueryAuthSchemes` fails), and libgit2 ends the request with "failed to
parse supported auth schemes" before it asks for a sign-in. No token can be offered, kept or
not. This is [libgit2 issue 6624](https://github.com/libgit2/libgit2/issues/6624), open
since 2023; the Schannel build is what its maintainer names for it, and libgit2 means to
drop WinHTTP.

## What follows from it

- Certificates are checked against the Windows certificate store, as before.
- A proxy is no longer found by WinHTTP. libgit2's own client reads git's `http.proxy` and
  `https_proxy`; the proxy of the system is asked for by the app and handed to libgit2
  (`notes_core::proxy`, used in `crates/notes-git/src/net.rs`).

## Updating

Take the new crate from crates.io, apply the change to `build.rs` again (and the one to `lib.rs`, if the warning is still there),
the ones that keep `openssl-sys` away from Apple systems (`Cargo.toml`, `openssl_init` in
`lib.rs`; `otool -L` on the built program must name no library outside the system), and update
the version above and the pin of `git2`. Drop this copy once `libgit2-sys` chooses Schannel
itself or offers a switch for it.
