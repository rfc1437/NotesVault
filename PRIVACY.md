# Privacy

Notes Vault collects no data.

- There is no account, no analytics, no advertising and no tracking, and the app has no
  server of its own.
- Your notes are files in a folder on your device (on iPhone and iPad: the app's folder in
  the Files app). The app reads and writes them there and sends them nowhere.
- The only network traffic is git, and only if you set it up: clone, fetch, pull and push
  go to the remote whose address you enter, over https (on the desktop also over SSH).
- In a vault with a git remote, the app also fetches from that remote by itself, to show
  what waits there to be pulled: each time the vault is opened or switched to, then every
  5 minutes (the interval is a setting; after failures it waits longer, up to an hour).
  Nothing is sent but what a fetch sends. Switch it off with **Check the remote in the
  background** on the **Git** page of the settings (in the terminal: in the settings list).
  The iPhone and iPad app has no such switch yet.
- A sign-in you enter for a git remote is kept in the keychain of your device and is sent
  only to that remote.
- A link you open in a note is handed to your browser.

Questions: open an issue at <https://git.rfc1437.de/hugo/NotesVault/issues>.
