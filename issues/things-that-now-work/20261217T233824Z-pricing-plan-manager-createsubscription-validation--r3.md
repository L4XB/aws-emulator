Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: e9674c2427e4a92b38d9b0f798edb8fc88d9a860

# A resource ARN written `type:id` is treated as a different resource from the same ARN written `type/id`, so two subscriptions can cover one resource

_Filed: 2026-12-17T23:38:24Z_
_Operation: CreateSubscription | Class: validation_

> _Note: this issue was identified against the code base at commit `e9674c2427e4a92b38d9b0f798edb8fc88d9a860`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate reads a resource ARN through two layers that disagree about what "one resource" is.

The CLASSIFICATION layer normalises both AWS separators. `service_common::arn::resource_id_of_type` strips either `/` or `:` after the resource type, and the workspace parse states outright that "an ARN of the `…:type:id` form parses exactly like one of the `…:type/id` form". The crate's own syntax gate `is_resource_arn` is built on that reader and its unit test pins a colon-separated CloudFront distribution ARN as a VALID `resourceArns` entry; `required_kind` then places that same colon-form ARN as `RequiredKind::Distribution` via `distribution_id`, and `resource_eligibility` asks CloudFront about the same distribution id for both spellings. So at every point where the crate asks "which resource is this?", `arn:aws:cloudfront::<acct>:distribution/E1…` and `arn:aws:cloudfront::<acct>:distribution:E1…` are ONE resource.

The SET layer compares the raw strings. `resource_in_another_subscription` — the one place the crate enforces "a resource is on at most ONE pricing plan" — matches with `held == resource`, and `names_a_resource_more_than_once` likewise. So the two spellings are TWO resources there.

Consequence, on input the model allows (`resourceArns` targets plain strings with no `@pattern`):

1. Across subscriptions: subscription #1 covers `arn:aws:route53:::hostedzone/Z1D633PJN98FT9`; a second `CreateSubscription` naming `arn:aws:route53:::hostedzone:Z1D633PJN98FT9` passes the exclusivity scan and is minted. Two flat-rate subscriptions then cover the same Route 53 hosted zone, and the documented business-rule refusal — "the specified resource might already be associated with another subscription" — is turned into a 200. The same hole applies to `AssociateResourcesToSubscription`, which calls the same helper.
2. Within one request: `resourceArns: ["arn:aws:route53:::hostedzone/Z1D633PJN98FT9", "arn:aws:route53:::hostedzone:Z1D633PJN98FT9"]` passes `duplicate_resource_refusal`, so the minted record stores one resource twice and every later `GetSubscription`/`ListSubscriptions` reports it twice inside the `@length(max: 10)` list.
3. Symmetrically, a `DisassociateResourcesFromSubscription` naming the other spelling of a covered resource takes nothing off the set and is answered 200 having removed nothing.

The defect is the disagreement, not the choice of either comparison: the crate cannot both resolve two spellings to one distribution id when it asks CloudFront about it and count them as two resources when it enforces exclusivity.

## Evidence

The workspace ARN reader normalises both separators — `services/common/src/arn.rs:262-264`:
```
/// Well formed here means all six fields are present, the first is literally `arn`,
/// and the partition, the vendor and the resource are non-empty. The resource field
/// keeps every colon it carries, so an ARN of the `…:type:id` form parses exactly
/// like one of the `…:type/id` form.
```
and `services/common/src/arn.rs:298-301`:
```
pub fn resource_id_of_type<'a>(value: &'a str, resource_type: &str) -> Option<&'a str> {
    let rest = resource(value)?.strip_prefix(resource_type)?;
    rest.strip_prefix('/').or_else(|| rest.strip_prefix(':'))
}
```

This crate's syntax gate ADMITS the colon spelling, and its own test pins it — `services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/resource_arn_syntax.rs:106-108`:
```
        (CLOUDFRONT_VENDOR, DISTRIBUTION_RESOURCE_TYPE) => {
            is_minted_token(id_of(DISTRIBUTION_RESOURCE_TYPE))
        }
```
and `src/state/resource_arn_syntax.rs:190-194`:
```
            (
                "a distribution written with the colon separator",
                "arn:aws:cloudfront::000000000000:distribution:E3EXAMPLE3EXAMPLE",
                true,
            ),
```

