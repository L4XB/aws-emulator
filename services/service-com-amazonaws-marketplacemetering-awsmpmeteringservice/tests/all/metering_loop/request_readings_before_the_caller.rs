// SPDX-License-Identifier: CC0-1.0

//! WHEN a metering request's own members are read: every judgement `MeterUsage` can take
//! from the request alone — the quantity it spells, the tags and shares its allocations
//! carry, and the instant it reports against the clock — is answered BEFORE the credential
//! the call was signed with and before the seller's catalog, so a badly formed request is
//! told what is wrong with it whoever sent it and whatever product code it named.
//!
//! A `#[path]` child of the `metering_loop` suite, driven through that suite's router and
//! helpers, for the reason stated where it is declared.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::service::caller_platform::METER_USAGE_UNSUPPORTED_CALLER_MESSAGE;
use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::{
    invalid_product_code_message, not_entitled_message, usage_instant_text,
    ALLOCATION_SUM_MESSAGE, METER_USAGE_BACKDATING_SECS, MISMATCHED_QUANTITY_TYPE_MESSAGE,
};

use super::{
    call_presenting, caller_account, error_code, now_secs, seeded, PLATFORM_SECURITY_TOKEN,
    PRODUCT, UNKNOWN_PRODUCT, UNSUBSCRIBED_PRODUCT,
};

/// The dimension every request in this suite reports, one `PRODUCT` was published with.
const DIMENSION: &str = "Users";

