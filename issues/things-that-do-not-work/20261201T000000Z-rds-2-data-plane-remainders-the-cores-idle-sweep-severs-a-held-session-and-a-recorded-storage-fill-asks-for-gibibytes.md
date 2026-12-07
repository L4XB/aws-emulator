Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.serverless-v2-open-connection-blocks-auto-pause rds.storage-autoscaling-triggers-on-usage-threshold
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.serverless-v2-open-connection-blocks-auto-pause|_sql_rows#18|OperationalError|cur.execute(statement)
Issue-Key: rds.storage-autoscaling-triggers-on-usage-threshold|_fill_storage_with_retry#20|Timeout|time.sleep(15)
Issue-Commit: 616e510b6c9fc5a742ae081415d2f4cf49efcb62

# rds: the two remainders of the data-plane bundle — the CORE's idle sweep severs a session a client is holding, and the recorded storage fill asks the emulator to store gibibytes

> _Note: this is the remainder of
> `issues/things-that-now-work/20261129T120000Z-rds-2-data-plane-causes-an-idle-serverless-v2-session-is-severed-and-storage-autoscaling-cannot-fire.md`,
> which is itself the remainder of
> `issues/things-that-now-work/20261123T041052Z-rds-7-net-new-causes-a-copied-snapshot.md`.
> The capability that bundle's cause 2 asked for — the storage a DB instance HAS being its
> `AllocatedStorage`, the published low-storage condition measured against it, the raise growing
> it, and the `FreeStorageSpace` series reporting it — is implemented and driven end to end by
> `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/instance_storage_capacity.rs`. What
> is re-filed here is what still makes the two recorded units diverge, so neither is recorded as
> working. Each remainder carries the Issue-Key of the unit that still diverges._

## Operation
CreateDBCluster

## Description

=== Remainder 1 of 2: an idle Aurora Serverless v2 session is severed mid-statement by the core's own idle sweep — VENDOR BLOCKER ===
AWS: an Aurora Serverless v2 PostgreSQL cluster accepts a session at its endpoint and holds it
open; while a connection is open the cluster does not auto-pause, so a statement issued after the
`SecondsUntilAutoPause` floor (300 s) has elapsed still succeeds on that same session.
Emulator: the session is established but a later `cur.execute(...)` fails with
`psycopg.OperationalError: consuming input failed: SSL error: unexpected eof while reading`.
Why: a client that keeps a pooled connection open loses it without a protocol-level close, and the
documented "an open connection blocks auto-pause" guarantee is inverted.
Where it is: NOT in this service. Its auto-pause state is already correct — a cluster with any open
session is not idle and a paused one resumes on the next login
(`services/service-com-amazonaws-rds-amazonrdsv19/src/state/serverless_capacity.rs`,
`settle_idle_clocks`). The connection is closed by the read-only CORE:
`vendor/server/src/listener_guard.rs:42` sets `IDLE_TIMEOUT_SECS = 300`, and
`vendor/server/src/listeners.rs:234` — `tcp_plaintext`, the constructor an in-band-TLS wire MUST
use so the handler sees the client's PostgreSQL `SSLRequest` — passes that constant to
`serve_native` with no way to override it, so `idle_elapsed` drops any connection that has made no
byte of progress for 300 s. The core already HAS the mechanism, `tcp_with_idle`
(`vendor/server/src/listeners.rs:213`), but only on the TLS-from-byte-0 constructor, which cannot
serve a client that negotiates encryption in band. No handler-side change can prevent it: the
PostgreSQL protocol has no server-initiated keepalive, `ActivityStream` resets only on a byte of
real progress, and writing unsolicited traffic to defeat the sweep would be protocol noise no real
server sends.
Required core change: a `Listeners::tcp_plaintext_with_idle` (or a raised/disabled idle sweep for a
native listener whose protocol holds long-lived sessions), after which this data plane can keep an
idle session open for as long as the client holds it. Until then this is a vendor blocker and
nothing inside `services/` can close it.
Traces: rds.serverless-v2-open-connection-blocks-auto-pause.

