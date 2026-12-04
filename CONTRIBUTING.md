# Contributing to GoXLR Reviveware

Reviveware builds **on top of** the public [GoXLR Utility](https://github.com/GoXLR-on-Linux/goxlr-utility)
(MIT). We depend on its published crates (for example `goxlr-ipc` and `goxlr-types`), pinned to a release tag.
We do not copy its code into this repository.

> **Upstream AI policy.** The GoXLR Utility does not accept AI-written code, commit messages, PR text or docs
> (see its `AI_POLICY.md`). Work in this repository is AI-assisted, so it **must not be submitted upstream as-is**.

---

## 1. Safety rules (these override everything else)

People use this project on the computer they stream and work from. A change must never leave someone without a
working microphone.

1. **No device writes by default.** Any command that changes GoXLR settings must be opt-in (for example
   `--apply`), show exactly what it will change first, and offer a way to undo the change.
2. **Never touch drivers or firmware.** No code in this repository installs, removes or updates drivers, and none of it
   flashes firmware. Do not commit driver or firmware binaries; link to them instead.
3. **Never talk to the USB device directly.** Settings go only through the GoXLR Utility daemon's public API.
   The official TC-Helicon app and the GoXLR Utility must never control the device at the same time. Tools must
   say so before they connect.
4. **Recording is read-only.** Audio capture opens an input device in normal shared mode. It must not change
   the system's default devices, volumes or exclusive-mode settings.
5. **Clamp everything.** Every value sent to the device must be clamped to the range the upstream crate allows
   (for example EQ −9..9 dB, gate threshold −59..0 dB, compressor threshold −40..0 dB).

## 2. Branches

- `main` is always releasable. Never commit to it directly; all changes go through a pull request.
- Branch names use the form `<type>/<short-description>`, for example `feat/autotune-prototype` or `fix/gate-clamp`.

## 3. Commit rules

Use [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <summary in the imperative, ≤ 72 chars>

<optional body: what changed and why, wrapped at 72 chars>

<optional trailers, e.g. Co-Authored-By:>
```

- **type**: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`.
- **scope**: the area touched, for example `autotune`, `docs`, `ci`.
- Keep each commit focused on one logical change. It must build and pass `cargo test` on its own.
- If AI tools helped write a commit, add a `Co-Authored-By:` trailer naming the tool.
- Never commit secrets, recordings of people's voices, driver or firmware binaries, or `target/` build output.

## 4. Pull request rules

Every PR uses the template in `.github/pull_request_template.md`. A PR can merge only when **all three**
test gates below are complete and recorded in the PR.

### Gate 1: Automated tests (CI)
- `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` all pass (CI runs them on Windows).
- New logic comes with unit tests. Bug fixes come with a test that fails without the fix.

### Gate 2: Independent agent test
- A **separate** AI agent tests the PR. It starts with a fresh context and must not be the agent that wrote the
  change. It follows [docs/testing/agent-test-protocol.md](docs/testing/agent-test-protocol.md).
- The agent posts its report as a PR comment: what it ran, what passed, what failed and any safety concerns.
- Every **blocking** finding is fixed, or the owner explains in writing why it won't be fixed, before merging.

### Gate 3: Hands-on owner test
- The repository owner tests on real hardware by following the feature's manual test guide (for example
  [docs/testing/manual-test-autotune.md](docs/testing/manual-test-autotune.md)) and ticks each step in the PR.
- If a feature changes behaviour the owner will notice, its PR must add or update a manual test guide.

### Merging
- Use **squash merge**. The squash commit message must follow the commit rules above.
- Delete the branch after merging.
