Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: f5cac36b10da0e63198ef590dc229f30dab0f02d

# A second charge to a closed month's bill runs the credit-application pass at the CHARGE's instant, not the clock's, re-opening a finalized application and double-deducting the credit's unused balance

_Filed: 2026-12-21T02:15:13Z_
_Operation: GetCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f5cac36b10da0e63198ef590dc229f30dab0f02d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBillingAwsbillingState::record_support_eligible_usage_charge` has two branches. The FIRST-charge branch delegates to `record_support_eligible_spend`, which runs the shared credit-application pass at `SystemTime::now()`. The branch that GROWS an existing bill runs the very same pass at `charge.charged_at` instead — the instant the charging service says the charge was incurred, which the `UsageCharge$charged_at` doc defines only as "when it was charged, which decides the billing month it falls in", not as the instant the pass runs at. The comment directly above the call claims the opposite: that it is "the rule [`Self::record_support_eligible_spend`] applies to the bill a month's first charge opens, applied to every charge that grows one".

The instant is not cosmetic: `apply_credits_to_bills` places every bill it walks against it through `SupportEligibleSpend::is_in_flight(at)`, which reports a bill of the month `at` falls in as still in flight. So a charge dated inside a billing month that has ALREADY closed makes the pass treat that month's (final) bill as open:

* the allocation entry for a credit already applied to that bill is rewritten with `is_estimated_bill: true`, and
* `budget.remaining_minor` is left untouched because the `if !in_flight` arm is skipped, while `estimated_minor` is reduced.

The next pass that runs at the real clock (e.g. `GetCredits`, which calls `apply_credits_to_bills(now)`) then sees `was_in_flight == true && !in_flight`, so `finalizing` is true and it subtracts the WHOLE recorded amount from `remaining_minor` a second time — on top of what the first pass already subtracted.

Worked example with one credit of 100.00 and one closed-month bill: first charge of 30.00 -> pass at `now`, bill final, remaining 100.00 -> 70.00, allocation 30.00 (not estimated). Second charge of 20.00 for the same service/month -> pass at `charged_at` (inside the closed month), bill judged in flight, remaining stays 70.00, estimated 70.00 -> 50.00, allocation rewritten to 50.00 marked estimated. Next pass at `now` -> finalizing, remaining = 70.00 - 0 - 50.00 = 20.00. The credit applied 50.00 of its 100.00 yet reports `remainingAmount` 20.00 and `estimatedAmount` 50.00 — 30.00 of balance destroyed, and `estimatedAmount` larger than `remainingAmount`, which the module's own definition ("the estimated remaining balance, INCLUDING in-flight bills") forbids.

The divergence should not exist at all: the pass is about the state of the store at the moment it runs, so both branches of one function must hand it the same instant its sibling writer and all five handler call sites hand it.

## Evidence

The two sides, inside ONE function, in this crate.

The branch that grows a bill — services/service-com-amazonaws-billing-awsbilling/src/state/recorded_charges.rs:261-267:
```
        // A charge raised a bill the account's credits are applied to, so the
        // credit-application pass runs over the store — the rule
        // [`Self::record_support_eligible_spend`] applies to the bill a month's
        // first charge opens, applied to every charge that grows one. The pass is
        // convergent, so what a previous charge's pass already applied is not
        // applied twice.
        self.apply_credits_to_bills(charge.charged_at);
```

The rule it names — services/service-com-amazonaws-billing-awsbilling/src/state/support_charges.rs:247-256:
```
    pub fn record_support_eligible_spend(&mut self, spend: SupportEligibleSpend) -> bool {
        let key = spend.key();
        ...
        self.support_eligible_spend.insert(key, spend);
        self.apply_credits_to_bills(::std::time::SystemTime::now());
```

What the parameter MEANS — services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:175-176:
```
    /// `at` is the instant this pass runs at, which places the bills it walks
    /// against the clock.
```

What `charged_at` means — services/service-com-amazonaws-billing-awsbilling/src/state/recorded_charges.rs:51-53:
```
    /// When it was charged, which decides the billing month it falls in.
    pub charged_at: SystemTime,
```

Why the instant changes the answer — services/service-com-amazonaws-billing-awsbilling/src/state/support_charges.rs:206-210:
```
    pub fn is_in_flight(&self, at: SystemTime) -> bool {
        self.is_estimated_bill
            || requested_month(&self.billing_month, at)
                .is_ok_and(|placement| placement != RequestedMonth::Past)
    }
```

The double deduction — services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:288-301:
```
                    let finalizing = already_minor > 0 && was_in_flight && !in_flight;
                    let applied_minor = uncovered_minor.min(budget.applicable_minor()).max(0);
                    ...
                    if !in_flight {
                        budget.remaining_minor = budget
                            .remaining_minor
                            .saturating_sub(applied_minor)
                            .saturating_sub(if finalizing { already_minor } else { 0 })
                            .max(0);
                    }
```

Every other call site in this crate passes the clock, never a stored instant: src/ops/get_credits.rs:233 `state.apply_credits_to_bills(now);`, src/ops/redeem_credits.rs:276, src/ops/transfer_credit.rs:439, src/ops/split_credit.rs:488, src/ops/update_billing_preferences.rs:503.

Test coverage: the grow-an-existing-bill branch with a past `charged_at` IS driven over the production entry point — tests/all/support_eligible_charges.rs:61-62 fixes the charge instants in a long-closed month (`const FEBRUARY: &str = "2024-02-15T00:00:00Z"; const MARCH: &str = "2024-03-15T00:00:00Z";`) and tests/all/support_eligible_charges.rs:106-123 (`charge(...)` -> `record_usage_charge`) lands several charges in one month — but that suite seeds no credits, so it asserts nothing about a credit balance. tests/all/credit_allocation_bill_standing.rs:139-152 charges at `charged_at: month_start(billing_month)` with credits seeded, but only ONE charge per month, so it always takes the first-charge branch and never reaches recorded_charges.rs:267. No test pins the `charge.charged_at` instant with a stated reason.

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:175-176: `at` is documented as "the instant this pass runs at".
2. Read src/state/support_charges.rs:247-256: the sibling writer of the same store runs the pass at `::std::time::SystemTime::now()`.
3. Read src/state/recorded_charges.rs:261-267: the comment claims it applies the same rule, then runs the pass at `charge.charged_at`.
4. Read src/state/support_charges.rs:206-210: `is_in_flight(at)` reports a bill of the month `at` falls in as still in flight, so a charge dated inside an already-closed month makes that month's final bill look open.
5. Seed one credit of 100.00 USD valid over the window, then hand over a charge of 30.00 for service S dated at the first instant of the PREVIOUS calendar month (the path tests/all/credit_allocation_bill_standing.rs:139-152 uses). The bill is opened and the pass runs at `now`: `remainingAmount` becomes 70.00 and one allocation of 30.00 is recorded, not estimated.
6. Hand over a SECOND charge of 20.00 for the same service and the same past month. This time the bill exists, so src/state/recorded_charges.rs:267 runs the pass at `charge.charged_at` — inside the closed month — and the bill is judged in flight: the allocation is rewritten to 50.00 marked estimated and `remainingAmount` stays 70.00 while `estimatedAmount` becomes 50.00.
7. Call GetCredits (src/ops/get_credits.rs:233 runs the pass at `now`): `finalizing` is now true for the 50.00 already recorded, so `remainingAmount` is reported as 20.00 and `estimatedAmount` as 50.00 — 30.00 of balance lost on a credit that applied only 50.00, with `estimatedAmount` above `remainingAmount`.
