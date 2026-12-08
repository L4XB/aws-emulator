Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: a27eed819111c7c061021afbd07ba461868249a0

# ListAccounts never consults the Compute Optimizer opt-in record it is documented to list

_Filed: 2026-12-07T21:00:31Z_
_Operation: ListAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a27eed819111c7c061021afbd07ba461868249a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model defines the set ListAccounts reports as "the accounts in your organization that are enrolled in Compute Optimizer", with each row's `status` reporting "whether they have enabled Automation" — so an account that is enrolled in Compute Optimizer but has never enabled Automation must appear, carrying an inactive Automation status.

The handler instead reports exactly the accounts THIS service's own Automation enrollment map holds an entry for. It reads the Organizations hierarchy but never reads the Compute Optimizer opt-in record, even though this crate already owns a reader for precisely that fact (`crate::state::ComputeOptimizerOptIns`) and a sibling handler in the same crate calls it for the same cross-service fact. Consequence: an account that opted in to Compute Optimizer and was never associated/enrolled in Automation is absent from ListAccounts altogether, so the member that exists to say "has not enabled Automation" can never be reported for it, and the two handlers disagree about which accounts count as "enrolled in Compute Optimizer".

## Evidence

Smithy (smithy_query query="doc" shape="ListAccounts"): "Lists the accounts in your organization that are enrolled in Compute Optimizer and whether they have enabled Automation."

Smithy (query="shape" shape="AccountInfo"), member `status`, @required: "The enrollment status of the account: Active, Inactive, Pending, or Failed."

Handler reads only this service's own store — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/list_accounts.rs:212,232:
```
let hierarchy = crate::state::OrganizationHierarchy::read(&*self.engine);
...
let accounts = guard.accounts_in_order(at, &hierarchy);
```

That source is the Automation enrollment map — src/state.rs:3768-3770:
```
let mut accounts: Vec<AccountInfo> = self
    .enrollments
    .iter()
```
with its own doc at src/state.rs:3742-3747: "These are the accounts this service KNOWS: one entry is written when an account configures its own enrollment and one when it is associated with the organization's management account ... An account the store has no entry for has never been seen and so is reported by nothing."

The crate already has the reader for the documented set — src/state/compute_optimizer_opt_in.rs:3-10: "Which accounts have OPTED IN to Compute Optimizer. ... so the set of accounts a put may enable is restricted by a fact this service does not own: the opt-in Compute Optimizer records", and src/state/compute_optimizer_opt_in.rs:69: `pub fn includes(&self, account_id: &str) -> bool`.

The sibling handler that DOES call it — src/ops/put_organization_enrollment_configuration.rs:233:
```
let opt_ins = crate::state::ComputeOptimizerOptIns::read(&*self.engine);
```

Test coverage: tests/all/account_listing.rs pins the current rule ("the listing reports one `AccountInfo` per account the enrollment store holds a configuration for", tests/all/account_listing.rs:5-6) and never seeds the Compute Optimizer store, so adding the missing rows leaves every assertion in that file unchanged.

## Steps to Reproduce

1. Mount the emulator with both the Compute Optimizer Automation and the Compute Optimizer services on one engine.
2. Opt the calling account in to Automation: UpdateEnrollmentConfiguration {"status":"Active"}.
3. Through the Compute Optimizer service, record an opt-in for member account 111111111111 (its UpdateEnrollmentStatus path), and record it as a member of the organization in the Organizations store.
4. Do NOT call AssociateAccounts and do NOT enroll 111111111111 in Automation.
5. Call ListAccounts and walk every page.
6. Observe 111111111111 is absent. Per the ListAccounts doc it is an account "in your organization that [is] enrolled in Compute Optimizer", so it must be listed with the Automation enrollment status it has (inactive).
