# Privacy

Notes Vault collects no data. There is no account, no analytics, no advertising and no
tracking, and the app has no server of its own: nothing is sent to its developer.

- [iPhone and iPad](#iphone-and-ipad)
- [Desktop: the window and the terminal](#desktop-the-window-and-the-terminal) (Linux,
  macOS, Windows)

## iPhone and iPad

The app for iPhone and iPad collects no data. It has no account, no analytics, no
advertising and no tracking, and no server of its own: nothing is sent to its developer.
It has no AI agent, no scripts and no web viewer.

**What stays on your device**

- Your notes are files in folders (vaults) in the app's folder, which the Files app shows.
  The app does not use iCloud.
- The app's settings and the snapshots of file recovery (earlier versions of your notes)
  are kept in the app's own data on the device.
- A sign-in you enter with **Sign in** for a git remote is kept in the Keychain of the
  device. A password or token written into the remote's address instead is kept in the
  vault's git settings (in its `.git` folder) until the address is replaced.
- The name and e-mail address of your git commits, asked for when none is set, are kept in
  the vault's git settings.

**What leaves your device, and when**

- **Git:** clone, fetch, pull and push go to the remote set in the vault, over https only:
  one you entered, or one already set in a vault you clone or copy in. In a vault with a
  remote, the app also fetches from it by itself, to show what waits there to be pulled:
  when the vault is opened, then every 5 minutes (after failures it waits longer, up to an
  hour). Nothing is sent but what a fetch sends; there is no switch for it yet. A push sends
  your commits, with the name and e-mail address in them. A sign-in is used only for https
  remotes on the host and port it was entered for, and can be limited to one vault.
- **Bases:** a map view is Apple's map (MapKit), which loads the map of the area shown
  from Apple. A card whose picture is a web address loads that picture from there.
- **Links:** a web link you tap opens in the system's browser. **Share** hands a file to
  the app you pick.

**Permissions.** The app asks for none: no access to your photo library, camera,
microphone, location or contacts. **Insert Photo…** uses the system's photo picker, so the
app gets only the photos you pick. **Insert Attachment…** uses the Files picker. Paste reads
the clipboard when you paste.

**Deleting your data.**

- **Delete** in the app moves a file to the vault's `.trash` folder, which the app does not
  show; it is not deleted for good. Deleting the whole vault folder in the Files app
  removes it. In a vault with git, what is in `.trash` is committed and pushed like any
  other file unless the vault's `.gitignore` leaves it out.
- The snapshots of a note older than the days set for them are removed when a new snapshot
  of that note is made. Those of a note or vault you deleted stay in the app's data.
  Deleting the app deletes its data and its folders: the vaults, the settings and the
  snapshots.
- A sign-in entered with **Sign in** is removed with **Forget** in the settings. One written
  into the remote's address goes when you set the remote to an address without it.
- What you pushed to a git remote stays there.

## Desktop: the window and the terminal

The same in the window and the terminal, unless said otherwise.

**What stays on your device**

- Your notes are files in folders you choose. The snapshots of
  [file recovery](docs/features/file-recovery.md) are copies of your notes, kept in the
  app's data folder. Those older than the days set for them are removed when a new snapshot
  of the same note is made; those of a note or vault you deleted stay until you delete them
  there.
- **Delete** moves a file to the vault's `.trash` folder; it is not deleted for good until
  you delete it there with your file manager. In a vault with git, what is in `.trash` is
  committed and pushed like any other file unless the vault's `.gitignore` leaves it out.
- Sign-ins entered with **Sign in** for a git remote, and the agent's API key, are kept in
  the system's password store (Keychain, Credential Manager, the Secret Service), and a
  sign-in is removed with **Forget**. **Linux only:** where there is no such store, they are
  kept in the app's settings file, which only your user can read. A password or token
  written into the remote's address is kept in the vault's git settings until the address
  is replaced.
- The name and e-mail address of your git commits come from git's settings; where none are
  set, the app asks and keeps them in the vault's git settings.
- The agent's sessions, with what its tools read and the pictures of web pages it was given,
  are kept in the app's data folder until you delete them.

**What leaves your device, and when.** Only for what you set up or open:

- **Git:** clone, fetch, pull and push go to the remote set in the vault, over https or SSH:
  one you entered, or one already set in a vault you clone or open. A push sends your
  commits, with the name and e-mail address in them. In a vault with a remote, the app also fetches from it by itself, to show what
  waits there to be pulled: each time the vault is opened or switched to, then every
  5 minutes (the interval is a setting; after failures it waits longer, up to an hour).
  Nothing is sent but what a fetch sends. Switch it off with **Check the remote in the
  background** on the **Git** page of the settings (in the terminal: in the settings list).
  A sign-in is used only for https remotes on the host and port it was entered for, and can
  be limited to one vault.
- **The agent**, if you set it up, talks to the endpoint you name:
  - To see whether the endpoint can be reached, the window asks it for its list of models
    when the agent's panel is opened. Once it could not be reached (there, or by a message
    in the window or the terminal), both ask again every 15 seconds until it answers. These
    checks send nothing of the vault.
  - Your messages, and what it reads of the vault for them, go there when you send a
    message. The older part of a conversation goes there to be summarised when it grows
    long, or when you run `/compact`. When you ask for a suggested commit message, the names
    of the changed files, excerpts of their changes and the beginning (at most 120
    characters) of each of up to ten earlier commit messages go there.
  - **Test connection** and **List models** send nothing of the vault.
