# Web viewer

The web viewer shows a web page in a tab, next to your notes.

## Open a page

1. Run **Open web viewer** from the command palette, or select it on a new tab.
2. Type an address into the field and press `Enter`. Text that is no address is searched for
   on the web (with DuckDuckGo).

**Open in browser** hands the page to the browser of your system. The **back** and **forward**
arrows of the tab step through the addresses you entered in it.

## Open links from notes in the app

By default a web link in a note opens in your browser. To open such links in a web viewer tab
instead, switch on **Settings → Files & links → Open web links in the app**.

## Where it works

| System | Web pages |
| --- | --- |
| macOS | shown in the tab |
| Windows | shown in the tab (uses WebView2) |
| Linux | not shown; the page opens in your browser |

Pages are shown in the main window only, not in a tab that was moved to
[a window of its own](../user-interface/tabs.md#windows). While a dialog, the command palette or
a menu is open, the page is hidden.

Web viewer tabs are restored with the other tabs and are part of
[workspaces](../user-interface/workspaces.md).
