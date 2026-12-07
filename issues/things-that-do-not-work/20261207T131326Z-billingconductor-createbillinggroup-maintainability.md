Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 8f151ebfba61fea86497c38032e5fa0e3466f2f1

# The RESOURCE_NAME_CONFLICT name-uniqueness refusal is written out six times instead of once beside its sibling refusals in state/refusals.rs

_Filed: 2026-12-07T13:13:26Z_
_Operation: CreateBillingGroup | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8f151ebfba61fea86497c38032e5fa0e3466f2f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps the modelled refusals that several operations share in one module, `src/state/refusals.rs`, whose header states the rule: "The modelled refusals several of this service's operations share, built from the request so one fault is reported the same way whichever operation carried it." Nine such refusals live there (`duplicate_account`, `accounts_already_associated`, `account_not_in_billing_family`, `billing_group_already_exists_in_current_billing_period`, `too_many_auto_associate_billing_groups`, `aws_managed_pricing_plan`, `cannot_delete_auto_associate_billing_group`, …).

The name-uniqueness refusal is not one of them. The same branch — "the name this request claims is held by another resource of this kind, so answer 409 `ConflictException` with `Reason = RESOURCE_NAME_CONFLICT`, `ResourceId` = the owner's ARN and `ResourceType` = the kind's segment" — is spelled out inline SIX times, once in each create/update pair of the three named resources (billing group, pricing plan, pricing rule). Six copies of one rule can drift: a correction to the reason, to which identifier goes in `ResourceId`, or to the `ResourceType` spelling has to be made in six places and silently reaches only the ones that were edited. Two issues of exactly this shape have already been fixed in this crate (`20261120T115919Z-billingconductor-associateaccounts-maintainability.md` collapsed the DUPLICATE_ACCOUNT refusal's three copies into `state/refusals.rs`; `20261201T175245Z-billingconductor-disassociatepricingrules-maintainability.md` collapsed the MISMATCHED_PRICINGPLAN_ARN refusal's four copies into the same module), so the home for this one is established.

The lookup half of the branch is also written two different ways for one question. The three UPDATE handlers ask the state helper (`conflicting_billing_group_name` / `conflicting_pricing_plan_name` / `conflicting_pricing_rule_name`), while the three CREATE handlers read the name index directly (`state.billing_group_names.get(&input.name)`, …) instead of passing the crate's own documented empty-string sentinel for a resource that has no ARN yet. CreateBillingGroup itself uses that sentinel twice, for the two sibling rules it shares with its update: `state.conflicting_association(account_id, "")` and `state.other_auto_associate_billing_groups("")`. So the same handler follows the convention for two rules and bypasses it for the third.

The fix is behaviour-preserving: `conflicting_X_name(name, "")` filters only an owner whose ARN equals the second argument, and no stored ARN is the empty string, so it returns exactly what the raw index `get` returns for a create. Every response body and every existing test stays byte-identical.

## Evidence

The stated home for a shared refusal — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/refusals.rs:3-5:
```
//! The modelled refusals several of this service's operations share, built from the
//! request so one fault is reported the same way whichever operation carried it.
```

Copy 1 — src/ops/create_billing_group.rs:238-247:
```
        // "The billing group name. The names must be unique."
        if let Some(existing) = state.billing_group_names.get(&input.name).cloned() {
            return Err(CreateBillingGroupErrorModeled::ConflictException(ConflictException {
                message: "a billing group with this name already exists".to_string(),
                resource_id: existing,
                resource_type: "billinggroup".to_string(),
                reason: Some("RESOURCE_NAME_CONFLICT".to_string()),
            })
            .into());
        }
```

Copy 2 — src/ops/update_billing_group.rs:205-219:
```
        if let Some(name) = input.name.as_deref() {
            if let Some(owner) = state
                .conflicting_billing_group_name(name, &group_arn)
                .map(str::to_string)
            {
                return Err(UpdateBillingGroupErrorModeled::ConflictException(
                    ConflictException {
                        message: "a billing group with this name already exists".to_string(),
                        resource_id: owner,
                        resource_type: "billinggroup".to_string(),
                        reason: Some("RESOURCE_NAME_CONFLICT".to_string()),
                    },
                )
                .into());
```

Copy 3 — src/ops/create_pricing_plan.rs:212-221:
```
        // "The names must be unique to each pricing plan."
        if let Some(existing) = state.pricing_plan_names.get(&input.name).cloned() {
            return Err(CreatePricingPlanErrorModeled::ConflictException(ConflictException {
                message: "a pricing plan with this name already exists".to_string(),
                resource_id: existing,
                resource_type: "pricingplan".to_string(),
                reason: Some("RESOURCE_NAME_CONFLICT".to_string()),
            })
            .into());
        }
```

Copy 4 — src/ops/update_pricing_plan.rs:214-227 (`conflicting_pricing_plan_name` + the same inline `ConflictException` with `reason: Some("RESOURCE_NAME_CONFLICT".to_string())` at line 222).

