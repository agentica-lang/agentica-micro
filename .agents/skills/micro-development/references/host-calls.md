# Host calls that park, and board host modules

The rules are in `docs/design.md` sections 3 and 5 (`HostRegistry`, `Pending`,
`complete_host`, `on_cancel`, `Vm::host_open`); read them first. This is the
checklist for a PR that adds or changes a board host module or a call that
parks. Each point lists the test row that must exist, and each row needs a
mutant that kills it (`references/testing.md`).

Trace every state a ticket or resource can be in (parked, completed but not
resumed, resumed) and every way out (cancel, end of run, heap limit).

## Checklist

- **Owner.** The VM owns a completed outcome from `complete_host` on. A cancel
  never frees it, and the host never frees or keeps a resource because of a
  cancel; the one release comes after the hook.
  Row: cancel a task whose outcome is stored but unread; the host hears the
  ticket and the data once, and the resource is released once.
- **Cancel in the same turn.** The hook runs at the cancel, before the next
  instruction, so a read made later in that turn finds the data back in place.
  A board that learns of cancels only at the turn end reorders bytes.
  Row: cancel, then read in the same turn; the bytes come back in stream order
  (`xy`, not `yx`).
- **Cancel in a task tree.** One `Task.cancel` of a tree, or the end of the
  run, reports every parked call once, in no set order.
  Row: a tree of several parked reads cancelled together.
- **Stream order.** Give data back by its place in the stream, never by ticket.
  A silent reorder is worse than a loss.
  Row: several cancels in one tree, and a partial span taken again; assert the
  bytes in stream order.
- **The hook is required.** A parked call with no `on_cancel` hook fails with
  `RUNTIME-HOST` at its first use; install the hook before registering a
  function that can park. The hook must not panic (the cancel is lost), must
  not allocate without bound (it shares the heap, so reserve ahead) and cannot
  touch the VM (`run` holds it).
  Row: the no-hook run is refused; the hook runs with its room already reserved.
- **Prune per-ticket records.** A host that keeps data per completed ticket
  (where its bytes sit in a stream) drops it once `Vm::host_open(ticket)` is
  false. A read outcome is never reported, so the hook alone leaks the record.
  Row: after a read and after a cancel, the record count is back to zero.
- **Ticket ids are never reused.** Take them from a counter. A reused id makes
  a late cancel name the new call, and keeps `host_open` true for a stale
  record.
  Row: two calls in a row get different ids, also after the first was
  cancelled.
- **Heap limit.** Every allocation on the completion path is needed or
  fail-safe. A copy of an outcome that fails to allocate must not strand the
  call (no `Stuck`, no hang). Host I/O bypasses the VM cap (`docs/design.md`
  section 5).
  Row: the same program under a tight limit gives `RUNTIME-HEAP-LIMIT` or the
  normal result, never a lost byte, release or ticket.
- **Self-cycles.** A handle a program can store in a value it owns (a task, a
  channel, a resource) can form a cycle in the reference-counted VM, and nothing
  reclaims it.
  Row: hold the handle in a global and in its own result, then end the run.

## Where the rows live

`crates/core/vm/tests/host.rs` has the VM side of each point (for example
`a_stale_cancel_names_a_reused_ticket`,
`the_host_hears_a_cancel_before_the_next_call_of_the_turn`,
`parking_without_a_hook_is_refused`,
`one_cancel_of_a_task_tree_reports_every_parked_read_once`,
`a_ticket_is_open_while_parked_or_unread`). A board adds its own rows over
`FakeHost` for what only the board does: stream order, pruning, its own limits.
Time the input to the event: complete the read in the same turn as the cancel,
not before or after it.
