---
node: platform
---

# Decision: macOS is the only supported platform

## Context

botsignal's value splits cleanly in two. Session discovery, state inference, the REST/WebSocket API, and the transcript window are OS-neutral — they read processes, tmux panes, and JSONL files. Desktop notification and click-to-focus are not: raising a notification and then activating a terminal and focusing a tmux pane requires native window-management APIs, which differ per OS and cannot be exercised without a real logged-in desktop session.

That second half is where the platform segment lives, and it is the half that decides how many platforms botsignal claims to support. Supporting a platform means someone can run the notification path against a real desktop and see whether it works. Claiming support for a platform no one can exercise produces code whose correctness is asserted rather than observed — the failure mode is silent, because an untested notification backend looks fine until a user depends on it.

Dropping a platform leaves a second question behind it: what an unsupported target does when someone builds and runs the daemon there anyway. `DefaultPlatform` resolves through `cfg(target_os)`, so an unmatched target falls to some default — and that default is the entire user-visible answer to "why is nothing notifying me?"

## Decision Elements

**Gate (inherited) — the crate builds and its test suite runs on a non-macOS host.** The test suite is this project's only verification surface: integration tests build the real crate and instantiate a platform, which is why a side-effect-free `NoopPlatform` is compiled unconditionally. Development and verification hosts are not all macOS. An option that makes the crate uncompilable off macOS removes the ability to check anything — including the OS-neutral majority of the system — from those hosts.

**Honesty of the unsupported-platform signal — major.** Turns on the *degrade loudly, never silently* tenet. A user on an unsupported OS must be told so by the software, not by inferring it from an absence of notifications. The worst outcome available here is a daemon that starts cleanly, lists sessions correctly, and never notifies, with nothing anywhere saying why.

**Preserved value on non-macOS hosts — moderate.** HLD goal 1 (every session in `GET /status` with an accurate state) and goals 3 and 4 are OS-neutral and work on any Unix with tmux. Only goal 2 (notify, click to pane) is platform-bound. An option's cost includes how much working functionality it removes from non-macOS hosts beyond the notification path it is actually retiring.

**Cost of carrying untestable platform code — major.** A backend that cannot be run against a real desktop still consumes review attention, breaks under refactors of the shared trait, and generates backlog items that can only be closed by reasoning rather than observation. Eight dropped Linux backlog items are the measured form of this cost.

**Cost of reversal — minor.** If a supported second platform becomes real, git history holds the removed backend, and the `Platform` trait boundary is unchanged by any option here.

## Options in the Domain

### A. Keep both macOS and Linux backends

Retain `src/platform/linux.rs` and its freedesktop-notification plus `xdotool` click path, continue to advertise Linux support, and work the open Linux backlog items as they arise.

- **Gate — passes.** Both backends compile under their own `cfg` arms.
- **Honesty — strong fit.** Nothing is unsupported, so nothing needs announcing.
- **Preserved value — strong fit.** Both platforms get the full feature set, in principle.
- **Untestable code — weak fit.** The Linux notification and click paths cannot be exercised against a real desktop session by anyone who maintains this project. Their correctness is asserted from code reading. The accumulated Linux backlog is the visible cost, including a Linux-only test file that did not compile against the current trait signature.
- **Reversal — strong fit.** Nothing is removed.
- **Summary:** full nominal coverage, purchased with a backend whose behavior is unverified.

### B. macOS only; non-macOS falls through to `NoopPlatform` with a loud startup warning

Delete the Linux backend. Narrow the `cfg` cascade to `macos` and a `not(target_os = "macos")` fallback that resolves `DefaultPlatform` to the existing `NoopPlatform`. On an unsupported target the daemon starts, discovers sessions, serves the full API, and emits an unmissable warning at startup stating that desktop notifications and click-to-focus are unavailable on this platform. "Unmissable" means written unconditionally to stderr, not through a log level a filter can suppress.

- **Gate — passes.** `NoopPlatform` is already compiled on every target and satisfies the whole trait.
- **Honesty — strong fit.** The one user-visible gap is announced in words at the moment the daemon starts, every start, on the stream an operator is already watching.
- **Preserved value — strong fit.** Everything that does not require a native desktop API keeps working; the daemon remains a usable read-only session dashboard on a non-macOS host.
- **Untestable code — strong fit.** The untestable backend is gone. What remains on non-macOS is a no-op with no behavior to get wrong.
- **Reversal — strong fit.** Reinstating a second backend is adding a `cfg` arm.
- **Summary:** removes the unverifiable claim rather than the working software, and pays for it with a warning that must be kept genuinely loud.

### C. macOS only; `compile_error!` on any non-macOS target

Delete the Linux backend and make the platform module refuse to compile unless `target_os = "macos"`, with a message naming macOS as the only supported platform. A user on another OS gets a build failure, not a daemon.

- **Gate — eliminated.** The crate cannot be built off macOS, so no test — including every OS-neutral test — can run there. The side-effect-free platform that integration tests depend on becomes unreachable on exactly the hosts that most need a cheap check.
- **Honesty — strong fit.** The strongest possible signal: the unsupported platform cannot produce a running daemon at all.
- **Preserved value — weak fit.** Removes the OS-neutral three quarters of the product from non-macOS hosts along with the notification path, though only the notification path is actually unsupported.
- **Untestable code — strong fit.** Same as B; the backend is gone either way.
- **Reversal — partial fit.** Reversible in principle, but any intermediate state — porting a backend, running the API on a Linux box — requires removing the guard first.
- **Summary:** maximum honesty about the unsupported half, bought by making the supported half unbuildable.

## Selection

**Option B: macOS only, with non-macOS resolving to `NoopPlatform` behind an unconditional startup warning.**

A and C are each eliminated by a single element. A fails the major *untestable code* criterion, which is the reason this decision exists: a backend nobody can run against a real desktop generates assertions instead of evidence, and the backlog it produced is the receipt. C fails the build-portability gate outright — it answers an honesty problem in the platform-bound quarter of the system by making the OS-neutral three quarters unbuildable, which is a larger loss than the claim it retracts.

B and C tie on honesty in principle, and B wins it in practice only if the warning is real. That is the one obligation this decision creates: the warning must be unconditional output, because a level-filtered log line reintroduces the silent no-op this decision exists to eliminate, while looking like it solved it. The *degrade loudly, never silently* tenet is what makes that obligation binding rather than advisory.

Committing to B forecloses advertising any second platform until someone can exercise its notification path against a real desktop, and it makes the startup warning load-bearing: it is now the only thing standing between a non-macOS user and an unexplained silence. Downstream it obligates the platform segment to emit that warning from `NoopPlatform`, narrows the `DefaultPlatform` cascade to two arms, and retires the Linux backend along with its specs, tests, and the `notify-rust` dependency.
