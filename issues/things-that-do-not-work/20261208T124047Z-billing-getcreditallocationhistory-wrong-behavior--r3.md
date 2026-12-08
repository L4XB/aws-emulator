Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: f50306d1aa1422800e32982fb1d09abb098c9e5e

# isEstimatedBill is a constant false on every allocation entry a client can produce, contradicting the crate's own "every report of this store decides from the clock" rule and the sibling charge reads

_Filed: 2026-12-08T12:40:47Z_
_Operation: GetCreditAllocationHistory | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f50306d1aa1422800e32982fb1d09abb098c9e5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreditAllocationHistoryEntry$isEstimatedBill` is read straight off the stored allocation, which the credit-application pass copies from the bill's stored `is_estimated_bill` flag. The ONE production writer that opens a bill — `record_support_eligible_usage_charge`, the entry point a charging service of this emulator hands a charge to — hard-codes that flag to `false`, and nothing else in `src/` ever sets it to `true`. So for every allocation a client can bring about, `isEstimatedBill` is `false`, including an allocation against the CURRENT, still-accruing billing month.

That is the exact month the crate's two sibling reads of the SAME store report as estimated: `ListBusinessSupportAccountCharges` and `GetEnterpriseSupportChargeSummary` derive estimated-ness from the month's calendar placement (`requested == RequestedMonth::Current`) and OR the stored per-bill flag in. The comment above the hard-coded `false` states that rule for the whole store — "which every report of this store decides from the clock as it answers" — and `GetCreditAllocationHistory` is the one report that does not: it reads the stored flag alone, so it never decides anything from the clock.

The observable contradiction: for one and the same current billing month and the same stored bills, `ListBusinessSupportAccountCharges` answers `isEstimated: true` (the bill is still accruing and so not finalized) while `GetCreditAllocationHistory` answers `isEstimatedBill: false` for the allocation made against that very bill. One of the two is wrong about the same fact.

The same hard-coded `false` also makes the `estimatedAmount` half of the credit ledger dead: `CreditData$estimatedAmount` is written only when the pass's `estimated_after_minor != remaining_after_minor`, which can only happen for an application to a bill carrying `is_estimated_bill: true`.

## Evidence

Smithy (the member's own doc):
- `smithy_query(query="doc", shape="CreditAllocationHistoryEntry", member="isEstimatedBill")` → "`true` when the entry was applied to an in-flight bill that has not yet been finalized."

The handler reads the stored flag and computes nothing:
- `services/service-com-amazonaws-billing-awsbilling/src/ops/get_credit_allocation_history.rs:560`:
  `is_estimated_bill: allocation.is_estimated_bill,`

The flag it reads is stamped from the bill:
- `services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:283-286`:
  `// "true when the entry was applied to an in-flight bill that has not yet`
  `// been finalized" — the bill's own standing, which the record of it carries.`
  `is_estimated_bill: spend.is_estimated_bill,`

The ONE production path that opens a bill hard-codes it false, and states the rule it breaks:
- `services/service-com-amazonaws-billing-awsbilling/src/state/recorded_charges.rs:228-234`:
  `// A recorded charge is an amount that was charged, not a`
  `// projection of one, so the bill itself is not an estimate.`
  `// Whether a MONTH's Support charge is estimated is the month's`
  `// own calendar placement — a month still accruing spend is`
  `// reported as estimated — which every report of this store`
  `// decides from the clock as it answers.`
  `is_estimated_bill: false,`

That path is the only cross-service writer: `services/service-com-amazonaws-route53domains-route53domains-v20140515/src/state/billed_charges.rs:59` calls `billing::record_usage_charge(...)`, which reaches `record_support_eligible_usage_charge` (`recorded_charges.rs:155-165, 194-240`). A repo-wide grep for `is_estimated_bill` in `services/service-com-amazonaws-billing-awsbilling/src` finds exactly one assignment — the `false` above.

The siblings DO decide from the clock:
- `services/service-com-amazonaws-billing-awsbilling/src/ops/list_business_support_account_charges.rs:548`:
  `let mut is_estimated = requested == RequestedMonth::Current;`
  then `:604` `is_estimated |= spend.is_estimated_bill;`
- `services/service-com-amazonaws-billing-awsbilling/src/ops/get_enterprise_support_charge_summary.rs:329`:
  `is_estimated |= spend.is_estimated_bill;`

Test coverage: `tests/all/credit_application.rs:121` (`is_estimated_bill: in_flight`) and `:220` exercise the propagation only by seeding `record_support_eligible_spend` directly; `tests/all/support_eligible_charges.rs:113`, the suite that drives the production `record_usage_charge` path, asserts nothing about `isEstimatedBill`. No test pins the constant `false` with a stated reason.

## Steps to Reproduce

1. Redeem a promotional credit code with `RedeemCredits` so the account holds an ENABLED credit whose validity period covers the current month and which is restricted to no product.
2. Make a charging service of this emulator put a charge on the current month's bill — e.g. route53domains `RegisterDomain`, which calls `billing::record_usage_charge` (`services/service-com-amazonaws-route53domains-route53domains-v20140515/src/state/billed_charges.rs:59`). The bill is opened with `is_estimated_bill: false` and the credit-application pass runs, recording one allocation entry.
3. Call `GetCreditAllocationHistory` with `accountId` = the account, `startDate` = the first instant of the current month and `endDate` = now. Observe the entry for that charge carries `"isEstimatedBill": false`.
4. Call `ListBusinessSupportAccountCharges` with `billingMonth` = the same current month. Observe it answers `"isEstimated": true` for the very bill that allocation was applied to.
5. Expected: the allocation against a month still accruing spend reports `isEstimatedBill: true` ("applied to an in-flight bill that has not yet been finalized"), consistent with the sibling read. Actual: `false`, and no request a client can make can ever make it `true`.
6. As a consequence, also observe `GetCredits` never reports `estimatedAmount` for any credit: it is written only when an application went to a bill carrying `is_estimated_bill: true` (`src/state/credit_application.rs:195-200`).
