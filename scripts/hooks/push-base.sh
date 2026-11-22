#!/usr/bin/env bash
# The base the pre-push hook diffs a push against, or nothing for a push it
# does not gate:
#
#     scripts/hooks/push-base.sh <remote ref> <remote sha> <local sha>
#
# A push to main is gated against main's head on the remote when this clone
# has that commit, else against the last fetched origin/main. A push to a
# lane branch (lane/<n>, scripts/hooks/lane-push.sh) is gated against its
# merge base with origin/main: everything its pull request adds to main, not
# only what it adds to the lane's previous push. Any other ref prints nothing.
# A git failure exits non-zero, so the hook fails instead of skipping.
set -euo pipefail
rref=$1 rsha=$2 lsha=$3
zero=0000000000000000000000000000000000000000
case $rref in
  refs/heads/main)
    if [ "$rsha" != "$zero" ] && git cat-file -e "$rsha^{commit}" 2>/dev/null; then
      echo "$rsha"
    else
      git merge-base origin/main "$lsha"
    fi
    ;;
  refs/heads/lane/*) git merge-base origin/main "$lsha" ;;
  *) ;;
esac
