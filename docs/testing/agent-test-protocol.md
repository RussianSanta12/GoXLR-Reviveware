# Independent agent test protocol (Gate 2)

A **separate** agent runs this protocol on every PR. It starts from a fresh context, with no memory of writing
the change. The point is a second pair of eyes that doesn't share the author's assumptions.

## Prompt to give the agent

> You are testing pull request `<PR URL or branch>` of GoXLR-Reviveware. You did not write it. Follow
> `docs/testing/agent-test-protocol.md` exactly. Do not modify code on the PR branch; only report.
> Do not run any command that writes to a real GoXLR device (no `apply --yes`). Do not install drivers or
> firmware. Post your report in the format below.

## Steps

1. **Check out the branch** into a clean working copy or worktree.
2. **Automated checks.** Run each of these and record whether it passed or failed, along with any error output:
   - `cargo fmt --check`
   - `cargo clippy --all-targets -- -D warnings`
   - `cargo test`
3. **Safety review** (CONTRIBUTING.md §1). Read the diff and answer each question with evidence (a file and line number):
   - Can any code path write to the device without an explicit opt-in flag?
   - Does anything touch drivers or firmware, or open the USB device directly?
   - Is every value sent to the device clamped to the upstream range?
   - Does audio capture avoid changing system default devices, volumes or exclusive mode?
4. **Behaviour probes** for the feature being changed. For autotune:
   - Generate synthetic WAV files (silence, quiet noise, loud noise, a tone, speech-like bursts) and run
     `goxlr-autotune analyse` on them. Check that the suggestions are within range and make sense: louder
     noise should give a higher gate threshold, and a sibilant-heavy signal should give a higher de-esser.
   - Run `goxlr-autotune apply` **without** `--yes` and check that it only prints and sends nothing.
   - Try bad input (a missing file, an empty WAV, a stereo file, a 96 kHz file, a malformed config) and check
     that it fails with a clear message and doesn't panic.
5. **Docs.** Check that the manual test guide and config docs match the actual CLI flags and defaults.

## Report format (post as a PR comment)

```
## Agent test report: <branch> @ <commit>

### Automated checks
- fmt: PASS/FAIL
- clippy: PASS/FAIL
- test: PASS/FAIL (N passed, M failed)

### Safety review
- Device writes need opt-in: YES/NO (evidence)
- Drivers/firmware/USB untouched: YES/NO (evidence)
- Values clamped: YES/NO (evidence)
- Capture is read-only: YES/NO (evidence)

### Behaviour probes
- <probe>: <result>

### Findings
- [BLOCKING] ...
- [NON-BLOCKING] ...
```
