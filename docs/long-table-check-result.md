# Split checks on the Mac: result for PR #45

**All 78 checks pass, exit code 0.** One run, on 25 December 2026.

| | |
|---|---|
| Branch | `mac/long-table-check` |
| Commit tested | `064829a745f8f7270e7d1a1e79b163d98fb8cd42` |
| Machine | Apple M1, macOS 27.2.1 (26B131) |
| Compiler | Swift 6.3.2, debug build |
| Working tree | clean |

## Command

From `macos/`:

```sh
swift build && .build/debug/Drawer --debug-split-checks
```

## Output of the checks

Complete, as printed:

```
INFO long table: 80 of 80 hash endings read in bands (8.3 s); one pass over the whole image read 52
INFO small table, 13 px: 20 of 20 hashes read whole
INFO small table, 14 px: 20 of 20 hashes read whole
INFO small table, 14 px, dark: 20 of 20 hashes read whole
INFO small table, 12 px, dark: 20 of 20 hashes read whole
RESULT: all 78 checks pass
```

The build took 15.37 s. Only the last 30 lines of its output were looked at. They held one warning, repeated: `SecKeychainSetUserInteractionAllowed` is deprecated (`macos/Sources/Drawer/UpdaterCheck.swift:19`), in a file this commit doesn't touch.

## What it means for this change

The commit changes only `macos/Sources/Drawer/Cropmark/SplitChecks.swift`: the long table's hashes are now fixed instead of random, 4 misreads in 80 are allowed instead of 1, and misread rows are printed.

- No row was misread, so this run would have passed under the old limit of 1 too.
- One pass over the whole image missed 28 of 80, far over the limit of 4. The check still tells reading in bands from the single pass it guards against.

## Not tested

- **Repeat runs.** The checks ran once, so this doesn't show that the result is the same every time, which is what the commit is for.
- **Printing misread rows.** There were none, so that line never printed anything.
- **Other machines.** The commit's comment says 0 to 2 misreads on GitHub's Macs; that wasn't checked here.

## To check this result

Check out the commit above, run the command, and compare: `RESULT: all 78 checks pass`, exit code 0, and at least 76 of 80 hash endings read in bands. The time will differ, and the counts may on another Mac or macOS version. To test the "every time" claim, run the second half of the command several times and compare the `INFO long table` lines.
