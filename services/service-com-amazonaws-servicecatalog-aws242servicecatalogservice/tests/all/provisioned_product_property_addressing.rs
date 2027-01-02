// SPDX-License-Identifier: CC0-1.0

//! WHICH provisioned product an `UpdateProvisionedProductProperties` request addresses, and
//! HOW FAR the idempotency token it spends reaches — driven as awsJson1_1 requests through
//! the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rules under test:
//!
//! * the request addresses the provisioned product by `ProvisionedProductId` alone
//!   (`smithy_query query="operation"
//!   operation="UpdateProvisionedProductProperties"`: `ProvisionedProductId` is "the
//!   identifier of the provisioned product", and the input carries no name member), so a
//!   value that is not the id of a provisioned product this account holds at the instant of
//!   the call — an id nothing was provisioned under, the NAME or the id of another resource,
//!   or the id of one whose termination the clock has settled — is refused with the modelled
//!   400 `ResourceNotFoundException` naming the kind of resource the request addressed and
//!   the identifier it used, and sets nothing;
//! * that request's `IdempotencyToken` is unique PER PROVISIONED PRODUCT: a token already
//!   spent on a property update of the provisioned product the request names is refused,
//!   while the same token reaches another provisioned product untouched.
//!
//! The rows differ along what the rules generalise over: which kind of value addresses the
//! provisioned product, whether anything is stored under it, which provisioned product a
//! token was spent on and which one the next request names.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product_of_type, emulator, error_code,
    first_provisioning_artifact_id, message, seed_launch_path, ACCOUNT_ID,
};

/// The modelled error an identifier resolving to nothing is refused with
/// (`smithy_query query="operation" operation="UpdateProvisionedProductProperties"`:
/// InvalidParametersException | InvalidStateException | ResourceNotFoundException, all 400).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code a constraint refusal of this service carries, which is what a reused token
/// travels with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How this operation refuses a token already spent on a property update of the provisioned
/// product the request names.
const REUSED_TOKEN: &str = "Idempotency token has been used before for this provisioned product. \
                            Please specify a new token";

/// The `RecordType` a record of a property update carries.
const PROPERTY_RECORD_TYPE: &str = "UPDATE_PROVISIONED_PRODUCT_PROPERTIES";

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: a loop that uses it waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long such a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// The launch every case of this suite provisions through: `(product id, version id)`.
async fn seed_launch(router: &MultiServiceRouter, slug: &str) -> (String, String) {
    let portfolio_id =
        create_portfolio(router, &format!("{slug}-portfolio"), "acme", &[], slug).await;
    let product_id = create_product_of_type(
        router,
        &format!("{slug}-product"),
        "CLOUD_FORMATION_TEMPLATE",
        slug,
    )
    .await;
    seed_launch_path(router, &product_id, &portfolio_id).await;
    let artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    (product_id, artifact_id)
}

/// Provision one product under `name` and answer the provisioned product id it minted.
async fn provision(
    router: &MultiServiceRouter,
    product_id: &str,
    artifact_id: &str,
    name: &str,
) -> String {
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": artifact_id,
            "ProvisionedProductName": name,
            "ProvisionToken": format!("provision-{name}"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "{name}: expected the product to be provisioned, got {status} with {provisioned}"
    );
    provisioned["RecordDetail"]["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("{name}: no ProvisionedProductId in {provisioned}"))
        .to_string()
}

/// Set `properties` on `provisioned_product_id` under `token`.
async fn update(
    router: &MultiServiceRouter,
    provisioned_product_id: &str,
    properties: Value,
    token: &str,
) -> (u16, Value) {
    call(
        router,
        "UpdateProvisionedProductProperties",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ProvisionedProductProperties": properties,
            "IdempotencyToken": token,
        }),
    )
    .await
}

/// The ARN of an IAM user of this account named `name`, which the owner key accepts.
fn user(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:user/{name}")
}

