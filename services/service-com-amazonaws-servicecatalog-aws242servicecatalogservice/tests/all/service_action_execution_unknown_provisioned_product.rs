// SPDX-License-Identifier: CC0-1.0

//! How `ExecuteProvisionedProductServiceAction` refuses a `ProvisionedProductId` that names
//! no provisioned product this account holds, driven as awsJson1_1 requests through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: the provisioned product a self-service action would be executed ON is
//! judged as an INPUT of the execute request — the same way the status that provisioned
//! product is in is — so an identifier that resolves to no provisioned product is refused with
//! HTTP 400 and the error code `ValidationException`, naming the identifier the request
//! addressed it by, rather than with the modelled `ResourceNotFoundException` the other
//! resources this operation resolves are reported missing with.
//!
//! The rows differ along the FORM of the identifier (its length at each modelled bound, its
//! character classes, a minted-looking id) and along WHAT it names (nothing at all, a
//! provisioned product's name rather than its id, another resource kind's id, and a
//! provisioned product that existed and was terminated), with the provisioned product the
//! case really launched as the control the same request is served from.
//!
//! Every assertion is about STORED state: each refused identifier is checked against what the
//! earlier creates, launches and the termination persisted, and the refusals are shown to have
//! written nothing by reading the live provisioned product back afterwards.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product, emulator, error_code, first_provisioning_artifact_id,
    is_catalog_id, message, seed_launch_path,
};

/// How long a poll keeps looking for a condition the emulator's clock owes before it gives
/// up. Far longer than any span this emulator settles on, so a loaded or slow host cannot
/// fail a case a fast one passes: every loop below waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(90);

/// How long a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// `ProvisionedProductStatus`'s stable value, "ready to perform any operation"
/// (`smithy_query query="shape" shape="ProvisionedProductStatus"`: AVAILABLE, UNDER_CHANGE,
/// TAINTED, ERROR, PLAN_IN_PROGRESS).
const AVAILABLE: &str = "AVAILABLE";

/// The `RecordType` the record of an EXECUTION of a self-service action carries, which the
/// three values `RecordDetail$RecordType` documents (`smithy_query query="doc"
/// shape="RecordDetail" member="RecordType"`: PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT,
/// TERMINATE_PROVISIONED_PRODUCT) do not include: it is recorded behaviour.
const EXECUTE_PROVISIONED_PRODUCT_ACTION: &str = "EXECUTE_PROVISIONED_PRODUCT_ACTION";

/// The longest `ProvisionedProductId` the model admits: `Id` is "len 1..100"
/// (`smithy_query query="operation" operation="ExecuteProvisionedProductServiceAction"`), so
/// an identifier of exactly this many characters is still the service's to resolve.
const LONGEST_ID: usize = 100;

/// The sentence a provisioned product that did not resolve is reported missing with.
///
/// Fixed text followed by the one variable part: the identifier the request addressed the
/// provisioned product by, taken verbatim from it.
fn not_found_sentence(identifier: &str) -> String {
    format!("Provisioned product not found: {identifier}")
}

/// One `ExecuteProvisionedProductServiceAction` request.
async fn execute(
    router: &MultiServiceRouter,
    provisioned_product_id: &str,
    service_action_id: &str,
    token: &str,
) -> (u16, Value) {
    call(
        router,
        "ExecuteProvisionedProductServiceAction",
        &json!({
            "ProvisionedProductId": provisioned_product_id,
            "ServiceActionId": service_action_id,
            "ExecuteToken": token,
        }),
    )
    .await
}

/// One `DescribeProvisionedProduct` by id.
async fn describe(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DescribeProvisionedProduct", &json!({"Id": id})).await
}

