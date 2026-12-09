Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: 2cd29d7e62b2a74f655e22a8759b7c92e045fe17

# BatchMeterUsage de-duplicates on ONE preferred customer form, so the same buyer named by its other form is metered twice for the same dimension and hour

_Filed: 2026-12-09T00:00:09Z_
_Operation: BatchMeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2cd29d7e62b2a74f655e22a8759b7c92e045fe17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A `UsageRecord` identifies its buyer with a PAIR of members (`CustomerIdentifier`, `CustomerAWSAccountId`), and this crate states — in its own words — that every decision about whether a stored object belongs to a record's buyer reads the WHOLE pair, because "Choosing one preferred form first would answer 'not this buyer' for an object stored under the other form, which the record names just as plainly". The handler follows that rule for the two decisions that read the catalog (`identity.in_set(&entitled_customers)`) and the license table (`License::names_customer`), but the de-duplication key — the ledger's only guard against metering one hour twice — is built from ONE preferred form: `identity.key_form()`, which is the record's `CustomerIdentifier` when it carried one and otherwise its `CustomerAWSAccountId`.

So two requests that name the SAME buyer in different forms land on two different `DedupKey`s and both are honored:

* record A names both forms → keyed under the `CustomerIdentifier`;
* record B (same product, same dimension, same hour) names only the account id of the same buyer → dedup MISS → `Status: Success` with a freshly minted `MeteringRecordId` and a second ledger row.

With a different quantity, the second record should be the status the model defines ("A previously metered `UsageRecord` had the same customer, dimension, and time, but a different quantity") — the previously metered record does have the same customer, by this crate's own definition of what a record's customer is. Instead both quantities are metered, which is the double charge the model says de-duplication exists to prevent. The same hole exists on the license path (the key form is used there too), and it is reached by exactly the traffic the model prescribes: `UsageRecord$CustomerIdentifier` says "`CustomerIdentifier` is not supported for new SaaS product integrations. Use `CustomerAWSAccountId` to identify the buyer", so a seller migrating a buyer from one form to the other sends both forms for one buyer.

## Evidence

The crate states the whole-pair rule and names the exact failure mode of picking one form — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state/customer_identity.rs:12-16`:

    //! Every decision about whether a stored object belongs to a record's buyer — the
    //! product's entitlement set, a granted license — is therefore taken over the WHOLE pair:
    //! the buyer is named when ANY form the record carries is a form the stored object holds.
    //! Choosing one preferred form first would answer "not this buyer" for an object stored
    //! under the other form, which the record names just as plainly.

But the de-duplication lookup picks one form — `.../src/ops/batch_meter_usage.rs:456-501`:

            let identity = record_customer(&record);
            // The form this record's ledger entries are keyed under. Already validated by
            // the pass above, so a record naming nobody never reaches here.
            let customer = identity.key_form().unwrap_or_default().to_string();
    ...
            let already_metered = state
                .dedup_entry(
                    &product_code,
                    license_arn.as_deref().unwrap_or_default(),
                    &customer,
                    &record.dimension,
                    timestamp_secs,
                )
                .cloned();

while the entitlement decision two lines above it reads both forms — `.../src/ops/batch_meter_usage.rs:484`:

            if !licensed && !identity.in_set(&entitled_customers) {

The key form is one form by construction — `.../src/state/customer_identity.rs:70-79`:

    /// The form this buyer's ledger entries are keyed under: the legacy identifier when
    /// the record carried one, otherwise the account id. `None` for a record that named
    /// nobody.
    ///
    /// This is a KEY, not a decision about who the buyer is — those read the whole pair
    /// through [`Self::names`] and [`Self::in_set`].
    pub fn key_form(self) -> Option<&'a str> {
        self.forms().next()
    }

and the state module admits the contradiction in one sentence — `.../src/state.rs:168-172`:

    /// The customer the usage is billed to, in the form its ledger entries are keyed
    /// under: the record's `CustomerIdentifier` when it carried one, otherwise its
    /// `CustomerAWSAccountId` (see [`CustomerIdentity::key_form`]). Which buyer a record
    /// NAMES is read off both forms; this is the key the de-duplication index uses.
    pub customer_identifier: String,

What the model says the de-duplication is for, and what the status it skips means — `smithy_query(query="shape", shape="UsageRecord")`: "Multiple requests with the same `UsageRecords` as input will be de-duplicated to prevent double charges."; `smithy_query(query="shape", shape="UsageRecordResult")`, member `Status`: "*DuplicateRecord*- Indicates that the `UsageRecord` was invalid and not honored. A previously metered `UsageRecord` had the same customer, dimension, and time, but a different quantity."; and `smithy_query(query="shape", shape="BatchMeterUsageRequest")`, member `ProductCode`: "Sending metering records with both `ProductCode` and `LicenseArn` for the same customer within the same hour will result in duplicate billing." — the unit of duplicate billing is the CUSTOMER within an hour, not one chosen spelling of the customer.

Test coverage: nothing pins this, and the one test that walks both forms deliberately steps around the key — `tests/all/metering_loop.rs:3903-3913` in `entitlement_reads_both_customer_members_a_record_names`:

        // A dimension of its own per row, so no row's record shares another's
        // de-duplication key and every row is judged on its customer members alone.

so its rows "a record naming that account id alone" (`:3831-3837`) and "a record naming BOTH forms of that buyer" (`:3838-3844`) — the same buyer, same product, same hour — never meet in one dedup key.

## Steps to Reproduce

1. Seed the engine as `tests/all/metering_loop.rs::seeded` does: `PRODUCT` published with dimension `Users` and `entitled_customers` holding BOTH forms of the buyer, `CUSTOMER_BY_IDENTIFIER` ("Lp8TgKBdc2w") and `CUSTOMER_BY_ACCOUNT` ("315241236658") (`tests/all/metering_loop.rs:166-179`).
2. POST `/` with `X-Amz-Target: AWSMPMeteringService.BatchMeterUsage` and body `{"ProductCode": "<PRODUCT>", "UsageRecords": [{"Timestamp": <now-60>, "CustomerIdentifier": "Lp8TgKBdc2w", "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 5}]}` — `Results[0].Status == "Success"`, one ledger row, keyed (via `key_form`) under "Lp8TgKBdc2w".
3. POST the same target with the SAME buyer named by its account id alone, same dimension, same hour, a different quantity: `{"ProductCode": "<PRODUCT>", "UsageRecords": [{"Timestamp": <now-60>, "CustomerAWSAccountId": "315241236658", "Dimension": "Users", "Quantity": 9}]}`.
4. Observe `Results[0].Status == "Success"` with a NEW `MeteringRecordId`, and `state.metering_records.len() == 2`: the same customer, dimension and time is metered twice (5 units plus 9 units) instead of the second record being answered `DuplicateRecord`.
5. Repeat step 3 with `"Quantity": 5` (identical usage, other spelling of the same buyer) and observe a second stored record again, where the documented idempotent replay would return the first `MeteringRecordId`.
6. Compare the sibling decisions in the same handler: `src/ops/batch_meter_usage.rs:484` (`identity.in_set(&entitled_customers)`) and `src/state/licenses.rs:53-55` (`License::names_customer`) both read the whole pair, as `src/state/customer_identity.rs:12-16` requires; only the dedup key at `src/ops/batch_meter_usage.rs:459` picks one form.