Copy 5 — src/ops/create_pricing_rule.rs:236-245:
```
        // "The pricing rule name. The names must be unique to each pricing rule."
        if let Some(existing) = state.pricing_rule_names.get(&input.name).cloned() {
            return Err(CreatePricingRuleErrorModeled::ConflictException(ConflictException {
                message: "a pricing rule with this name already exists".to_string(),
                resource_id: existing,
                resource_type: "pricingrule".to_string(),
                reason: Some("RESOURCE_NAME_CONFLICT".to_string()),
            })
            .into());
        }
```

Copy 6 — src/ops/update_pricing_rule.rs:221-234 (`conflicting_pricing_rule_name` + the same inline `ConflictException` with `reason: Some("RESOURCE_NAME_CONFLICT".to_string())` at line 229).

The helper the three updates already share — src/state.rs:4301-4329:
```
    /// The pricing rule a name is taken by, when it is not `rule_arn`'s own name.
    pub fn conflicting_pricing_rule_name(&self, name: &str, rule_arn: &str) -> Option<&str> {
        self.pricing_rule_names
            .get(name)
            .map(String::as_str)
            .filter(|existing| *existing != rule_arn)
    }
```
(and `conflicting_pricing_plan_name` / `conflicting_billing_group_name` immediately below it, identical but for the index).

The empty-string convention the SAME create handler follows for its two sibling rules — src/ops/create_billing_group.rs:317-328:
```
        // "Account IDs must be ... not associated with another billing group." The
        // same state method `AssociateAccounts` uses decides it, so the
        // one-account-one-group rule lives in one place; the group being created has
        // no ARN yet, so EVERY existing association of one of its accounts refuses
        // the request.
        for account_id in &linked_account_ids {
            if let Some(owner) = state
                .conflicting_association(account_id, "")
```
and src/ops/create_billing_group.rs:400-402:
```
        if input.account_grouping.auto_associate.unwrap_or(false) {
            let holders = state.other_auto_associate_billing_groups("");
```
with the state side documenting the sentinel — src/state.rs:4331-4335:
```
    /// The ARNs of the stored billing groups OTHER than `group_arn` that have
    /// automatic account association enabled — what the
    /// [`MAX_AUTO_ASSOCIATE_BILLING_GROUPS`] cap is decided against.
    ///
    /// `group_arn` is the group the request is about, and the empty string for a group
```

Existing test coverage that must stay unchanged (all six copies are exercised):
- tests/all/update_billing_group.rs:678 — `Some("RESOURCE_NAME_CONFLICT")` (header at line 18 names the rule)
- tests/all/pricing_plan_update.rs:687-688 — `Some("RESOURCE_NAME_CONFLICT")`, "case \"update onto a name another plan holds\""
- tests/all/pricing_rule_update.rs:763 — `reason: Some("RESOURCE_NAME_CONFLICT")`
- tests/all/pricing_rule_core_loop.rs:514 — `Some("RESOURCE_NAME_CONFLICT")`
- tests/all/account_exclusivity_refusal.rs:437,457 — pins that a taken NAME is `RESOURCE_NAME_CONFLICT` (409) while a taken ACCOUNT is the input-validation refusal
- tests/all/billing_group_core_loop.rs, tests/all/pricing_plan_list.rs — the create paths

## Steps to Reproduce

1. Read src/state/refusals.rs:3-5: the module states it is where "the modelled refusals several of this service's operations share" live, and it already holds nine of them.
2. Grep the crate for `RESOURCE_NAME_CONFLICT`: six inline construction sites in src/ops (create_billing_group.rs:244, update_billing_group.rs:215, create_pricing_plan.rs:218, update_pricing_plan.rs:222, create_pricing_rule.rs:242, update_pricing_rule.rs:229) and none in src/state/refusals.rs.
3. Compare the six branches: each is the same rule — owner ARN in `ResourceId`, the kind's segment in `ResourceType`, `Reason = RESOURCE_NAME_CONFLICT`, 409 — differing only in the resource noun.
4. Compare the lookup halves: the three updates call `conflicting_billing_group_name` / `conflicting_pricing_plan_name` / `conflicting_pricing_rule_name` (src/state.rs:4302-4329) while the three creates read `*_names.get(...)` directly.
5. Compare with the two sibling rules in the SAME create handler, which do pass the crate's documented empty-string sentinel into the shared predicate: create_billing_group.rs:327 `state.conflicting_association(account_id, "")` and create_billing_group.rs:401 `state.other_auto_associate_billing_groups("")`, documented at src/state.rs:4335.
6. Observe the precedent: issues/20261120T115919Z-billingconductor-associateaccounts-maintainability.md and issues/20261201T175245Z-billingconductor-disassociatepricingrules-maintainability.md are both FIXED issues that moved an identically-duplicated refusal into src/state/refusals.rs.
7. Confirm the collapse is behaviour-preserving: `conflicting_X_name(name, "")` excludes only an owner whose ARN is the empty string, which no stored ARN is, so a create gets exactly the owner the raw index lookup returns; all five listed tests keep asserting the same status, reason, `ResourceId` and message.
