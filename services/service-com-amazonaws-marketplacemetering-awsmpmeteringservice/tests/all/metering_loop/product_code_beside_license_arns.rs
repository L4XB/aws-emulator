// SPDX-License-Identifier: CC0-1.0

//! What a `BatchMeterUsage` request that names a `ProductCode` BESIDE the licenses its
//! records carry is answered.
//!
//! One call identifies its product ONE way. `BatchMeterUsageRequest$ProductCode` names the
//! two styles and which member belongs to which: "`ProductCode` is required only for legacy
//! integrations that use `CustomerIdentifier`. For new integrations using `LicenseArn`
//! (Concurrent Agreements), do NOT include `ProductCode` at the request level. The
//! `LicenseArn` in each `UsageRecord` identifies both the product and the specific
//! agreement." So a request that supplies a non-empty `ProductCode` while any of its records
//! names a `LicenseArn` has named the member the license integration does not take, and the
//! whole request is refused with `InvalidProductCodeException` (HTTP 400) and the fixed
//! sentence for that member — before the code is looked up in the catalog and before any
//! license is resolved, with nothing metered.
//!
//! The sentence names no value because no value is what was rejected: the remedy is to drop
//! the member and keep the ARNs, whichever code was sent. The member's duplicate-billing
//! warning is about the migration ACROSS calls that the same sentence tells a seller how to
//! avoid ("stop sending `ProductCode` before you start sending `LicenseArn`"): one hour
//! reported in one batch under the product and in another under the agreement is two records,
//! because the agreement is part of the ledger's de-duplication key.
//!
//! The refusal table's rows differ along what the rule generalises over: whether the catalog
//! holds the code at all, which product it names, the length and form of the code, how many
//! records the batch carries and where in it the agreement-naming records sit, whether some
//! records name no agreement, the form the records name their buyer in, the quantity member
//! and the dimension. The served table then pins the boundary — each member ALONE still
//! identifies the product it is documented to identify.

use serde_json::{json, Value};

use super::*;

/// The whole sentence a request that named both identifiers is refused with: fixed text for
/// this error class, carrying no product code, customer or ARN from the request. Spelled by
/// the suite that drives the class, and read by the parent suite's one row for it, so the two
/// cannot drift apart.
pub(crate) const UNSUPPORTED_PRODUCT_CODE: &str =
    "ProductCode is not supported for this product. Provide LicenseArn and retry";

/// One refused batch: the `ProductCode` the request names beside its records' agreements, and
/// the records it carries.
struct BothIdentifiersRow {
    case: &'static str,
    product_code: String,
    records: Vec<Value>,
}

/// A record that names NO agreement: its usage would be metered against the request's own
/// `ProductCode`, as a legacy integration reports it.
fn product_named_record(customer: &str, timestamp: i64) -> Value {
    record_naming(timestamp, None, Some(customer), DIMENSIONS[0])
}

