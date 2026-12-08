Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: d485bfaf7e7a99a71e4421504d241c205b963415

# The archive tier's documented 90-day retention minimum is never judged, although the crate judges exactly that magnitude half for the sibling DeprecateRule

_Filed: 2026-12-08T05:26:00Z_
_Operation: CreateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `d485bfaf7e7a99a71e4421504d241c205b963415`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`schedule_rule_violation` judges every nested schedule rule the crate claims to judge, but for the `ArchiveRule`'s `RetentionArchiveTier` it judges only the FORM (which of Count / Interval+IntervalUnit the schedule's retention mode requires) and never the MAGNITUDE the very same shape's documentation publishes: "The archive retention rule must retain snapshots in the archive tier for a minimum of 90 days."

The crate already states that the archive tier and the deprecation rule are the same family of sentence and are "judged the same way" (`archive_tier_violation`'s own doc comment), and it already carries a whole module for the deprecation rule's magnitude half — `src/state/deprecate_magnitude.rs`, whose header says it is "the MAGNITUDE half of the documented deprecation sentences, beside the FORM half `super::deprecate_rule_violation` judges", with `Period` / `stated_period` / `unit_span` / `above_maximum_period` / `period_refused_against` to compare spans across `RetentionIntervalUnitValues`. The archive tier gets no such step: the `.or_else(...)` chain in `schedule_rule_violation` has `deprecate_rule_violation` AND `deprecate_magnitude_violation`, but only `archive_tier_violation` for the tier. So a schedule is accepted, stored and reported with an archive tier the model says the service must refuse, and a later read hands that configuration back unchanged.

The documentation states the rule for both forms, including the arithmetic for the count form, so nothing has to be invented:
* age form — `Interval` in `IntervalUnit` must be at least 90 days;
* count form — `RetentionArchiveTier$Count`: "The count must ensure that each snapshot remains in the archive tier for at least 90 days. For example, if the schedule creates snapshots every 30 days, you must specify a count of 3 or more to ensure that each snapshot is archived for at least 90 days." The creation frequency that count is multiplied by is already computed in this crate, in `TimeDelta`, by `src/state/archive_creation_frequency.rs` (`interval_frequency` / `cron_frequency`), for the other archive sentence.

Same class, same operation, second symptom: the identically-worded documented ceilings on the two OTHER interval members of a schedule are never judged either, although `deprecate_magnitude.rs::above_maximum_period` judges the deprecation rule's "it can't be greater than 10 years" ceiling. `FastRestoreRule$Interval` is "The amount of time to enable fast snapshot restore. The maximum is 100 years. This is equivalent to 1200 months, 5200 weeks, or 36500 days." and `CrossRegionCopyRetainRule$Interval` is "The amount of time to retain a cross-Region snapshot or AMI copy. The maximum is 100 years. This is equivalent to 1200 months, 5200 weeks, or 36500 days." Both members are `@range(min: 1)` only, so the ceiling falls outside what the model expresses — exactly the reason the crate gives for enforcing the deprecation ceiling itself — and a grep of the crate finds no reader of either sentence.

Both write paths share `schedule_rule_violation`, so `UpdateLifecyclePolicy` accepts the same configurations; the gap is one rule, filed on the create.

## Evidence

MODEL (the rule itself) — `smithy_query(query="doc", shape="RetentionArchiveTier")`:
  "<note><p>The archive retention rule must retain snapshots in the archive tier for a minimum of 90 days.</p></note>"
and `smithy_query(query="doc", shape="RetentionArchiveTier", member="Count")`:
  "The count must ensure that each snapshot remains in the archive tier for at least 90 days. For example, if the schedule creates snapshots every 30 days, you must specify a count of 3 or more to ensure that each snapshot is archived for at least 90 days."

REPO SIDE 1 — the crate says the tier is judged like the deprecation rule, services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:3016-3020:
```
/// `RetentionArchiveTier` carries the deprecation rule's sentence word for word
/// ("For count-based schedules, you must specify Count. For age-based schedules,
/// you must specify Interval and IntervalUnit"), so it is judged the same way.
```
…and its whole body is one form check, src/state.rs:3021-3048:
```
fn archive_tier_violation(
    label: &str,
    path: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    let tier: &RetentionArchiveTier = &schedule
        .archive_rule
        .as_ref()?
        .retain_rule
        .retention_archive_tier;
    EitherOrRule {
        …
        count: tier.count,
        interval: tier.interval,
        interval_unit: tier.interval_unit.as_deref(),
        required: form_for_retention_mode(…),
    }
    .violation()
}
```
Nothing in it (or anywhere else) reads a 90-day bound: `grep -n "90"` over `src/` returns no hit at all.

REPO SIDE 2 — the sibling DOES get a magnitude step. src/state/deprecate_magnitude.rs:3-5:
```
//! How much a deprecation rule may deprecate: the MAGNITUDE half of the
//! documented deprecation sentences, beside the FORM half
//! `super::deprecate_rule_violation` judges.
```
and the chain that composes them, src/state.rs:2657-2663:
```
            create_rule_violation(&label, &path, schedule.create_rule.as_ref())
                .or_else(|| retain_rule_violation(&label, &path, schedule))
                .or_else(|| fast_restore_rule_violation(&label, &path, schedule))
                .or_else(|| deprecate_rule_violation(&label, &path, schedule))
                .or_else(|| deprecate_magnitude_violation(&label, schedule))
                .or_else(|| archive_tier_violation(&label, &path, schedule))
                .or_else(|| archive_creation_frequency_violation(&label, schedule))
```
— a form step AND a magnitude step for the deprecation rule; a form step alone for the archive tier.

REPO SIDE 3 — the ceiling machinery that exists for one sentence and not the other, src/state/deprecate_magnitude.rs:229-241:
```
fn above_maximum_period(
    label: &str,
    member: &str,
    deprecated: Option<&Period<'_>>,
) -> Option<InvalidRequestException> {
    let deprecated = deprecated?;
    (deprecated.measured > DEPRECATE_PERIOD_MAX_YEARS * YEAR).then(|| {
```
No caller of it (or of `stated_period`) ever passes a `FastRestoreRule` or a `CrossRegionCopyRetainRule`: in `fast_restore_rule_violation` (src/state.rs:2958) and in the copy-rule walk the only use of `CrossRegionCopyRetainRule` is as the BOUND a deprecation is compared against (`deprecate_magnitude.rs:162-170`), never as a value judged on its own.

TEST COVERAGE — the form tests pin acceptance of a sub-90-day tier, with no reason given about its magnitude. tests/all/schedule_rule_forms.rs:825-832 runs `mode_bound_rows("RetentionArchiveTier", "ArchiveRule.RetainRule.RetentionArchiveTier", …)`, whose accepted rows are tests/all/schedule_rule_forms.rs:710-725:
```
                "a count".to_string(),
                json!({"Count": 3}),
…
                "a complete interval".to_string(),
                json!({"Interval": 3, "IntervalUnit": "DAYS"}),
```
`Interval: 3 DAYS` in the archive tier is 3 days, not the documented minimum of 90; the rows are `Owed::Accepted` because their FORM matches the schedule's mode (the file's stated subject — tests/all/schedule_rule_forms.rs:30-33 quotes only "For count-based schedules, you must specify Count. For age-based schedules…"), so no test states a reason for admitting the magnitude. Every other archive-tier fixture in the suite happens to satisfy the minimum (`{"Count": 90}` at tests/all/policy_configuration_validation.rs:1203 and tests/all/archive_creation_frequency.rs:261, `{"Interval": 90, "IntervalUnit": "DAYS"}` at tests/all/schedule_retention_floor.rs:325), which is consistent with the rule being intended and simply unwritten.

