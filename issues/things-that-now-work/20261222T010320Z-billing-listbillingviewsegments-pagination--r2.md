Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: fdf4de3321da7d6d8c9a7b64bf09c14530ff8069

# The segment page cursor truncates sub-second instants, so two refined segments of one record share a key and the resumed page drops one

_Filed: 2026-12-22T01:03:20Z_
_Operation: ListBillingViewSegments | Class: pagination_

> _Note: this issue was identified against the code base at commit `fdf4de3321da7d6d8c9a7b64bf09c14530ff8069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListBillingViewSegments` walks a view's recorded timeline refined by the account-relationship timeline: one stored record reports as SEVERAL entries when a relationship changed inside its period, and each entry is cut under the key `entry_key(record_key, begin_secs)`. That key renders the entry's begin instant as WHOLE SECONDS (`begin_secs.max(0.0) as u64`), while the instants the entries actually begin at carry sub-second precision — the requested `timeRange.beginDateInclusive` is read through `date_time_secs`, which keeps `subsec_nanos`, and the relationship change instant is Organizations' own `JoinedTimestamp`, read the same way.

So two entries of one record that begin inside the same whole second (the request's own begin bound, and a relationship change later in that same second) get the IDENTICAL key, which contradicts the function's own doc ("Keys built this way rise strictly through the walk"). The handler then resumes a page with a STRICTLY-GREATER comparison against that key, so the second entry — a different segment, with a different `managementAccountId` — is dropped from the resumed page and the walk ends with no `nextToken`: a silently incomplete 200 in which a segment the first page never reported can never be reached.

The same truncation is in the segment's STORE key, whose own doc claims it replaces "a record of the same view that began at the same instant" — two records of one view that began at different instants inside one second replace each other instead.

## Evidence

The cursor's own promise, and the truncation that breaks it — services/service-com-amazonaws-billing-awsbilling/src/state/billing_view_segments.rs:229-236:
```
/// A record can report as several entries, so a cursor naming only the record
/// would resume a page before entries the previous one already returned. Keys
/// built this way rise strictly through the walk — record key first, then the
/// entry's own begin — which is the order the pages are cut in.
fn entry_key(record_key: &str, begin_secs: f64) -> String {
    let began = begin_secs.max(0.0) as u64;
    format!("{record_key}\u{1f}{began:0>20}")
}
```

The resumed page drops an entry whose key EQUALS the cursor — src/ops/list_billing_view_segments.rs:530-534:
```
matched.retain(|entry| {
    resume_after
        .as_deref()
        .is_none_or(|after| entry.key.as_str() > after)
});
```

The begins are sub-second, so equal keys are reachable:
- src/state.rs:2984-2985 — `pub fn date_time_secs(at: &::aws_smithy_types::DateTime) -> f64 { at.secs() as f64 + f64::from(at.subsec_nanos()) / 1_000_000_000.0 }`
- src/ops/list_billing_view_segments.rs:281-284 — the requested begin is that value of the request's own instant: `let begin = requested_begin.map_or_else(|| crate::state::date_time_secs(&month_begin), crate::state::date_time_secs);`
- src/state/account_relationships.rs:193-196 — "When the account joined is that store's own record of it — what its `JoinedTimestamp` reports — so the segment boundary is the instant the relationship began" / `joined_secs: date_time_secs(&account.joined_timestamp),`
- src/state/billing_view_segments.rs:319-328 — the two pieces are pushed as two entries (they differ in `management_account_id`, so `ReportedSegment::joins` is false and they are not merged).

Corroborating second face of the same truncation — src/state.rs:1436-1438 says `record_billing_view_segment` "[replaces] a record of the same view that began at the same instant rather than duplicating it", while src/state/billing_view_segments.rs:119-125 builds that key with the same `epoch_secs(at).max(0.0) as u64` truncation.

Test coverage: the relationship-refinement tests only ever use whole-second instants — tests/all/billing_view_segment_relationships.rs:130 `account.joined_timestamp = aws_smithy_types::DateTime::from_secs(joined);` — so no existing test exercises a sub-second boundary, and none pins the current behaviour.

## Steps to Reproduce

1. Mount the billing emulator beside Organizations and let Organizations record the emulated account's `JoinedTimestamp` at a clock-derived instant with a non-zero sub-second part (e.g. epoch second 1700000000, 500 ms).
2. Keep one recorded billing-view segment for the account's PRIMARY view covering that instant (the provisioned open-ended segment does).
3. Call ListBillingViewSegments with `timeRange.beginDateInclusive` = epoch second 1700000000 (whole second, inside the same second as the join but before it), `endDateExclusive` well after it, and `maxResults` = 1.
4. Observe page 1: one item for [1700000000.000, 1700000000.500) with no `managementAccountId`, plus a `nextToken`.
5. Replay the request with that `nextToken`: the second entry — [1700000000.500, …) with `managementAccountId` set — carries the same truncated key, is removed by the strict `>` filter at list_billing_view_segments.rs:530-534, and the answer is an empty `items` list with no `nextToken`, so that segment is never reported by any page.
