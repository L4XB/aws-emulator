Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: bcd75ae798954067cd6c68b8ac9d1d533f723388

# CreateMonitor applies the resource-list ceiling to the DEDUPED list, after fingerprinting, not to the request's own lists like its sibling write paths

_Filed: 2026-12-27T19:08:08Z_
_Operation: CreateMonitor | Class: validation_

> _Note: this issue was identified against the code base at commit `bcd75ae798954067cd6c68b8ac9d1d533f723388`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_MONITOR_RESOURCES` is documented as two things at once: the most entries one monitor's stored list holds AND "the most entries one request may name in any ONE of its resource lists (`CreateMonitor`'s two, `UpdateMonitor`'s four)". Every other write path of a resource list in this crate enforces the request half of that rule on the request's own list length, before any work is done over it:

* `UpdateMonitor` calls `state::request_overflow(&input)` as the very first thing in `handle`, before the lock, before the monitor is read and before the request is fingerprinted;
* `UpdateScope` runs the same loop over `to_add.len()` / `to_delete.len()` "Before the store is reached at all".

`CreateMonitor` does neither. It (1) computes `monitor_create_fingerprint(&input)` — which internally calls `deduped_entries` over both raw request lists and feeds every identity into SHA-256 — and only afterwards (2) dedupes the lists again and (3) measures the ceiling against the DEDUPED lengths.

Two consequences, both from input the model admits:

1. The documented per-request ceiling is not enforced. `MonitorLocalResources`/`MonitorRemoteResources` carry no `@length` max (the handler's own comment says so), so a `CreateMonitor` may name 150 `localResources` entries of which 100 are distinct: the deduped length is 100, `100 > 100` is false, and the create is ACCEPTED — even though the constant's own doc says 100 is "the most entries one request may name in any ONE of its resource lists (`CreateMonitor`'s two...)". The identical request shape routed through `UpdateMonitor.localResourcesToAdd` is refused by `request_overflow` on its raw length.
2. The bound does not bound the work. Because the request list is unbounded by the model and the ceiling is only consulted after step (1) and (2), a single create naming an arbitrarily long `localResources` list (e.g. a million repeats of one entry) builds a `BTreeSet` over it and digests it twice before anything checks a length — the exact ordering `request_overflow`'s doc says the update path exists to avoid ("every later step — the work the merge does, and the digest the remembered `clientToken` keeps — is derived from a request this ceiling already bounds").

The handler's own comment claims parity it does not have: "with the same ceiling `UpdateMonitor` enforces, so the cap cannot be sidestepped by creating the oversized monitor instead of growing it" — but `UpdateMonitor` enforces the ceiling twice (on the request's lists and on the merged result) and `CreateMonitor` only on the deduped result.

## Evidence

The rule, stated by the constant — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:182-196`:

    /// The most entries one monitor's `localResources` or `remoteResources` list
    /// holds, and the most entries one request may name in any ONE of its resource
    /// lists (`CreateMonitor`'s two, `UpdateMonitor`'s four).
    ///
    /// Neither `MonitorLocalResources` nor `MonitorRemoteResources` carries a
    /// `@length`, so nothing before a handler caps how long these lists grow, and an
    /// entry's `identifier` is caller-chosen free text: without a ceiling here a
    /// caller repeating `UpdateMonitor` with fresh identifiers grows one record — and
    /// the work every later call does over it — without limit.
    pub const MAX_MONITOR_RESOURCES: usize = 100;

