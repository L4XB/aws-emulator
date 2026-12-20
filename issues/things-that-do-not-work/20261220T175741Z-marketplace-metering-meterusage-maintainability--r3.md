Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: c3bd7dc58cc7a58b33291622500755843c9dd1b6

# The "a buyer is named by the non-empty members of its two customer forms" flattening is spelled a second time in settle_entitled_customers

_Filed: 2026-12-20T17:57:41Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c3bd7dc58cc7a58b33291622500755843c9dd1b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CustomerIdentity::forms` is declared by this crate to be the one place a buyer's two customer members (`CustomerIdentifier` and `CustomerAWSAccountId`) become one identity: it pairs the two members and drops the ones that carry no value. `settle_entitled_customers`, which writes the very set `MeterUsage`'s entitlement decision reads through that type, spells the same rule again by hand — it flat-maps a licence's two customer fields into an array and filters out the empty ones. The two copies can drift: a change to what counts as "a form that names the buyer" in `CustomerIdentity::forms` leaves the publication seam writing an entitled-customer set built by the other spelling, and nothing in the crate would fail to compile. Folding the second copy onto `CustomerIdentity::new(..).forms()` leaves every response and every existing test unchanged.

## Evidence

The single-homing claim — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:48-50`:

    /// The pair of members a usage record identifies its buyer by — the one place a record's
    /// two customer forms become one identity.
    mod customer_identity;

The rule, in that one place — `.../src/state/customer_identity.rs:46-52`:

    /// Every form this identity names its buyer by — the members that carry a value, so
    /// an identity naming nobody yields nothing.
    pub fn forms(self) -> impl Iterator<Item = &'a str> {
        [self.customer_identifier, self.customer_aws_account_id]
            .into_iter()
            .filter(|form| !form.is_empty())
    }

The second spelling of the same rule — `.../src/state/published_grants.rs:243-254`:

    let buyers: BTreeSet<String> = store
        .licenses
        .values()
        .filter(|license| license.product_code == product_code)
        .flat_map(|license| {
            [
                license.customer_aws_account_id.clone(),
                license.customer_identifier.clone(),
            ]
        })
        .filter(|form| !form.is_empty())
        .collect();

and the handler that reads the set it writes, through the type that owns the rule — `.../src/ops/meter_usage.rs:359-361` (`product.entitlement_refusal(caller, ...)`), which reaches `Product::entitles` -> `CustomerIdentity::in_set` -> `forms` (`.../src/state/entitlement.rs:23-25`, `.../src/state/customer_identity.rs:74-76`).

Test coverage for both copies, unchanged by folding one onto the other: `.../src/state/customer_identity.rs:96-136` `either_form_names_the_buyer_and_neither_names_nobody` pins `forms`/`names`/`in_set`, and `.../src/state/published_grants.rs:391` `a_published_grant_is_what_the_metering_loop_resolves` plus `:624` `a_grant_the_publisher_no_longer_makes_stops_being_metered` pin the entitled-customer set the seam writes (`src/state/entitlement.rs:214` `both_metering_operations_refuse_an_unentitled_buyer_alike` pins the refusal read off it).

## Steps to Reproduce

1. Read `src/state.rs:48-50`: the crate states that `customer_identity` is "the one place a record's two customer forms become one identity".
2. Read `src/state/customer_identity.rs:46-52`: `forms()` is that one place — the two members, with the empty ones dropped.
3. Read `src/state/published_grants.rs:243-254`: `settle_entitled_customers` spells the same pair-and-drop-empty rule by hand over a licence's two customer fields.
4. Confirm the behaviour is identical today, so replacing the hand-rolled flat_map with `super::CustomerIdentity::new(Some(&license.customer_identifier), Some(&license.customer_aws_account_id)).forms()` changes no response and no existing assertion.