/// Provision one product and answer the id of the provisioned product it minted together with
/// the id of the record of that provisioning.
async fn provision(
    router: &MultiServiceRouter,
    name: &str,
    product_id: &str,
    provisioning_artifact_id: &str,
) -> (String, String) {
    let (status, provisioned) = call(
        router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ProvisionedProductName": name,
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "provisioning {name}: expected 200, got {status} with {provisioned}"
    );
    let record = provisioned["RecordDetail"].clone();
    let id = record["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {name}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    let record_id = record["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {name}: no RecordId in {provisioned}"))
        .to_string();
    (id, record_id)
}

/// Look at the provisioned product until it reports `AVAILABLE`, or the generous deadline
/// passes: the transition belongs to the emulator's clock, so the loop waits for the
/// CONDITION and never for a fixed time.
async fn settles(router: &MultiServiceRouter, case: &str, id: &str) {
    let started = std::time::Instant::now();
    loop {
        let (status, described) = describe(router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeProvisionedProduct({id}): expected 200, got {status} with \
             {described}"
        );
        if described["ProvisionedProductDetail"]["Status"].as_str() == Some(AVAILABLE) {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected the provisioned product to reach {AVAILABLE}, last reported \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Terminate one provisioned product and look until it has stopped existing, so a case can
/// address an identifier a provisioned product really carried and no longer does.
async fn terminated(router: &MultiServiceRouter, id: &str) {
    let (status, terminating) = call(
        router,
        "TerminateProvisionedProduct",
        &json!({"ProvisionedProductId": id, "TerminateToken": format!("{id}-terminate")}),
    )
    .await;
    assert_eq!(
        status, 200,
        "terminating {id}: expected 200, got {status} with {terminating}"
    );
    let started = std::time::Instant::now();
    loop {
        let (status, described) = describe(router, id).await;
        if status != 200 {
            return;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "expected the termination of {id} to settle, still reported as {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create one `SSM_AUTOMATION` self-service action and answer the id the service minted.
///
/// The definition keys are the model's own (`smithy_query query="shape"
/// shape="ServiceActionDefinitionKey"`: Name, Version, AssumeRole, Parameters) and
/// `DefinitionType` is the one value `ServiceActionDefinitionType` admits.
async fn create_service_action(router: &MultiServiceRouter, name: &str, document: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": document, "Version": "1"},
            "IdempotencyToken": format!("{name}-action"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateServiceAction {name}: expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateServiceAction {name}: no Id in {created}"))
        .to_string()
}

/// Associate one self-service action with one product version.
async fn associate(
    router: &MultiServiceRouter,
    product_id: &str,
    provisioning_artifact_id: &str,
    service_action_id: &str,
) {
    let (status, body) = call(
        router,
        "AssociateServiceActionWithProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ServiceActionId": service_action_id,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "associating {service_action_id} with {provisioning_artifact_id}: expected 200, got \
         {status} with {body}"
    );
}

/// Every identifier that resolves to no provisioned product is refused with HTTP 400 and
/// `ValidationException`, whatever its form and whatever it names elsewhere, while the
/// identifier of the provisioned product the action is associated with is served.
#[tokio::test]
async fn an_execution_naming_no_provisioned_product_is_refused_as_an_invalid_request() {
    let router = emulator();
    let name = "unknown-pp";
    let portfolio_id =
        create_portfolio(&router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product(&router, &format!("{name}-product"), name).await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(&router, &product_id).await;
    let service_action_id =
        create_service_action(&router, &format!("{name}-restart"), "AWS-RestartEC2Instance").await;
    associate(
        &router,
        &product_id,
        &provisioning_artifact_id,
        &service_action_id,
    )
    .await;

    // The provisioned product the control row executes the action on, and a second one that
    // is terminated so a row can address an identifier that HAD a provisioned product.
    let live_name = format!("{name}-live");
    let (live_id, live_record_id) =
        provision(&router, &live_name, &product_id, &provisioning_artifact_id).await;
    let doomed_name = format!("{name}-doomed");
    let (doomed_id, _) =
        provision(&router, &doomed_name, &product_id, &provisioning_artifact_id).await;
    settles(&router, "the control", &live_id).await;
    settles(&router, "the one that is terminated", &doomed_id).await;
    terminated(&router, &doomed_id).await;

    // Rows differ along the form of the identifier and along what it names: each modelled
    // length bound, the character classes the modelled pattern `^[a-zA-Z0-9_\-]*$` admits, a
    // minted-looking id, this provisioned product's NAME (this operation addresses it by id
    // alone), the ids of two OTHER resource kinds the account really holds, and the id of a
    // provisioned product that was terminated.
    let cases: Vec<(String, String)> = vec![
        (
            "a minted-shape id nothing holds".to_string(),
            "pp-2kqxc7hdnwrla".to_string(),
        ),
        (
            "the shortest id the model admits".to_string(),
            "p".to_string(),
        ),
        (
            "the longest id the model admits".to_string(),
            format!("pp-{}", "d".repeat(LONGEST_ID - 3)),
        ),
        (
            "mixed case, digits, underscore and hyphen".to_string(),
            "Ghost_Provisioned-Product_42".to_string(),
        ),
        (
            "the provisioned product's name rather than its id".to_string(),
            live_name.clone(),
        ),
        (
            "the id of the product it was provisioned from".to_string(),
            product_id.clone(),
        ),
        (
            "the id of the record of its provisioning".to_string(),
            live_record_id.clone(),
        ),
        (
            "the id of a provisioned product that was terminated".to_string(),
            doomed_id.clone(),
        ),
    ];

    for (index, (case, identifier)) in cases.iter().enumerate() {
        let (status, refused) = execute(
            &router,
            identifier,
            &service_action_id,
            &format!("{name}-{index}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {identifier:?}, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected an absent provisioned product to be refused as an invalid \
             request, got {refused}"
        );
        assert_eq!(
            message(&refused),
            not_found_sentence(identifier),
            "case {case:?}: expected the refusal to echo the identifier asked for, got {refused}"
        );
    }

    // None of those refusals wrote anything: the provisioned product that does exist still
    // reports the record of its provisioning as its last operation, and is still ready for
    // any operation.
    let (status, described) = describe(&router, &live_id).await;
    assert_eq!(
        status, 200,
        "the refusals must leave the live provisioned product readable, got {status} with \
         {described}"
    );
    assert_eq!(
        (
            described["ProvisionedProductDetail"]["Status"].as_str(),
            described["ProvisionedProductDetail"]["LastRecordId"].as_str(),
        ),
        (Some(AVAILABLE), Some(live_record_id.as_str())),
        "the refusals must record nothing on the live provisioned product, got {described}"
    );

    // The control: the identifier that DOES resolve takes the same request, so the rows above
    // are refused for the absence of the provisioned product and nothing else.
    let (status, served) = execute(
        &router,
        &live_id,
        &service_action_id,
        &format!("{name}-control"),
    )
    .await;
    assert_eq!(
        status, 200,
        "the control: an identifier that resolves must be served, got {status} with {served}"
    );
    let record = served["RecordDetail"].clone();
    let record_id = record["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("the control: no RecordId in {served}"))
        .to_string();
    assert!(
        is_catalog_id("rec", &record_id),
        "the control: the minted record id must have this service's own form, got {record_id:?}"
    );
    assert_eq!(
        (
            record["RecordType"].as_str(),
            record["ProvisionedProductId"].as_str(),
        ),
        (
            Some(EXECUTE_PROVISIONED_PRODUCT_ACTION),
            Some(live_id.as_str()),
        ),
        "the control: expected the record of an execution on that provisioned product, got \
         {served}"
    );
}