The sibling that enforces it on the REQUEST, first — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:998-1002` (doc of `request_overflow`):

    /// This is the FIRST thing the handler checks, before it reads the monitor,
    /// fingerprints the request or merges anything: no list a monitor may hold can
    /// name more entries than a monitor holds, whether it adds them or removes them,
    /// so every later step — the work the merge does, and the digest the remembered
    /// `clientToken` keeps — is derived from a request this ceiling already bounds.

...and its call site, `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_monitor.rs:202-212`:

    // Before this request reaches the store at all: no resource list a monitor
    // may hold can name more entries than a monitor holds, whether it adds them
    // or removes them. Refusing that first is what keeps every later step — the
    // merge's work and the fixed-size digest a remembered `clientToken` keeps —
    // derived from a bounded request.
    if let Some((member, reason)) = crate::state::request_overflow(&input) {

The same belt on the scope side — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_scope.rs:184-194`:

    // Before the store is reached at all: neither list this request carries
    // may name more targets than one scope holds. ... this is the belt the
    // monitor lists wear too (`state::request_overflow`), so one request can
    // never allocate past the ceiling the stored list is held to below.
    for (member, named) in [
        ("resourcesToAdd", to_add.len()),
        ("resourcesToDelete", to_delete.len()),
    ] {
        if named > crate::state::MAX_SCOPE_TARGETS {

The path that does neither — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_monitor.rs:215` (the digest, taken over the raw request lists, FIRST):

    let fingerprint = crate::state::monitor_create_fingerprint(&input);

(`monitor_create_fingerprint` walks both raw lists: `src/state/create_tokens.rs:137-141` — `hash_resources(&mut hasher, &deduped_entries(&input.local_resources));`)

then `create_monitor.rs:271-292`, the ceiling measured against the already-deduped lists:

    let local_resources = crate::state::deduped_entries(&input.local_resources);
    let remote_resources =
        crate::state::deduped_entries(input.remote_resources.as_deref().unwrap_or_default());

    // Neither resource list carries a `@length`, so the boundary validator caps
    // neither: a monitor this emulator cannot hold is refused here, with the
    // same ceiling `UpdateMonitor` enforces, so the cap cannot be sidestepped by
    // creating the oversized monitor instead of growing it.
    for (member, named) in [
        ("localResources", local_resources.len()),
        ("remoteResources", remote_resources.len()),
    ] {
        if named > crate::state::MAX_MONITOR_RESOURCES {

The model side that makes the request unbounded (`smithy_query(query="operation",operation="CreateMonitor")`): `"localResources": {"target": "MonitorLocalResources", "length": {"min": 1}, "required": true}` — a minimum only, no maximum; `"remoteResources": {"target": "MonitorRemoteResources"}` — no `@length` at all.

Test coverage: `tests/all/monitor_local_resource_floor.rs` covers the monitor list floor/ceiling refusals and `tests/all/control_plane_updates.rs` covers `UpdateMonitor`'s refusals; neither exercises a `CreateMonitor` whose raw list is over the ceiling but whose deduped list is not, which is why the divergence is unobserved.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:182-184`: the ceiling is documented as "the most entries one request may name in any ONE of its resource lists (`CreateMonitor`'s two, `UpdateMonitor`'s four)".
2. Read `src/ops/update_monitor.rs:202-212`: `UpdateMonitor` enforces that request-level half with `state::request_overflow(&input)` before the lock, before the monitor is read and before the request is fingerprinted.
3. Read `src/ops/create_monitor.rs:215` and then `src/ops/create_monitor.rs:271-292`: `CreateMonitor` fingerprints the raw request (which dedupes and digests both lists) first, and only then measures `MAX_MONITOR_RESOURCES` against the DEDUPED list lengths. No check is ever made against `input.local_resources.len()` / `input.remote_resources.len()`.
4. Send `CreateMonitor` with a `localResources` list of 150 entries whose identities collapse to 100 distinct `(type, identifier)` pairs (e.g. each distinct entry repeated, plus 50 repeats). The deduped length is 100, `100 > 100` is false, and the create is accepted — while the constant's own doc says 100 is the most entries one request may name in that list, and the same 150-entry list sent as `UpdateMonitor.localResourcesToAdd` is refused 400 by `request_overflow`.
5. Send `CreateMonitor` with a `localResources` list of one entry repeated an arbitrary number of times (the model places no `@length` maximum on `MonitorLocalResources`). `monitor_create_fingerprint` (`src/state/create_tokens.rs:131-144`) builds a `BTreeSet` over every entry and SHA-256s the result, and `deduped_entries` does it again, all before any length is compared against the ceiling — the ordering `request_overflow`'s doc (state.rs:998-1002) says the update path exists to avoid.
