Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 8f151ebfba61fea86497c38032e5fa0e3466f2f1

# A forced delete narrows every derived view's source list with a raw retain, skipping the minimum the crate's own narrowing helper enforces, so the view is left — and served — with an empty required sourceViews list

_Filed: 2026-12-07T13:08:53Z_
_Operation: DeleteBillingView | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8f151ebfba61fea86497c38032e5fa0e3466f2f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

DeleteBillingView(force=true) hands the cascade to `ComAmazonawsBillingAwsbillingState::forget_view`, which removes the deleted ARN from each derived view's `source_views` with a bare `Vec::retain`. That is the one path in the crate that NARROWS a stored view's source list without going through `crate::state::remove_source_views`, the helper the crate states every narrowing writer collects through and which refuses a removal that would take the stored set below `MIN_SOURCE_VIEWS_PER_VIEW`.

So a forced delete of a view that is the ONLY source of another view leaves that other view persisted with zero source views. Reads then serve that record: `ListSourceViewsForBillingView` resolves the view, takes `view.listed_source_views()` (which for a caller-created view is exactly the persisted list), finds nothing remaining, and answers HTTP 200 with `"sourceViews": []` — while `GetBillingView` reports `sourceViewCount: 0`.

That answer is outside the modelled contract: `ListSourceViewsForBillingViewResponse$sourceViews` is `@required` and targets `BillingViewSourceViewsList`, whose `@length` minimum is 1. The crate states this itself ("The modelled answer leaves no room for the other reading") and already enforces it on both the write side (`remove_source_views`) and the managed-view read path. The delete cascade is the remaining writer that produces a record the model says cannot exist, and `remove_source_views`' own doc admits it does.

Nothing in the modelled `force` doc licenses this: "forces deletion of the billing view even if it has derived resources (e.g. other billing views or budgets)" says the delete goes through, not that a surviving derived view may be stored and served below the list's modelled minimum.

## Evidence

Smithy (smithy_query query="shape" shape="ListSourceViewsForBillingViewResponse"):
```
"sourceViews": {"target": "BillingViewSourceViewsList", "required": true, "length": {"min": 1, "max": 10}, "type": "list"}
```
and shape `BillingViewSourceViewsList`: `"length": {"min": 1, "max": 10}`.

Smithy (smithy_query query="doc" shape="DeleteBillingViewRequest" member="force"): "If set to true, forces deletion of the billing view even if it has derived resources (e.g. other billing views or budgets). Use with caution as this may break dependent resources."

The crate states the invariant — services/service-com-amazonaws-billing-awsbilling/src/state.rs:709-713:
```
    /// The modelled answer leaves no room for the other reading: the read's
    /// `sourceViews` output is `@required` and targets
    /// `BillingViewSourceViewsList`, whose `@length` minimum is
    /// [`MIN_SOURCE_VIEWS_PER_VIEW`], so a managed view is reported as drawing
    /// from at least one view.
```

The helper every narrowing writer is said to share enforces it — src/state.rs:2206-2208 and 2227-2231:
```
/// `BillingViewSourceViewsList` — a view that draws from nothing is a record no
/// create can produce and no read can report inside that `@required` 1..10
/// output. Every writer that NARROWS a view's source set collects through here,
```
```
    if remaining.len() < held.len() && remaining.len() < MIN_SOURCE_VIEWS_PER_VIEW {
        return Err(format!(
            "A billing view must draw from at least {MIN_SOURCE_VIEWS_PER_VIEW} source view"
        ));
    }
```

The cascade skips it — src/state.rs:1328-1335:
```
        for derived_arn in self.derived_view_arns(arn) {
            let Some(view) = self.billing_views.get_mut(&derived_arn) else {
                continue;
            };
            view.source_views.retain(|source| source != arn);
            view.updated_at = Some(at);
            view.view_definition_last_updated_at = Some(at);
        }
```
and the same module admits the resulting state — src/state.rs:2213-2217:
```
/// keeps a view whose last source was DELETED out from under it (see
/// [`ComAmazonawsBillingAwsbillingState::forget_view`], the cascade a forced
/// delete runs) answerable: the caller of this did not take that set down, and
/// refusing it would not put the deleted source back.
```

The handler calls it unconditionally — src/ops/delete_billing_view.rs:219:
```
        state.forget_view(&input.arn, ::std::time::SystemTime::now());
```

The read then serves the empty list — src/ops/list_source_views_for_billing_view.rs:464-472:
```
        } else {
            (&remaining[..], None)
        };

        Ok(ListSourceViewsForBillingViewOutput {
            // Derived on every read from the one stored copy of the view, so a
            // page cannot disagree with the sources `GetBillingView` counts as
            // `sourceViewCount` for the views it reports one for.
            source_views: page.iter().map(|arn| (*arn).to_string()).collect(),
```

Test coverage: tests/all/source_view_minimum.rs:293-334 pins exactly this state as acceptable, with a reason drawn only from the `force` doc and not from the list's `@length`:
```
async fn a_forced_delete_still_takes_the_last_source_away_and_a_no_op_removal_is_answered() {
    // "If set to true, forces deletion of the billing view even if it has
    // derived resources": the view that drew from the deleted one loses that
    // source, and what it is left with is nothing.
```
```
    let (sources, count, _) = stored(&router, case, &drawing).await;
    assert_eq!(
        (sources.clone(), count),
        (Vec::<String>::new(), 0),
```
and `stored` (tests/all/source_view_minimum.rs:126-132) asserts the read answers 200 for that view:
```
    let (status, listed) =
        call(router, "ListSourceViewsForBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
```
tests/all/billing_view_delete_cascade.rs:52-57 carries the same row (`case: "the only source view", held: 1, ..., derived: 1`) and asserts the drawing view lists exactly `expected`, which for that row is the empty vector.

This is distinct from the open issue 20261207T041057Z-billing-listsourceviewsforbillingview-pagination--r2, which states of its own scenario: "The stored view is never below the minimum here ... only the page projected out of it is." Here the STORED record is below the minimum.

## Steps to Reproduce

1. CreateBillingView {"name": "src", "sourceViews": [<PRIMARY arn>]} → note the returned ARN as S.
2. CreateBillingView {"name": "drawing", "sourceViews": [S]} → note the returned ARN as D. D now draws from exactly one source.
3. ListSourceViewsForBillingView {"arn": D} → 200 with "sourceViews": [S].
4. DeleteBillingView {"arn": S, "force": true} → 200. forget_view (src/state.rs:1332) retains D's source list without S, leaving it empty; remove_source_views was never consulted.
5. ListSourceViewsForBillingView {"arn": D} → HTTP 200 with "sourceViews": [], although the member is @required and targets BillingViewSourceViewsList with @length(min: 1).
6. GetBillingView {"arn": D} → "sourceViewCount": 0, and a DisassociateSourceViews against D is answered rather than refused, so the record stays below the minimum the crate enforces everywhere else.
