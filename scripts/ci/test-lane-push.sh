#!/usr/bin/env bash
# GAP-GOV-02: a lane reaches main only through a pull request. Runs this
# checkout's scripts/hooks/lane-push.sh, pre-push and push-base.sh against a
# temporary bare remote, with fake `gh` and `cargo` on PATH; no network.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
for tool in git flock; do
  command -v "$tool" >/dev/null || { echo "test-lane-push: $tool is missing" >&2; exit 1; }
done
unset GIT_DIR GIT_INDEX_FILE GIT_WORK_TREE GIT_PREFIX
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=lane GIT_AUTHOR_EMAIL=lane@example.invalid
export GIT_COMMITTER_NAME=lane GIT_COMMITTER_EMAIL=lane@example.invalid
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export CARGO_BUILD_BUILD_DIR="$WORK/build" CARGO_TARGET_DIR="$WORK/target"
mkdir -p "$WORK/bin"
cat >"$WORK/bin/gh" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$GH_LOG"
case "$1 $2" in
  "pr view")
    [ -s "$GH_STATE" ] || { echo "no pull requests found" >&2; exit 1; }
    case "$*" in *url*) echo "https://example.invalid/pull/1" ;; *) cat "$GH_STATE" ;; esac ;;
  "pr create")
    # As the real CLI does, --fill reads the local ref named by --head.
    case " $* " in *" --fill "*)
      head=$(sed -n 's/.*--head \([^ ]*\).*/\1/p' <<<"$*")
      git rev-parse -q --verify "refs/heads/$head" >/dev/null || { echo "unknown revision $head" >&2; exit 1; } ;;
    esac
    echo OPEN >"$GH_STATE"; echo "https://example.invalid/pull/1" ;;
  *) echo "unexpected gh $*" >&2; exit 64 ;;
esac
SH
cat >"$WORK/bin/cargo" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$CARGO_LOG"
exit 1
SH
chmod +x "$WORK/bin/gh" "$WORK/bin/cargo"
export PATH="$WORK/bin:$PATH" GH_LOG="$WORK/gh.log" GH_STATE="$WORK/gh.state" CARGO_LOG="$WORK/cargo.log"
: >"$GH_LOG"; : >"$GH_STATE"; : >"$CARGO_LOG"
fail() { echo "FAIL: $*" >&2; exit 1; }
remote() { git ls-remote "$WORK/origin.git" "$1" | cut -f1; }
zero=0000000000000000000000000000000000000000
passed=0

# The remote's main holds this checkout's hooks, so a clone's pre-push finds
# its own scripts/hooks/ (the hook sources $root/scripts/hooks/lane-cfg.sh).
git init -q --bare -b main "$WORK/origin.git"
git clone -q "$WORK/origin.git" "$WORK/seed" 2>/dev/null
mkdir -p "$WORK/seed/scripts"
cp -p -r "$ROOT/scripts/hooks" "$WORK/seed/scripts/"
git -C "$WORK/seed" add -A
git -C "$WORK/seed" commit -q -m base
git -C "$WORK/seed" push -q origin HEAD:main
git clone -q "$WORK/origin.git" "$WORK/lane"
git clone -q "$WORK/origin.git" "$WORK/bot"
cd "$WORK/lane"
push() { LANE_N=${1:-3} scripts/hooks/lane-push.sh; }
change() { echo "$1" >>notes; git add notes; git commit -q -m "$1"; }
hook() { printf '%s\n' "$1" | LANE_N=3 scripts/hooks/pre-push; }

# 1. The first push writes lane/3, leaves main alone and opens a draft PR.
main0=$(remote refs/heads/main)
change lane-1
push >/dev/null 2>&1 || fail "1: lane-push exited non-zero"
[ "$(remote refs/heads/lane/3)" = "$(git rev-parse HEAD)" ] || fail "1: lane/3 is not HEAD"
[ "$(remote refs/heads/main)" = "$main0" ] || fail "1: main was written"
grep -q -- "pr create --draft --base main --head lane/3" "$GH_LOG" || fail "1: no draft PR opened"
grep -q -- "--title lane-1" "$GH_LOG" || fail "1: the PR title is not HEAD's subject"
passed=$((passed + 1))

# 2. A later push fast-forwards lane/3, does not rebase, opens no second PR.
git -C "$WORK/seed" commit -q --allow-empty -m main-1
git -C "$WORK/seed" push -q origin HEAD:main
main1=$(remote refs/heads/main)
previous=$(git rev-parse HEAD)
change lane-2
: >"$GH_LOG"
push >/dev/null 2>&1 || fail "2: lane-push exited non-zero"
[ "$(remote refs/heads/lane/3)" = "$(git rev-parse HEAD)" ] || fail "2: lane/3 is not HEAD"
[ "$(git rev-parse HEAD^)" = "$previous" ] || fail "2: the lane was rebased"
[ "$(remote refs/heads/main)" = "$main1" ] || fail "2: main was written"
! grep -q "pr create" "$GH_LOG" || fail "2: a second PR was opened"
passed=$((passed + 1))

# 3. A push the remote refuses fails the run and opens no PR.
printf '#!/bin/sh\nexit 1\n' >"$WORK/origin.git/hooks/pre-receive"
chmod +x "$WORK/origin.git/hooks/pre-receive"
: >"$GH_STATE"; : >"$GH_LOG"
change lane-refused
if out=$(push 2>&1); then fail "3: a refused push exited 0"; fi
grep -q "the push was refused" <<<"$out" || fail "3: no refusal message"
! grep -q "pr create" "$GH_LOG" || fail "3: a PR was opened after a refused push"
rm "$WORK/origin.git/hooks/pre-receive"
echo OPEN >"$GH_STATE"
passed=$((passed + 1))

