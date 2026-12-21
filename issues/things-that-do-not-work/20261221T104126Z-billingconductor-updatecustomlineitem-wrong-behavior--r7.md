Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: b9b6a6b46e971015a1b1ed6f7a1f4f1285602c88

# An UpdateCustomLineItem that names no BillingPeriodRange reports AssociationSize for the CURRENT billing period, not for the period the generation it wrote applies from

_Filed: 2026-12-21T10:41:26Z_
_Operation: UpdateCustomLineItem | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9b6a6b46e971015a1b1ed6f7a1f4f1285602c88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateCustomLineItem` derives the `AssociationSize` of its answer for `applied_from`, which falls back to `current_billing_period()` whenever the request carries no `BillingPeriodRange`. But a request that names no range does NOT take effect from the current billing period: it is handed to `put_custom_line_item` with `takes_effect_from = None`, and that write is applied to exactly the billing periods the generation in effect already holds — `updated.spans`, left untouched by `merge`.

When a previous bounded `DeleteCustomLineItem` (or bounded `UpdateCustomLineItem`) has narrowed the item out of the current billing period, the generation this unbounded update leaves applies only in earlier periods. The answer then counts the associations in effect in a period the item applies in nowhere — zero — while the SAME generation, read a moment later through `ListCustomLineItemVersions`, reports the associations in effect in the period it actually starts in.

So one generation of one item is reported with two different `AssociationSize` values by two reads of this crate, which is exactly what the version listing's own doc says cannot happen ("that count is the one `ListCustomLineItems` and `ListResourcesAssociatedToCustomLineItem` report for that same period"), and what this crate's own test states the rule to be ("the answer is scoped to the period the write applies from, not to the period the call is made in").

This is distinct from the already-fixed `UpdateCustomLineItem` wrong-behavior issues, which are about which billing periods a write claims or erases; here the periods written are correct and only the reported `AssociationSize` of the answer is taken for the wrong period.

## Evidence

The fallback that picks the current billing period for a request that names no range — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/update_custom_line_item.rs:224-232:
```
        // "The billing period range in which the custom line item request will be
        // applied": the first period the generation this update leaves is in effect in,
        // and so the period the answer describes the item as of. A request naming no
        // range is applied from the period the call itself lands in ("If you don't
        // provide a billing period, the current billing period is used", the fallback
        // every period-scoped read of this service takes).
        let applied_from = bounded_start
            .clone()
            .unwrap_or_else(crate::state::current_billing_period);
```

and the member it decides — src/ops/update_custom_line_item.rs:449-453 and :465:
```
/// `AssociationSize` is counted for `billing_period`, the period this update is applied
/// from: a resource is associated to the item only in the billing periods its
/// association record covers, so the answer reports the resources in effect in the
/// period the generation it just left takes effect in.
```
```
        association_size: item.association_size(billing_period),
```

The write path says the opposite about an unbounded write — src/state.rs:3701-3706 (`put_custom_line_item`):
```
    /// it stood then, and this write opens a new generation at `now`. A write that names
    /// no billing period to be applied from (`takes_effect_from` `None`) is applied to
    /// exactly the billing periods the generation in effect NOW holds — the periods
    /// `updated` itself carries — so it REPLACES that one generation and takes no period
    /// from any other: the frozen generations keep every period they hold, because such a
    /// request names none of them.
```
and that is exactly how the handler calls it — src/ops/update_custom_line_item.rs:239 and :261:
```
        let takes_effect_from = bounded_start;
```
```
            state.put_custom_line_item(updated, now, takes_effect_from.as_deref());
```

The generation's own start period comes from its SPANS, never from the clock — src/state.rs:2665-2676:
```
    /// `StartBillingPeriod`: the billing period this generation is in effect FROM,
    /// inclusive.
    ...
    pub fn start_billing_period(&self) -> String {
        self.spans
            .first()
            .and_then(|span| span.inclusive_start.clone())
            .unwrap_or_else(|| billing_period_at(self.start_time_millis))
    }
```

and the sibling read of the SAME generation counts the member for that start period — src/ops/list_custom_line_item_versions.rs:190-196, :202 and :215:
```
/// `AssociationSize` is the one member that is scoped to a billing period rather than to
/// the generation as a whole, so it is derived for the period the element itself names:
/// the `StartBillingPeriod` this generation took effect in. It is counted over the item's
/// own association records, whichever generation is being reported, because a resource is
/// associated to the item only in the periods its association record covers — so that
/// count is the one `ListCustomLineItems` and `ListResourcesAssociatedToCustomLineItem`
/// report for that same period.
```
```
        let start_billing_period = version.start_billing_period();
```
```
        association_size: item.association_size(&start_billing_period),
```

The crate's own test states the rule the unbounded path breaks — services/service-com-amazonaws-billingconductor-awsbillingconductor/tests/all/association_size_is_billing_period_scoped.rs:496-498:
```
    // An update applied from the PREVIOUS billing period answers with THAT period's
    // count instead — the answer is scoped to the period the write applies from, not to
    // the period the call is made in.
```

Test coverage: `tests/all/association_size_is_billing_period_scoped.rs` asserts the answer only for updates that NAME a `BillingPeriodRange` (lines 442-458 and 499-514); `tests/all/bounded_delete_narrows_resource_associations.rs` and `tests/all/bounded_update_narrows_resource_associations.rs` pin the narrowing of associations but read `AssociationSize` through `ListCustomLineItems`, never through an UpdateCustomLineItem answer made after the item was narrowed out of the current billing period — which is why the hole survives.

## Steps to Reproduce

1. Create a pricing plan and a billing group G, then `CreateCustomLineItem` on G with a percentage `ChargeDetails` and `BillingPeriodRange = { InclusiveStartBillingPeriod: <previous billing period> }` — the item applies from the previous period on.
2. `BatchAssociateResourcesToCustomLineItem` with `TargetArn` = the item, `ResourceArns = [G]` and `BillingPeriodRange = { InclusiveStartBillingPeriod: <previous billing period> }`. The association is now in effect from the previous period on.
3. `DeleteCustomLineItem` with `BillingPeriodRange = { InclusiveStartBillingPeriod: <current billing period> }`. `remove_custom_line_item_periods` narrows the item to `[previous, current)` and `take_item_association_periods` narrows the association keyed on it to the same stretch, so the item and its association are in effect in the previous period only.
4. Confirm the state: `ListCustomLineItems` with `BillingPeriod = <previous>` reports the item with `AssociationSize = 1`; with `BillingPeriod = <current>` it reports the item not at all.
5. Call `UpdateCustomLineItem` with only `Arn` and `Name` (no `BillingPeriodRange`). `bounded_start` is `None`, so `applied_from = current_billing_period()` and the answer carries `AssociationSize = 0`.
6. Call `ListCustomLineItemVersions` for the same item: the one generation is reported with `StartBillingPeriod = <previous>` and `AssociationSize = 1` — the same generation the update just answered 0 for.
