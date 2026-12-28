# Updates

Both apps find a new version on GitHub and install it when the person says so. They share the update key and little else: this page is the Mac's way, then [Windows'](#windows).

**Files (Mac):** `Updater.swift`, `Clipmark/HistoryKey.swift`, `UpdaterCheck.swift` (debug builds), the `SU…` keys in `Resources/Info.plist`, and in `scripts/`: `make-keys.sh`, `with-signing.sh`, `make-appcast.sh`, `check-signature.swift`, `release-certificate.txt`, `check-updater.sh`. Paths are relative to `macos/`.

On the Mac, [Sparkle](https://sparkle-project.org) does the work.

## How it goes

1. The welcome window has a switch for checking once a day (`Updater.choose`). Someone who had Drawer before that window, or closed it before its last page, is asked by Sparkle on the second launch instead; not while the window is waiting (`updaterShouldPromptForPermissionToCheckForUpdates`). The answer is the switch in Settings › About. (It belongs to this Mac, so it isn't in a `.drawer` file.)
2. A check reads `SUFeedURL`: `appcast.xml`, attached to the latest GitHub release. It has that version's build number, address and signature. (While a release waits for its Mac app, for minutes or for days, it has the last release's `appcast.xml`, so Macs find nothing new yet. A release of the Mac alone has the last one's `windows-update.json` in the same way.)
3. Sparkle compares its build number (`sparkle:version`) with the app's `CFBundleVersion`. **Raise `CFBundleVersion` for every release**, or nobody is offered it (the workflow refuses a tag that forgot).
4. A daily check never opens a window. `Updater` adds **Update to 1.3.0…** at the top of the menu and shows one toast. **Check for Updates…** opens Sparkle's window straight away.
5. On Install, Sparkle downloads the `.dmg`, checks it, asks Drawer to quit (a running recording is saved first), replaces the app and opens it. It never installs by itself (`SUAllowsAutomaticUpdates` is off).

`build.sh` removes `SUFeedURL` unless `UPDATES=1`, which only `release.sh` sets. A copy built from source is signed with another certificate, so a release put over it would lose its permissions.

## The keys

`make-keys.sh` made them once, in `~/.drawer-release` (or `$DRAWER_KEYS`). They're not in git, and must never be.

| File | What it does | If it's lost |
|---|---|---|
| `signing.p12`, `signing-password.txt` | Our own certificate, valid for 25 years. It signs every release, so macOS takes an update for the same app and keeps its permissions | Make another and change `release-certificate.txt`. Updates still install; everyone grants permissions again, once |
| `update-key.txt` | Signs the list and the download, and Windows' list. Its public half is `SUPublicEDKey`, and `KEY` in `windows/drawer/src/updates.rs`; Drawer refuses anything signed with another key | Existing copies can't update themselves. Everyone downloads the next version by hand |

**Back up the whole folder** somewhere that outlives the Mac, such as a password manager. To release from another Mac, copy it there. Anyone who has the update key and can also publish to the repository's releases can send people a false update.

The workflow reads them from three secrets, which can't be read back, so they aren't a backup. Keep them in an **environment** called `release` (Settings › Environments) that only `v*` tags may deploy to, not as repository secrets: any branch's workflow could read those. A dry run (Run workflow) signs with throwaway keys, so don't hand out what it makes.

| Secret | From |
|---|---|
| `DRAWER_SIGNING_P12` | `base64 -i ~/.drawer-release/signing.p12` |
| `DRAWER_SIGNING_PASSWORD` | `signing-password.txt` |
| `DRAWER_UPDATE_KEY` | `update-key.txt` |

`with-signing.sh` puts the certificate in a keychain of its own while a command runs, then deletes it. `release.sh` stops if the app isn't signed with the certificate in `release-certificate.txt`, or if the update key isn't the other half of `SUPublicEDKey`.

This is not Apple's Developer ID: the first install still needs Open Anyway. An update doesn't, because files the app downloads itself aren't marked as downloads.

## The clipboard history's key

Permissions follow the certificate, but the Keychain doesn't. Without an Apple Developer ID, macOS ties an item to the exact build that saved it (its "partition" is the build's code hash), so an updated Drawer would have to ask for the login password every time. Instead, the key is handed over:

1. Sparkle says it's about to reopen Drawer (`Updater.isRelaunching`). As the old version quits, `handOver` writes the key to `.key-for-update` beside the history: readable only by this account, left out of backups.
2. The new version's `HistoryKey.load()` reads the file and deletes it, whatever is in it. The key is used only if it opens the history, and the file is this account's, private, and under an hour old.
3. It saves a Keychain item of its own, which it can read without asking from then on, and deletes the replaced version's.

If any of that fails, it reads the first item ever made (`history-key`, never deleted), and macOS asks for the login password. Once is enough, even with Allow rather than Always Allow, because the build then saves its own copy. The same goes for the first version that has this, and for one installed by hand.

The key is on the disk, unencrypted, for the seconds the update takes. A program already running as this person could copy it then, and it doesn't change afterwards. That was chosen over a password box at every update: such a program can already watch the clipboard. A Developer ID would make the handover unnecessary. If the update fails after Drawer has quit, the file stays until Drawer next opens.

## Checking

`scripts/check-updater.sh` updates a throwaway copy for real, from a local server, with keys of its own: the new version is installed, opens, counts as the same app to macOS, and reads the old one's clipboard history without the Keychain asking (it checks that it *would* ask without the handover); a changed download, a changed list and one signed with other keys are refused. It uses a dummy key in the login keychain, and removes it. A keychain made with `security create-keychain` doesn't tie items to a build, so a check there passes when it shouldn't. Run it after changing `HistoryKey`, signing, the `SU…` keys or Sparkle's version.

`--debug-settings 9 --updates [--update 1.3.0]` shows the Updates section, and `--debug-menu --update 1.3.0` the menu item.

It can't check that macOS really keeps Screen Recording after an update, only that the new app meets the old one's signature rule, which is what macOS compares.

## Windows

**Files:** `drawer/src/updates.rs` (finding and fetching), `drawer/src/install.rs` (putting it in place), `drawer/src/sandbox.rs` (debug builds), `crates/win/src/http.rs`, `installer/drawer.iss`, and in `scripts/`: `release.ps1`, `make-update-list.sh`, `check-installer.ps1`. Paths are relative to `windows/`.

### How it goes

1. Drawer asks, on the second start, whether to look once a day. The answer is the switch in Settings › About, and isn't in a `.drawer` file.
2. A check reads `windows-update.json`, attached to the latest GitHub release: the version, the address of the zip, and the size and SHA-256 of the `Drawer.exe` in it, with a signature over all of that. It compares versions (`1.3.0`), so there's no build number to raise.
3. A daily check never opens a window. It adds **Update to 1.3.0…** at the top of the tray menu and shows one toast.
4. On Update, Drawer downloads the zip, takes `Drawer.exe` out and checks it against the list. The new exe replaces the old one, which is renamed aside because it's still running, and starts with `--after <pid>`; the old one quits (a running recording is saved first), and the new one deletes what was set aside.

It downloads the exe, not Setup: the same steps then serve both places Drawer can be. Setup is for the first install, and for moving from a version that can't update itself.

**In Program Files**, step 4 needs an administrator. The download is in the person's own folder, where any program of theirs could swap it after the check. So the administrator's copy (`--install-update`) first copies it to `C:\Program Files\Drawer`, where only administrators can write, checks the signature and the exe again there, and only then runs it, with `--set-up-access`: the new version marks, signs and installs itself as Turn On… does. Keep that order.

Only a release looks for updates: `release.ps1` builds with `DRAWER_UPDATES=1`. A copy built from source would be replaced by an older one.

### The list

`{"signature": "…", "update": "…"}`: `update` is JSON as text, and the signature is over `drawer-windows-update\n` followed by exactly those characters. The first line keeps anything else signed with the key from passing for a list. The workflow's `windows-update` job signs it on a machine of its own, so the key is never on the one that builds. It uses `DRAWER_UPDATE_KEY` for a tag (and stops if that isn't the key Drawer trusts), or a throwaway key in a dry run.

Someone who can change what GitHub serves, but hasn't the key, can only hold an update back by serving an older list: it can't make Drawer go back a version.

### Checking

`scripts/check-installer.ps1` (two minutes) installs a debug build with Setup, updates it from a local server, moves it to a stand-in for Program Files, updates and uninstalls it there, and refuses a list signed with other keys and an older version. It all happens in a sandbox: `DRAWER_SANDBOX=<folder>` gives a debug build its own folders, registry keys and names, and only a hidden window, so it runs beside the Drawer you use without touching it. Without that variable, `--quit`, `--uninstall` and `--forget` act on the real one.

It can't check Windows' administrator prompt, the certificate, or SmartScreen: those are in `windows/README.md`'s checklist. `--debug-settings 8 --update 1.3.0 [--update-state …]` shows the Updates section.
