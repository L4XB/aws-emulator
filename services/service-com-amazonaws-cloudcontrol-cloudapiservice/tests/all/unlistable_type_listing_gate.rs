// SPDX-License-Identifier: CC0-1.0

//! `ListResources` against a resource type whose provider publishes NO `list` handler.
//!
//! The rule every case here holds the service to: **Cloud Control API enumerates the
//! resources of a type only through the `list` handler that type's provider publishes, so a
//! type whose published handler block omits it is REFUSED with the modelled
//! `UnsupportedActionException` and the sentence "Resource type <TypeName> does not support
//! LIST action" — decided from the type's handler metadata before any page is built, so no
//! paging or selection member the request carries changes the answer — while a type whose
//! block DOES declare the handler is enumerated from the store that owns its resources and
//! answers an empty page when the account holds none of them.**
//!
//! The two answers state different facts: a refusal says the type cannot be listed at all,
//! an empty page says the account holds none of a type that can be. A caller enumerating
//! types for inventory or cleanup has to be able to tell them apart, and code that falls
//! back to a type-specific API on `UnsupportedActionException` only fires on the first.
//!
//! The table is not written here: it is every type whose handler block
//! `service_common::cfn_provisioning` records — the one catalogue the registry reports a
//! type's `handlers` from — split by whether that block declares `list`, so the suite covers
//! every recorded unlistable type rather than one, and cannot target a type the registry
//! publishes differently. The rows of the second axis differ along what else the request
//! carries: nothing, each bound of `MaxResults`, a continuation token, a resource model
//! selector, and a role with a type version.
//!
//! The sibling suites state the neighbouring halves of this: `unsupported_actions` the gate
//! across all five actions, `published_type_action_gate` that a published type reaches the
//! gate rather than being reported absent, and `s3_bucket_provisioning` what a listing of a
//! type another service owns reports. This one is about the LISTING's own gate and the empty
//! page it is not.

use serde_json::{json, Map, Value};

use super::emulator::{code, descriptions, message, text, Emulator};
use super::unsupported_actions::assert_unsupported;

/// The action word `ListResources` performs, as the refusal names it.
const LIST_ACTION: &str = "LIST";

/// The type whose resources live in the Amazon S3 service's own store — the listable control
/// this suite reads an inventory through.
const BUCKET: &str = "AWS::S3::Bucket";

/// One `ListResources` request body: the type, plus whichever other members the row carries.
///
/// Spelled here rather than through the shared helper because the point of the table is the
/// members that helper does not reach — `RoleArn` and `TypeVersionId` among them.
fn list_request(type_name: &str, extras: &[(&str, Value)]) -> Value {
    let mut request = Map::new();
    request.insert("TypeName".to_string(), json!(type_name));
    for (member, value) in extras {
        request.insert((*member).to_string(), value.clone());
    }
    Value::Object(request)
}

/// What a `ListResources` request may carry beside the type, one row per case: the refusal is
/// reached before any of it is read, so every row must get the same answer.
///
/// `MaxResults` is asked at both ends of the range the model declares for it (`range
/// 1..100`), and `NextToken` carries a value this store never minted — which a listable type
/// would refuse as no continuation token of its listing, so a row that still reports the
/// unsupported action pins the ORDER of the two judgements.
fn request_variants() -> Vec<(&'static str, Vec<(&'static str, Value)>)> {
    vec![
        ("the type alone", vec![]),
        ("the smallest page the model admits", vec![("MaxResults", json!(1))]),
        ("the largest page the model admits", vec![("MaxResults", json!(100))]),
        (
            "a continuation token this store never minted",
            vec![("NextToken", json!("not-a-token-of-this-listing"))],
        ),
        (
            "a resource model selector",
            vec![("ResourceModel", json!(json!({ "Name": "whatever" }).to_string()))],
        ),
        (
            "a role and a type version",
            vec![
                (
                    "RoleArn",
                    json!(format!(
                        "arn:aws:iam::{}:role/cc-listing",
                        engine::emulator_account_id()
                    )),
                ),
                ("TypeVersionId", json!("00000001")),
            ],
        ),
    ]
}

/// Every recorded resource type whose provider declares the `list` handler, and every one
/// whose provider does not — read from the one catalogue the registry reports a type's
/// `handlers` from.
fn catalogued_types() -> (Vec<&'static str>, Vec<&'static str>) {
    use ::service_common::cfn_provisioning::{
        declares_handler, handler, handler_catalogued_resource_types,
    };

    handler_catalogued_resource_types()
        .partition(|type_name| declares_handler(type_name, handler::LIST))
}

