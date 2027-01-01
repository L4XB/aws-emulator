Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 46458047c915d022919b98743d5050470ecf133a

# The name-uniqueness modules state the rule governs EVERY named resource of this service, but the fourth named kind (custom line item) has no name index, no wrapper and no check

_Filed: 2027-01-01T17:58:11Z_
_Operation: CreateBillingGroup | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `46458047c915d022919b98743d5050470ecf133a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has two places that state, as a fact about the whole service, that the name-uniqueness rule governs every named resource it holds: the module header of `src/state/resource_names.rs` ("The ONE name-uniqueness lookup every named resource of this service is governed by" / "Each of this service's named resources documents its name as unique among the resources of its own kind") and the doc of the shared refusal constructor in `src/state/refusals.rs` ("Every named resource of this service documents its name as unique among the resources of its kind"). Both sentences then quote exactly THREE model sentences — the billing group's, the pricing plan's and the pricing rule's.

The crate knows a FOURTH named kind. `TaggableResourceKind` enumerates `CustomLineItem`, and the very refusal those sentences introduce carries a clause for it: `resource_noun` has a `TaggableResourceKind::CustomLineItem => "custom line item"` arm. But:

* the store holds no custom-line-item name index at all — only `billing_group_names`, `pricing_plan_names` and `pricing_rule_names` exist;
* `src/state/resource_names.rs` declares per-kind wrappers for exactly those three indexes and none for custom line items;
* `CreateCustomLineItem`'s handler performs no name-uniqueness check of any kind — it goes from the reserved-tag-key refusal straight to the idempotency replay and the charge-details check;
* consequently `resource_name_conflict` is never called with `TaggableResourceKind::CustomLineItem`, so that arm of `resource_noun` is unreachable.

The CODE is the right half here: the model does NOT document a custom line item's name as unique (`CreateCustomLineItemInput$Name` is documented only as "The name of the custom line item.", unlike the three that carry a uniqueness sentence), and this crate's own suite already says so — `tests/all/shared_name_uniqueness_lookup.rs` describes the rule's claimants as the THREE creates plus the automatic billing-group creation path, never a custom line item. The two module sentences are the stale, over-general half.

The drift matters because those two headers are exactly what a later change reads to learn which resources this rule covers. A maintainer following "every named resource of this service" — and finding a ready-made `CustomLineItem` clause in `resource_noun` waiting to be used — would add a fourth name index and a `ConflictException` to `CreateCustomLineItem`, refusing a create the model admits.

There is no behavioural impact on any response: the fix is to narrow the two sentences to the three kinds whose names the model documents as unique (and to say, beside `resource_noun`, why its fourth clause answers no caller — or to drop it). Nothing about `CreateCustomLineItem`, about the three name indexes, or about `resource_name_conflict`'s shape should change, and no custom-line-item name check should be added.

## Evidence

Sentence 1 — `src/state/resource_names.rs:3-11`:
```
//! The ONE name-uniqueness lookup every named resource of this service is governed by,
//! and the per-kind wrappers that name the index it is decided against.
//!
//! Each of this service's named resources documents its name as unique among the
//! resources of its own kind ("The billing group name. The names must be unique.", "The
//! name must be unique to each pricing plan", "The pricing rule name. The names must be
//! unique to each pricing rule"), so the decision is always the same one — does the
//! kind's name index hold this name for a resource OTHER than the one the request is
//! about — and only the index differs.
```

Sentence 2 — `src/state/refusals.rs:32-36`:
```
/// Every named resource of this service documents its name as unique among the resources
/// of its kind ("The billing group name. The names must be unique.", "The name must be
/// unique to each pricing plan", "The pricing rule name. The names must be unique to each
/// pricing rule"), so a request claiming a name another resource of that kind holds asks
/// for a state the service cannot be in
```

The fourth named kind the same crate knows — `src/state/tagging.rs:179-185`:
```
pub enum TaggableResourceKind {
    BillingGroup,
    PricingPlan,
    PricingRule,
    CustomLineItem,
}
```
and the clause the refusal already carries for it, `src/state/refusals.rs:69-76`:
```
fn resource_noun(kind: TaggableResourceKind) -> &'static str {
    match kind {
        TaggableResourceKind::BillingGroup => "billing group",
        TaggableResourceKind::PricingPlan => "pricing plan",
        TaggableResourceKind::PricingRule => "pricing rule",
        TaggableResourceKind::CustomLineItem => "custom line item",
    }
}
```

The wrappers cover three kinds only — `src/state/resource_names.rs:43-57`:
```
    pub fn conflicting_pricing_rule_name(&self, name: &str, rule_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.pricing_rule_names, name, rule_arn)
    }
...
    pub fn conflicting_pricing_plan_name(&self, name: &str, plan_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.pricing_plan_names, name, plan_arn)
    }
