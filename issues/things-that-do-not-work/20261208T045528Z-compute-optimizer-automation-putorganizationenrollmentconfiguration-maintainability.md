Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# The "which accounts a configuration target reaches" predicate is written out twice in organization_enrollment.rs, once per half of the same documented sentence

_Filed: 2026-12-08T04:55:27Z_
_Operation: PutOrganizationEnrollmentConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutOrganizationEnrollmentConfiguration`'s one store write performs the two halves of a single documented sentence, and each half resolves "which accounts does this target reach?" with its OWN verbatim copy of the same three-clause predicate: the account is not the management account, AND (its id IS the target id OR the target id is one of its ancestors).

`OrganizationHierarchy::member_accounts_affected_by` applies it over the organization's member accounts (the enabling half), and `ComAmazonawsComputeoptimizerautomationComputeoptimizerautomationserviceState::accounts_covered_by` applies it over this service's enrollment keys (the rule-mode-drop half). The only difference between the two bodies is which key set they iterate; the predicate, the management-account exclusion and the ancestor walk are character-for-character identical, and each function's doc comment points at the other as the reason it excludes the management account — so they are explicitly two halves of one rule, kept in two places where they can drift.

Fix: give the hierarchy one `target_reaches_account(target_id, account_id) -> bool` (or equivalent) and have both call sites iterate their own key set through it. Every response and every existing test stays unchanged: both functions keep returning the same `Vec<String>` for the same inputs.

## Evidence

Copy 1 — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/organization_enrollment.rs:374-387:
```
    pub fn member_accounts_affected_by(&self, target_id: &str) -> Vec<String> {
        self.account_parents
            .keys()
            .filter(|account_id| !self.is_management_account(account_id))
            .filter(|account_id| {
                account_id.as_str() == target_id
                    || self
                        .ancestors_of(account_id)
                        .iter()
                        .any(|ancestor| ancestor == target_id)
            })
            .cloned()
            .collect()
    }
```

Copy 2 — same file:940-957:
```
    fn accounts_covered_by(
        &self,
        hierarchy: &OrganizationHierarchy,
        target_id: &str,
    ) -> Vec<String> {
        self.enrollments
            .keys()
            .filter(|account_id| !hierarchy.is_management_account(account_id))
            .filter(|account_id| {
                account_id.as_str() == target_id
                    || hierarchy
                        .ancestors_of(account_id)
                        .iter()
                        .any(|ancestor| ancestor == target_id)
            })
            .cloned()
            .collect()
    }
```

That the two are halves of ONE rule is stated in the crate itself — same file:934-939 (the doc above copy 2):
```
    /// NEVER the organization's management account, for the reason
    /// [`OrganizationHierarchy::member_accounts_affected_by`] excludes it from
    /// the same sentence's other half: no configuration applies to that account
    /// ([`Self::effective_rule_mode_for_account`]), so the mode an association
    /// set on it is not one a configuration supplies from now on, and dropping
    /// it would lose the association record itself.
```
and both are called from the one write, same file:683-699 (`put_organization_enrollment_configuration`): `for account_id in hierarchy.member_accounts_affected_by(target_id) ...` then `for account_id in self.accounts_covered_by(hierarchy, target_id) ...`, reached from src/ops/put_organization_enrollment_configuration.rs:276-283.

Tests that cover both copies and must stay unchanged: `tests/all/organization_configuration_enables_automation.rs::a_put_enables_automation_for_the_member_accounts_its_target_affects` (:349), `::an_enabled_accounts_inventory_is_what_the_organization_lists_and_automates` (:480) and `::a_repeat_changes_nothing_and_a_delete_leaves_the_accounts_enabled` (:559) for copy 1; `tests/all/inherited_configuration_association_refusal.rs` (which asserts the dropped per-account mode, e.g. `stored.organization_rule_mode, None` at :590) and `tests/all/configured_account_membership_refusal.rs` for copy 2; plus `tests/all/management_account_enrollment_inheritance.rs` and `tests/all/management_account_enrollment_target.rs` for the management-account exclusion both copies share.

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/organization_enrollment.rs and read lines 374-387 and lines 940-957 side by side: the `!is_management_account(..)` filter, the `account_id == target_id` clause and the `ancestors_of(account_id).iter().any(|ancestor| ancestor == target_id)` clause are identical in both; only the iterated key set differs (`account_parents` vs `enrollments`).
2. Read the doc at :934-939, which states the two are "the same sentence's other half" — i.e. one rule in two bodies.
3. Confirm both are driven by the single write at :683-699, reached from src/ops/put_organization_enrollment_configuration.rs:276-283, so a change to the reach rule has to be made twice or the two halves of one put disagree about which accounts the target reaches.
