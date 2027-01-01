Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: c6d42d23ec1d6ec6c86ff70fa9f906e87e3542ee

# Sixteen call sites say observing the organization applies "the enabling half" of a stored configuration, while that call applies BOTH halves — including the one that drops the association AssociateAccounts just wrote

_Filed: 2026-12-29T09:40:10Z_
_Operation: AssociateAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c6d42d23ec1d6ec6c86ff70fa9f906e87e3542ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::ObservedOrganization::observe(..)` runs `apply_organization_enrollment_configurations(..)`, which is explicitly two halves: `enable_automation_where_configured(..)` AND `drop_rule_modes_where_configured(..)`. The module that owns it says so in capitals ("BOTH halves of a stored configuration are applied"), its own function doc says so ("apply both halves of every stored organization enrollment configuration to it"), one handler says so (`delete_organization_enrollment_configuration.rs:203`), and a test pins the dropping half as a continuous reach.

But sixteen of the seventeen call sites in `src/ops/` describe that same call as applying only one half: "Observing the organization also applies the enabling half of the stored organization enrollment configurations to it as it stands now". The sentence then names only the enabling consequence ("which is how such a configuration reaches a member account ... after the put") and never mentions that the same call also TAKES AWAY the per-account `organizationRuleMode`.

For `AssociateAccounts` the denied half is the one that matters most: `drop_rule_modes_where_configured` removes exactly the `AnyAllowed` organization rule mode that this handler writes via `associate_account(..)`, and this handler's response is computed from that same field (`requested.filter(|id| guard.is_associated(id))`). A reader of `associate_accounts.rs:225-230` is told the pre-lock observation only enables accounts, when in fact it can delete the association fact the operation is about and that its own answer is derived from. The crate's own counter-example (`delete_organization_enrollment_configuration.rs:203`) proves the correct wording was available; the other sixteen comments state a rule the code under them breaks.

The writes themselves are deliberate and justified; what is wrong is the sixteen comments that describe the call as making only one of them.

## Evidence

The call, and what it actually does:

- `src/state/observed_organization.rs:56-57` — `/// Observe the organization reachable from `engine` and apply both halves` / `/// of every stored organization enrollment configuration to it.`
- `src/state/observed_organization.rs:15-18` — `//! ([`super::OrganizationHierarchy`], [`super::ComputeOptimizerOptIns`]). Nothing` / `//! tells this service when one of them changes, so BOTH halves of a stored` / `//! configuration are applied against them wherever this service looks at them`
- `src/state/observed_organization.rs:68-72` —
```
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
```
- `src/state/organization_enrollment.rs:747-749` (the two halves) —
```
        let enabled = self.enable_automation_where_configured(hierarchy, opt_ins, at);
        let dropped = self.drop_rule_modes_where_configured(hierarchy, at);
        enabled || dropped
```
- `src/state/organization_enrollment.rs:809-815` (what the second half writes) —
```
        for account_id in covered {
            if let Some(enrollment) = self.enrollments.get_mut(&account_id) {
                if enrollment.organization_rule_mode.take().is_some() {
                    enrollment.last_updated_timestamp = Some(at);
                    changed = true;
```

The claim this handler makes about that same call:

- `src/ops/associate_accounts.rs:225-229` — `// Observing the organization also applies the enabling half of the` / `// stored organization enrollment configurations to it as it stands now,` / `// which is how such a configuration reaches a member account the` / `// organization placed under its target, or that opted in to Compute` / `// Optimizer, after the put (`crate::state::ObservedOrganization`).`
- `src/ops/associate_accounts.rs:230` — `let hierarchy = crate::state::ObservedOrganization::observe(&*self.engine).hierarchy;`

The field that half removes is the field this handler writes and answers from:

- `src/ops/associate_accounts.rs:334` — `guard.associate_account(account_id, associated_at);`
- `src/state.rs:4037-4038` — `enrollment.organization_rule_mode = Some(ORGANIZATION_RULE_MODE_ANY_ALLOWED.to_string());` / `enrollment.last_updated_timestamp = Some(at);`
- `src/ops/associate_accounts.rs:371-374` — `let account_ids: Vec<String> = requested` / `.into_iter()` / `.filter(|account_id| guard.is_associated(account_id))`

The one call site in this crate that words it correctly:

- `src/ops/delete_organization_enrollment_configuration.rs:203-205` — `// Observing the organization also applies both halves of the stored` / `// organization enrollment configurations to it as it stands now, which` / `// is how such a configuration reaches a member account the organization`

The other fifteen sites carrying the same "enabling half" wording: `src/ops/disassociate_accounts.rs:224`, `src/ops/create_automation_rule.rs:279`, `src/ops/update_automation_rule.rs:259`, `src/ops/start_automation_event.rs:203`, `src/ops/rollback_automation_event.rs:203`, `src/ops/put_organization_enrollment_configuration.rs:225`, `src/ops/get_enrollment_configuration.rs:189`, `src/ops/list_accounts.rs:217`, `src/ops/list_organizational_units.rs:230`, `src/ops/list_automation_events.rs:239`, `src/ops/list_automation_event_summaries.rs:281`, `src/ops/list_recommended_actions.rs:252`, `src/ops/list_recommended_action_summaries.rs:260`, `src/ops/list_automation_rule_preview.rs:267`, `src/ops/list_automation_rule_preview_summaries.rs:270`.

Test coverage of the half those comments deny: `tests/all/configuration_drops_rule_modes_of_accounts_that_join_later.rs:8-24` — `//! RULE: a stored organization enrollment configuration drops the organization` / `//! rule mode `AssociateAccounts` / `DisassociateAccounts` set on every account it` / `//! covers, resolved against the organization AS IT STANDS` ... `//! Being covered is the same continuous reach the ENABLING half of the same` / `//! configuration has, "including accounts that join later"`. No test asserts that an observation applies only the enabling half.

## Steps to Reproduce

1. Read `src/ops/associate_accounts.rs:225-229`: the comment above the observation states it "applies the enabling half of the stored organization enrollment configurations".
2. Read line 230 of the same file: `crate::state::ObservedOrganization::observe(&*self.engine)`.
3. Follow it to `src/state/observed_organization.rs:56-57` and `:68-72`: the function's own doc says "apply both halves", and the body calls `apply_organization_enrollment_configurations(..)`.
4. Follow that to `src/state/organization_enrollment.rs:747-749`: it runs `enable_automation_where_configured(..)` AND `drop_rule_modes_where_configured(..)`.
5. Read `src/state/organization_enrollment.rs:809-815`: the second half assigns `enrollment.organization_rule_mode.take()` and re-stamps `last_updated_timestamp` — i.e. it removes the `AnyAllowed` mode that `associate_account` (`src/state.rs:4037-4038`) writes and that this handler's response filter reads back at `src/ops/associate_accounts.rs:371-374`.
6. Compare with `src/ops/delete_organization_enrollment_configuration.rs:203-205`, the single call site that describes the same call as applying "both halves": the two descriptions of one call cannot both stand, and the one the code contradicts is the "enabling half" wording repeated at the sixteen sites listed in the evidence.
