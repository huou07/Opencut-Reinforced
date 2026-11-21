#!/usr/bin/env bash
# One call for the checkout state the work loop opens with.
#
# Step 1 of the work loop is "record branch, HEAD, dirty files and worktrees".
# There was no command for it, so the loop cost four or five separate calls —
# measured across 84 recorded sessions: 171 `git status` -> `git log`, 163 the
# other way round, 95 `git status` -> `git diff`, 88 `git log` -> `git branch`,
# 706 such neighbouring pairs in total. Each one is a model round trip to learn
# something one shell command can answer.
#
# Prints five short sections and exits 0 even on a dirty tree: this reports
# state, it is not a gate. `--json` emits the same facts for a caller that will
# parse them.
#
#   bash scripts/repo_state.sh
#   bash scripts/repo_state.sh --json
set -uo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(git -C "$script_dir/.." rev-parse --show-toplevel)"
cd "$repo_root" || exit 1

json=0
[[ "${1:-}" == "--json" ]] && json=1

branch="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo '?')"
head_sha="$(git rev-parse --short HEAD 2>/dev/null || echo '?')"
head_subject="$(git log -1 --pretty=%s 2>/dev/null || echo '?')"
upstream="$(git rev-parse --abbrev-ref '@{upstream}' 2>/dev/null || true)"
ahead_behind=''
[[ -n "$upstream" ]] && ahead_behind="$(git rev-list --left-right --count "$upstream...HEAD" 2>/dev/null || true)"
dirty="$(git status --porcelain 2>/dev/null || true)"
untracked="$(git ls-files --others --exclude-standard 2>/dev/null || true)"
worktrees="$(git worktree list 2>/dev/null || true)"

if (( json == 1 )); then
  json_array() { printf '%s' "$1" | python3 -c 'import json,sys;print(json.dumps([l for l in sys.stdin.read().splitlines() if l]))'; }
  printf '{\n'
  printf '  "branch": %s,\n' "$(printf '%s' "$branch" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')"
  printf '  "head": %s,\n' "$(printf '%s' "$head_sha" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')"
  printf '  "subject": %s,\n' "$(printf '%s' "$head_subject" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')"
  printf '  "upstream": %s,\n' "$(printf '%s' "$upstream" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')"
  printf '  "ahead_behind": %s,\n' "$(printf '%s' "$ahead_behind" | python3 -c 'import json,sys;print(json.dumps(sys.stdin.read()))')"
  printf '  "changes": %s,\n' "$(json_array "$dirty")"
  printf '  "untracked": %s,\n' "$(json_array "$untracked")"
  printf '  "worktrees": %s\n' "$(json_array "$worktrees")"
  printf '}\n'
  exit 0
fi

printf '%s at %s — %s\n' "$branch" "$head_sha" "$head_subject"
if [[ -n "$upstream" ]]; then
  printf 'upstream %s, ahead/behind %s\n' "$upstream" "${ahead_behind:-?}"
else
  printf 'no upstream\n'
fi

if [[ -z "$dirty" ]]; then
  printf '\nworking tree: clean\n'
else
  printf '\nworking tree: %s changed path(s)\n' "$(printf '%s\n' "$dirty" | wc -l | tr -d ' ')"
  printf '%s\n' "$dirty" | sed -n '1,20p' | sed 's/^/  /'
  total="$(printf '%s\n' "$dirty" | wc -l | tr -d ' ')"
  (( total > 20 )) && printf '  ... %s more\n' "$((total - 20))"
fi

if [[ -n "$untracked" ]]; then
  printf '\nuntracked (gitignored paths excluded): %s\n' "$(printf '%s\n' "$untracked" | wc -l | tr -d ' ')"
  printf '%s\n' "$untracked" | sed -n '1,10p' | sed 's/^/  /'
fi

printf '\nworktrees:\n'
printf '%s\n' "$worktrees" | sed 's/^/  /'
