# Updates (Mac)

**Files:** `Updater.swift`, `UpdaterCheck.swift` (debug builds), the `SU…` keys in `Resources/Info.plist`, and in `scripts/`: `make-keys.sh`, `with-signing.sh`, `make-appcast.sh`, `check-signature.swift`, `release-certificate.txt`, `check-updater.sh`. Paths are relative to `macos/`.

Drawer finds a new version on GitHub, and installs it when the person says so. [Sparkle](https://sparkle-project.org) does the work.

## How it goes

1. Sparkle asks, on the second launch, whether to check once a day. The answer is the switch in Settings › About. (It belongs to this Mac, so it isn't in a `.drawer` file.)
2. A check reads `SUFeedURL`: `appcast.xml`, attached to the latest GitHub release. It has that version's build number, address and signature.
3. Sparkle compares its build number (`sparkle:version`) with the app's `CFBundleVersion`. **Raise `CFBundleVersion` for every release**, or nobody is offered it (the workflow refuses a tag that forgot).
4. A daily check never opens a window. `Updater` adds **Update to 1.3.0…** at the top of the menu and shows one toast. **Check for Updates…** opens Sparkle's window straight away.
5. On Install, Sparkle downloads the `.dmg`, checks it, asks Drawer to quit (a running recording is saved first), replaces the app and opens it. It never installs by itself (`SUAllowsAutomaticUpdates` is off).

`build.sh` removes `SUFeedURL` unless `UPDATES=1`, which only `release.sh` sets. A copy built from source is signed with another certificate, so a release put over it would lose its permissions.

## The keys

`make-keys.sh` made them once, in `~/.drawer-release` (or `$DRAWER_KEYS`). They're not in git, and must never be.

| File | What it does | If it's lost |
|---|---|---|
| `signing.p12`, `signing-password.txt` | Our own certificate, valid for 25 years. It signs every release, so macOS takes an update for the same app: permissions and Clipmark's Keychain key keep working | Make another and change `release-certificate.txt`. Updates still install; everyone grants permissions again, once |
| `update-key.txt` | Signs the list and the download. Its public half is `SUPublicEDKey`; Drawer refuses anything signed with another key | Existing copies can't update themselves. Everyone downloads the next version by hand |

**Back up the whole folder** somewhere that outlives the Mac, such as a password manager. To release from another Mac, copy it there. Anyone who has the update key and can also publish to the repository's releases can send people a false update.

The workflow reads them from three secrets, which can't be read back, so they aren't a backup. Keep them in an **environment** called `release` (Settings › Environments) that only `v*` tags may deploy to, not as repository secrets: any branch's workflow could read those. A dry run (Run workflow) signs with throwaway keys, so don't hand out what it makes.

| Secret | From |
|---|---|
| `DRAWER_SIGNING_P12` | `base64 -i ~/.drawer-release/signing.p12` |
| `DRAWER_SIGNING_PASSWORD` | `signing-password.txt` |
| `DRAWER_UPDATE_KEY` | `update-key.txt` |

`with-signing.sh` puts the certificate in a keychain of its own while a command runs, then deletes it. `release.sh` stops if the app isn't signed with the certificate in `release-certificate.txt`, or if the update key isn't the other half of `SUPublicEDKey`.

This is not Apple's Developer ID: the first install still needs Open Anyway. An update doesn't, because files the app downloads itself aren't marked as downloads.

## Checking

`scripts/check-updater.sh` updates a throwaway copy for real, from a local server, with keys of its own: the new version is installed, opens, and counts as the same app to macOS; a changed download, a changed list and one signed with other keys are refused. Run it after changing signing, the `SU…` keys or Sparkle's version.

`--debug-settings 8 --updates [--update 1.3.0]` shows the Updates section, and `--debug-menu --update 1.3.0` the menu item.

It can't check that macOS really keeps Screen Recording after an update, only that the new app meets the old one's signature rule, which is what macOS compares.
