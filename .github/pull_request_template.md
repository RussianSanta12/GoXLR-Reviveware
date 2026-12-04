## What does this change?

<!-- One or two sentences. Link any issue. -->

## Safety check (see CONTRIBUTING.md §1)

- [ ] Nothing writes to the GoXLR unless the user explicitly opts in (for example `--apply`)
- [ ] No driver or firmware is installed, changed or committed
- [ ] No direct USB access; device changes go only through the GoXLR Utility daemon API
- [ ] Every value sent to the device is clamped to the range upstream allows

## Gate 1: Automated tests

- [ ] `cargo fmt --check` passes
- [ ] `cargo clippy -- -D warnings` passes
- [ ] `cargo test` passes (CI is green)
- [ ] New or changed logic has unit tests

## Gate 2: Independent agent test

<!-- A separate agent with a fresh context runs docs/testing/agent-test-protocol.md and comments its report. -->

- [ ] Agent report posted as a PR comment (link: )
- [ ] All blocking findings fixed or answered in writing

## Gate 3: Hands-on owner test

<!-- The owner follows the manual test guide on real hardware and ticks each step. -->

- Guide used: `docs/testing/...`
- [ ] All steps in the guide were completed
- [ ] Microphone and computer work normally afterwards (official app / Utility unaffected)

Notes from hands-on testing:
