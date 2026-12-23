# Typemark

Text replacement for Windows, inside Drawer. Type an abbreviation in any app (`;addr`) and Typemark replaces it with its text (your address). The Mac app has a Typemark too, without suggestions and pictures (see [docs/modules/typemark.md](../../../docs/modules/typemark.md)); `snippets.json` is the same on both.

## Using it

Open **Edit Snippets…** from the tray menu's Typemark submenu (or Settings › Typemark). The window has two panes:

- **Left:** a search box, a chip for each group (All, Examples, + Group), **New snippet**, and the snippets, each with a Copy button while the mouse is over it. Right-click a group's chip to edit or delete it.
- **Right:** the chosen snippet, with these parts:
  - **Copy**: puts its text on the clipboard
  - **Abbreviation** (optional)
  - **Expands to**, with **Insert** buttons for the variables
  - **Expands**: as in Settings, or this snippet's own choice
  - **Group**
  - **Types now**: what it would type right now
  - **Delete snippet**

  A group shows its name, whether its snippets expand, and the apps it's limited to.
- **Try it** at the bottom: a box to type abbreviations into and see them expand. Every snippet that's on expands here, even one in a group limited to other apps.

Changes are saved as you type.

**Without an abbreviation** a snippet never expands: it's kept, to use with **Copy** or the search. Copy works on every snippet. It fills in the date, the clipboard and so on, asks for the blanks first if there are any, and keeps formatting and pictures. It's an ordinary copy, so Clipmark keeps it too.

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
| `{ask:Name}` | A blank you fill in each time: a small form asks for it before the text goes in. `{ask:Name=Sir}` starts with a value, `{ask:Status=Open\|Closed}` is a drop-down of choices. A name used again is the same blank, asked once (names ignore case). |
| `{if:Name}…{else}…{end}` | The first part when the blank `Name` isn't empty, otherwise the part after `{else}` (which can be left out). `{if:Status=late}` and `{if:Status!=late}` compare it, in any case. Blocks can be inside each other. |
| `{snippet:;sig}` | Another snippet's text, by its abbreviation. Its blanks are asked too. At most 5 deep. |
| `{match:1}` | In a pattern snippet: what the pattern's first `( )` caught. `{match:0}` is all of it. |
| `{image:C:\Pictures\logo.png}` | A picture. Alone in a snippet it's pasted as a picture (chat apps take that); in other text it goes in as formatted text. |
| `{{`, `}}` | A brace |

**Formatted text.** Switch on **Formatted text (Markdown)** on a snippet, and its text is pasted with formatting where the app takes it (Word, Outlook, Gmail, most editors), and as plain text elsewhere: `**bold**`, `*italic*`, `~~struck~~`, `` `code` ``, `[a link](https://example.com)`, `# ` headings, `- ` and `1. ` lists, and blank lines between paragraphs.

**Patterns.** Switch on **The abbreviation is a pattern**, and the abbreviation is a regular expression matched against what was just typed. For example, `#(\d+)` with the text `https://tracker.example.com/ticket/{match:1}` turns `#123 ` into a link to ticket 123. A pattern ends at the same place as an abbreviation (after a space, or right away) and, after a space, starts a word. Case counts unless the pattern starts with `(?i)`.

**Search.** Set a shortcut in Settings › Shortcuts › Typemark › Search snippets. It opens a search box over every snippet that's on: type part of an abbreviation or of the text, choose with ↑↓, and Enter puts it into the app you were in (through the form if it has blanks).