#[tokio::test]
async fn a_type_with_no_list_handler_is_refused_whatever_else_the_request_carries() {
    let emulator = Emulator::new();
    let (listable, unlistable) = catalogued_types();
    assert!(
        !unlistable.is_empty(),
        "expected the handler catalogue to record at least one type whose provider declares no \
         list handler, got {unlistable:?}"
    );
    assert!(
        !listable.is_empty(),
        "expected the handler catalogue to record at least one type whose provider does \
         declare one, got {listable:?}"
    );
    // The table must span more than the types no provider stands behind at all, or it would
    // say nothing about a type that declares SOME handlers and not `list`.
    let partially_declared: Vec<&&str> = unlistable
        .iter()
        .filter(|type_name| {
            ::service_common::cfn_provisioning::declared_handlers(type_name)
                .is_some_and(|handlers| !handlers.is_empty())
        })
        .collect();
    assert!(
        !partially_declared.is_empty(),
        "expected at least one recorded type that declares some handlers but not list, got \
         {unlistable:?}"
    );

    for type_name in &unlistable {
        for (variant, extras) in request_variants() {
            let case = format!("{type_name} with {variant}");
            let (status, body) = emulator
                .cc("ListResources", list_request(type_name, &extras))
                .await;
            assert_unsupported(status, &body, type_name, LIST_ACTION, &case);
        }
    }
}

#[tokio::test]
async fn a_type_with_a_list_handler_answers_a_page_rather_than_a_refusal() {
    let emulator = Emulator::new();
    let (listable, _) = catalogued_types();

    // Every recorded type that DOES declare the handler is enumerated: an account holding
    // none of them answers the empty page, which is the other fact — and the one a refusal
    // must never be reported as.
    for type_name in &listable {
        for (variant, extras) in request_variants() {
            let case = format!("{type_name} with {variant}");
            let (status, body) = emulator
                .cc("ListResources", list_request(type_name, &extras))
                .await;
            assert!(
                !code(&body).contains("UnsupportedActionException"),
                "case {case:?}: the type declares the list handler, so the listing must not be \
                 refused as an unsupported action, got {status} with body {body:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_empty_inventory_is_a_page_and_an_unlistable_type_is_a_refusal() {
    let emulator = Emulator::with_s3();
    let unlistable = "AWS::MediaTailor::ChannelPolicy";

    // An account holding no bucket: the listing is SERVED, reporting the type it was asked
    // about and no resource.
    let (status, empty) = emulator.cc("ListResources", list_request(BUCKET, &[])).await;
    assert_eq!(
        status, 200,
        "case \"an account holding no resource of the type\": expected HTTP 200, got {status} \
         with body {empty:?}"
    );
    assert_eq!(
        text(&empty, "TypeName"),
        BUCKET,
        "case \"an account holding no resource of the type\": the listing must report the type \
         it was asked about, got {empty:?}"
    );
    assert!(
        descriptions(&empty).is_empty(),
        "case \"an account holding no resource of the type\": expected no resource, got {empty:?}"
    );

    // A bucket the OWNING service's own API created is then reported by that same listing, so
    // the empty page above was an inventory read rather than a stub.
    let bucket = "cc-listable-bucket";
    let (status, created) = emulator.s3_bucket_call("PUT", &format!("/{bucket}")).await;
    assert_eq!(
        status, 200,
        "s3:CreateBucket {bucket:?}: expected HTTP 200, got {status} with body {created:?}"
    );
    let listed = emulator.walk(BUCKET, None).await;
    assert_eq!(
        listed,
        vec![bucket.to_string()],
        "case \"a bucket the owning API created\": expected the listing to report it, got \
         {listed:?}"
    );

    // And in the SAME emulator, with that inventory populated, the type whose provider
    // publishes no list handler is still refused: the answer comes from the type's handler
    // block, not from what any store holds.
    let (status, refused) = emulator
        .cc("ListResources", list_request(unlistable, &[]))
        .await;
    assert_unsupported(
        status,
        &refused,
        unlistable,
        LIST_ACTION,
        "a listing beside a populated inventory of another type",
    );
    assert!(
        refused["ResourceDescriptions"].is_null(),
        "case \"a listing beside a populated inventory of another type\": a refused listing \
         reports no page, got {refused:?}"
    );
    assert!(
        message(&refused).contains(unlistable),
        "case \"a listing beside a populated inventory of another type\": the refusal must name \
         the type the request carried, got {:?}",
        message(&refused)
    );
}
