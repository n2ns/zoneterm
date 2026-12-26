# Windows PTY resource use

This directory contains the library sources, manifest, README and Apache license
from the crates.io release of alacritty_terminal 0.26.0 (upstream commit
94e7c8874e526b1e67b349d9ba30ddf81669119e). The archive SHA-256 is
`bda177466b9524d59f1b12f0dd30b68696788e9992a7e959021c4a0ed96fcf59`.
The external reference fixtures and their test target are omitted.

In `conpty.rs`, the creator releases
both console pipe handles and the primary thread handle after CreateProcessW,
owns the pseudoconsole throughout startup, frees the attribute list, and
loads the API once. In `child.rs`, the watcher owns the process handle and
waits for pending callbacks before releasing its context. If the child exits
before IOCP registration, the watcher posts the pending exit on registration.

With `Options::leave_job`, `conpty.rs` starts the shell outside the job of the
application. ZoneTerm sets it for PowerShell and the Command Prompt, so that programs
with a window of their own outlive the terminal. The application test
`closing_a_windows_shell_spares_the_programs_with_a_window_of_their_own` covers it.

On Windows, `event_loop.rs` uses 64 KiB per read buffer or pipe ring.
Each PTY drains up to 32 IOCP completions per poll instead of reserving 1024 slots.
After a full read it schedules another drain because piper only registers
a waker on Pending. When write interest resumes, the writer polls for space
to arm a wake even if the previous packet filled the ring exactly. The reader
distinguishes EOF from WouldBlock. After a
child exit the event loop waits up to 250 ms for outstanding ConPTY reads
and flushes an unfinished synchronized update before publishing the exit.
Only pipe waits count toward this timeout. To avoid an endless drain if a
descendant keeps writing, the reader allows 256 more full parser batches.
The application runs the loop on its PTY startup worker. A failed resize,
I/O error or panic sends `PtyError` before ConPTY teardown, allowing the
session to release its job. Both Windows pipe workers report failures through IOCP
even when the last packet already entered the ring. A queued child exit takes priority.
The tests in `engine/src/session/exit_test.rs` cover
the full ring, abnormal termination and final output ordering.

On macOS, dropping the PTY in `tty/unix.rs` closes the master if the child
has not exited one second after the hangup signal. A shell that missed the signal during its
startup then still exits, and any other has time to signal its jobs. The tests
`closing_ends_a_shell_that_missed_the_hangup_signal` and
`closing_busy_tab_reaps_its_shell_and_its_jobs` cover this.

In `grid/storage.rs`, spare rows grow in batches of 128 on Windows (1,000
elsewhere, as upstream) without reducing the history limit.
The alternate screen is allocated at its first use with the current grid
dimensions, retained across screen switches and released on full reset.

ZoneTerm also adds explicit history compaction for inactive terminals. In
`grid/row/compact.rs`, old rows store UTF-8 text and runs of identical cell
attributes. Reads restore a single row and edits return it to normal storage.
`grid/row.rs` preserves the existing row and serialization interfaces.
`grid/storage.rs` swaps whole rows without assuming a fixed memory layout.
`grid/resize.rs` can widen hard lines lazily. When narrowing, it skips only
rows beyond the existing history limit, at a hard line boundary with no
scroll anchor. `term/mod.rs` exposes bounded compaction and handles printable
single-column ASCII directly when neither insertion nor wrapping applies.
The batched input_ascii path borrows the destination row once. It falls back
to individual writes for insert mode, wraps, wide cells and extra attributes.
The application test batched_ascii_matches_bytewise_input compares both paths.

When reading scrollback, `grid/resize.rs` tracks the first visible cell through
column reflow in oldest-first output order. It retains a nonzero offset while
history remains, so a taller pane does not restart automatic scrolling.
Only scrolling that moves rows into history advances the reading offset.
Clearing above the cursor includes the first row when the cursor is on row two.
The application tests in `engine/src/session/scrollback.rs` exercise this behavior.

`grid/mod.rs` counts rows dropped from the oldest end of history in `Grid::dropped`:
rotating a full history, lowering the history limit and clearing it. Find results
count their rows after that value, so output never moves an earlier hit. A resize
or a screen switch still invalidates them. The application tests in
`engine/src/session/find.rs` exercise this.

For wide characters, `term/mod.rs` blanks partial glyphs at both edges of
a character deletion and resolves a selected wrap placeholder on the next
row. In `grid/resize.rs`, a wrap placeholder does not count as a source
cell when remapping the cursor. Run `cargo test --locked --test wide_cells`
from the project root to check these paths.

When evaluating an upstream replacement, run the following on Windows with
Ubuntu_26 to check handle growth, shutdown and large I/O.

```powershell
cargo test --locked --lib session::tests:: -- --ignored --test-threads=1 --nocapture
cargo test --locked --lib -- session::scrollback session::exit_test --include-ignored --test-threads=1
```

Term forwards the private OSC callbacks from VTE to the PTY event listener.
Keep these synchronous with title changes. Run the application test
`native_events_follow_foreground_changes_at_every_read_boundary`.
Color query formatters capture the current OSC override at parse time.
The caller supplies only the fallback palette color. See
`color_queries_snapshot_each_override_and_reset_in_one_read`.
