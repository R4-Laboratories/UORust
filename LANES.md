# Machine lanes

How an agent session works on UORust when it is asked to advance the
evaluator. The register, not the prompt, carries the work: a session reads its
queue from the files below and needs no other brief.

## Work queue

- `crates/uorust/core/frontier.toml` and `crates/uorust/std/frontier.toml`:
  the `[embedding]` totals and the `[[construct]]` queue, ranked by bodies
  blocked. CI's core.yml and std.yml shards write them; never edit them.
- Take the largest construct first. Close it as evaluator machinery
  (`crates/uorust/assets/embed/src/Mir.lex.tex`, `crates/uorust/src/embed.rs`,
  `crates/uorust/src/layouts.rs`), derived from rustc's own data (MIR, layouts,
  `crate::mir::spec`, core's fallback bodies), never per body.
- Where core gives an intrinsic a fallback body (`#[rustc_intrinsic]` with a
  body), the evaluator runs that body; only intrinsics without one are modelled.

## Rules

- Push with `LANE_N=<n> scripts/hooks/lane-push.sh`, not `git push`. It pushes
  the worktree's commits to the lane's own branch `lane/<n>`, never to main,
  and opens a draft pull request against main when none is open. It holds the
  machine's push lock through the hook's tests and the push.
- A lane's work reaches main only through that pull request. The accountable
  owner reviews it, approves it and merges it after `just vv` passes
  (GOVERNANCE.md). A lane never merges its pull request and never deletes its
  branch.
- A lane never force-pushes its branch: CI's regeneration commits land on it
  too (`scripts/ci/push-branch.sh`). When `lane-push.sh` reports the branch
  has commits the worktree lacks, merge `origin/lane/<n>`. When the pull
  request is behind main or conflicts with it, merge `origin/main`. Then push
  again.
- After the owner merges, run `git fetch --prune origin` and
  `git reset --hard origin/main` before new work. The next push starts the
  branch again from main.
- Use the versioned hooks (`git config core.hooksPath scripts/hooks`, `LANE_N`
  per worktree). They gate a push to `lane/<n>` as they gate one to main.
  Never `--no-verify`, never weaken a gate, no magic numbers, and the
  translator ratchet never grows.
- A code pull request stays red until generate's regeneration commit lands on
  its branch. Dispatching `generate.yml --ref lane/<n>` is the owner's action,
  and a lane dispatches it only when the owner asks on that pull request. Each
  dispatch costs Actions minutes.
- Don't run `uorust mir .` locally; CI owns the dumps (`scripts/mir/fetch-mir.sh`
  fetches them).
- In hand-written `.lex.tex` sources, write a list of more than a few records
  as balanced `prim append` halves (as `embed.rs` `term_list` does), not one
  nested cons chain: the pinned SDK's linker has a nesting bound (LLP2001).
- Push few, large commits. Report: commits, the pull request, blocked counts
  from CI before and after it, and what is left.