The classifier places both spellings as the SAME kind of resource — `src/state/subscription_resources.rs:104-108`:
```
fn required_kind(resource_arn: &str) -> Option<RequiredKind> {
    if distribution_id(resource_arn).is_some() {
        return Some(RequiredKind::Distribution);
    }
```
with `src/state/resource_eligibility.rs:312-318` reading the id through `resource_id_of_type`, i.e. the reader above:
```
pub(super) fn distribution_id(value: &str) -> Option<&str> {
    if !::service_common::arn::is_resource_arn_of(value, CLOUDFRONT_VENDOR) {
        return None;
    }
    ::service_common::arn::resource_id_of_type(value, DISTRIBUTION_RESOURCE_TYPE)
        .filter(|id| !id.is_empty())
}
```

The exclusivity rule, and the raw-string comparison that implements it — `src/state/subscription_resources.rs:466-473`:
```
/// A resource is on at most ONE pricing plan: the business-rule failure this service models
/// is documented "the specified resource might already be associated with another
/// subscription" (`smithy_query(query="shape", shape="ValidationException")`), so a
/// subscription may be sold over a resource only while no other subscription covers it. A
/// stored subscription covers exactly the resources its own `resourceArns` names, whatever
/// status it is in and whatever change is pending on it
```
and `src/state/subscription_resources.rs:491-492`:
```
        for (position, resource) in requested.iter().enumerate() {
            let covered = record.resource_arns.iter().any(|held| held == resource);
```

The duplicate rule compares the same way, and states the premise this finding contradicts — `src/state/requested_resources.rs:86-94`:
```
/// Whether `resource_arns` names any one resource more than once.
///
/// Compared as the values they are: an ARN names one resource, and two ARNs that differ at
/// all name different resources, so equality is exact.
fn names_a_resource_more_than_once(resource_arns: &[String]) -> bool {
    resource_arns
        .iter()
        .enumerate()
        .any(|(index, entry)| resource_arns[..index].contains(entry))
}
```

The handler that reaches the scan, and the breadth it claims for it — `src/ops/create_subscription.rs:363-372`:
```
        // A resource is on at most ONE pricing plan, so a subscription is sold over a
        // resource only while no other subscription covers it — "the specified resource
        // might already be associated with another subscription". The scan is over the
        // stored sets, so it holds for every resource kind and every plan family, and it
        // runs before anything is minted: a refused call leaves no subscription behind.
        if let Some(taken) = crate::state::resource_in_another_subscription(
            store.subscriptions.values(),
            &resource_arns,
            None,
        ) {
```

Test coverage: `src/state/resource_arn_syntax.rs:177-299` (`an_entry_is_a_resource_arn_only_in_the_form_its_owner_writes`) pins the colon spelling as admissible; `src/state/requested_resources.rs:115-173` (`a_resource_named_more_than_once_is_refused_for_the_set`) and `tests/all/concurrent_resource_claim.rs` / `tests/all/requested_resource_set_refusals.rs` exercise the set rules only with identically spelled ARNs, so no existing test pins the two spellings as distinct resources.

## Steps to Reproduce

1. Create the first subscription: POST /v1/CreateSubscription with {"planFamily":"Route53","planTier":"PRO","resourceArns":["arn:aws:route53:::hostedzone/Z1D633PJN98FT9"]}. It is minted (the Route 53 family has no documented composition and no cross-service eligibility prerequisite, so only is_resource_arn and the exclusivity scan apply).
2. Create a second subscription naming the SAME hosted zone in the other separator AWS writes: POST /v1/CreateSubscription with {"planFamily":"Route53","planTier":"PRO","resourceArns":["arn:aws:route53:::hostedzone:Z1D633PJN98FT9"]}.
3. Observe HTTP 200 and a second subscription ARN: resource_in_another_subscription compared `arn:aws:route53:::hostedzone:Z1D633PJN98FT9` to the stored `arn:aws:route53:::hostedzone/Z1D633PJN98FT9` with `held == resource` (src/state/subscription_resources.rs:492) and found no match, although service_common::arn resolves both to hostedzone id Z1D633PJN98FT9 (services/common/src/arn.rs:298-301).
4. Call ListSubscriptions and see two subscriptions covering one hosted zone, contradicting "A resource is on at most ONE pricing plan" (src/state/subscription_resources.rs:466) and the modelled refusal "the specified resource might already be associated with another subscription".
5. Within one request: POST /v1/CreateSubscription with resourceArns ["arn:aws:route53:::hostedzone/Z1D633PJN98FT9","arn:aws:route53:::hostedzone:Z1D633PJN98FT9"]. duplicate_resource_refusal passes and GetSubscription reports the same hosted zone twice in resourceArns.
6. Symmetric no-op: on the subscription from step 1, POST /v1/DisassociateResourcesFromSubscription naming "arn:aws:route53:::hostedzone:Z1D633PJN98FT9" with the current If-Match. plan_resource_removal retains every stored entry, so the handler writes nothing and answers 200 with the resource still covered.