## Steps to Reproduce

1. POST /policies (CreateLifecyclePolicy) with `ExecutionRoleArn` = a passable role of the served account, `Description` = "archive tier", `State` = "ENABLED", and `PolicyDetails` = {"ResourceTypes":["VOLUME"],"TargetTags":[{"Key":"k","Value":"v"}],"Schedules":[{"Name":"s","CreateRule":{"CronExpression":"cron(0 0 1 * ? *)"},"RetainRule":{"Interval":30,"IntervalUnit":"DAYS"},"ArchiveRule":{"RetainRule":{"RetentionArchiveTier":{"Interval":30,"IntervalUnit":"DAYS"}}}}]} — a monthly creation frequency, so the 28-day archive floor `archive_creation_frequency_violation` enforces is met, and an archive tier that retains each snapshot for 30 days.
2. Observe HTTP 200 with a minted `PolicyId`. Expected: `InvalidRequestException` (400) naming `PolicyDetails.Schedules[1].ArchiveRule.RetainRule.RetentionArchiveTier`, because "The archive retention rule must retain snapshots in the archive tier for a minimum of 90 days."
3. GET /policies/{PolicyId} (GetLifecyclePolicy): the stored configuration reports the 30-day archive tier back, so the refused-nowhere value is persisted and re-readable.
4. Count form, same gap: repeat step 1 with `RetainRule` = {"Count":1} and `RetentionArchiveTier` = {"Count":1} (one monthly snapshot kept in the archive tier for ~30 days, where the member's own example requires "a count of 3 or more" for a 30-day creation frequency). Observe HTTP 200.
5. Secondary symptom, same class: repeat step 1 with `RetainRule` = {"Count":3} and a `FastRestoreRule` = {"Interval":200,"IntervalUnit":"YEARS","AvailabilityZones":["us-east-1a"]} (drop the ArchiveRule). Observe HTTP 200, although `FastRestoreRule$Interval` documents "The maximum is 100 years" — the same kind of ceiling `deprecate_magnitude.rs::above_maximum_period` enforces for `DeprecateRule$Interval`.
6. PATCH /policies/{PolicyId} (UpdateLifecyclePolicy) with the same `PolicyDetails`: accepted too, since both write paths share `schedule_rule_violation`.
