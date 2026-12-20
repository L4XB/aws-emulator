Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: b1d148647e2d46ea7c4a6d96b1008c9ffd301a67

# The "(currency code, minor units) -> modelled Amount" projection is written out three times across the contractual-investment reads

_Filed: 2026-12-20T10:30:02Z_
_Operation: ListContractualInvestments | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b1d148647e2d46ea7c4a6d96b1008c9ffd301a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds every monetary value in minor units of the record's own currency and renders that scale with the single helper `crate::state::amount`. The second half of the projection — pairing that rendering with the record's `currencyCode` to build the modelled `Amount` structure — is implemented three separate times in this crate's own `src/ops`, once per read of the contractual-investment plane: as an identical private `fn amount(currency_code: &str, minor: i64) -> Amount` in `list_contractual_investments.rs` and again in `list_contractual_investment_attestations.rs`, and inline a third time in `list_contractual_investment_summaries.rs`.

The copies can drift: a change to how an amount is paired with its currency (for example, normalising the currency code, or how a zero amount is rendered) has to be made in three places, and nothing makes the three agree. This is the same shape of finding the crate has already accepted and fixed once for the sibling projection rule — "The 'an empty stored list is reported as an absent member' projection rule is written out four times, once per projecting handler" (20261216T103612Z-billing-getcredits-maintainability.md), which was resolved by stating the rule once in `crate::state::optional_list`. The `list_projection` module even documents the pattern: "what an empty stored list projects to is this one computation, so no two reads can report an unrecorded list two ways".

The fix is to state the one projection once beside `crate::state::amount` and call it from the three reads; every response byte and every existing test stays unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investments.rs:264-269:

```
fn amount(currency_code: &str, minor: i64) -> Amount {
    Amount {
        currency_code: currency_code.to_string(),
        currency_amount: crate::state::amount(minor),
    }
}
```

Copy 2 — services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_attestations.rs:288-293 (character-for-character the same):

```
fn amount(currency_code: &str, minor: i64) -> Amount {
    Amount {
        currency_code: currency_code.to_string(),
        currency_amount: crate::state::amount(minor),
    }
}
```

Copy 3 — services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_summaries.rs:255-261, the same projection inline:

```
        max_allowed_investment_disbursement_value: stored
            .max_allowed_disbursement
            .as_ref()
            .map(|ceiling| Amount {
                currency_code: ceiling.currency_code.clone(),
                currency_amount: crate::state::amount(ceiling.value_minor),
            }),
```

The rule each copy restates, documented once in services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investments.rs:260-263:

```
/// An amount of minor units as the modeled `Amount` shape, in the currency the
/// investment is denominated in: this service holds every amount in minor units
/// of the record's own currency, and [`crate::state::amount`] is the one
/// rendering of that scale as the modeled decimal string.
```

The crate's own precedent for stating such a projection once — services/service-com-amazonaws-billing-awsbilling/src/state/list_projection.rs:16-19:

```
//! Which members a read projects this way stays beside that read, next to the
//! modelled member they are reported on; what an empty stored list projects to
//! is this one computation, so no two reads can report an unrecorded list two
//! ways.
```

Existing tests that pin the rendered amounts and must stay green unchanged: tests/all/optional_list_projection.rs:440-458 (investmentRestrictions "2500.00"/"5000.00" and investmentDistributions "1000.00"/"250.00" over ListContractualInvestments and ListContractualInvestmentAttestations), tests/all/contractual_investments.rs, tests/all/contractual_investment_attestations.rs, tests/all/contractual_investment_attestation_listing.rs and tests/all/contractual_investment_summaries.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investments.rs and read lines 264-269.
2. Open services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_attestations.rs and read lines 288-293 — the same function body.
3. Open services/service-com-amazonaws-billing-awsbilling/src/ops/list_contractual_investment_summaries.rs and read lines 255-261 — the same projection written inline a third time.
4. Note that only the decimal rendering (crate::state::amount) is shared; the pairing with the record's currencyCode is not, so the three can drift.
