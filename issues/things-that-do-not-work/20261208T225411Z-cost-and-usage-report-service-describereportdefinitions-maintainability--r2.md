Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: b35a37ebf3037bac33d4ac2bf4f63727ff6140fe

# Establish the instant one delivery was performed once, instead of reading the wall clock twice per delivery

_Filed: 2026-12-08T22:54:11Z_
_Operation: DescribeReportDefinitions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b35a37ebf3037bac33d4ac2bf4f63727ff6140fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The instant at which ONE delivery was performed is established twice on the same code path, in this crate's own `src/state/delivery.rs`: once in `write_manifest` (used to compute the billing period the manifest states) and once in `StoredReport::record_delivery` (used as the `lastDelivery` the service reports for that delivery). Both are documented as the instant the service performed the delivery, and both are reached from the one pass `materialise_due_deliveries` makes for a single due delivery, so the two copies can drift: the manifest the delivery writes into the destination bucket and the delivery status the service reports for that SAME delivery are derived from two independent wall-clock reads, and a pass that straddles a boundary (a second, a day, or the first instant of a calendar month) makes the manifest's `billingPeriod` and the report's `lastDelivery` disagree about when — and in which billing month — that one delivery happened. A later change to how the delivery instant is obtained applied to one copy would leave the manifest and the reported status on different rules with no compile error.

The defect is the duplication only. Stating the instant once for a pass and threading it through to both the manifest and the recording leaves every response and every existing test unchanged: no test pins the VALUE of either instant, only its form. This is the same granularity as the already-fixed maintainability finding in this file, "Compute 'when the next delivery falls due' once instead of twice in state/delivery.rs" (20261201T130658Z).

## Evidence

Copy 1 — services/service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice/src/state/delivery.rs:228-233, where the instant drives the manifest's billing period:
```rust
fn write_manifest<Eng: Send + Sync + 'static>(
    engine: &Eng,
    definition: &ReportDefinition,
) -> Option<&'static str> {
    let delivered_at = SystemTime::now();
    let body = manifest(definition, delivered_at);
```
with src/state/delivery.rs:293-294 `fn manifest(definition: &ReportDefinition, delivered_at: SystemTime) -> Vec<u8> { let (start, end) = billing_period(delivered_at);` and src/state/delivery.rs:308-310: "The billing period `delivered_at` falls in: the first instant of its calendar month and the first instant of the next one".

Copy 2 — services/.../src/state/delivery.rs:122-127, inside `StoredReport::record_delivery`, where the instant is what the report reports:
```rust
        self.last_delivery = Some(ReportDelivery {
            // The instant the service performed the delivery, which is what the report's
            // `lastDelivery` states.
            at: SystemTime::now(),
            status: status.to_string(),
        });
```

Both copies are reached for ONE delivery from one pass — src/state/delivery.rs:176-187:
```rust
    let performed: Vec<(String, Instant, &'static str)> = due
        .into_iter()
        .filter_map(|(report_name, due_at, definition)| {
            perform_delivery(engine, &definition).map(|status| (report_name, due_at, status))
        })
        .collect();
    let mut store = state.lock();
    for (report_name, due_at, status) in performed {
        if let Some(report) = store.get_mut(&report_name) {
            report.record_delivery(due_at, status, now);
```
(`perform_delivery` -> `write_manifest` is copy 1, `record_delivery` is copy 2), reached from the read handler at src/ops/describe_report_definitions.rs:180.

Existing tests that must stay unchanged, and which pin only the FORM of each instant: src/state/delivery.rs:384 `the_billing_period_is_the_calendar_month_the_delivery_falls_in` and :420 `the_manifest_states_the_report_it_was_delivered_for` (both pass a fixed instant in, so neither observes the clock read); tests/all/recorded_report_delivery.rs:449-474, which asserts only that `billingPeriod.start/end` are report timestamps at the first instant of a month and that the period runs forwards; and tests/all/report_definition_lifecycle.rs:239 `assert_delivery_status` / :362 `is_report_timestamp`, which assert only that `lastDelivery` is stated as `yyyymmddThhmmssZ`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice/src/state/delivery.rs and read line 232 (`let delivered_at = SystemTime::now();` in `write_manifest`) and line 125 (`at: SystemTime::now(),` in `record_delivery`): two reads of the wall clock for one delivery, each documented as the instant that delivery was performed.
2. Run `grep -n 'SystemTime::now()' src/state/delivery.rs` — two hits, one feeding the manifest's `billingPeriod` (via `manifest`/`billing_period`, lines 293-330) and one feeding the report's `lastDelivery` (via `report_timestamp`, src/state.rs:163).
3. Note that both are reached from a single pass of `materialise_due_deliveries` (src/state/delivery.rs:176-187) for the same due delivery, so a pass crossing the first instant of a calendar month makes the delivered manifest's billing month and the reported `lastDelivery` month disagree about that one delivery.
4. Establish the delivery instant once per pass and thread it to both the manifest and `record_delivery`, then run `cargo test -p service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice`: src/state/delivery.rs's own unit tests and tests/all/recorded_report_delivery.rs must pass unchanged, since no test pins either instant's value.
