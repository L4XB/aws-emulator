Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 69bf34eaf6d6dcf0feca6ba9ce3b181294131f36

# A custom line item is created applying in a billing period its own billing group was not billing in, because the group's existence is checked live instead of per period

_Filed: 2026-12-20T15:21:01Z_
_Operation: CreateCustomLineItem | Class: validation_

> _Note: this issue was identified against the code base at commit `69bf34eaf6d6dcf0feca6ba9ce3b181294131f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateCustomLineItem` resolves `BillingGroupArn` with a LIVE map lookup (`state.billing_groups.contains_key`) and then stores the item over exactly the `BillingPeriodRange` the request named, with no check that the named billing group was billing in those periods.

Because the crate lets a create act in the PREVIOUS billing period (`check_billing_period_range_is_modifiable`) while `BillingPeriodSpan::started_now` keeps an inclusive start the request DID name, a request naming the previous billing period as its start puts the item into a period in which the group does not exist: a billing group is reported only from the period it was created in on (`VersionedResource::exists_in`).

The result is a billing period that reports a custom line item whose `BillingGroupArn` names no group of that period, and a charge that no cost report ever prices:

* `ListCustomLineItems(BillingPeriod = previous)` reports the item, carrying `BillingGroupArn = G`;
* `ListBillingGroups(BillingPeriod = previous)` reports no `G` at all;
* `GetBillingGroupCostReport` drops that period from the summary (it filters every period of the range through `billing_group_billing_in`), and a range covering only that period is answered 404 `ResourceNotFoundException` — so the item's charge in that period is reported nowhere.

This is the only direction of the rule the crate does not keep. Every other period-scoped cross-reference in this crate asks existence OF THE PERIOD being read or written (`pricing_rule_exists_in`, `pricing_plan_in`, `custom_line_item_in`, `billing_group_billing_in`), the delete side explicitly keeps an item only for the periods the deleted group is still reported in, and this very handler already bounds each `AssociatedValues` entry to the periods the named resource applies in and refuses one that applies in none. The handler's own comment above the span it computes even states the bound it does not apply.

## Evidence

The live, period-unscoped existence check — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/create_custom_line_item.rs:259-268:
```
        // "The Amazon Resource Name (ARN) that references the billing group where the
        // custom line item applies to" — it has to be a billing group that exists.
        let billing_group_arn = crate::state::normalize_billing_group_arn(&input.billing_group_arn);
        if !state.billing_groups.contains_key(&billing_group_arn) {
```

The span the item is stored over, and the comment that claims a bound the code does not apply — src/ops/create_custom_line_item.rs:308-321:
```
        // The billing periods the item this create mints applies in: the range the
        // create named, bounded below by the period this call was made in, because a
        // billing period that closed before the item existed never carries it
        // ([`crate::state::BillingPeriodSpan::started_now`]). ...
        let item_periods = crate::state::BillingPeriodSpan::started_now(
            period_range
                .as_ref()
                .map(|range| range.inclusive_start_billing_period.clone()),
```
and src/ops/create_custom_line_item.rs:466: `spans: vec![item_periods],`

`started_now` keeps a named start rather than bounding it below — src/state.rs:405-410:
```
    pub fn started_now(inclusive_start: Option<String>, exclusive_end: Option<String>) -> Self {
        Self::new(
            Some(inclusive_start.unwrap_or_else(current_billing_period)),
            exclusive_end,
        )
    }
```

A billing group exists only from its own creation period on — src/state.rs:1262-1276:
```
    /// Does this resource exist in `billing_period`? A resource does not exist in a
    /// period that precedes the one it was created in ...
    fn exists_in(&self, billing_period: &str) -> bool {
```
and the per-ARN form every reader uses, src/state.rs:3449-3455:
```
    pub fn billing_group_billing_in(&self, group_arn: &str, billing_period: &str) -> bool {
        if let Some(group) = self.billing_groups.get(group_arn) {
            return group.exists_in(billing_period);
        }
```

The rule the crate keeps at the OTHER end — src/state.rs:3492-3501 (`remove_billing_group`):
```
        // A custom line item "applies to" one billing group, so it cannot outlive it —
        // and, like every other billing-period-scoped record a delete that names no
        // range of its own ends, it stops applying FROM the billing period the delete is
        // made in and never earlier ...: the periods
        // before it are closed bills the item really carried its charge in, and they go
        // on reporting the group ([`Self::billing_groups_in`]), so they go on reporting
        // the item and pricing it.
```

The same handler already enforces the symmetric bound for the resources it associates — src/ops/create_custom_line_item.rs:374-385:
```
            let in_effect =
                state.associable_billing_periods(&arn, std::slice::from_ref(&item_periods));
            if in_effect.is_empty() {
                return Err(validation(
                    "ILLEGAL_CHILD_ASSOCIATE_RESOURCE",
                    "ChargeDetails.Percentage.AssociatedValues",
                    format!(
                        "the resource {arn} applies in none of the billing periods the custom \
                         line item being created applies in"
                    ),
                ));
```

And the reader that silently drops the charge — src/ops/get_billing_group_cost_report.rs:313-320:
```
        let reported_periods: Vec<&str> = billing_periods
            .iter()
            .filter(|period| state.billing_group_billing_in(&group_arn, period))
            .map(String::as_str)
            .collect();
        if reported_periods.is_empty() {
            return Err(no_such_billing_group(&group_arn));
        }
```

Test coverage: tests/all/custom_line_item_creation_billing_period.rs and tests/all/create_custom_line_item_billing_period_window.rs pin the item's own creation-period bound and the current-or-previous window; tests/all/billing_group_cost_report_row_period_scope.rs and tests/all/deleted_billing_group_keeps_its_period_charges.rs pin the group-side period scoping. None of them creates an item whose range starts before its billing group existed, which is why the hole survives.

## Steps to Reproduce

1. Create a pricing plan, then `CreateBillingGroup` in the current billing period — call its ARN G. G exists only from the current period on (`VersionedResource::exists_in`, src/state.rs:1268).
2. Call `CreateCustomLineItem` with `BillingGroupArn = G`, a flat `ChargeDetails`, and `BillingPeriodRange = { InclusiveStartBillingPeriod: <previous billing period>, ExclusiveEndBillingPeriod: <current billing period> }`. The range is inside the current-or-previous window, so `check_billing_period_range_is_modifiable` passes and the item is minted with `spans = [previous, current)`.
3. Call `ListCustomLineItems` with `BillingPeriod = <previous billing period>`: the item is reported, carrying `BillingGroupArn = G`.
4. Call `ListBillingGroups` with `BillingPeriod = <previous billing period>`: G is not reported — the period holds no such billing group.
5. Call `GetBillingGroupCostReport` with `Arn = G` and `BillingPeriodRange = { InclusiveStartBillingPeriod: <previous>, ExclusiveEndBillingPeriod: <current> }`: `reported_periods` is empty, so the read answers 404 `ResourceNotFoundException` and the charge the item carries in the previous period is priced by no report at all.
