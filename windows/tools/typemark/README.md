# Typemark

Text replacement for Windows, inside Drawer. Type an abbreviation in any app (`;addr`) and Typemark replaces it with its text (your address). It's Windows only: macOS has text replacement of its own (System Settings › Keyboard › Text Replacements).

## Using it

Open **Edit Snippets…** from the tray menu (or Settings › Typemark). The window has two panes:

- **Left:** a search box, a chip for each group (All, Examples, + Group), **New snippet**, and the snippets. Right-click a group's chip to edit or delete it.
- **Right:** the chosen snippet, with these parts:
  - **Abbreviation**
  - **Expands to**, with **Insert** buttons for the variables
  - **Expands**: as in Settings, or this snippet's own choice
  - **Group**
  - **Types now**: what it would type right now
  - **Delete snippet**

  A group shows its name, whether its snippets expand, and the apps it's limited to.
- **Try it** at the bottom: a box to type abbreviations into and see them expand. Every snippet that's on expands here, even one in a group limited to other apps.

Changes are saved as you type.

**When a snippet expands** (Settings › Typemark, and per snippet):

- **After a space, Enter or punctuation** (the default): the abbreviation must be a whole word, and expands when it's finished. The space or punctuation you typed stays after the text. An abbreviation that's also a word, or the start of a longer one, is safe this way.
- **Right away**: as soon as its last character is typed, anywhere, even inside a word (like Beeftext).

**Capitals.** An abbreviation in lowercase matches any case, and the text follows what you typed:
- `;addr` types the text as written.
- `;Addr` starts it with a capital.
- `;ADDR` types it all in capitals.

An abbreviation with capitals of its own (`ID`) must be typed exactly.

**Variables** in the text:

| Variable | Types |
|---|---|
| `{date}`, `{time}` | Now, in Windows' short date and time formats (Settings › Time & language › Region) |
| `{date:dd MMM yyyy}`, `{time:HH:mm}` | Now, in a format of your own. Windows' letters: `d dd ddd dddd`, `M MM MMM MMMM`, `yy yyyy`, `h hh H HH`, `mm`, `ss`, `tt` (AM/PM); text in single quotes is kept |
| `{clipboard}` | The text on the clipboard |
| `{cursor}` | Nothing: the text cursor is left here afterwards |
| `{{`, `}}` | A brace |

**Groups** collect snippets. A group can be switched off, or limited to some apps (file names, one per line: `OUTLOOK.EXE`).

**Pausing.**
- **Pause Snippets** in the tray menu.
- The **Expand snippets** switch in Settings.
- A shortcut, once you set one (Settings › Shortcuts › Typemark).

While paused, the keyboard isn't watched at all.

## How it works

- **Watching:** a thread watches the keyboard with a low-level hook (`drawer_win::typing`). It turns each key into the character the app's keyboard layout makes, and keeps the last 64.
  - Arrows, a mouse click, another window, a shortcut, or an input method composing (Chinese, Japanese, Korean) start it over.
  - Backspace removes the last character.
  - When the characters end with an abbreviation, the watcher holds that last key back and tells the app.
- **Expanding:** the app deletes the abbreviation with Backspace, then types the text as characters.
  - Text with line breaks, or over 200 characters, is pasted instead, because Enter would send a chat message. That paste carries Clipmark's marker, so it doesn't join the clipboard history. What was on the clipboard is put back 0.6 s later.
  - Then it types the space or punctuation that ended the abbreviation, and moves the cursor back for `{cursor}`.
- **Never expands:**
  - in a password field (checked through UI Automation just before expanding)
  - in the apps listed under Settings › Typemark (password managers by default)
  - in apps running as administrator: Windows keeps other apps from typing into them
- **Log:** `%APPDATA%\Typemark\typemark.log` notes when the keyboard watcher starts and stops, which app keys go to (with how many came as characters and as resets), and each abbreviation found and what became of it. Never what you type. Settings › Typemark says whether the watcher is running.
- **Storage:** the snippets are plain JSON in `%APPDATA%\Typemark\snippets.json`, easy to back up or sync. Settings are in `settings.json` next to it. A file that can't be read is renamed to `.bad` rather than lost. Don't keep passwords in snippets.

Source: `src/matcher.rs` (finding an abbreviation, capitals), `src/render.rs` (variables), `src/library.rs` (groups, snippets, the file), `src/engine.rs` (the watcher's side), `src/app.rs` (expanding, pasting, pausing), `src/manager.rs` (the Snippets window).

## Checking it

- `cargo test -p typemark --lib`.
- `Drawer.exe --debug-expand "Today ;date, ;Thanks ok" [--immediately]`: feeds the text to the matcher one character at a time, as the watcher would, over the example snippets. It prints each expansion and the text as it would read. It doesn't watch the keyboard or type anything.
- `Drawer.exe --debug-snippets [--select ;thanks] [--theme dark] --grab-to out.png --show-in-captures --quit-after 4`: the Snippets window over the example snippets, in a temporary folder.

The real keyboard hook types into whatever app has the focus, so like the real app it must not run in an unattended session.

## Checklist (at the keyboard)

- [ ] In Notepad, `;date ` types today's date followed by the space; `;shrug.` types ¯\\\_(ツ)\_/¯ followed by the full stop.
- [ ] `;Thanks ` in an email: the text is pasted (it has line breaks), the cursor waits after "message.", and the clipboard holds what it held before. Clipmark's history doesn't gain the snippet.
- [ ] In Teams or WhatsApp, a snippet with line breaks doesn't send the message early.
- [ ] Right away (Settings › Typemark): `;shrug` expands without a space.
- [ ] Typing `;dat`, Backspace, `te `: it expands. Typing `;da`, clicking elsewhere in the text, then `te `: it doesn't.
- [ ] A password field (a browser login page, Windows' own sign-in boxes): `;date ` stays as typed.
- [ ] An app listed in Settings › Typemark: nothing expands there.
- [ ] Pause Snippets in the tray: nothing expands; resume, and it works again. The same with a pause shortcut set in Settings › Shortcuts.
- [ ] A group limited to `notepad.exe`: its snippets expand in Notepad only.
- [ ] Microsoft Pinyin: typing Chinese doesn't trigger anything, and abbreviations work again after switching back to English.
- [ ] An accent typed with a dead key (US-International `'` then `e` gives é) still works while Typemark runs.
- [ ] Beeftext running at the same time: if both have the same abbreviation, both expand. Turn one off.
- [ ] The edited snippets are in `%APPDATA%\Typemark\snippets.json` after Drawer quits.
