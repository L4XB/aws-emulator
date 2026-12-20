Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: b1d148647e2d46ea7c4a6d96b1008c9ffd301a67

# ListBillingViewSegments refuses a BILLING_GROUP (and BILLING_TRANSFER) arn, although the member's own doc names those as valid types

_Filed: 2026-12-20T10:30:02Z_
_Operation: ListBillingViewSegments | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b1d148647e2d46ea7c4a6d96b1008c9ffd301a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`resolve_view` in the ListBillingViewSegments handler accepts ONLY a `PRIMARY` billing view: after resolving the request's `arn` against the stored views and the projected `BILLING_GROUP` views, it refuses anything whose `billing_view_type` is not `PRIMARY` with a 400 `ValidationException` whose sentence is "The ARN must reference a primary billing view. Custom billing views aren't supported."

The modelled `ListBillingViewSegmentsRequest$arn` documentation says the opposite: it enumerates FOUR valid types for that member — `PRIMARY`, `BILLING_GROUP`, `BILLING_TRANSFER`, `BILLING_TRANSFER_SHOWBACK` — and excludes exactly one, `CUSTOM`. It goes further and describes reading segments through a non-primary view explicitly: "The bill transfer account reads the bill source's segments from its own BILLING_TRANSFER and BILLING_TRANSFER_SHOWBACK views. It can't read the bill source's PRIMARY view."

So the one well-formed non-primary view this emulator actually materialises — the `BILLING_GROUP` view the crate projects from each Billing Conductor billing group — can never have its segment timeline read at all, even though the handler already resolves it (`.or_else(|| billing_group_views.get(arn))`) and even though the output element the read serves carries a `billingGroupPrimaryAccountId` member. The refusal sentence the handler hard-codes is also text that appears nowhere in the model for this member.

The handler's own inline comment admits the refusal is deliberate and states the (stale) rule it is based on, so this is not a missing feature: the resolution path exists and is then thrown away.

## Evidence

Smithy model, `ListBillingViewSegmentsRequest$arn` (smithy_query query="doc", shape="ListBillingViewSegmentsRequest", member="arn"):

  "The Amazon Resource Name (ARN) of the billing view to query. If you don't provide an ARN, the request uses your PRIMARY billing view. The billing view must be one of the following valid types: PRIMARY - The billing view that contains all cost management data associated with an account. BILLING_GROUP - The billing view for an Billing Conductor billing group. BILLING_TRANSFER - The billing view for the billing data that a bill transfer account is financially responsible for. BILLING_TRANSFER_SHOWBACK - The billing view for billing data configured for showback or chargeback purposes. CUSTOM billing views aren't supported. In a billing transfer, the bill transfer account pays the bill of another organization, the bill source. The bill transfer account reads the bill source's segments from its own BILLING_TRANSFER and BILLING_TRANSFER_SHOWBACK views. It can't read the bill source's PRIMARY view."

Handler, services/service-com-amazonaws-billing-awsbilling/src/ops/list_billing_view_segments.rs:343-348 — the BILLING_GROUP view IS resolved:

```
        Some(arn) => state
            .billing_views
            .get(arn)
            // A `BILLING_GROUP` view is one of this account's views too, so an
            // ARN naming one resolves here rather than answering not-found: what
            // refuses it is the modelled rule below, which admits only a primary
            // view.
            .or_else(|| billing_group_views.get(arn))
```

…and then discarded, services/service-com-amazonaws-billing-awsbilling/src/ops/list_billing_view_segments.rs:373-378:

```
    if view.billing_view_type != crate::state::BILLING_VIEW_TYPE_PRIMARY {
        return Err(ListBillingViewSegmentsErrorModeled::ValidationException(
            ValidationException {
                message: "The ARN must reference a primary billing view. Custom billing views \
                          aren't supported."
```

The handler's doc comment states the stale rule as if it were the model's, services/service-com-amazonaws-billing-awsbilling/src/ops/list_billing_view_segments.rs:331-334:

```
/// The modeled `arn` "must reference a primary billing view. Custom billing
/// views aren't supported", so a resolved view of any other `BillingViewType`
/// makes the request invalid rather than answering with another view's
/// timeline.
```

The crate does materialise BILLING_GROUP views (services/service-com-amazonaws-billing-awsbilling/src/state/billing_group_views.rs:142 `billing_view_type: BILLING_VIEW_TYPE_BILLING_GROUP.to_string(),`) and the type set the model declares is already known to the crate (services/service-com-amazonaws-billing-awsbilling/src/ops/types/shared_types.rs:202 `pub const BILLING_VIEW_TYPE_VALUES: &[&str] = &["BILLING_GROUP", "BILLING_TRANSFER", "BILLING_TRANSFER_SHOWBACK", "CUSTOM", "PRIMARY"];`).

Test coverage: services/service-com-amazonaws-billing-awsbilling/tests/all/billing_group_billing_views.rs:450-456 currently PINS the refusal under the test name `a_group_view_is_no_resource_this_surface_writes` — but ListBillingViewSegments is `@readonly` (smithy_query query="operation", operation="ListBillingViewSegments" reports `"readonly": true`), so that test's stated reason ("no resource this surface WRITES") does not reach a read, and the model sentence above contradicts it. The precedent in this crate is the already-fixed `ListSourceViewsForBillingView` issue (20261129T222751Z-billing-listsourceviewsforbillingview-refuses-every-non-custom-billing-view-with.md), which was exactly this defect on the sibling per-view read.

## Steps to Reproduce

1. Start the emulator with a Billing Conductor billing group so the account has a BILLING_GROUP billing view.
2. Call ListBillingViews and note the ARN of the BILLING_GROUP view (the crate projects one per billing group).
3. Call ListBillingViewSegments with { "arn": "<that BILLING_GROUP view ARN>" }.
4. Observe HTTP 400 ValidationException "The ARN must reference a primary billing view. Custom billing views aren't supported." instead of the view's segment timeline.
5. Compare with the modelled ListBillingViewSegmentsRequest$arn doc, which lists BILLING_GROUP (and BILLING_TRANSFER / BILLING_TRANSFER_SHOWBACK) as valid types and excludes only CUSTOM.
