Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: f50306d1aa1422800e32982fb1d09abb098c9e5e

# The credit-application pass finalizes only the FIRST of several credits that applied to one service of an in-flight bill, although its own doc says one pass finalizes the bill

_Filed: 2026-12-08T12:40:47Z_
_Operation: RedeemCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f50306d1aa1422800e32982fb1d09abb098c9e5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`apply_credits_to_bills` documents that an application made to an in-flight bill "is finalized, against the credit's `remainingAmount`, by the pass that sees the same bill recorded as finalized" — one pass. The module docs further claim the pass is convergent: "running the pass again over the same bills and credits records and consumes nothing."

The per-service loop in `planned_credit_applications` breaks out as soon as `uncovered_minor` reaches zero. When a bill is seen as finalized, every credit that had already applied to that service has `applied_minor == 0` and `uncovered_minor` is already `0` on entry to the loop, so the FIRST credit that needs finalizing is planned and the `break` fires immediately — every further credit with an in-flight application to the same service is skipped. That credit keeps the amount it already committed in its `remainingAmount`, and its stored allocation entry keeps `isEstimatedBill: true` even though the bill it names is finalized.

This is also the exact opposite of the convergence claim: a second pass over the same bills and credits DOES record and consume more, one credit per pass, so N credits need N separate credit-affecting events to settle. The writer that finalizes a bill calls the pass exactly once (`record_support_eligible_spend` → `self.apply_credits_to_bills(...)`), so nothing drives the remaining passes.

"A bill with several applicable credits" is a first-class scenario the module docs are built around ("in the order AWS documents for a bill with several applicable credits: the soonest-expiring credit first, then the credit restricted to the fewest products, then the oldest"), so the broken case is the ordinary multi-credit one, not an exotic edge.

## Evidence

The rule the code breaks, stated in the function's own doc:
- `services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:174-180`:
  `/// ... An application to an in-flight bill reduces only the`
  `/// estimated balance — the bill is not final, so the credit's unused`
  `/// balance is not spent yet — and is finalized, against the credit's`
  `/// `remainingAmount`, by the pass that sees the same bill recorded as`
  `/// finalized, whatever the credit's status then says about billing runs:`
  `/// that amount is already committed to that bill.`
  `pub fn apply_credits_to_bills(&mut self, at: SystemTime) -> usize {`
- and the module doc, `credit_application.rs:27-32`:
  `//! It is CONVERGENT, not incremental: an application already recorded is the`
  `//! amount of that charge the credit has already covered, so running the pass`
  `//! again over the same bills and credits records and consumes nothing.`

The code under it, `credit_application.rs:241-295`:
```
                for budget in budgets.iter_mut() {
                    if !budget.applies_to(spend, &service, month) { continue; }
                    let (already_minor, was_in_flight) = ...;
                    let finalizing = already_minor > 0 && was_in_flight && !spend.is_estimated_bill;
                    let applied_minor = uncovered_minor.min(budget.applicable_minor()).max(0);
                    if applied_minor == 0 && !finalizing { continue; }
                    uncovered_minor -= applied_minor;
                    ...
                    planned.push(PlannedApplication { ... });
                    if uncovered_minor == 0 {
                        break;
                    }
                }
```
On the finalizing pass `uncovered_minor` is already 0 (the charge is fully covered by the recorded allocations, `credit_application.rs:234-240`) and `applied_minor` is 0, so the first finalizing budget is pushed and `break` fires — no further budget is reached.

The writer that sees the bill finalized runs the pass exactly once:
- `services/service-com-amazonaws-billing-awsbilling/src/state/support_charges.rs:226-228`:
  `self.support_eligible_spend.insert(key, spend);`
  `self.apply_credits_to_bills(::std::time::SystemTime::now());`
- and each handler calls it once too: `src/ops/redeem_credits.rs:276`, `src/ops/split_credit.rs:462`, `src/ops/transfer_credit.rs:418`, `src/ops/update_billing_preferences.rs:503`.

Test coverage: `tests/all/credit_application.rs` exercises the in-flight/finalized transition (`:121` `is_estimated_bill: in_flight`, `:220` reads `entry["isEstimatedBill"]`) and `tests/all/cancelled_credit_finalization.rs` exercises finalization, but no test covers TWO credits with in-flight applications to the SAME service of one bill, which is the case the `break` drops.

## Steps to Reproduce

1. Record one in-flight bill for the account — one billing month, one contributing service, charge 100.00 — i.e. a `SupportEligibleSpend` with `is_estimated_bill: true` (the state the crate's own suite builds at `tests/all/credit_application.rs:99-124` and records through `record_support_eligible_spend`).
2. Put two credits of the account in the ledger whose validity periods cover that month and which are restricted to no product, with balances 60.00 and 40.00.
3. Let the credit-application pass run (any of RedeemCredits / SplitCredit / TransferCredit / UpdateBillingPreferences on a credit status, or the bill record itself). Both credits now hold an allocation entry against that service with `isEstimatedBill: true`, and each reports `estimatedAmount` 0.00 beside an unchanged `remainingAmount`.
4. Record the SAME bill again with `is_estimated_bill: false` — the bill is now finalized, and that write runs the pass once (`src/state/support_charges.rs:227`).
5. Call `GetCredits`. Expected (per the quoted doc: finalized "by the pass that sees the same bill recorded as finalized"): BOTH credits have `remainingAmount` 0.00 and no `estimatedAmount`. Actual: only the first credit in the pass order is finalized; the second still reports `remainingAmount` 40.00 with `estimatedAmount` 0.00.
6. Call `GetCreditAllocationHistory` for that month: the second credit's entry still carries `isEstimatedBill: true` although the bill it names is finalized. Only a further, unrelated credit-affecting event settles it — contradicting the stated convergence ("running the pass again ... records and consumes nothing").