...
    pub fn conflicting_billing_group_name(&self, name: &str, group_arn: &str) -> Option<&str> {
        name_owner_other_than(&self.billing_group_names, name, group_arn)
    }
```
and there is no fourth index to wrap: `src/state.rs:3010` (`pub pricing_plan_names: BTreeMap<String, String>,`) and `src/state.rs:3036-3037`:
```
    /// Billing group name -> ARN ("The billing group name. The names must be unique.").
    pub billing_group_names: BTreeMap<String, String>,
```
while `src/state.rs:3035` declares `pub custom_line_items: BTreeMap<String, CustomLineItemRecord>,` with no name index beside it.

The handler that the sentences therefore misdescribe — `src/ops/create_custom_line_item.rs:220-253` runs the reserved-tag-key refusal, takes the lock, replays the idempotency token and goes straight to the charge details, with no name lookup anywhere:
```
        if let Err(refusal) = crate::state::check_tag_keys_not_reserved(
...
        if let Some(arn) = state.replayed_idempotent_arn(Self::NAME, input.client_token.as_deref())
        {
            return Ok(CreateCustomLineItemOutput { arn: Some(arn) });
        }

        // "The charge details of a custom line item. It should contain only one of
```
and `grep -n 'resource_name_conflict' src/ops/*.rs` lists only `create_billing_group.rs:248`, `update_billing_group.rs:211`, `create_pricing_plan.rs:222`, `update_pricing_plan.rs:220`, `create_pricing_rule.rs:248`, `update_pricing_rule.rs:227` — never a custom line item, so `resource_noun`'s fourth arm answers nobody.

The model is the side the code follows, not the sentences: `smithy_query(query="doc", shape="CreateCustomLineItemInput", member="Name")` → `"<p> The name of the custom line item. </p>"` — no uniqueness sentence, against `CreateBillingGroupInput$Name` → `"<p> The billing group name. The names must be unique. </p>"` and `CreatePricingPlanInput$Name` → `"<p>The name of the pricing plan. The names must be unique to each pricing plan. </p>"`.

The suite already states the correct scope — `tests/all/shared_name_uniqueness_lookup.rs:3-16`:
```
//! The ONE name-uniqueness LOOKUP — "does this kind's name index hold the name for a
//! resource whose ARN is not the one the request is about" — driven through an operation
//! at each of the four places this crate used to decide it separately.
...
//! claimant — the three creates a caller makes (`CreatePricingRule`, `CreatePricingPlan`,
//! `CreateBillingGroup`, each over its own kind's index) and the billing group an enabled
//! auto billing group creation preference brings into being without a caller asking
```

Test coverage of the surface the sentences describe (none of which reads those headers, which is why the drift is not caught): `tests/all/shared_name_uniqueness_lookup.rs`, `tests/all/billing_group_core_loop.rs`, `tests/all/pricing_plan_update.rs`, `tests/all/pricing_rule_update.rs`, `tests/all/custom_line_item_and_create_name_refusals.rs`, `tests/all/create_custom_line_item_association_periods.rs`. Every response and every existing assertion stays unchanged by correcting the two sentences.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/resource_names.rs:3-11`: the header claims this is "The ONE name-uniqueness lookup every named resource of this service is governed by" and that "Each of this service's named resources documents its name as unique among the resources of its own kind", quoting three model sentences.
2. Read `src/state/refusals.rs:32-36`: the shared refusal constructor repeats the claim — "Every named resource of this service documents its name as unique among the resources of its kind" — with the same three quotes.
3. Read `src/state/tagging.rs:179-185` and `src/state/refusals.rs:69-76`: this service names FOUR taggable/named kinds, and `resource_noun` already carries a `TaggableResourceKind::CustomLineItem => "custom line item"` clause for the refusal those sentences introduce.
4. Read `src/state/resource_names.rs:43-57` and `src/state.rs:3010`, `:3035-3037`: only `pricing_rule_names`, `pricing_plan_names` and `billing_group_names` exist — the store holds no custom-line-item name index and declares no fourth wrapper.
5. Read `src/ops/create_custom_line_item.rs:220-253`: the create performs no name-uniqueness lookup at all, and `grep -n 'resource_name_conflict' src/ops/*.rs` shows the refusal is only ever built for a billing group, a pricing plan or a pricing rule — so `resource_noun`'s fourth arm is unreachable.
6. Ask the model: `smithy_query(query="doc", shape="CreateCustomLineItemInput", member="Name")` answers "The name of the custom line item." — no uniqueness sentence, unlike `CreateBillingGroupInput$Name` ("The names must be unique.") and `CreatePricingPlanInput$Name` ("The names must be unique to each pricing plan."). The code is right and the two "every/each named resource" sentences are the stale half.
7. Read `tests/all/shared_name_uniqueness_lookup.rs:3-16`: the suite already scopes the rule to the three caller creates plus the automatic billing-group creation path, contradicting the two headers inside the same crate.
