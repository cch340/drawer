# Typemark

**Files:** `Typemark/*.swift`

Snippets: type an abbreviation in any app and it becomes its text. A port of the Windows app's Typemark (`windows/tools/typemark/`), off until it's switched on in Settings › General (a new install's welcome window has it on).

## What it's for, next to macOS's own

macOS has text replacement (System Settings › Keyboard › Text Replacements): fixed plain text, in apps that use the system's text fields. Typemark covers the rest: every app, dates and other variables, blanks to fill in, formatted text, patterns, per-app groups, and a search. It imports macOS's list, so one list can do.

Of the Windows version, the Mac's leaves out:

| Left out | Why |
|---|---|
| Suggestions (sentences typed often) | It would have to remember what's typed, against the promise that nothing is kept |
| `{image:…}` | Clipmark's pinned clips paste pictures. The text is typed as written |
| Import from Beeftext and Espanso | Beeftext is Windows only. A `snippets.json` from Drawer on Windows, or a CSV, brings those over |
| The log file | Settings and the Snippets window show the status |

## Files

| File | Does |
|---|---|
| `SnippetLibrary.swift` | Groups and snippets, and their file |
| `SnippetMatcher.swift` | Finding an abbreviation (`SnippetMatcher`), and what's been typed so far (`TypingState`). Pure |
| `SnippetRenderer.swift` | The variables, the same as on Windows |
| `SnippetFormatting.swift` | Markdown to HTML, RTF and plain text |
| `SnippetImport.swift` | macOS replacements, `.plist`, `snippets.json`, CSV |
| `KeyWatcher.swift` | The event tap, and typing for the person (`Typist`) |
| `TypemarkController.swift` | Expanding, pasting, permission, the windows |
| `SnippetsWindow.swift`, `SnippetPanels.swift` | The Snippets window; the fill-in form and the search |
| `TypemarkSettings.swift` | `typemark.paused`, `typemark.expand`, `typemark.excludedApps` in UserDefaults |

The snippets are in `~/Library/Application Support/Drawer/Typemark/snippets.json`, in the Windows app's format. A file that can't be understood is set aside as `snippets-unreadable-….json`; one that can't be read stops Typemark rather than being overwritten.

**A snippet without an abbreviation** is one to keep and copy: it's never expanded, the search finds it, and nothing warns about it. Every snippet has a Copy button, in the list when pointed at and by the text (`TypemarkController.copySnippet`). It asks for the blanks first, and the copy carries the formatting. Unlike a paste, Clipmark keeps it. `SnippetImport.identity` tells two of them apart by their text when importing.

## Watching the keyboard

- **An active event tap** (`CGEvent.tapCreate`, `.defaultTap`), which needs Accessibility, the permission Clipmark's paste already uses. It has to be active, not listen-only, so it can hold back the key that finishes an abbreviation: a Return would otherwise send a chat message before the text is in.
- **On its own thread.** Every key in every app waits for the callback, so it must never wait for the main thread. Patterns get 20 ms per key (`NSRegularExpression` can backtrack for ages; Rust's can't).
- **`TypingState`** keeps the last 64 characters. A click, an arrow, a shortcut or another app starts it over.
- **Suspended** while Typemark's own windows have the keys, while a shortcut is recorded, and while the input source is an input method (Pinyin, Kotoeri), whose keys aren't the text they make.
- **Password fields:** macOS turns on secure input, and no tap sees those keys. An app can leave it on (Terminal's Secure Keyboard Entry); the status says so.
- **Permission** comes and goes without a notification, so a timer looks every 2 s while Typemark is on. If it's taken away the tap is stopped, not re-enabled: an active tap without permission can stall the keyboard.

## Expanding

1. Check that the same app is in front and the field isn't protected; otherwise give the held key back.
2. Ask for the blanks, if any. A snippet chosen in the search, or in Drawer's panel (`putIn`), gets here too. The form and the search are non-activating panels ([`FloatingPanel`](shared-ui.md)), so the app stays in front and only needs a moment (`refocus`) to take the keys back.
3. Delete the abbreviation with Backspace, then type the text (Unicode events, no keyboard layout involved), or **paste** it when it has line breaks or tabs, is over 200 characters, or is formatted.
4. Send the held key, and move back to `{cursor}`. After a paste this waits 150 ms: web-based apps take ⌘V from the menu, so a Return right behind it could be read first.

A paste carries `ClipboardIO.ownMarker` (Clipmark skips it) and `org.nspasteboard.TransientType` (other clipboard managers do). What was on the clipboard, in every type, is put back 0.6 s later unless something new was copied. A copy marked private (`ClipboardIO.privateMarkers`) isn't put back, and the clipboard is left empty: password managers wipe what they copied only while the clipboard hasn't changed, so a password put back would stay.

Every posted event carries `ClipmarkController.ownEventMark`, so neither the watcher nor paste in order takes it for the person's typing.

## Checking changes

- `--debug-typemark-checks`: everything above that's pure, plus how key events are read.
- `--debug-expand "Today ;date, ok" [--immediately]`: what a text would read as.
- `--debug-snippets [--select ";reply"|kept]`, `--debug-form ";reply"`, `--debug-search`, `--debug-settings 4`.

None of them watches the keyboard, types or saves. The rest has to be tried at the keyboard, with the real app:

- [ ] Switching Typemark on without Accessibility shows Drawer's dialog; once allowed, the status turns to On within 2 s.
- [ ] TextEdit and a web-based app (Slack, VS Code): `;date ` types the date and the space; `;shrug.` ends with the full stop.
- [ ] `;thanks ` pastes, the cursor waits after "message. ", and the clipboard and Clipmark's history are as before.
- [ ] In a chat app, `;thanks` then Return: the whole text is sent, not `;thanks`.
- [ ] `;reply ` opens the form; Return fills it in, Esc leaves `;reply ` as typed, a click elsewhere types nothing.
- [ ] A formatted snippet in Mail or Notes and in Gmail comes in bold, with its link.
- [ ] Copy on a snippet with blanks opens the form, then the filled-in text is on the clipboard.
- [ ] A password field: nothing expands. An excluded app: nothing expands.
- [ ] With Pinyin on, nothing expands; back in ABC, it does. Option-E then E still gives é.
- [ ] An abbreviation that's also in macOS's replacements expands once.
- [ ] Taking the Accessibility permission away while Typemark runs: typing goes on working.
