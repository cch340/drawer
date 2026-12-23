#!/bin/sh
# Claude Code Stop hook: when app code has changed and docs/platforms.md hasn't been updated for
# it, asks Claude to do that before it finishes. It asks once per state of the code, so a change
# that needs no entry isn't nagged about. Git and sh only, so it runs in Git Bash on Windows too.
#
# Run by hand: sh .claude/hooks/platform-doc.sh; echo $?   (0: nothing to do, 2: the doc needs a look)
doc=docs/platforms.md

# The checkout the session works in, from the "cwd" Claude Code sends: usually a worktree, while
# CLAUDE_PROJECT_DIR stays the folder it was started in. That one is used if there's no such doc.
cwd=
[ -t 0 ] || cwd=$(sed -n 's/.*"cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 | sed 's/\\\\/\//g')
top=
[ -n "$cwd" ] && top=$(cd "$cwd" 2>/dev/null && git rev-parse --show-toplevel 2>/dev/null)
if [ -z "$top" ] || [ ! -f "$top/$doc" ]; then
    top=$(cd "${CLAUDE_PROJECT_DIR:-.}" 2>/dev/null && git rev-parse --show-toplevel 2>/dev/null)
fi
[ -n "$top" ] && cd "$top" || exit 0

state=$(git rev-parse --git-path platform-doc-state)

# This branch's changes: everything since it left main, committed or not.
base=$(git merge-base HEAD origin/main 2>/dev/null || git merge-base HEAD main 2>/dev/null) || exit 0

changed() { # the files under the given paths that differ from main, new ones too
    { git -c core.quotePath=false diff --name-only "$base" -- "$@"
      git -c core.quotePath=false ls-files --others --exclude-standard -- "$@"; } | sort -u
}
fingerprint() { # of their contents, so committing changes nothing
    while IFS= read -r file; do
        if [ -f "$file" ]; then echo "$file $(git hash-object -- "$file")"; else echo "$file deleted"; fi
    done | git hash-object --stdin
}

files=$(changed 'macos/Sources/*.swift' 'windows/*.rs' 'integrations/*.cs')
[ -n "$files" ] || exit 0

code=$(printf '%s\n' "$files" | fingerprint)
docs=$(changed "$doc" | fingerprint)
none=$(printf '' | git hash-object --stdin)
seen_code= seen_docs=$none
[ -f "$state" ] && read -r seen_code seen_docs < "$state"
printf '%s %s\n' "$code" "$docs" > "$state"
[ "$code" = "$seen_code" ] && exit 0

# The doc changed since the last look (or on this branch, when there was none): it's up to date.
[ "$docs" != "$none" ] && [ "$docs" != "$seen_docs" ] && exit 0

cat >&2 <<MESSAGE
App code changed, but $doc (what the Mac and Windows apps each have) wasn't updated for it. Changed on this branch:
$(printf '%s\n' "$files" | head -20)

If something was added, changed or fixed: update its row, add a line to the Log, and if the other app needs the same, add it to "Still to do". Check the other app's code for the same bug before writing that it isn't affected. If the work isn't finished yet, or nothing changed for the user (a refactor, tests, comments), leave the doc and say so in one line. This is asked once for this state of the code.
MESSAGE
exit 2
