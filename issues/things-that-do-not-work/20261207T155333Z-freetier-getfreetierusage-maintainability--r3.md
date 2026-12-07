Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 87c4003b120995bdd976ffdfb1522661ba1d012b

# The USAGE_PERCENTAGE computation (and the Dimension→member mapping) is written three times in this crate: once in state.rs and twice, byte-identically, in the suites that pin it

_Filed: 2026-12-07T15:53:33Z_
_Operation: GetFreeTierUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `87c4003b120995bdd976ffdfb1522661ba1d012b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UsageRecord::usage_percentage` is this crate's statement of the value the `USAGE_PERCENTAGE` dimension compares — "the share of the offer's limit the account has used, as a percentage", zero when the offer carries no limit — and it is what `GetFreeTierUsage`'s filter evaluation compares a record by (`UsageRecord::dimension_value` returns `DimensionValue::Number(self.usage_percentage())`, reached from `matches_dimension`).

The same computation, including its `limit == 0.0 -> 0.0` branch and the exact `actual / limit * 100.0` expression, is written out a second and a third time as private helpers in the two suites that pin the numeric filter: `tests/all/dimension_decode.rs::percentage` and `tests/all/free_tier.rs::dimension_of`. Those copies are what decide which records each suite requires the filter to select, so the production rule is asserted against a reimplementation of itself: change the production formula in `state.rs` only (a different rounding, a different zero-limit answer, clamping at 100) and the two suite copies keep computing the old value — the suites then assert a selection the handler no longer produces, failing for a reason that is only the stale copy, or passing while the sides disagree about a record the change does not move.

`tests/all/free_tier.rs::dimension_of` additionally restates the whole `Dimension` -> record-member mapping that `UsageRecord::dimension_value` already states (seven arms, the same seven keys), with the same drift exposure: a dimension whose stored member changes in `state.rs` is still mapped the old way by the suite.

The deduplication is mechanical and response-neutral: `UsageRecord` is `pub` with `pub` fields and derives `Default`, and `usage_percentage` is already a `pub fn`, so each suite can build the record from the members the response carries and ask the crate for the value instead of recomputing it. No handler branch, no response byte and no assertion in the named tests changes, because the copies compute the same thing today.

## Evidence

Copy 1 — the production rule, `services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:328-353`:
```
impl UsageRecord {
    /// The share of the offer's limit the account has used, as a percentage.
    /// Zero when the offer carries no limit, because no share of nothing is
    /// defined.
    pub fn usage_percentage(&self) -> f64 {
        if self.limit == 0.0 {
            return 0.0;
        }
        self.actual_usage_amount / self.limit * 100.0
    }

    /// This record's value for one `Dimension`, or `None` when the dimension
    /// names nothing this record carries.
    pub fn dimension_value(&self, key: &str) -> Option<DimensionValue> {
        let text = match key {
            "SERVICE" => &self.service,
            "OPERATION" => &self.operation,
            "USAGE_TYPE" => &self.usage_type,
            "REGION" => &self.region,
            "FREE_TIER_TYPE" => &self.free_tier_type,
            "DESCRIPTION" => &self.description,
            "USAGE_PERCENTAGE" => return Some(DimensionValue::Number(self.usage_percentage())),
            _ => return None,
        };
        Some(DimensionValue::Text(text.clone()))
    }
}
```
Reached by the handler under review — `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_free_tier_usage.rs:665` (in `matches_dimension`):
```
    match (record.dimension_value(comparison.key), &comparison.wanted) {
```

