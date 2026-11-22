#!/usr/bin/env bash
# Push this worktree's commits to its lane branch and open a pull request:
#
#     LANE_N=<n> scripts/hooks/lane-push.sh
#
# Every change reaches main through a pull request (GOVERNANCE.md), so a lane
# pushes lane/<n>, never main, and opens a draft pull request against main
# when none is open. Marking it ready, approving it and merging it are the
# accountable owner's. Other writers push to the branch too (CI's
# scripts/ci/push-branch.sh lands regeneration merges on it), so the branch is
# never rewritten: only its first push, when the remote has no lane/<n>,
# rebases onto origin/main; every later push is a plain fast-forward, and the
# forge refuses it while the branch holds commits this worktree lacks. The
# push lock (beside the build dir's hooks lock) is held through the pre-push
# hook's tests and the push, so the lanes on this machine take turns with the
# build dir they share.
set -euo pipefail
case ${LANE_N:-} in
  '' | *[!0-9]*) echo "lane-push: set LANE_N to this worktree's lane number" >&2; exit 2 ;;
esac
root=$(git rev-parse --show-toplevel)
cd "$root"
branch=lane/$LANE_N
build=${CARGO_BUILD_BUILD_DIR:-/home/user/uorust-engine/target}
mkdir -p "$build"
exec 8>"$build/.push.lock"
flock 8
# The remote decides whether the branch exists; a local origin/<branch> can
# outlive the branch on the forge.
git fetch -q origin
found=0
git ls-remote -q --exit-code origin "refs/heads/$branch" >/dev/null || found=$?
case $found in
  0) ;;
  2) git rebase -q origin/main ;;
  *) echo "lane-push: cannot read origin's $branch (ls-remote exit $found)" >&2; exit 1 ;;
esac
if ! git push origin "HEAD:refs/heads/$branch"; then
  echo "lane-push: the push was refused (above); if $branch has commits this worktree lacks, merge origin/$branch first" >&2
  exit 1
fi
state=$(gh pr view "$branch" --json state -q .state 2>/dev/null || true)
if [ "$state" != OPEN ]; then
  # Title and body from HEAD's own history: `--fill` reads the local ref
  # lane/<n>, which a worktree on another branch name does not have.
  gh pr create --draft --base main --head "$branch" \
    --title "$(git log -1 --format=%s HEAD)" \
    --body "$(git log --format='- %s' origin/main..HEAD)"
fi
gh pr view "$branch" --json url -q .url
