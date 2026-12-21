Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# Deleting an organization enrollment configuration restores the association of an account that joined the configured node after the put

_Filed: 2026-12-16T22:42:51Z_
_Operation: DeleteOrganizationEnrollmentConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteOrganizationEnrollmentConfiguration` documents that "earlier account associations aren't restored" and that affected accounts then "inherit the organization rule mode from the closest parent that has an organization enrollment configuration, or get None allowed if no parent has one". The crate honours that by having the PUT drop the per-account `organizationRuleMode` an association wrote, but it drops it in ONE pass over the accounts the target reaches at the instant of the put (`accounts_covered_by`). The ENABLING half of the same stored configuration, by contrast, is re-resolved against the organization on every observation (`enable_automation_where_configured`, called from `ObservedOrganization::observe`), which is how the crate implements "including accounts that join later".

So for a member account that is associated first and is placed at or under the configured OU / organization root only AFTER the put, the association's `AnyAllowed` is never dropped. While the configuration is stored this is invisible, because `effective_rule_mode_for_account` resolves the configuration (`Applied`/`Inherited`) ahead of the account's own setting. The moment the configuration is deleted, that fallback reaches the surviving per-account setting and reports `organizationRuleMode: AnyAllowed` with `organizationRuleModeSource.sourceType: Direct` — i.e. the earlier association is restored, the one outcome the delete documents as not happening, and the account becomes reachable again by `may_initiate_in` / `may_scope_rule_to` (organization rules may apply to it, automations may be started and rolled back in it).

Two accounts in identical standing at delete time — both associated, both sitting under the configured node — therefore report different modes depending only on whether the organization already placed them under the node when the put arrived. The same root cause also leaves `AssociateAccounts` / `DisassociateAccounts` able to re-reach such an account afterwards.

## Evidence

Smithy, the rule itself — `smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`:
  "After deletion, Automation stays enabled for affected accounts and earlier account associations aren't restored. Affected accounts inherit the organization rule mode from the closest parent that has an organization enrollment configuration, or get None allowed if no parent has one."

The crate states the same rule and names the drop as how it is honoured — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/organization_enrollment.rs:637-645:
  "/// The configuration \"take[s] precedence over settings made by\n  /// `AssociateAccounts` and `DisassociateAccounts`\", and deleting it later\n  /// does not bring those settings back — \"earlier account associations aren't\n  /// restored\" ... — so the rule mode an association set on each account this target covers\n  /// is DROPPED here rather than shadowed: from now on the mode of those\n  /// accounts comes from the configuration, and removing the configuration\n  /// leaves them with no mode of their own."

But the drop is a ONE-SHOT pass over the accounts covered at put time — organization_enrollment.rs:692-701:
  "        // The rule-mode half: the setting an association wrote on each account\n        // the target covers is dropped, the configuration supplying it from now\n        // on.\n        for account_id in self.accounts_covered_by(hierarchy, target_id) {\n            if let Some(enrollment) = self.enrollments.get_mut(&account_id) {\n                if enrollment.organization_rule_mode.take().is_some() {"
and `accounts_covered_by` walks only what the hierarchy holds right then — organization_enrollment.rs:1032-1036:
  "        self.enrollments\n            .keys()\n            .filter(|account_id| hierarchy.target_reaches_account(target_id, account_id))"

The sibling half of the SAME configuration is continuous — organization_enrollment.rs:787-792:
  "        let eligible: BTreeSet<String> = self\n            .organization_enrollment_configurations\n            .keys()\n            .flat_map(|target_id| hierarchy.member_accounts_affected_by(target_id))\n            .filter(|account_id| opt_ins.includes(account_id))"
re-run on every observation — src/state/observed_organization.rs:65-69:
  "        if let Some(state) = service_state(engine) {\n            state\n                .lock()\n                .enable_automation_where_configured(&hierarchy, &opt_ins, now());"

The surviving setting is what the reader falls back to once the configuration is gone — organization_enrollment.rs:929-939:
  "        match self.enrollment(account_id).organization_rule_mode {\n            Some(mode) => EffectiveRuleMode {\n                mode,\n                source: OrganizationRuleModeSource {\n                    source_type: RULE_MODE_SOURCE_DIRECT.to_string(),"

Test coverage: tests/all/configuration_target_reach.rs pins the intended answer only for an account the target reached AT PUT TIME — lines 311-315:
  "            let (expected_mode, expected_source) = if is_reached {\n                (NONE_ALLOWED, SOURCE_DEFAULT)\n            } else {\n                (ANY_ALLOWED, SOURCE_DIRECT)\n            };"
and tests/all/organization_configuration_reaches_accounts_that_join_later.rs covers the ENABLING half for a later-joining account only (its header: "an account the organization places at or under the target after the put ... are enabled by that configuration"). No case covers the rule-mode drop for a later-joining account, so the scenario below is unpinned.

## Steps to Reproduce

1. Opt the calling (management) account in: `UpdateEnrollmentConfiguration {"status": "Active"}`.
2. Seed an organization with a root and an OU `ou-abcd-11111111` in the Organizations store (as tests/all/organization_configuration_enables_automation.rs::seed_organization does), WITHOUT placing member account 666666666666 anywhere yet.
3. `AssociateAccounts {"accountIds": ["666666666666"]}` — served, since no organization enrollment configuration applies to it yet. `ListAccounts` now reports that account with organizationRuleMode=AnyAllowed, organizationRuleModeSource.sourceType=Direct.
4. `PutOrganizationEnrollmentConfiguration {"target": {"organizationalUnitId": "ou-abcd-11111111"}, "organizationRuleMode": "NoneAllowed"}`. The account is not under the OU yet, so `accounts_covered_by` does not reach it and its Direct AnyAllowed survives.
5. Place 666666666666 under `ou-abcd-11111111` in the Organizations store (tests/all/organization_configuration_enables_automation.rs::place_member_account).
6. `ListAccounts` (or `GetEnrollmentConfiguration` for that account): it now reports organizationRuleMode=NoneAllowed with sourceType=Inherited — the configuration has taken over, as documented.
7. `DeleteOrganizationEnrollmentConfiguration {"target": {"organizationalUnitId": "ou-abcd-11111111"}, "configurationTypes": ["RuleMode"]}`.
8. `ListAccounts` again. Observed: organizationRuleMode=AnyAllowed, organizationRuleModeSource.sourceType=Direct — the earlier association is restored, and the account is again reachable by `may_initiate_in`/`may_scope_rule_to` (e.g. `CreateAutomationRule` with an organizationConfiguration naming it is served). Expected per the delete's own documented sentence and the crate's own comment: organizationRuleMode=NoneAllowed with sourceType=Default, exactly as tests/all/configuration_target_reach.rs already requires for an account the target reached at put time.
