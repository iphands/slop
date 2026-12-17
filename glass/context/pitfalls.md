# Pitfalls & Gotchas — glass

Every bug, gotcha and trap — **especially anything that took more than one attempt to fix.** Read
before new work. Tag entries that actually bit `[OBSERVED YYYY-MM-DD]`; untagged entries are
hazards seeded from reading, not incidents.

Cross-cutting entries also go up to `../../context/pitfalls.md`; project-specific ones stay here.

<!-- Entry template (~200 words per half; quote the symptom verbatim):

# <Pitfall title>

## Problem
[OBSERVED YYYY-MM-DD] What happened, the exact error/output, why it was confusing, what was
tried first and why that failed.

## How to avoid
The fix, the rule that prevents it, and how to detect it early next time.

## Sources
- <project/sub-project>: `<short_filename>` (`<function_name>`)
-->

---

# A "retry until delivered" loop spins forever once the receiver has hung up

## Problem
[OBSERVED 2026-12-16] `crates/glassd/tests/ipc.rs` (stalled-client test) hung for 10 minutes
(`has been running for over 60 seconds`, then the 600 s tool timeout). The reader thread returned
as soon as it saw the last `seq`, which **dropped its `Subscriber`**. The main thread then looped
`while s.publish(&last).sent < 1 { … }` to make sure the last packet arrived — but the peer was now
closed, so every send hit `EPIPE`, the server removed the client, and `sent` stayed 0 forever. The
non-blocking fan-out did exactly what it is designed to do; the test logic assumed the client was
still there. It looked like a publisher bug ("publish blocks?") until the drop order was traced.

## How to avoid
Never loop on a delivery condition the peer can make permanently false. Signal completion
explicitly (an `AtomicBool` set by the reader), keep the reader's socket alive until it is joined
(return it from the thread), and give every wait loop a deadline that `assert!`s with a message.
In tests that can hang, poll (`latest()` + short sleep) rather than block in `recv()`. Run new
socket tests under `timeout 120 cargo test …` until they are known to terminate.

## Sources
- glass: `crates/glassd/tests/ipc.rs` (`stalled_client_never_blocks_publisher_or_starves_others`)
