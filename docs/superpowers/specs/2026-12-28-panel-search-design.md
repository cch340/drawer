# Drawer's panel finds everything: design

Date: 2026-12-28
Status: approved, and built on the Mac and on Windows.

## Intent

Drawer's panel (⌃⇧D) searches only Drawer's own features. It should also open apps, find files, work out sums and search the web, so that it can take the place of Spotlight on the Mac, and later of Windows' search.

It isn't a copy of Raycast. There are no extensions and no store, and the list below is the whole scope.

Success means the owner puts the panel on ⌘Space and leaves it there.

## Decided with the owner

- Snippets and clips in the panel are each a switch in Settings, **off** at first. They have windows of their own, and showing everything would clutter the panel.
- Cover what Spotlight does, but for the parts under [Left out](#left-out).
- ⌃⇧D stays the default shortcut. Drawer guides whoever wants ⌘Space instead.
- The Mac first, then Windows.

## Scope

| | What |
|---|---|
| **First version** | Apps, files and folders with a preview, sums, unit conversions, web search, Drawer's features (as now), snippets and clips when switched on, the ⌘Space guide |
| **Next** | Currency, word definitions, contacts, pages of System Settings, the person's own short keywords, running Shortcuts, switching to an open window |

### Left out

- **Siri, and actions inside other apps.** They're Apple's own.
- **Searching emails and messages.** Drawer would need Full Disk Access, which opens nearly everything on the Mac to it.
- **Suggestions from the web while typing.** What's typed would leave the computer.

## What it shows

One list, best first, with what each thing is on the right ("App", "Documents"). The icon is the app's or the file's own.

| Order | Kind | From | At most | Return |
|---|---|---|---|---|
| 1 | Answer to a sum or conversion | It reads as one | 1 | Copies it |
| 2 | Apps and Drawer's features, ranked together | 1 letter | 8 | Opens or starts it |
| 3 | Snippets (when on) | 2 letters | 3 | Puts it in, as Find a Snippet does |
| 4 | Clips (when on) | 2 letters | 3 | Pastes it, as the history does |
| 5 | Files and folders | 2 letters | 6 | Opens it |
| 6 | Search the web for "…". For an address, Open github.com instead, right after 2 | 1 letter | 1 | Opens the browser |
| 7 | Search clips for "…" (Clipmark on, clips in the panel off). After the web, so that Return on words nothing matches still searches the web | 2 letters | 1 | Opens the history with that search |

- **Before anything is typed:** the features and apps used last. No files or clips, since someone may be watching the screen.
- **A tool's tiles** (Tab) stay as they are.
- **The marked row never moves by itself.** Files arrive a moment after the rest. They go in below what's there; if the person has already moved to a later row, that row stays marked.
- **Return never waits.** Apps and features are in memory, so `saf` and Return, typed fast, opens Safari.

New keys, besides today's:

| Key | Does |
|---|---|
| ⌘↩ | Shows the app or file in Finder |
| ⌘Y | Previews the file (Quick Look). Space does too, once ↑ or ↓ was used and until the next letter |

## Ranking

1. How it matches: the whole name, then the start of the name, the start of a word in it, the first letters of its words (`vsc`, Visual Studio Code), then a part of a word (from 3 letters, as now).
2. Among equals: how often and how lately it was chosen here. Those never chosen take turns, a feature then an app, or one kind would push the other out.

What was chosen is kept in `~/Library/Application Support/Drawer/panel.json`: the app, feature or file, how often, and when last, for the 200 used last. What was typed isn't kept. **Forget What I've Used** in Settings empties it. It isn't exported or synced. `Preferences.recentFeatures` moves into it.

## Where things come from

Measured on the owner's Mac (macOS 27.2.1) with throwaway programs.

### Apps

Read `/Applications`, `/System/Applications`, `/System/Library/CoreServices/Applications` and `~/Applications`, and the folders directly in them, then add Finder. 122 apps in 17 ms: at launch, and again in the background each time the panel opens.

- **Don't skip hidden files:** Safari is marked hidden in `/Applications`, and a reading that skips them misses it.
- **Not from the Spotlight index:** it has 400 apps, most of them helpers inside others, and no Safari.
- Take `.app` off the display name (it's there when Finder shows extensions). The file's own name finds the app too, for a Mac in another language.
- Icons take about 15 ms each: load them in the background and keep them.

### Files

Two steps, because asking the index for every name with two letters in it took 4.7 seconds.

1. **Files opened before.** Read once when the panel opens (194 files, 42 ms), then matched in memory from 2 letters.
2. **The index**, from 3 letters, 150 ms after the last key, off the main thread: names in the home folder with a word that starts with what was typed (`MDQuery`, `'…*'cdw`), at most 5,000. 30 to 560 ms, when the dates are asked for with the question. A lower limit is no faster and drops files.

- **Folders meant for programs are left out**, up to half of what's found here: anything hidden, `node_modules`, `build`, `target`, `Pods`, `DerivedData`, and `~/Library` **except** `Mobile Documents` (iCloud Drive) and `CloudStorage` (Dropbox, Google Drive, OneDrive).
- An answer to an earlier search is dropped.
- What the person excluded from Spotlight isn't found, since it isn't in the index.

### Sums and conversions

Both pure, and the same on both systems. The cases go in `shared/panel-cases.json`, which both apps' checks run, as with `shared/sync-cases.json`.

- **Sums:** `+ − × ÷ * / ^ ( ) √ %`, `15% of 85`, commas in numbers. A parser of our own, not `NSExpression`, which ends the app on text it can't read. Decimal arithmetic, so 0.1 + 0.2 is 0.3.
- **Not a sum:** a number alone, a date (`2026-12-28`), a phone number, anything not understood to the end. A wrong answer is worse than none.
- **Conversions:** `10 kg in lb`, `32f to c`. Length, weight, temperature, volume, area, speed, time and file sizes, with fixed factors.
- The copied answer has no commas, and Clipmark keeps it like any copy.

### The web

Google at first; DuckDuckGo or Bing in Settings. It opens the default browser. Drawer itself sends nothing.

## Privacy

- **Clips on, the panel hides as the history does.** It follows Clipmark's **Hide from screenshots and screen sharing** (`ClipmarkController.sharingType`). Today it's never hidden except while Screenmark records, which stays. Without this, a clip could show to everyone watching a shared screen.
- **It works on macOS 27.2.1.** There are reports that newer systems ignore `sharingType = .none`, so it was tried: a window with it was missing from a ScreenCaptureKit screenshot, a ScreenCaptureKit stream and `screencapture`; the same window without it was in all three.
- **Snippets don't hide it.** The Snippets window shows in captures too.
- The clips' switch is off and gray while Clipmark is off.
- Clips an app marked private are never in the history, so they can't be here.

## Settings

**General › Drawer's panel** (General then has to scroll, as Clipmark and Shortcuts do):

| Setting | At first |
|---|---|
| Files and folders | On |
| Snippets | Off |
| Clips, with "Stays hidden from screen sharing, as set in Clipmark" (or that it doesn't) | Off |
| Search the web with | Google |
| Forget What I've Used | |

They're exported and synced, each under a name of its own in `TransferFile.Settings` (`webSearch`, …), so a version that doesn't know one leaves it alone.

## The ⌘Space guide

**Settings › Shortcuts**, under Open Drawer: **Use ⌘Space…** opens a sheet with three steps.

1. **Free it from Spotlight.** A button opens System Settings' Keyboard page, and the sheet says which switch to turn off. It looks once a second whether Spotlight still has it (`AppleSymbolicHotKeys` 64; missing means on) and ticks the step by itself. If it's off already, as on the owner's Mac, the step starts ticked.
2. **Try it.** Drawer listens for ⌘Space while the sheet is open. The step is ticked when it arrives.
3. **Use ⌘Space.** Only now does the shortcut change. **Back to ⌃⇧D** undoes it, and says how to give ⌘Space back to Spotlight.

**Another launcher may have ⌘Space too**, and macOS doesn't say so: a second program asking for a taken shortcut is allowed it, and both open. So step 2 says "If something else opened as well, take ⌘Space away from it first", and names Raycast, Alfred or LaunchBar when it's running. (For the same reason, the "Another app is already using…" warning in Settings › Shortcuts hardly ever shows. That isn't part of this.)

## How it's built

New files in `macos/Sources/Drawer/Panel/`; `Launcher.swift` moves there.

| File | Does | Pure |
|---|---|---|
| `PanelItem.swift` | One row: a feature, app, file, answer, snippet, clip or web search | Yes |
| `PanelRanking.swift` | How well it matches, the order, how many of each | Yes |
| `Sum.swift`, `Units.swift`, `WebSearch.swift` | What's typed → an answer, an address, or nothing | Yes |
| `AppList.swift` | The apps, and their icons | |
| `FileSearch.swift` | The two steps; which folders are left out (that rule is pure) | |
| `PanelUse.swift` | What was chosen, how often and when | |
| `SpaceGuide.swift` | The ⌘Space sheet | |

- `Launcher.entries` stays the list of Drawer's features, so adding a feature stays one line.
- `LauncherModel` gets its rows from the parts above instead of a fixed list.
- **Kept as they are:** Return acts when it's let go, and the app behind has the keys back before anything that works on it (features, snippets, clips). Opening an app, a file or the browser doesn't give them back first.
- Snippets and clips use what's there: `TypemarkController.use` and `ClipmarkController.paste` (both private now). So blanks still get their form, and Accessibility is asked for in the same way.

### Order of work

Each is a pull request that works by itself:

1. Apps, sums, conversions, web search and ranking.
2. Files and the preview.
3. Snippets and clips, their switches, and hiding.
4. The ⌘Space guide.

They're released together, since nobody can leave Spotlight without files. Then Windows.

### Checks

- `--debug-launcher-checks` grows: ranking, the shared cases, which folders are left out, the marked row staying put. It's in GitHub's checks already.
- `--debug-launcher` lists sample apps, files, snippets and clips. Nothing of the person's shows unless `--real` is given.
- `--debug-file-search rea` prints counts and times, no names.
- `--debug-space-guide spotlight|free|tried|on [--other Raycast]` shows the sheet in that state and changes nothing.

By hand, with the real app: `saf` and Return typed fast; a preview over a full screen app; a shared screen with clips on; ⌘Space with Raycast running.

## To find out first

1. **Does Drawer find files in Desktop, Documents and Downloads without a permission?** No, and macOS doesn't say so. A signed test app found 0 of 2,721 files in Documents, and 3 of 194 opened before. Allowed each folder in macOS's own question, it found them all at once. So the panel offers that until it's been asked, and Settings shows the answer. Full Disk Access isn't needed.
2. **Can Quick Look open over a panel that never activates Drawer?** Its own panel belongs to the app in front, so the preview is a pane beside the list (`QLPreviewView`). That works.
3. **What Spotlight's switch is called** in System Settings, and whether Drawer sees it change while it runs. Show Spotlight search, under Keyboard › Keyboard Shortcuts… › Spotlight, on macOS 27 (from macOS's own files; older versions not looked at). A program that's running sees such a change within its next look, tried with made-up settings.

## Windows

The same list, order, ranking and shared cases.

**Apps** come from the Start menu's list (`shell:AppsFolder`), Store apps included. On the owner's PC it had 231 entries; 197 are left without links, help pages and uninstallers, read in 0.3 s. Icons take about 30 ms each. Explorer opens what's chosen, so that nothing gets `uiAccess` from Drawer.

**Files** come from Windows' own search index, asked in SQL for names in which a word starts with what's typed. On the owner's PC three letters took 30 to 150 ms, and found up to 920 files. There's no permission to ask for. It looks wherever the person has Windows index (their own folder at first), not only in the home folder. Those opened before are the shortcuts in File Explorer's `Recent` folder. The preview is drawn by Drawer: File Explorer's picture of a file, the start of a text, or the names in a folder. Windows has preview handlers, as Quick Look has generators, but they're windows of other programs that don't fit in a panel drawn with egui.

**Snippets and clips** follow the Mac's rules. The panel is hidden with `set_excluded`, as Clipmark's history is.

**Win+S** is a switch beside Clipmark's **Win+V**, and freed the same way (`DisabledHotkeys`, `winkeys.rs`): File Explorer has to restart, or the person has to sign in again.
