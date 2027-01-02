Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 6319a4596c51f95c49574f283198d6eaabd4428a

# custom_view's census claims none of its callers resolves the ARN first, while DisassociateSourceViews does exactly that and answers unresolved_billing_view_arn through it

_Filed: 2026-12-29T03:04:00Z_
_Operation: DisassociateSourceViews | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6319a4596c51f95c49574f283198d6eaabd4428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBillingAwsbillingState::custom_view` documents the contract its callers keep: every caller of it decides ELIGIBILITY before existence, it enumerates the callers as the edit, the delete and the resource-policy read, and it concludes that "no own-account ARN reaches `unresolved_billing_view_arn` through them".

`DisassociateSourceViews` is a fourth caller of that helper (and of its `_mut` sibling), and it does the opposite of all three claims: it resolves the ARN against the view plane FIRST and answers `crate::state::unresolved_billing_view_arn` for an own-account ARN nothing is stored under, and only then asks `custom_view` whether the view is eligible. So the census in `state.rs` names the wrong caller set and states a rule about its callers that one of them breaks; the same divergence is visible over the wire, where an own-account ARN no view is stored under is 404 `ResourceNotFoundException` from `DisassociateSourceViews` and 400 `ValidationException` (`not_a_custom_view`) from `UpdateBillingView`/`DeleteBillingView`.

Nothing in `custom_view`'s doc admits the fourth caller or the ordering it takes, and nothing in the handler's own comment acknowledges that it contradicts the helper it calls.

## Evidence

The census, services/service-com-amazonaws-billing-awsbilling/src/state.rs:1903-1913:
```
    /// `None` is the answer for both an ARN no view is stored under and one
    /// naming a stored view that is not `CUSTOM` (the account's `PRIMARY`
    /// view), so this says only whether the view is eligible — and that is the
    /// whole question each caller of it asks, because each decides ELIGIBILITY
    /// before existence: the edit and the delete answer [`not_a_custom_view`]
    /// for either input, and the read of the resource-based policy attached to a
    /// view answers [`no_custom_billing_view`]. None of them resolves the ARN
    /// first, so no own-account ARN reaches [`unresolved_billing_view_arn`]
    /// through them, whatever errors their models declare. The operations that
    /// REPORT the view the ARN names resolve it the other way round and answer
    /// that not-found instead.
    pub fn custom_view(&self, arn: &str) -> Option<&BillingView> {
```

The fourth caller, which resolves the ARN first — src/ops/disassociate_source_views.rs:278-294:
```
        if state
            .billing_views
            .get(&input.arn)
            .or_else(|| billing_group_views.get(&input.arn))
            .is_none()
        {
            return Err(not_found(&input.arn));
        }
        ...
        let now = ::std::time::SystemTime::now();
        if state.custom_view(&input.arn).is_none() {
            return Err(not_a_custom_view());
        }
```
...and `not_found` is precisely the payload the census says cannot be reached through these helpers — src/ops/disassociate_source_views.rs:145-150:
```
fn not_found(arn: &str) -> DisassociateSourceViewsError {
    DisassociateSourceViewsErrorModeled::ResourceNotFoundException(
        crate::state::unresolved_billing_view_arn(arn),
    )
    .into()
}
```
The same handler also calls the `_mut` sibling at src/ops/disassociate_source_views.rs:323 (`let Some(view) = state.custom_view_mut(&input.arn) else`), so both accessors have a caller the census omits.

Test coverage: tests/all/absent_billing_view_arn_refusal.rs and tests/all/rejection_fidelity.rs pin the per-operation refusals for an unresolvable ARN; nothing pins the helper doc's claim about its caller set.

## Steps to Reproduce

1. Read src/state.rs:1903-1913 and note the three callers it enumerates and the claim "None of them resolves the ARN first, so no own-account ARN reaches `unresolved_billing_view_arn` through them".
2. Grep the crate for `custom_view(` / `custom_view_mut(`: src/ops/disassociate_source_views.rs:292 and :323 are callers the census does not name.
3. Read src/ops/disassociate_source_views.rs:278-294: the handler resolves the ARN against `billing_views`/`billing_group_views` and returns `not_found(&input.arn)` BEFORE the `custom_view` eligibility question.
4. Read src/ops/disassociate_source_views.rs:145-150: `not_found` is built from `crate::state::unresolved_billing_view_arn`.
5. Over the wire, call DisassociateSourceViews with a well-formed own-account billingview ARN no view is stored under: it answers 404 ResourceNotFoundException, while UpdateBillingView/DeleteBillingView answer 400 ValidationException for the same ARN.