# 4. Without a numeric LANE_N nothing is pushed.
before=$(git ls-remote "$WORK/origin.git" | sort)
if (unset LANE_N; scripts/hooks/lane-push.sh) >/dev/null 2>&1; then fail "4: unset LANE_N exited 0"; fi
if push x >/dev/null 2>&1; then fail "4: LANE_N=x exited 0"; fi
[ "$(git ls-remote "$WORK/origin.git" | sort)" = "$before" ] || fail "4: a ref was written"
passed=$((passed + 1))

# 5. A commit another writer put on lane/3 is never lost.
git -C "$WORK/bot" fetch -q origin
git -C "$WORK/bot" checkout -q -B lane/3 origin/lane/3
git -C "$WORK/bot" commit -q --allow-empty -m bot-regeneration
git -C "$WORK/bot" push -q origin HEAD:refs/heads/lane/3
bot=$(remote refs/heads/lane/3)
if out=$(push 2>&1); then fail "5: a push over another writer's commit exited 0"; fi
grep -q "merge origin/lane/3 first" <<<"$out" || fail "5: no merge hint"
[ "$(remote refs/heads/lane/3)" = "$bot" ] || fail "5: the bot commit was lost"
passed=$((passed + 1))

# 6-8. The hook gates pushes to lane branches and main, and nothing else.
sha=$(git rev-parse HEAD)
for dest in lane/3 main; do
  : >"$CARGO_LOG"
  if hook "refs/heads/x $sha refs/heads/$dest $zero" >/dev/null 2>&1; then
    fail "the hook passed a push to $dest that its gates refuse"
  fi
  head -1 "$CARGO_LOG" | grep -q "^fmt" || fail "the hook ran no gate on a push to $dest"
  passed=$((passed + 1))
done
: >"$CARGO_LOG"
hook "refs/heads/x $sha refs/heads/feature/x $zero" >/dev/null 2>&1 || fail "8: the hook refused another branch"
[ ! -s "$CARGO_LOG" ] || fail "8: the hook ran gates on another branch"
passed=$((passed + 1))

# 9. A lane push is diffed against its merge base with main, not the
#    remote's previous lane head; main's against main's remote head.
git fetch -q origin
base=$(git merge-base origin/main "$sha")
[ "$(scripts/hooks/push-base.sh refs/heads/lane/3 "$previous" "$sha")" = "$base" ] || fail "9: lane base"
[ "$base" != "$previous" ] || fail "9: the fixture cannot tell the bases apart"
[ "$(scripts/hooks/push-base.sh refs/heads/main "$main0" "$sha")" = "$main0" ] || fail "9: main base"
[ -z "$(scripts/hooks/push-base.sh refs/heads/feature/x "$previous" "$sha")" ] || fail "9: other ref"
passed=$((passed + 1))

# 10. After its PR merges and the forge deletes lane/3, the next push
#     starts again from main, though this clone's origin/lane/3 is stale.
git reset -q --hard "$bot"
git -C "$WORK/seed" fetch -q origin
git -C "$WORK/seed" checkout -q main
git -C "$WORK/seed" reset -q --hard origin/main
git -C "$WORK/seed" merge -q --no-ff -m merge-lane-3 origin/lane/3
git -C "$WORK/seed" push -q origin HEAD:main
git -C "$WORK/seed" push -q origin --delete lane/3
main2=$(remote refs/heads/main)
git rev-parse -q --verify refs/remotes/origin/lane/3 >/dev/null || fail "10: the fixture's stale ref is gone"
change lane-after-merge
: >"$GH_STATE"; : >"$GH_LOG"
push >/dev/null 2>&1 || fail "10: lane-push exited non-zero"
[ "$(remote refs/heads/lane/3)" = "$(git rev-parse HEAD)" ] || fail "10: lane/3 is not HEAD"
[ "$(git rev-parse HEAD^)" = "$main2" ] || fail "10: the restart did not start from main"
grep -q "pr create" "$GH_LOG" || fail "10: no new PR opened"
passed=$((passed + 1))

# 11. Deleting a lane branch is not gated.
: >"$CARGO_LOG"
hook "(delete) $zero refs/heads/lane/3 $sha" >/dev/null 2>&1 || fail "11: the hook refused a deletion"
[ ! -s "$CARGO_LOG" ] || fail "11: the hook ran gates on a deletion"
passed=$((passed + 1))

# 12. A base the hook cannot compute fails the hook instead of skipping it.
: >"$CARGO_LOG"
bad=$(printf 'deadbeef%.0s' 1 2 3 4 5)
if hook "refs/heads/x $bad refs/heads/lane/3 $zero" >/dev/null 2>&1; then
  fail "12: the hook passed a push whose base it could not compute"
fi
[ ! -s "$CARGO_LOG" ] || fail "12: the hook ran gates without a base"
passed=$((passed + 1))

# 13. The helper the hook runs by path is executable.
[ -x "$ROOT/scripts/hooks/push-base.sh" ] || fail "13: push-base.sh is not executable"
if mode=$(git -C "$ROOT" ls-files -s scripts/hooks/push-base.sh 2>/dev/null) && [ -n "$mode" ]; then
  [ "${mode%% *}" = 100755 ] || fail "13: push-base.sh is committed as ${mode%% *}"
fi
passed=$((passed + 1))

echo "$passed isolated shell scenarios passed"