/// One request, and whether a reading of its OWN members decides the answer.
struct Row {
    case: &'static str,
    /// Every member beside `ProductCode`, which each product column fills in.
    body: Value,
    /// The code and the sentence the request's own reading is owed, or `None` where the
    /// request holds together and the caller and the catalog decide instead.
    reading: Option<(&'static str, String)>,
}

/// The sentence a modelled error carries, in either member one travels in.
fn error_message(answered: &Value) -> &str {
    answered
        .get("message")
        .or_else(|| answered.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A badly formed `MeterUsage` request is answered by what its own members say, before the
/// credential it was signed with and before the catalog it names.
///
/// The rows differ along what the reading of the request faults on — the tags of one
/// allocation, the sum of the allocated shares, the member those shares are spelled in,
/// whether two allocations name one bucket twice, and which side of the window the reported
/// instant falls on — and the columns along the two judgements that follow them: the
/// credential the call presents (the platform's own role, or a long-term access key), and
/// what the catalog holds for the code (a product entitling the caller, one entitling
/// nobody, and no product at all).
#[tokio::test]
async fn every_reading_of_the_request_is_answered_before_the_caller_and_the_catalog() {
    let (router, _engine) = seeded();
    let now = now_secs();
    // The handler reads the clock itself, so a row meant to lie INSIDE the window keeps a
    // margin from the edge rather than sitting on it; a row meant to lie outside it only
    // moves further out while the test runs.
    let margin = 300;
    let inside_the_band = now - METER_USAGE_BACKDATING_SECS + margin;
    let past_the_band = now - METER_USAGE_BACKDATING_SECS - 1;
    let in_the_future = now + 3600;

    let allocated = |quantity: i64, key: &str, value: &str| {
        json!({"AllocatedUsageQuantity": quantity, "Tags": [{"Key": key, "Value": value}]})
    };
    let out_of_range =
        |timestamp: i64| format!("Timestamp {} is out of allowed range", usage_instant_text(timestamp));

    let rows: Vec<Row> = vec![
        Row {
            case: "a sound request, a minute old",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": now - 60}),
            reading: None,
        },
        Row {
            case: "a sound request reported inside the six-hour band",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": inside_the_band}),
            reading: None,
        },
        Row {
            case: "allocated shares that do not add up to the quantity",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": now - 60,
                         "UsageAllocations": [allocated(1, "team", "blue")]}),
            reading: Some((
                "InvalidUsageAllocationsException",
                ALLOCATION_SUM_MESSAGE.to_string(),
            )),
        },
        Row {
            case: "allocated shares spelled in the other quantity member",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": now - 60,
                         "UsageAllocations": [
                             {"AllocatedUsageQuantityAsDecimal": "4",
                              "Tags": [{"Key": "team", "Value": "blue"}]}]}),
            reading: Some((
                "InvalidUsageAllocationsException",
                MISMATCHED_QUANTITY_TYPE_MESSAGE.to_string(),
            )),
        },
        Row {
            case: "two allocations naming one bucket twice",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": now - 60,
                         "UsageAllocations": [allocated(2, "team", "blue"),
                                              allocated(2, "team", "blue")]}),
            reading: Some((
                "InvalidUsageAllocationsException",
                "Each UsageAllocation must have a unique set of tags (include no tags)"
                    .to_string(),
            )),
        },
        Row {
            case: "one allocation naming a tag key twice",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": now - 60,
                         "UsageAllocations": [
                             {"AllocatedUsageQuantity": 4,
                              "Tags": [{"Key": "team", "Value": "blue"},
                                       {"Key": "team", "Value": "red"}]}]}),
            reading: Some((
                "InvalidTagException",
                "Tag keys are not unique in one of the usage allocation: \
                 [Tag(key=team, value=blue), Tag(key=team, value=red)]"
                    .to_string(),
            )),
        },
        Row {
            case: "an instant one second past the six-hour band",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": past_the_band}),
            reading: Some(("TimestampOutOfBoundsException", out_of_range(past_the_band))),
        },
        Row {
            case: "an instant in the future",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": in_the_future}),
            reading: Some(("TimestampOutOfBoundsException", out_of_range(in_the_future))),
        },
        Row {
            case: "allocated shares that do not add up, reported outside the band too",
            body: json!({"UsageDimension": DIMENSION, "UsageQuantity": 4,
                         "Timestamp": past_the_band,
                         "UsageAllocations": [allocated(1, "team", "blue")]}),
            reading: Some((
                "InvalidUsageAllocationsException",
                ALLOCATION_SUM_MESSAGE.to_string(),
            )),
        },
    ];

    for row in &rows {
        for product_code in [PRODUCT, UNSUBSCRIBED_PRODUCT, UNKNOWN_PRODUCT] {
            for platform in [true, false] {
                let signed = if platform {
                    "by the platform's own role"
                } else {
                    "with a long-term access key"
                };
                let case = format!("{} for {product_code} signed {signed}", row.case);
                let mut body = row.body.clone();
                body.as_object_mut()
                    .expect("the row's request is an object")
                    .insert("ProductCode".to_string(), json!(product_code));

                let (status, answered) = call_presenting(
                    &router,
                    "MeterUsage",
                    &body,
                    platform.then_some(PLATFORM_SECURITY_TOKEN),
                )
                .await;

                // What the request's own members say is owed first; only a request that
                // holds together is answered by the credential it was signed with, and then
                // by what the catalog holds for the code it named.
                let (expected_status, expected_code, expected_message) = match &row.reading {
                    Some((code, message)) => (400, *code, message.clone()),
                    None if !platform => (
                        400,
                        "AccessDeniedException",
                        METER_USAGE_UNSUPPORTED_CALLER_MESSAGE.to_string(),
                    ),
                    None if product_code == UNKNOWN_PRODUCT => (
                        400,
                        "InvalidProductCodeException",
                        invalid_product_code_message(product_code),
                    ),
                    None if product_code == UNSUBSCRIBED_PRODUCT => (
                        400,
                        "CustomerNotEntitledException",
                        not_entitled_message(&caller_account(), product_code),
                    ),
                    None => (200, "", String::new()),
                };

                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status}, got {status}: {answered}"
                );
                if expected_code.is_empty() {
                    assert!(
                        answered
                            .get("MeteringRecordId")
                            .and_then(Value::as_str)
                            .is_some_and(|id| !id.is_empty()),
                        "case {case:?}: expected a MeteringRecordId, got {answered}"
                    );
                    continue;
                }
                assert!(
                    error_code(&answered).contains(expected_code),
                    "case {case:?}: expected {expected_code}, got {}",
                    error_code(&answered)
                );
                assert_eq!(
                    error_message(&answered),
                    expected_message,
                    "case {case:?}: expected {expected_message:?}, got {:?}",
                    error_message(&answered)
                );
            }
        }
    }
}
