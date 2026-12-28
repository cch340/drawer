# Mac and Windows: what each has

The two apps share behaviour, not code, so a feature or fix reaches one of them first. This page says where each stands. It covers what the person using Drawer sees; how things work is in [modules](modules/README.md) (Mac) and [windows/README.md](../windows/README.md).

**Keep it true.** Whenever something is added, changed or fixed in either app, in the same change:

1. Update its row under [Features](#features).
2. Add a line at the top of the [Log](#log).
3. If the other app needs it too, add it to [Still to do](#still-to-do). For a fix, look in the other app's code for the same bug first.

A Claude Code hook (`.claude/hooks/platform-doc.sh`) asks for this when app code changed and this page didn't.

## Still to do

- Nothing for now.

Not checked yet: the Logi Options+ plugin on Windows. Drawer's panel on Windows putting snippets and clips into apps, and opening with Win+S. The welcome window on a real first install, on either system. Compress a Video and the editor on the Mac with a video from a real iPhone (made-up ones, filmed upright and in HDR, are right).

Ideas for new tools are in [backlog.md](backlog.md).

## Features

**Same** means it behaves alike, apart from Ctrl for ⌘ and each system's own look. **By design** means the difference is meant to stay.

### Drawer

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| One app, one icon, one Settings window, tools switched on and off | Yes | Yes | Same |
| Menu with a submenu and icon for each tool | Yes | Yes | Same (the tray menu on Windows) |
| A panel to search and start every feature, from one shortcut or by opening Drawer again | Yes | Yes | Same, with Tilemark's layouts in it on the Mac. ⌃⇧D, Ctrl+Shift+D on Windows. On the Mac it doesn't show when Drawer starts by hand, only once it runs |
| The panel opens apps, works out sums and conversions, and searches the web | Yes | Yes | Same. What's used most comes first. The web search engine is in Settings › General. ⌘↩ or Ctrl+Enter shows an app in its folder |
| The panel finds files and folders, and previews them | Yes | Yes | Its switch is in Settings › General. ⌘Y on the Mac, with Quick Look, in the home folder. Ctrl+Y on Windows, with File Explorer's picture, a text's start or a folder's names, wherever Windows' own search looks |
| The panel finds snippets and clips, each when switched on | Yes | Yes | Off at first. At most 3 of each. With clips it's hidden from captures as the history is; with clips off, a row opens the history with that search |
| Open the panel with the system's own search keys | Yes | Yes | Settings › Shortcuts: a guide for ⌘Space, in place of Spotlight, on the Mac; a switch for Win+S on Windows, which takes a restart of File Explorer, as Win+V does. ⌃⇧D and Ctrl+Shift+D stay the default |
| A welcome window the first time Drawer opens: set up as new, sync with your other devices or import a file, choose the tools, permissions, Open at login and updates | Yes | Yes | Same. Only for a new install, not after an update. Every tool is on in it, also the Mac's Typemark and Tilemark, which stay off for people who had Drawer already. Clipmark and Typemark start once it's done or closed. The Mac's permissions page has Screen Recording and Accessibility, only those the chosen tools need |
| Appearance: light, dark, accent color | Yes | Yes | Same |
| Open at login | Yes | Yes | Same |
| Shortcuts you can record, with clash warnings | Yes | Yes | Tilemark's are in its own tab on the Mac |
| Export and import settings, snippets and clips (`.drawer` file) | Yes | Yes | Same file, either way between them. Shortcuts, app lists and the save folder stay on their own system |
| Sync snippets and settings through Google Drive (Settings › Sync) | Yes | Yes | Same, from 1.5.0. No clips. Shortcuts and app lists sync only between PCs, or between Macs |
| Permissions list in Settings | Yes | Yes | Mac: Screen Recording and Accessibility, each turned on in System Settings (macOS asks for the microphone and camera when Screenmark first uses them). Windows: one, "Work over administrator apps" (Task Manager and other apps run as administrator), which installs Drawer in Program Files as an accessibility app (`uiAccess`) |
| "Permissions Needed…" in the menu | Yes | No | By design: nothing on Windows stops working without the permission |
| Updates itself | Yes | Yes | From a release; a copy built from source doesn't. Only updates signed with our key are accepted. Windows: asks for an administrator when Drawer is in Program Files |
| Installer | Yes (`.dmg`) | Yes (`Drawer-Setup.exe`) | Neither is known to Apple or Microsoft, so both systems warn the first time. Windows also has a zip |
| Uninstaller | No | Yes | By design: on the Mac, drag Drawer to the Trash. Windows: from Installed apps; asks whether to delete settings and history |
| In the Start menu | Yes (Applications) | Yes | Windows: once installed |
| `cropmark://` links | Yes | Yes | Same |
| Logi Options+ plugin | Yes | Not checked | One plugin for both, built and released from the Mac |

### Cropmark (screenshots)

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| Area, window, full screen, last area, delayed captures | Yes | Yes | Same |
| Scrolling and full page capture | Yes | Yes | Same |
| Editor: tools, crop, ruler, zoom, undo, default tool | Yes | Yes | Same |
| Copy, save, drag out, pin | Yes | Yes | Same |
| Copy Text | Yes | Yes | Mac: detects the language. Windows: English and Simplified Chinese |
| Reading codes | QR and barcodes | QR only | Each system's own reader |
| Split Rows, into a collection or the history | Yes | Yes | Same |
| Capture or record Drawer's own Settings, Snippets window and panels | Yes | Yes | Same: Cropmark's editor, pins and toasts and Screenmark's windows are left out. The clipboard history follows its setting. Click one to take just that window |
| Pins and toasts hidden from other apps' screen captures | No | Yes | Cropmark's own captures leave them out on both |

### Clipmark (clipboard history)

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| Encrypted history of text, images and files; ignored apps; pause; clear | Yes | Yes | Same. Key in the Keychain on the Mac, DPAPI on Windows |
| Two-pane popup, filters, fuzzy search, pins, editing clips | Yes | Yes | Same |
| Collections, table rows, paste in order | Yes | Yes | Same |
| Read a collection's text again (right-click its chip) | Yes | Yes | Same |
| A search from All finds rows in collections | Yes | Yes | Same: ranked with the history's matches |
| Save a clip as a snippet | Yes | Yes | Same |
| Text actions: change, tidy, convert, add up or search the clips for the text selected in any app; a shortcut for each | Yes | Yes | Same actions. ⌃⌥A on the Mac (⌃⌥T is Tilemark's), Ctrl+Alt+T on Windows. In a terminal the Mac reads the selection and only copies the result; Windows says to copy first |
| Also opens with Win+V | No | Yes | By design: there's no such key on a Mac |

### Typemark (snippets)

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| On at first | No | Yes | By design: macOS has text replacement of its own, and Typemark needs a permission there |
| Expanding, variables, blanks, `{if}`, formatted text, patterns, groups, search | Yes | Yes | Same, and `snippets.json` is the same file |
| A private copy isn't put back on the clipboard after a paste | Yes | Yes | Same |
| Snippets without an abbreviation, kept to copy; a Copy button on every snippet | Yes | Yes | Same |
| Pictures (`{image:…}`) | No | Yes | By design: Clipmark's pinned clips do it |
| Suggestions from what you type often | No | Yes | By design: the Mac app promises to keep nothing typed |
| Import | macOS replacements, `snippets.json`, CSV | Beeftext, Espanso, CSV | By design: what's found on each system |
| Export as CSV | Yes | Yes | Same |

### Tilemark (window layouts)

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| Halves, quarters, thirds, maximize, center, next display, restore | Yes | No | By design: Windows has Snap |

### Screenmark (screen recording)

| Feature | Mac | Windows | Notes |
|---|---|---|---|
| Record an area, a window or the full screen as MP4, 30 or 60 fps; countdown, pause | Yes | Yes | Same |
| Computer sound and microphone | Yes | Yes | Same. Drawer's own sounds are left out on the Mac |
| Rings around clicks, shortcuts pressed, camera | Yes | Yes | Same. Shortcuts need Accessibility on the Mac |
| Recover a recording after a crash | Yes | Yes | Same, up to about its last second |
| Editor: cut the ends, shapes, backgrounds, GIF | Yes | Yes | Same |
| Compress a Video: a smaller copy of any MP4 or MOV, by quality or to fit a size limit | Yes | Yes | Same, from 1.5.0 |
| Automatic zoom on clicks, pointer drawn afterwards | Yes | Yes | Same, and the `.track.json` beside a recording is the same file. Only for recordings made with "Zoom and polish afterwards" |

## Log

Newest first. One line per feature or fix: what changed for the person using it, and what that means for the other app.

| Date | App | What | The other app |
|---|---|---|---|
| 2026-12-28 | Windows | Settings › Shortcuts › **Win+S opens it too** has Win+S open Drawer's panel, in place of Windows' own search. Windows lets go of it when File Explorer restarts (there's a button) or at the next sign-in | The Mac has ⌘Space |
| 2026-12-28 | Windows | Drawer's panel finds snippets and clips, once switched on in Settings › General: Enter puts the snippet in, or pastes the clip. With clips in it the panel is hidden from screenshots and screen sharing, as the history is. With clips off, **Search clips for "…"** opens the history with that search. An abbreviation typed in the panel no longer expands there | The Mac had it first |
| 2026-12-28 | Windows | Drawer's panel finds files and folders by name, and previews them (Ctrl+Y, or Space after an arrow key). Those opened before come at once, the rest from Windows' own search index | The Mac had it first |
| 2026-12-28 | Windows | Drawer's panel opens apps (`calc`, `vsc`, Store apps too), works out sums and conversions, and searches the web or opens an address. What's used most comes first; what's typed is never kept. Settings › General has the search engine and **Forget what I've used** | The Mac had it first |
| 2026-12-28 | Mac | Settings › Shortcuts › **Use ⌘Space…** puts Drawer's panel on ⌘Space, in place of Spotlight: it shows what to turn off in macOS, has the keys tried, and only then changes the shortcut. It names Raycast, Alfred or LaunchBar when one is running, since macOS lets two apps have the same shortcut. A shortcut on ⌘Space says so when macOS uses it | Done on Windows, with Win+S (above) |
| 2026-12-28 | Mac | Drawer's panel finds snippets and clips, once switched on in Settings › General: Return puts the snippet in, or pastes the clip. With clips in it the panel is hidden from screenshots and screen sharing, as the history is. With clips off, **Search clips for "…"** opens the history with that search. An abbreviation typed in the panel doesn't expand there | Done on Windows (above) |
| 2026-12-28 | Mac | Drawer's panel finds files and folders in the home folder by name, and previews them (⌘Y). Those opened before come at once. macOS has to allow Desktop, Documents, Downloads and iCloud Drive first: the panel and Settings › General offer it | Done on Windows (above) |
| 2026-12-28 | Mac | Drawer's panel opens apps (`saf`, `vsc`), works out sums and conversions (`15% of 85`, `10 kg in lb`), and searches the web or opens an address. What's used most comes first; what's typed is never kept | Still to do |
| 2026-12-28 | Mac | Fixed: Settings, Edit Snippets and other windows often opened behind the app in front when chosen with Return in Drawer's panel, so it looked as if nothing had happened | Windows brings its windows forward in its own way, and nobody has seen it there |
| 2026-12-28 | Mac | Screenmark: Compress a Video makes a smaller copy of any MP4 or MOV: best quality, balanced, smaller, or at most 10 to 100 MB. For a limit, the picture is made smaller when fewer bits alone don't do it | Windows had it first. There, a limit that very detailed videos can't meet by fewer bits still says to try a bigger one |
| 2026-12-28 | Mac | Screenmark's editor: videos filmed upright aren't squashed sideways, and iPhone HDR videos aren't dark | Windows had it first |
| 2026-12-28 | Mac | Screenmark's editor: where the recording stands still, the drawn pointer and the zooms move smoothly in the preview and the saved video, and a GIF keeps its timing. They went by the recording's own frames, about four a second there | Windows: not needed (it draws every frame at the frame rate) |
| 2026-12-28 | Mac | Screenmark's editor: a video whose sound starts before its picture no longer ends Drawer | Windows: not needed (it skips to the first picture) |
| 2026-12-28 | Mac | Screenmark: two windows saving copies of one video at once get different names, and a save that's cut off leaves no half a file next to the original | Windows had the names first |
| 2026-12-28 | Windows | Screenmark: Compress a Video makes a smaller copy of any MP4 or MOV on the PC: best quality, balanced, smaller, or at most 10 to 100 MB | Done on the Mac (above) |
| 2026-12-28 | Windows | Screenmark's editor: videos filmed sideways fill the picture and are saved upright, and iPhone HDR videos aren't dark | Done on the Mac (above) |
| 2026-12-28 | Both | The welcome window can sync with your other devices: sign in to Google there, and your snippets and settings arrive before you choose the tools | Same |
| 2026-12-27 | Mac | Settings › Sync: sign in with Google in the browser, and snippets and settings stay the same on all your devices. A copy is kept before sync changes anything, and can be restored for 30 days | Windows had it first |
| 2026-12-27 | Windows | Settings › Sync: sign in with Google in the browser, and snippets and settings stay the same on all your devices. A copy is kept before sync changes anything, and can be restored for 30 days | Done on the Mac (above) |
| 2026-12-27 | Mac | A new install opens a welcome window: set up as new or import from a PC or Mac, choose the tools (all on), the permissions they need, then Open at login and the daily look for updates (instead of the question at the second start). Nothing copied or typed is watched until it's done or closed | Windows had it first |
| 2026-12-27 | Windows | A new install opens a welcome window: set up as new or import from a PC or Mac, choose the tools (all on), one optional permission, then Open at login and the daily look for updates (instead of the question at the second start). Nothing copied or typed is watched until it's done or closed | Done on the Mac (above) |
| 2026-12-24 | Windows | While choosing what to capture or record, a click on Settings, the Snippets window or one of Drawer's panels takes that window. It used to take the window behind it | Mac had it first |
| 2026-12-24 | Mac | ⌃⇧D, **Open Drawer** in the menu, or opening Drawer again shows a panel with every feature and one entry for Settings: search it, or pick a tool from the row at the bottom. What was used last comes first | Windows had it first |
| 2026-12-24 | Mac | Clipmark: Text actions. Select text in any app, press ⌃⌥A and change its case, remove line breaks, tidy JSON, convert a timestamp, remove link tracking, add up numbers, search the clips for it and more. Each can have a shortcut of its own. Has its own switch | Windows had it first |
| 2026-12-24 | Mac | Typemark: a snippet doesn't need an abbreviation. One without is kept in the Snippets window; every snippet has a Copy button. Imports bring them in | Windows had it first |
| 2026-12-24 | Mac | Clipmark: right-click a collection › Read the Text Again corrects rows whose text was misread, keeping their columns | Windows had it first |
| 2026-12-24 | Mac | Split Rows and Copy Text: macOS sometimes read whole columns of a table upside down ("2026/12/21" as "Z1/Z1/920Z"). Those lines are noticed and read again. Rows under 40 px high were read already | Windows: not needed as far as is known. It uses another engine, and this wasn't seen there |
| 2026-12-24 | Mac | OCR: in a `0x` word, l and I are read as 1, g and q as 9, s as 5, z as 2, as O already was as 0 | Windows had it first |
| 2026-12-24 | Mac | Screenmark: a screen that changes just after Pause can't get one frame of the change into the recording | Windows had it first |
| 2026-12-24 | Mac | Screenshots and recordings show Drawer's Settings, Snippets window and panels. They used to vanish from the picture as soon as a capture started. Clicks in them get rings and zooms in a recording | Windows showed them already. Clicking one to take just that window came there the same day |
| 2026-12-24 | Mac | Settings is wider, so every tab shows. Shortcuts and About were in a » menu, and while it was open no shortcut worked, so Settings couldn't be captured | Windows: not needed (its pages are in a sidebar) |
| 2026-12-24 | Mac | Settings: Clipmark and Shortcuts scroll instead of growing taller than the screen | Windows: not needed (its pages scroll) |
| 2026-12-24 | Windows | Text actions: Search my clips opens the clipboard history with the clips that have the selected text. Any action can have a shortcut of its own (Settings › Shortcuts), which runs it without the list | Done on the Mac (above) |
| 2026-12-24 | Windows | Ctrl+Shift+D, or opening Drawer again, shows a panel with every feature, and one entry for Settings: search it, or pick a tool from the row at the bottom. What was used last comes first | Done on the Mac (above) |
| 2026-12-24 | Windows | Clipmark: Text actions. Select text in any app, press Ctrl+Alt+T and change its case, remove line breaks, tidy JSON, convert a timestamp, remove link tracking, add up numbers and more. Has its own switch | Done on the Mac (above) |
| 2026-12-23 | Windows | Typemark: a snippet doesn't need an abbreviation. One without is kept in the Snippets window, with a Copy button (every snippet has one), and the search finds it. Imports bring them in | Done on the Mac (above) |
| 2026-12-23 | Windows | Emoji show in color in Drawer's windows (snippets, clips, the search) instead of as boxes. Not in Cropmark's text annotations, which still can't draw them | Mac: not needed, macOS draws them |
| 2026-12-23 | Windows | Drawer updates itself: Check for Updates… in the tray menu, a daily check (it asks first) that adds a menu item, and one click to install. Only updates signed with our key are accepted | The Mac had it first |
| 2026-12-23 | Windows | The download is an installer, `Drawer-Setup-<version>.exe`: no administrator needed, adds Drawer to Start, and uninstalls from Installed apps. The copy in Program Files can be uninstalled from there too. The zip is still there | The Mac has a `.dmg` |
| 2026-12-23 | Windows | Importing a `.drawer` file never switches on Screenmark's microphone, camera or showing shortcuts, and says so | The Mac had it first |
| 2026-12-23 | Windows | Screenmark: on a busy PC, the last frames before a pause or the end could show what came on the screen after it. They no longer do | Done on the Mac (above) |
| 2026-12-23 | Mac | Clipmark: an update no longer has macOS ask for the login password to read the history. The old version passes its key to the new one. Moving from 1.2.0 or earlier still asks once | Windows: not needed (DPAPI goes by the account, not the app) |
| 2026-12-23 | Mac | Drawer updates itself: Check for Updates… in the menu, a daily check that adds a menu item, and one click to install. Permissions stay as they were. Only updates signed with our key are accepted | Done on Windows (above) |
| 2026-12-23 | Mac | The download is an installer (`.dmg`): open it and drag Drawer to Applications. It works on Intel Macs too. macOS still blocks the first launch until Open Anyway, as before | Done on Windows (above) |
| 2026-12-23 | Mac | Screenmark: records an area, a window or the full screen with sound, voice and camera, recovers a recording after a crash, and has the editor with cuts, zooms on clicks, backgrounds and GIFs. Its settings are in the `.drawer` file for another Mac, but importing never switches on the microphone, camera or shortcuts | Windows had it first |
| 2026-12-22 | Windows | Screenmark: records the screen with sound, voice and camera, and has an editor with cuts, zooms on clicks, backgrounds and GIFs | Done on the Mac (above) |
| 2026-12-22 | Windows | Clipmark: right-click a collection › Read the text again corrects rows whose text was misread, keeping their columns | Done on the Mac (above) |
| 2026-12-22 | Windows | Split Rows and Copy Text read small text far better (pictures are enlarged 1.5 times first), read rows under 40 px high (they gave no text at all), and put a shortened hash split at its dots back together. On 650 real rows, those with a whole hash went from 476 to 641 | Done on the Mac (above) |
| 2026-12-22 | Windows | OCR: in a `0x` word, l and I are read as 1, g and q as 9, s as 5, z as 2, as O already was as 0 | Done on the Mac (above) |
| 2026-12-22 | Windows | Import no longer looks at a save folder on a network share (`\\server\share`), which could have Windows sign in to a server a file named. It says yours stays, to be chosen in Settings › Cropmark | Mac: nothing to do (its paths can't name a server) |
| 2026-12-22 | Windows | Turn On… (working over administrator apps) runs Windows' own PowerShell by its full path with only its own modules, and makes the signing key where only administrators can use it, not exportable | Mac: nothing to do (no such install) |
| 2026-12-22 | Mac | Clipmark: collection rows a search from All finds are ranked with the history's matches, without a heading | Windows had it first |
| 2026-12-21 | Windows | Uses about a third less memory: the graphics device now reserves memory in small blocks (wgpu `MemoryHints::MemoryUsage`) instead of the 128 MB / 64 MB blocks meant for games. Measured with Settings open: private working set 156 → 100 MB, video memory 185 → 65 MB, shared GPU memory 93 → 35 MB | Mac: nothing to do (draws with AppKit, no wgpu) |
| 2026-12-21 | Windows | Settings › General › Permissions: "Work over administrator apps". Turn On… asks Windows once, installs Drawer in C:\Program Files\Drawer as an accessibility app (`uiAccess`, signed with a certificate made on that PC), adds it to Start and restarts it. Print Screen, Typemark and Clipmark then work while Task Manager or another administrator app is in front. Dragging a capture out works into Telegram but not WhatsApp (copy and paste still works there). `build.ps1` installs the same way | Mac: nothing to do (macOS has no such block) |
| 2026-12-21 | Windows | Clipmark: collection rows a search from All finds are ranked with the history's matches, without a heading | Done on the Mac (above) |
| 2026-12-21 | Windows | Export and Import in Settings › General, the Mac's `.drawer` file both ways | The Mac had it first |
| 2026-12-21 | Windows | The tray menu has a submenu with an icon for each tool | The Mac had it first |
| 2026-12-21 | Windows | Clipmark: a search from All finds rows in collections; Alt+Up/Alt+Down move a collection's rows again (egui's Up/Down took them first) | The Mac had the search first; its keys don't have that bug |
| 2026-12-21 | Windows | Typemark leaves the clipboard empty after pasting over a private copy, and puts nothing back over a newer copy | The Mac had it first |
| 2026-12-21 | Mac | Export and Import in Settings › General: settings, snippets and clips in one file, with a password; Import first lists what will and won't come in | Done on Windows (above) |
| 2026-12-21 | Mac | The menu bar menu has a submenu with an icon for each tool, so it stays short | Done on Windows (above) |
| 2026-12-21 | Mac | Tilemark: move and resize windows with shortcuts | Not needed: Windows has Snap |
| 2026-12-21 | Mac | Typemark, without suggestions and pictures (PR #15) | Windows had it first |
| 2026-12-21 | Mac | Typemark leaves the clipboard empty rather than putting back a private copy (PR #15) | Done on Windows (above) |
| 2026-12-21 | Mac | Permissions in Settings (PR #13) | Not needed |
| 2026-12-21 | Mac | Clipmark: a search from All finds rows in collections (PR #13) | Done on Windows (above) |
| 2026-12-21 | Mac | Clipmark's two-pane popup and editing clips, the editor's new toolbar (PR #13) | Windows had them first |

Older changes are in the git history.