/// The batches that name both identifiers, and so are refused whole.
fn both_identifiers_rows(now: i64) -> Vec<BothIdentifiersRow> {
    vec![
        BothIdentifiersRow {
            case: "the published code the records' own agreement grants",
            product_code: PRODUCT.to_string(),
            records: vec![licensed_record(
                LICENSE_BY_ACCOUNT,
                CUSTOMER_BY_ACCOUNT,
                now - 3600,
            )],
        },
        BothIdentifiersRow {
            // The catalog is never consulted, so a code it does not hold is refused for
            // having been named rather than for naming no published product.
            case: "a code nobody published",
            product_code: UNKNOWN_PRODUCT.to_string(),
            records: vec![licensed_record(
                LICENSE_BY_ACCOUNT,
                CUSTOMER_BY_ACCOUNT,
                now - 3600,
            )],
        },
        BothIdentifiersRow {
            case: "a published code naming another product than the agreement does",
            product_code: UNSUBSCRIBED_PRODUCT.to_string(),
            records: vec![licensed_record(
                LICENSE_BY_ACCOUNT,
                CUSTOMER_BY_ACCOUNT,
                now - 3600,
            )],
        },
        BothIdentifiersRow {
            // `ProductCode`'s `@length` maximum is 255
            // (`smithy_query(query="shape", shape="ProductCode")`).
            case: "a code at the modelled maximum length",
            product_code: "z".repeat(255),
            records: vec![licensed_record(
                LICENSE_BY_ACCOUNT,
                CUSTOMER_BY_ACCOUNT,
                now - 60,
            )],
        },
        BothIdentifiersRow {
            // ANY record naming an agreement is enough: the member is sent at the REQUEST
            // level, so it is named beside every record the batch carries.
            case: "only the last of three records names an agreement",
            product_code: PRODUCT.to_string(),
            records: vec![
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 3600),
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 1800),
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 900),
            ],
        },
        BothIdentifiersRow {
            case: "the first of two records names an agreement, the other names none",
            product_code: PRODUCT.to_string(),
            records: vec![
                licensed_record(SECOND_LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 3600),
            ],
        },
        BothIdentifiersRow {
            case: "an agreement naming its buyer by the legacy identifier, a decimal quantity",
            product_code: PRODUCT.to_string(),
            records: vec![json!({
                // Far back in the band, but never beyond what the billing cycle still
                // admits on the day the test runs: this row is refused for the member it
                // named, so its instant must not be what refuses it on the first of a month.
                "Timestamp": backdated_inside_the_billing_cycle(now, 23 * 3600),
                "CustomerIdentifier": CUSTOMER_BY_IDENTIFIER,
                "Dimension": DIMENSIONS[1],
                "QuantityAsDecimal": "2.5",
                "LicenseArn": LICENSE_BY_IDENTIFIER,
            })],
        },
        BothIdentifiersRow {
            // No license is resolved either: an ARN this store holds nothing for is still
            // the license integration's member, so the request is refused for the code.
            case: "an agreement this store never granted",
            product_code: PRODUCT.to_string(),
            records: vec![licensed_record(
                UNKNOWN_LICENSE,
                CUSTOMER_BY_ACCOUNT,
                now - 3600,
            )],
        },
    ]
}

/// A batch that names a `ProductCode` beside the licenses its records carry is refused whole,
/// with the fixed sentence for that member, and meters nothing.
#[tokio::test]
async fn a_product_code_beside_license_arns_is_refused_for_the_member_it_named() {
    let now = now_secs();
    for row in both_identifiers_rows(now) {
        let case = row.case;
        // A store of its own per row, so the ledger a row asserts holds only its records.
        let (router, engine) = seeded();
        let request = json!({"ProductCode": row.product_code, "UsageRecords": row.records});

        let (status, answered) = call(&router, "BatchMeterUsage", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidProductCodeException",
            "case {case:?}: expected InvalidProductCodeException, got {}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            UNSUPPORTED_PRODUCT_CODE,
            "case {case:?}: expected {UNSUPPORTED_PRODUCT_CODE:?}, got {:?}",
            error_message(&answered)
        );
        // The sentence is the same for every row, so nothing the request carried reaches it.
        assert!(
            !error_message(&answered).contains(row.product_code.as_str()),
            "case {case:?}: the sentence names no submitted value, got {:?}",
            error_message(&answered)
        );
        let stored = ledger_len(&engine);
        assert_eq!(
            stored, 0,
            "case {case:?}: a refused batch meters nothing, got {stored} records"
        );
    }
}

/// The boundary of that refusal: each identifier ALONE still names what the model says it
/// names, so a batch on one style is metered. The rows differ along which member identifies
/// the product, how the `ProductCode` member is left unnamed on the license style, and how
/// many records the batch carries.
#[tokio::test]
async fn either_identifier_on_its_own_still_meters_the_batch() {
    let now = now_secs();

    // (case, the request, how many records the ledger must hold afterwards)
    let rows: Vec<(&str, Value, usize)> = vec![
        (
            "the legacy style: a published code, records naming no agreement",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 3600),
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 1800),
            ]}),
            2,
        ),
        (
            "the license style: no ProductCode member, records naming their agreements",
            json!({"UsageRecords": [
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
                licensed_record(SECOND_LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
            2,
        ),
        (
            "the license style with the member submitted EMPTY, which names no product",
            json!({"ProductCode": "", "UsageRecords": [
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 600),
            ]}),
            1,
        ),
    ];

    for (case, request, metered) in rows {
        let (router, engine) = seeded();
        let answered = ok_call(&router, "BatchMeterUsage", &request).await;
        let results = answered["Results"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Results list, got {answered}"));
        for (index, result) in results.iter().enumerate() {
            assert_eq!(
                result.get("Status").and_then(Value::as_str),
                Some("Success"),
                "case {case:?}: record {index} expected Success, got {result}"
            );
        }
        let stored = ledger_len(&engine);
        assert_eq!(
            stored, metered,
            "case {case:?}: expected {metered} metered records, got {stored}"
        );
    }
}
