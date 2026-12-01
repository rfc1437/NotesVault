# Find and replace

Find text in the note that is open. To look through all notes, use
[Search](../features/search.md).

![The find bar with Replace](../images/find-and-replace.png)

## Find

1. Press `Ctrl+F`, or choose **Edit → Find**.
2. Type the text. All matches are highlighted and the bar shows which one you are at, as
   `1 of 3`.
3. `Enter` goes to the next match, `Shift+Enter` to the previous one. The arrows in the bar do
   the same.

`Esc` closes the bar.

## Replace

1. Press `Ctrl+H` (or `Ctrl+Alt+F`), or select **Replace** in the find bar.
2. Type the new text into **Replace with…**.
3. Select **Replace** for the current match or **Replace all** for every match.

## How it matches

- Upper and lower case make no difference.
- The text is searched as typed: there are no regular expressions and no whole-word option.
- The whole file is searched, its properties included.

In Source mode the current match is also selected in the editor.