/// The PROPERTY records `provisioned_product_id`'s history holds, in the order it reports
/// them.
async fn property_record_ids(
    router: &MultiServiceRouter,
    case: &str,
    provisioned_product_id: &str,
) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListRecordHistory",
        &json!({
            "SearchFilter": {"Key": "provisionedproduct", "Value": provisioned_product_id},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the record history, got {status} with {listed}"
    );
    listed["RecordDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no RecordDetails in {listed}"))
        .iter()
        .filter(|detail| detail["RecordType"].as_str() == Some(PROPERTY_RECORD_TYPE))
        .map(|detail| detail["RecordId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Look at the provisioned product `id` until reading it is REFUSED, or the deadline passes
/// — the termination the clock owes having fallen due. Waits for the CONDITION, so how fast
/// the host runs decides nothing.
async fn stops_resolving(router: &MultiServiceRouter, case: &str, id: &str) {
    let started = std::time::Instant::now();
    loop {
        let (status, body) = call(
            router,
            "DescribeProvisionedProduct",
            &json!({"Id": id}),
        )
        .await;
        if status != 200 {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected provisioned product {id} to stop existing, last reported \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `ProvisionedProductId` that is not the id of a provisioned product this account holds
/// is the modelled not-found, naming the identifier the request used — and the request sets
/// nothing.
///
/// The rows differ along which kind of value addresses the provisioned product and whether
/// anything at all is stored under it.
#[tokio::test]
async fn an_id_resolving_to_no_provisioned_product_is_the_modelled_not_found() {
    let router = emulator();
    let (product_id, artifact_id) = seed_launch(&router, "addressing").await;
    let kept_name = "addressing-kept";
    let kept_id = provision(&router, &product_id, &artifact_id, kept_name).await;
    let doomed_id = provision(&router, &product_id, &artifact_id, "addressing-doomed").await;

    // One accepted update on the provisioned product that stays, so a refusal has something
    // it could have overwritten.
    let owner = user("kept-owner");
    let (status, answered) = update(
        &router,
        &kept_id,
        json!({"OWNER": owner}),
        "addressing-accepted",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the first update to be served, got {status} with {answered}"
    );
    let before = property_record_ids(&router, "before the refusals", &kept_id).await;

    // The provisioned product one row addresses after its termination has settled: the
    // transition is owed by the CLOCK, so the row looks until it stops resolving.
    let (status, terminated) = call(
        &router,
        "TerminateProvisionedProduct",
        &json!({
            "ProvisionedProductId": doomed_id,
            "TerminateToken": "addressing-terminate",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the termination to be served, got {status} with {terminated}"
    );
    stops_resolving(&router, "a terminated provisioned product", &doomed_id).await;

    let rows: Vec<(&str, String)> = vec![
        (
            "an id nothing was ever provisioned under",
            "pp-neverprovisioned".to_string(),
        ),
        (
            "the NAME of a provisioned product that exists, which is not its id",
            kept_name.to_string(),
        ),
        (
            "the id of another kind of resource this service holds",
            product_id.clone(),
        ),
        (
            "the id of a provisioned product whose termination has settled",
            doomed_id.clone(),
        ),
    ];

    for (round, (case, addressed)) in rows.iter().enumerate() {
        let (status, refused) = update(
            &router,
            addressed,
            json!({"OWNER": user("usurper")}),
            &format!("addressing-{round}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Provisioned product not found: {addressed}"),
            "case {case:?}: expected the not-found to name the identifier the request used, \
             got {:?}",
            message(&refused)
        );
    }

    // Nothing the refusals named reached the store: the provisioned product that stays
    // carries the owner the accepted update named, and its history holds no record of a
    // refusal.
    let (status, searched) = call(
        &router,
        "SearchProvisionedProducts",
        &json!({"Filters": {"SearchQuery": [format!("id:{kept_id}")]}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the provisioned product to be searchable, got {status} with {searched}"
    );
    assert_eq!(
        searched["ProvisionedProducts"][0]["UserArn"].as_str(),
        Some(owner.as_str()),
        "expected the owner the accepted update named, got {searched}"
    );
    let after = property_record_ids(&router, "after the refusals", &kept_id).await;
    assert_eq!(
        after, before,
        "expected a refused update to open no record, got {after:?}"
    );
}

/// The token is unique PER PROVISIONED PRODUCT: a token spent on one provisioned product is
/// refused for that one and served for another, each spend opening its own record.
///
/// The rows differ along which provisioned product the request names and whether the token
/// it carries was already spent on that one.
#[tokio::test]
async fn a_property_update_token_is_unique_per_provisioned_product() {
    let router = emulator();
    let (product_id, artifact_id) = seed_launch(&router, "scoped").await;
    let first_id = provision(&router, &product_id, &artifact_id, "scoped-first").await;
    let second_id = provision(&router, &product_id, &artifact_id, "scoped-second").await;

    /// One row: the provisioned product the request names, the token it carries and whether
    /// the service serves it.
    struct Row {
        case: &'static str,
        provisioned: usize,
        token: &'static str,
        served: bool,
    }

    // The two provisioned products, addressed by the index a row carries.
    let addressed = [first_id.clone(), second_id.clone()];
    let shared = "scoped-shared-token";
    let rows = [
        Row {
            case: "the shared token on the first provisioned product",
            provisioned: 0,
            token: shared,
            served: true,
        },
        Row {
            case: "the same token on another provisioned product, which never spent it",
            provisioned: 1,
            token: shared,
            served: true,
        },
        Row {
            case: "the shared token again on the first provisioned product",
            provisioned: 0,
            token: shared,
            served: false,
        },
        Row {
            case: "the shared token again on the second provisioned product",
            provisioned: 1,
            token: shared,
            served: false,
        },
        Row {
            case: "a fresh token on the first provisioned product",
            provisioned: 0,
            token: "scoped-fresh-token",
            served: true,
        },
    ];

    // The records each spend opened, per provisioned product.
    let mut opened: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    for row in &rows {
        let owner = user(&format!("owner-{}", row.case.len()));
        let (status, answered) = update(
            &router,
            &addressed[row.provisioned],
            json!({"OWNER": owner}),
            row.token,
        )
        .await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {:?}: expected the update to be served, got {status} with {answered}",
                row.case
            );
            let record_id = answered["RecordId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {:?}: no RecordId in {answered}", row.case))
                .to_string();
            assert!(
                !opened[0].contains(&record_id) && !opened[1].contains(&record_id),
                "case {:?}: expected the spend to open its own record, got {record_id:?} \
                 beside {opened:?}",
                row.case
            );
            assert_eq!(
                answered["ProvisionedProductId"].as_str(),
                Some(addressed[row.provisioned].as_str()),
                "case {:?}: expected the provisioned product the request named, got {answered}",
                row.case
            );
            opened[row.provisioned].push(record_id);
        } else {
            assert_eq!(
                status, 400,
                "case {:?}: expected the spent token to be refused, got {status} with \
                 {answered}",
                row.case
            );
            assert_eq!(
                error_code(&answered),
                VALIDATION_EXCEPTION,
                "case {:?}: expected {VALIDATION_EXCEPTION}, got {answered}",
                row.case
            );
            assert_eq!(
                message(&answered),
                REUSED_TOKEN,
                "case {:?}: expected the reused-token refusal, got {:?}",
                row.case,
                message(&answered)
            );
        }
    }

    // Each provisioned product's history holds exactly the records its own accepted spends
    // opened: a token spent on one of them opened nothing on the other, and the refused
    // repeats opened nothing at all.
    for (index, provisioned_product_id) in addressed.iter().enumerate() {
        let mut reported =
            property_record_ids(&router, "the whole history", provisioned_product_id).await;
        let mut expected = opened[index].clone();
        reported.sort();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {provisioned_product_id:?}: expected one record per accepted spend, got \
             {reported:?}"
        );
    }
}