=== Remainder 2 of 2: the recorded storage-autoscaling check asks for a fill no in-process emulator can store ===
AWS: with `MaxAllocatedStorage` set above `AllocatedStorage`, RDS autoscales storage once free
space crosses the documented threshold (10% free), raising `AllocatedStorage` and passing the
instance through `storage-optimization`.
Emulator: the trigger and the storage behind it now work — a client that fills its database over
the wire crosses the published threshold, reads the condition back on the instance's own
`FreeStorageSpace` series, has `AllocatedStorage` raised with no `ModifyDBInstance` call, and has
the write that had no room served on the raised storage
(`src/state/storage_autoscaling.rs`, `src/state/instance_metrics.rs`,
`src/state/data_plane/sql_engine.rs`; `tests/all/instance_storage_capacity.rs`). The RECORDED check
nevertheless still ends at `Error: Check timed out after 600.0s` inside its own
`_fill_storage_with_retry` loop.
Where it is: the quantity, not the trigger. The storage an instance has in this process is its
`AllocatedStorage` at a CHOSEN scale — `ENGINE_BYTES_PER_ALLOCATED_GIB` in
`src/state/storage_autoscaling.rs`, one mebibyte of this process's storage per gibibyte of the
allocation, bounded by what one database of the engine may grow to
(`src/state/data_plane/sql_engine.rs`, `MAX_DATABASE_PAGES`, 64 MiB). So every storage figure a
client reads — `FreeStorageSpace` included — is that same projection of the engine's real page
count and is NOT a byte-accurate series: an instance holding ~20 MiB of engine data reports a
20 GiB allocation fully used. That is what lets the published condition be reached at all, but it
does not help a client that writes the bytes themselves: the recorded check fills ~92% of a 20 GiB
volume in a handful of chunks between its 15-second sleeps, and a single statement carrying
hundreds of mebibytes is refused for want of room (correctly, under `53100`) and stores nothing,
so the fill never progresses and the loop spends its whole budget retrying.
Fix: whatever lets a client's own gibibytes be accounted without being held — storage the engine
accounts for a write that it does not keep every byte of is a fabrication and must not be written,
so this needs either a core bound that admits far more data per instance than the 64 MiB one
database may grow to, or an accounting seam that is honest about what it holds. Raising the
engine's page ceiling alone is the memory-exhaustion bound that ceiling exists for.
Traces: rds.storage-autoscaling-triggers-on-usage-threshold.

## Evidence
Remainder 1: `psycopg.OperationalError: consuming input failed: SSL error: unexpected eof while reading`,
raised from `cur.execute(statement)` on an already-established session held idle past 300 s.
Remainder 2: `Error: Check timed out after 600.0s`, inside `_fill_storage_with_retry` at its
`time.sleep(15)`, with the instance's `AllocatedStorage` never rising above its initial value —
unchanged by the capacity, the `FreeStorageSpace` series, the `disk_full` condition and the row
generators the fix for the parent issue added.

## Steps to Reproduce
Remainder 1: CreateDBCluster(Engine=aurora-postgresql) with ServerlessV2ScalingConfiguration
SecondsUntilAutoPause=300 and a writer member, poll to available, open a PostgreSQL session, hold it
idle ~360 s, then issue a statement on the SAME session — it must succeed rather than fail with an
SSL EOF.
Remainder 2: CreateDBInstance(Engine=postgres, AllocatedStorage=20, MaxAllocatedStorage=<higher>),
poll to available, then write ~18 GiB of rows over the wire in a few statements — each must be
served rather than refused for want of room — and poll DescribeDBInstances for a raised
`AllocatedStorage`. Filling the storage in mebibyte-sized statements instead already works and is
what `tests/all/instance_storage_capacity.rs` drives.