Copy 2 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/dimension_decode.rs:66-77`:
```
/// The share of its limit a reported record has used, as a percentage — the
/// value `USAGE_PERCENTAGE` compares, recomputed from the members the response
/// carries so the expectation is derived and not transcribed.
fn percentage(record: &Value) -> f64 {
    let actual = record["actualUsageAmount"].as_f64().unwrap_or_default();
    let limit = record["limit"].as_f64().unwrap_or_default();
    if limit == 0.0 {
        0.0
    } else {
        actual / limit * 100.0
    }
}
```
and where that copy decides the expectation, `dimension_decode.rs:190-201`:
```
            let expected: BTreeSet<String> = records
                .iter()
                .filter(|record| {
                    let value = percentage(record);
```

Copy 3 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:999-1021`:
```
/// The value one `Dimension` takes on a reported record: text for every
/// dimension but `USAGE_PERCENTAGE`, which is the share of the offer's limit
/// the account has used.
fn dimension_of(record: &Value, key: &str) -> Result<String, f64> {
    match key {
        "SERVICE" => Ok(text(record, "service")),
        "OPERATION" => Ok(text(record, "operation")),
        "USAGE_TYPE" => Ok(text(record, "usageType")),
        "REGION" => Ok(text(record, "region")),
        "FREE_TIER_TYPE" => Ok(text(record, "freeTierType")),
        "DESCRIPTION" => Ok(text(record, "description")),
        "USAGE_PERCENTAGE" => {
            let actual = record["actualUsageAmount"].as_f64().unwrap_or_default();
            let limit = record["limit"].as_f64().unwrap_or_default();
            Err(if limit == 0.0 {
                0.0
            } else {
                actual / limit * 100.0
            })
        }
        other => panic!("{other} is not a modelled Dimension"),
    }
}
```
and where that copy decides the expectation, `free_tier.rs:1032-1050` (`expected_for_dimension`, used by the filter suite).

A grep over the crate finds exactly these three statements of the computation and no fourth:
```
src/state.rs:332:    pub fn usage_percentage(&self) -> f64 {
tests/all/dimension_decode.rs:69: fn percentage(record: &Value) -> f64 {
tests/all/free_tier.rs:1010:   "USAGE_PERCENTAGE" => {
```

This is the same duplication shape this crate has already accepted as a defect once and deduplicated by exposing the production helper: the fixed issue `20261028T115023Z-freetier-getaccountactivity-maintainability` ("The LanguageCode primary-subtag computation is written twice in this crate — once in state.rs and once, byte-identically, in the suite that pins it"), after which `state.rs:99-107` records "the suites that pin that grouping call it here instead of restating it" for `pub fn primary_subtag`.

Test coverage of both sides, which must stay green and unchanged: `tests/all/dimension_decode.rs:165` `one_magnitude_selects_the_same_records_however_it_is_spelled` (uses copy 2 for every magnitude a record holds) and `tests/all/free_tier.rs:1075` `a_dimensions_filter_selects_exactly_the_matching_records` (uses copy 3 for all 17 dimension/option rows, including the two `USAGE_PERCENTAGE` rows).

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:328-353 — `UsageRecord::usage_percentage` (the percentage rule, with its zero-limit branch) and `UsageRecord::dimension_value` (the Dimension -> member mapping), the pair `GetFreeTierUsage`'s `matches_dimension` evaluates every filter through (src/ops/get_free_tier_usage.rs:665).
2. Read tests/all/dimension_decode.rs:66-77 — the same percentage formula and the same zero-limit branch, privately redefined as `percentage`.
3. Read tests/all/free_tier.rs:999-1021 — the formula a third time, plus a hand-written second copy of the seven-arm Dimension -> member mapping, inside `dimension_of`.
4. Observe that both suite copies are what produce the expectations asserted at dimension_decode.rs:190-201 and free_tier.rs:1032-1050, i.e. the production rule is pinned against reimplementations of itself.
5. Change the production rule in state.rs only (for example return 0.0 for a limit of 0.0 but clamp the result at 100.0, or read the percentage off a different member) and run `cargo test -p service-com-amazonaws-freetier-awsfreetierservice`: the two suite copies keep computing the old value, so what the suites require of the filter no longer follows the rule the handler applies.
6. Confirm the fix is response-neutral: `UsageRecord` is `pub` with `pub` fields and derives `Default`, and `usage_percentage` is already `pub`, so each suite can build the record from `actualUsageAmount`/`limit` (and the text members) and ask the crate for the value; every request, every response body and every assertion in the two named tests stays identical.