**Import and export.** In the Snippets window, **More**:
- **Import from Beeftext** (shown when Beeftext's `comboList.json` is in `%LOCALAPPDATA%\beeftext.org\Beeftext`): its snippets and groups, with its variables turned into Typemark's (`#{clipboard}`, `#{date}`, `#{time}`, `#{dateTime:…}`, `#{cursor}`, `#{combo:…}`, `#{input:…}`). Snippets that are off in Beeftext come in a group that's off.
- **Import a file…**: a Beeftext `.json`, an Espanso match file (`.yml`: `trigger`/`triggers`, `replace` or `form`, `$|$`, and clipboard, date and form variables), or a `.csv` of abbreviation, text and group.
- **Export as CSV…**: every snippet, as abbreviation, text and group.

An abbreviation that's already used (in any case) is left out of an import, and the window says how many. So is a snippet without an abbreviation whose text is already here.

**From Clipmark.** A text clip in Clipmark's history has **Save as snippet**: it becomes a snippet in the group "From Clipmark", and the Snippets window opens on it to give it an abbreviation.

**Suggestions** (Settings › Typemark › Suggest snippets, off by default). Typemark notices sentences of three words or more that you finish (with Enter, Tab, `.`, `!` or `?`) and counts them. One typed three times appears under **Suggestions** in the Snippets window, with **Make a snippet** and **Dismiss**. The counts are kept in memory only: never written to a file or the log, forgotten when Drawer quits or the setting is switched off, and never taken from excluded apps, Drawer's own windows, or a sentence in which an abbreviation expanded.

**Groups** collect snippets. A group can be switched off, or limited to some apps (file names, one per line: `OUTLOOK.EXE`).

**Pausing.**
- **Pause Snippets** in the tray menu's Typemark submenu.
- The **Expand snippets** switch in Settings.
- A shortcut, once you set one (Settings › Shortcuts › Typemark).

While paused, the keyboard isn't watched at all.

## How it works

- **Watching:** a thread watches the keyboard with a low-level hook (`drawer_win::typing`). It turns each key into the character the app's keyboard layout makes, and keeps the last 64.
  - Arrows, a mouse click, another window, a shortcut, or an input method composing (Chinese, Japanese, Korean) start it over.
  - Backspace removes the last character.
  - When the characters end with an abbreviation, the watcher holds that last key back and tells the app.
- **Expanding:** the app deletes the abbreviation with Backspace, then types the text as characters.
  - Text with line breaks, or over 200 characters, is pasted instead, because Enter would send a chat message. That paste carries Clipmark's marker, so it doesn't join the clipboard history. What was on the clipboard is put back 0.6 s later, unless something new was copied meanwhile. A copy an app marked private (a password from a password manager) isn't put back: the clipboard is left empty, so the manager can still clear it and no clipboard history keeps it.
  - Then it types the space or punctuation that ended the abbreviation, and moves the cursor back for `{cursor}`.
- **Fill-in form:** a snippet with blanks (`{ask:…}`) first opens a small form next to the text cursor (in the middle of the screen when the app doesn't show where its cursor is), with a box or drop-down per blank and a preview. Enter (or Insert) closes it, gives the focus back to the app the abbreviation was typed in, and expands it there 0.15 s later with the values. Esc (or Cancel) goes back and leaves the abbreviation as typed. Clicking another window while the form is open cancels it, without going back.
- **Formatted text and pictures** (`src/rich.rs`) are always pasted: the Markdown as HTML (the clipboard's "HTML Format") with a plain-text copy, or a picture alone as a picture. `{cursor}` is found again in the plain text.
- **Search popup:** the app in front is noted when the shortcut is pressed; Enter gives it the focus back and the snippet goes in 0.15 s later (or the form opens first).
- **Never expands:**
  - in a password field (checked through UI Automation just before expanding)
  - in the apps listed under Settings › Typemark (password managers by default)
  - in apps running as administrator: Windows keeps other apps from typing into them
- **Log:** `%APPDATA%\Typemark\typemark.log` notes when the keyboard watcher starts and stops, which app keys go to (with how many came as characters and as resets), and each abbreviation found and what became of it. Never what you type. Settings › Typemark says whether the watcher is running.
- **Storage:** the snippets are plain JSON in `%APPDATA%\Typemark\snippets.json`, easy to back up or sync. Settings are in `settings.json` next to it. A file that can't be read is renamed to `.bad` rather than lost. Don't keep passwords in snippets.

Source: `src/matcher.rs` (finding an abbreviation or pattern, capitals), `src/render.rs` (variables, blanks, `{if}`, snippets inside snippets), `src/rich.rs` (Markdown, pictures), `src/library.rs` (groups, snippets, the file), `src/import.rs` (Beeftext, Espanso, CSV), `src/engine.rs` (the watcher's side, sentences for suggestions), `src/app.rs` (expanding, pasting, pausing, suggestions), `src/manager.rs` (the Snippets window), `src/form.rs` (the fill-in form), `src/search.rs` (the search popup).

## Checking it

- `cargo test -p typemark --lib`.
- `Drawer.exe --debug-expand "Today ;date, ;Thanks ok" [--immediately]`: feeds the text to the matcher one character at a time, as the watcher would, over the example snippets. It prints each expansion and the text as it would read. It doesn't watch the keyboard or type anything.
- `Drawer.exe --debug-form ;reply --grab-to out.png --show-in-captures --quit-after 4`: the fill-in form for the `;reply` example. Pressing Enter or Esc in it prints `FORM ;reply {values}` or `FORM ;reply cancelled`; nothing is typed.
- `Drawer.exe --debug-search --grab-to out.png --show-in-captures --quit-after 4`: the search popup over the example snippets. Enter or Esc prints `PICKED ;abbreviation` or `PICKED nothing`; nothing is typed.
- `Drawer.exe --debug-snippets [--select ;thanks | suggestions | kept] [--theme dark] --grab-to out.png --show-in-captures --quit-after 4`: the Snippets window over the example snippets, in a temporary folder. `kept` adds one with emoji and no abbreviation. Copy prints `COPIED id` and leaves the clipboard alone.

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
- [ ] `;reply ` in Notepad: the form opens by the cursor with Name empty and Status on "on its way". Typing a name, Tab, an order number, Enter: Notepad has the focus again and the filled-in text replaces `;reply`. Esc instead leaves `;reply ` as typed. Clicking another window while the form is open closes it and types nothing.
- [ ] The same in a browser text box (no Windows caret): the form opens in the middle of the screen.
- [ ] Search: set a shortcut, press it in Notepad, type `than`, Enter: the `;thanks` text goes into Notepad. Esc goes back to Notepad and types nothing. `;reply` chosen there opens the form first.
- [ ] A formatted snippet (`**Hi** [site](https://example.com)`) in Word or Outlook comes in bold with a link; in Notepad as `Hi site (https://example.com)`.
- [ ] A snippet that's only `{image:C:\path\picture.png}` pastes the picture in WhatsApp or Telegram.
- [ ] A snippet without an abbreviation: Copy (in the list, and by the text) says Copied, and pasting in WhatsApp gives the text with its emoji. One with `{ask:Name}` opens the form first; Enter copies, Esc copies nothing.
- [ ] A pattern snippet `#(\d+)` → `ticket {match:1}`: `#42 ` becomes `ticket 42 `; `x#42 ` doesn't expand.
- [ ] `{snippet:;sig}` puts the other snippet's text in, and its blanks are asked.
- [ ] More › Import from Beeftext: Beeftext's groups and snippets appear, ones you already have are left out, and the window says how many came in.
- [ ] More › Export as CSV, then Import a file… of that CSV: everything is left out (already there).
- [ ] Clipmark: a text clip's Save as snippet opens the Snippets window on a new snippet in "From Clipmark", with the abbreviation box ready. With Typemark off, the button isn't there.
- [ ] Suggest snippets on: type the same sentence three times (ending with Enter) in Notepad; it appears under Suggestions. Make a snippet opens it; Dismiss removes it. Switching the setting off clears the list.
- [ ] The edited snippets are in `%APPDATA%\Typemark\snippets.json` after Drawer quits.
