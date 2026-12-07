Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: a27eed819111c7c061021afbd07ba461868249a0

# Organization enrollment configuration enables Automation only for accounts affected at put time, not "accounts that join later"

_Filed: 2026-12-07T21:00:31Z_
_Operation: PutOrganizationEnrollmentConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a27eed819111c7c061021afbd07ba461868249a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The put is documented to enable Automation for the affected, Compute-Optimizer-opted-in member accounts "including accounts that join later". The implementation materialises the enabling half ONCE, from a snapshot of the organization hierarchy and of the Compute Optimizer opt-ins taken during that single call, and the write is deliberately never re-run from any later path. So an account that joins the configured OU (or the organization root) after the put — or one that opts in to Compute Optimizer after the put — is never enabled by the stored configuration.

The result is internally inconsistent inside this crate: the RULE-MODE half of the same configuration IS resolved dynamically on every read through the hierarchy (`effective_rule_mode_for_account`), so a later-joining account does inherit the configured organization rule mode — and `ListOrganizationalUnits` keeps reporting `autoEnrollMemberAccounts: All` for the node, documented as "An organization enrollment configuration applies and enables Automation for affected member accounts, including accounts that join later" — while that account's own Automation enrollment is never enabled, so this service reports no such account at all and nothing of it is listable, previewable or automatable.

## Evidence

Smithy (smithy_query query="doc" shape="PutOrganizationEnrollmentConfiguration"): "The organization enrollment configuration sets the organization rule mode on the specified account, organizational unit (OU), or organization root and enables Automation for affected member accounts that have opted in to Compute Optimizer, including accounts that join later."

Smithy (query="shape" shape="OrganizationalUnitInfo"), member `autoEnrollMemberAccounts`: "`All` - An organization enrollment configuration applies and enables Automation for affected member accounts, including accounts that join later."

The enabling half is a one-shot loop over a snapshot — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/organization_enrollment.rs:683-689:
```
for account_id in hierarchy
    .member_accounts_affected_by(target_id)
    .into_iter()
    .filter(|account_id| opt_ins.includes(account_id))
{
    self.enable_automation(&account_id, at);
}
```
where both inputs are snapshots taken inside the one call — src/ops/put_organization_enrollment_configuration.rs:219 and :233:
```
let hierarchy = crate::state::OrganizationHierarchy::read(&*self.engine);
...
let opt_ins = crate::state::ComputeOptimizerOptIns::read(&*self.engine);
```

and the write is explicitly confined to that call — src/state.rs:4202-4204: "Called from the operations that ENROLL an account — never from a read path, so what a reader sees does not depend on who read before it."

The other half of the same configuration IS dynamic, which is the inconsistency — src/state/organization_enrollment.rs:1000 (`effective_rule_mode_for_node`) / src/state.rs:3775 (`self.effective_rule_mode_for_account(hierarchy, account_id)`), resolved from the hierarchy on every read.

Test coverage: tests/all/organization_configuration_opt_in_restriction.rs quotes the very sentence (lines 11-15, "...that have opted in to Compute Optimizer, including accounts that join later") but every row is an account already present at put time; no test in the crate covers an account that joins afterwards, and `grep -r "join later"` finds no implementation.

## Steps to Reproduce

1. Mount the Automation, Compute Optimizer and Organizations services on one engine and opt the calling account in to Automation.
2. In the Organizations store create a root and an OU, with no member accounts under the OU yet.
3. Call PutOrganizationEnrollmentConfiguration {"target":{"organizationalUnitId":"<ou-id>"},"organizationRuleMode":"AnyAllowed"}.
4. Now add member account 111111111111 under that OU in the Organizations store and record its Compute Optimizer opt-in.
5. Call ListOrganizationalUnits: the OU still reports autoEnrollMemberAccounts = All, i.e. "enables Automation for affected member accounts, including accounts that join later".
6. Call ListAccounts (and ListRecommendedActions): 111111111111 is absent and has no inventory — the configuration never enabled Automation for the account that joined later.
