Turn the queue into a scheduler: `new Scheduler({ parallel = 1, log = createLog() })` in src/scheduler.js, exported from src/index.js. `Queue` stays as it is.

`add(name, run, { priority = 0, retries = 0, backoff = 100, timeout = 0, signal } = {})` starts the job as soon as there is room and returns a promise of its result. Higher priority first, equal ones in order of adding; a running job is never interrupted for another. `run(signal)` gets an AbortSignal of its own for every attempt.

- A failed attempt is repeated up to `retries` times, after `backoff * 2^(attempt-1)` ms (first repeat after `backoff`). A job that waits for its next attempt does not take up room; when the time is over it queues by its priority.
- `timeout` ms per attempt: the attempt's signal aborts and the attempt counts as failed, also when `run` ignores the signal.
- `signal` cancels a waiting, running or pausing job: the promise rejects with the signal's reason at once, no further attempt, the room is free.
- After the last failed attempt the promise rejects with that error (timeout: an Error whose name is `TimeoutError`).
- The log gets one line per event: `start NAME`, `success NAME`, `retry NAME`, `failure NAME`, `cancel NAME`.
- `idle()` resolves when nothing is running, waiting or pausing.

Add tests. Run `npm test`.