- **The agent's web tools** (the window; on Linux also the terminal), with **Web access** switched on (off at
  first): what it searches for goes to the search engine, and the pages it opens are loaded
  from their sites; what comes back goes to the endpoint like a note it reads. With **The
  model reads pictures** switched on (off at first), the agent may also ask for a picture of
  a page it opens, which goes to the endpoint as well. It asks you
  first in every session, and for every address that neither you nor a result gave it.
  On macOS and Windows (where it is written, never built or run) the pages are loaded by
  the system's web view (WebKit, WebView2), in
  a view of the window that is never shown, one for every search and page and closed after:
  it sends none of your sign-ins or cookies, nor the web viewer's, and keeps nothing — no
  cookies, storage or cache on disk, no download; a page is granted no camera, microphone,
  place or notifications, and plays no sound (on macOS 11 and on Windows it may). Every address it goes to on the way is
  checked (on Windows not those of its frames); what a page loads by itself is not.
  On Linux the pages are loaded by Ladybird or Obscura, a browser you installed. For every search
  and page it is started unseen, with nothing stored, in an empty folder of its own, and
  ended after: none of your sign-ins or cookies are sent, and the browser keeps nothing.
  What the tools gave the agent stays in its session, like the rest. What the browser
  cannot be held to: a redirect on the way and what a page loads by itself are not checked
  (in Ladybird a page can reach addresses on your computer or network, as in any browser;
  Obscura refuses those by itself, except during a search with a search engine you added
  yourself); while Ladybird runs, its driver listens on a port of `127.0.0.1` without a
  password; Obscura runs a page's scripts without a sandbox, and its headers name Chrome
  beside its own honest name. Details: [the agent and the web](docs/features/agent.md#the-web).
- **The web viewer** (the window) loads the pages you open in it, in the system's web view
  on macOS and Windows; on Linux it loads nothing itself, and hands a page to your browser
  when you choose **Open in browser**. Text you type into it that is no address becomes a
  search with the search engine chosen in the agent's settings, sent when the page is
  loaded. The addresses of its open tabs, searches included, are kept in the app's
  settings and in saved workspaces.
- **Bases** (the window): a map view loads its map tiles from Esri's map server, or from
  the one the view names; a card whose picture is a web address loads that picture from
  there.
- **Links:** a web link you open in a note is handed to your browser (or, if you switched
  it on, opened in the web viewer). The terminal opens none: it shows the address.

Questions: open an issue at <https://git.rfc1437.de/hugo/NotesVault/issues>.
