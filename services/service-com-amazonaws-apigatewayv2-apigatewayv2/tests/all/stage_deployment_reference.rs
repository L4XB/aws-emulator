// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `DeploymentId` a stage write CARRIES.
//!
//! The rules these cases assert:
//!
//! * **A `DeploymentId` a stage write carries as a VALUE must name a deployment of the api
//!   the request addresses** — the deployment "that the Stage is associated with"
//!   (`Stage$DeploymentId`) is one of its own api's — so a value that names none of them is
//!   an input the caller has to fix: `CreateStage` and `UpdateStage` refuse it with the
//!   modelled `BadRequestException` (HTTP 400) and the fixed sentence AWS words such a
//!   value with, whether the id was never minted, has since been deleted, was minted for
//!   another kind of resource, or was minted by ANOTHER api.
//! * **A refused stage write writes nothing**: the create mints no stage (the api's stage
//!   collection and the name the create tried to take are both as they were), and the patch
//!   leaves the stored stage document exactly as it was.
//! * **A `DeploymentId` that ADDRESSES a deployment is a different fact**: the readers and
//!   writers of one deployment (`GET`/`PATCH`/`DELETE
//!   /v2/apis/{ApiId}/deployments/{DeploymentId}`) still answer the modelled
//!   `NotFoundException` (HTTP 404) with the deployment kind's own unknown-identifier
//!   sentence, so a caller can tell "the value I sent is wrong" from "the resource I
//!   addressed is not there".
//! * The positive control for both: the api that OWNS a deployment accepts it, and the
//!   stage reports that `DeploymentId` back through `GetStage`.
//!
//! The rows vary what the rule generalises over: the FORM of the rejected id (length from
//! one character to the longest this model's identifier members admit, the empty string,
//! lower and mixed case) and WHY it names no deployment of the api (never minted, deleted,
//! minted for another resource kind of the same api, minted by another api). The recorded
//! case that filed the issue — a `CreateStage` on one api naming a `DeploymentId` minted by
//! another api of the same account — is ONE row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    invalid_identifier_message, DEPLOYMENT_ID_DOES_NOT_EXIST_MESSAGE, DEPLOYMENT_RESOURCE,
};

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The longest identifier any member of this model admits
/// (`__stringMin10Max30PatternAZ09`), used to span the LENGTH an id can arrive with.
const MAX_ID_LEN: usize = 30;

/// The stage the patch rows aim at, pinned to a deployment of its own api.
const PINNED_STAGE: &str = "live";

/// Create one resource that must be accepted and answer the document it reported.
async fn created(emulator: &MultiServiceRouter, case: &str, uri: &str, request: Value) -> Value {
    let (status, body) = call(emulator, "POST", uri, Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from POST {uri}, got {status} {body}"
    );
    body
}

/// One HTTP api carrying one route — a deployment "FREEZES" the api's routes, so an api
/// with none has nothing to deploy — and answer its `ApiId`.
async fn api_with_a_route(emulator: &MultiServiceRouter, name: &str) -> String {
    let api = created(
        emulator,
        name,
        "/v2/apis",
        json!({ "name": name, "protocolType": "HTTP" }),
    )
    .await;
    let api_id = as_str(&api, "apiId");
    created(
        emulator,
        name,
        &format!("/v2/apis/{api_id}/routes"),
        json!({ "routeKey": "GET /items" }),
    )
    .await;
    api_id
}

/// Release one deployment of `api_id` and answer the `DeploymentId` the service minted.
async fn create_deployment(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> String {
    let deployment = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/deployments"),
        json!({}),
    )
    .await;
    let deployment_id = as_str(&deployment, "deploymentId");
    assert!(
        !deployment_id.is_empty(),
        "case {case:?}: CreateDeployment must mint a DeploymentId, got {deployment}"
    );
    deployment_id
}

/// `CreateStage` on `api_id`.
async fn create_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    request: Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(request),
    )
    .await
}

/// `UpdateStage` on one stage of `api_id`.
async fn update_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    stage_name: &str,
    patch: Value,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        Some(patch),
    )
    .await
}

/// `GetStage`.
async fn get_stage(
    emulator: &MultiServiceRouter,
    api_id: &str,
    stage_name: &str,
) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{stage_name}"),
        None,
    )
    .await
}

/// Every `StageName` `GetStages` reports for `api_id`.
async fn stage_names(emulator: &MultiServiceRouter, api_id: &str) -> Vec<String> {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}/stages"), None).await;
    assert_eq!(
        status, 200,
        "expected 200 from GetStages, got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("GetStages must report an items list, got {body}"))
        .iter()
        .map(|item| as_str(item, "stageName"))
        .collect()
}

/// Assert one refusal of a `DeploymentId` the request CARRIED: the modelled 400, its error
/// code, and the sentence that states the value's own condition.
fn assert_value_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from the stage write, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        DEPLOYMENT_ID_DOES_NOT_EXIST_MESSAGE,
        "case {case:?}: expected the refusal {DEPLOYMENT_ID_DOES_NOT_EXIST_MESSAGE:?}, \
         got {body}"
    );
}

/// The api every row aims at, and the `DeploymentId`s that name no deployment OF IT.
struct Fixture {
    /// The api the stage writes are sent to. It holds a deployment of its own, so a
    /// refusal is attributable to the VALUE and not to an api with nothing deployed.
    target: String,
    /// A deployment of `target`: the positive control.
    own_deployment: String,
    /// `(case, id)` for every id that names no deployment of `target`.
    rejected: Vec<(String, String)>,
}

/// Build the fixture: the target api with one deployment of its own, a second api whose
/// deployment is the recorded cross-api case, a deployment of the target that is then
/// DELETED, and ids minted for other kinds of resource of the target.
async fn fixture(emulator: &MultiServiceRouter, name: &str) -> Fixture {
    let target = api_with_a_route(emulator, &format!("{name}-target")).await;
    let own_deployment = create_deployment(emulator, "the target api", &target).await;

    // The recorded case: a deployment minted by a DIFFERENT api of the same account.
    let other_api = api_with_a_route(emulator, &format!("{name}-other")).await;
    let other_deployment = create_deployment(emulator, "another api", &other_api).await;
    assert_ne!(
        other_deployment, own_deployment,
        "a minted DeploymentId denotes one deployment, so two apis' must differ; \
         got {other_deployment} twice"
    );

    // A deployment of the target api that has SINCE BEEN DELETED: it named one of its
    // deployments once and names none now.
    let deleted = create_deployment(emulator, "the deployment that is deleted", &target).await;
    let (status, body) = call(
        emulator,
        "DELETE",
        &format!("/v2/apis/{target}/deployments/{deleted}"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "expected 204 from DeleteDeployment, got {status} {body}"
    );

    // An id minted for ANOTHER KIND of resource of the same api: no two kinds mint the
    // same id, so a route's id addresses no deployment.
    let route = created(
        emulator,
        "a second route of the target api",
        &format!("/v2/apis/{target}/routes"),
        json!({ "routeKey": "GET /other" }),
    )
    .await;
    let route_id = as_str(&route, "routeId");
    let integration = created(
        emulator,
        "an integration of the target api",
        &format!("/v2/apis/{target}/integrations"),
        // "Currently, an API with a protocol type of HTTP may only be associated with
        // proxy integrations", so the target api's integration is an HTTP_PROXY one
        // (`CreateIntegration$IntegrationType`).
        json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://example.com/upstream",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0"
        }),
    )
    .await;
    let integration_id = as_str(&integration, "integrationId");

    let rejected = vec![
        (
            "a DeploymentId minted by another api of the account".to_string(),
            other_deployment,
        ),
        (
            "a DeploymentId of this api that has since been deleted".to_string(),
            deleted,
        ),
        (
            "an id minted for a route of this api".to_string(),
            route_id,
        ),
        (
            "an id minted for an integration of this api".to_string(),
            integration_id,
        ),
        (
            "an id of the alphabet this service mints from that nothing minted".to_string(),
            "nosuchdep0".to_string(),
        ),
        (
            "a single-character id".to_string(),
            "z".to_string(),
        ),
        (
            format!("an id {MAX_ID_LEN} characters long, the longest this model admits"),
            "9".repeat(MAX_ID_LEN),
        ),
        (
            "a mixed-case id".to_string(),
            "MixedCase1".to_string(),
        ),
        (
            "the empty string, which names no deployment either".to_string(),
            String::new(),
        ),
    ];

    Fixture {
        target,
        own_deployment,
        rejected,
    }
}

#[tokio::test]
async fn a_create_naming_a_deployment_of_no_other_api_is_refused_as_a_bad_value() {
    let emulator = emulator();
    let fixture = fixture(&emulator, "create").await;
    let target = &fixture.target;

    for (index, (case, deployment_id)) in fixture.rejected.iter().enumerate() {
        let stage_name = format!("probe{index}");
        let (status, body) = create_stage(
            &emulator,
            target,
            json!({ "stageName": stage_name, "deploymentId": deployment_id }),
        )
        .await;
        assert_value_refusal(case, status, &body);

        // The refused create minted nothing: the name it tried to take is still free, and
        // the api's stage collection does not list it.
        let (status, fetched) = get_stage(&emulator, target, &stage_name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused CreateStage must mint no stage, got {status} {fetched}"
        );
        let listed = stage_names(&emulator, target).await;
        assert!(
            !listed.contains(&stage_name),
            "case {case:?}: expected {stage_name:?} to be absent from GetStages, got {listed:?}"
        );
    }

    // The positive control: the api that OWNS the deployment takes the same request, and
    // the stored stage reports that DeploymentId back through GetStage.
    let (status, created_stage) = create_stage(
        &emulator,
        target,
        json!({ "stageName": PINNED_STAGE, "deploymentId": &fixture.own_deployment }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateStage naming the api's own deployment, got {status} \
         {created_stage}"
    );
    assert_eq!(
        as_str(&created_stage, "deploymentId"),
        fixture.own_deployment,
        "expected the created stage to serve the DeploymentId the request named, got \
         {created_stage}"
    );
    let (status, read) = get_stage(&emulator, target, PINNED_STAGE).await;
    assert_eq!(status, 200, "expected 200 from GetStage, got {status} {read}");
    assert_eq!(
        as_str(&read, "deploymentId"),
        fixture.own_deployment,
        "expected GetStage to report the stored DeploymentId, got {read}"
    );
}

#[tokio::test]
async fn a_patch_naming_a_deployment_of_no_other_api_is_refused_and_rewrites_nothing() {
    let emulator = emulator();
    let fixture = fixture(&emulator, "patch").await;
    let target = &fixture.target;

    // The stage every row patches, pinned to a deployment of its own api.
    let (status, body) = create_stage(
        &emulator,
        target,
        json!({ "stageName": PINNED_STAGE, "deploymentId": &fixture.own_deployment }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateStage, got {status} {body}"
    );
    let (status, stored) = get_stage(&emulator, target, PINNED_STAGE).await;
    assert_eq!(
        status, 200,
        "expected 200 from GetStage on the fresh stage, got {status} {stored}"
    );

    for (case, deployment_id) in &fixture.rejected {
        let (status, body) = update_stage(
            &emulator,
            target,
            PINNED_STAGE,
            json!({ "deploymentId": deployment_id, "description": "the patch that is refused" }),
        )
        .await;
        assert_value_refusal(case, status, &body);

        // The refused patch rewrote nothing: the whole stage document is what it was,
        // including the deployment it still serves and the description it still carries.
        let (status, read) = get_stage(&emulator, target, PINNED_STAGE).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetStage, got {status} {read}"
        );
        assert_eq!(
            read, stored,
            "case {case:?}: a refused UpdateStage must leave the stage as it was"
        );
    }

    // The positive control: a deployment of the stage's OWN api moves it, and GetStage
    // reports the deployment it now serves.
    let next = create_deployment(&emulator, "the deployment the patch moves to", target).await;
    let (status, patched) = update_stage(
        &emulator,
        target,
        PINNED_STAGE,
        json!({ "deploymentId": &next }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from UpdateStage naming the api's own deployment, got {status} {patched}"
    );
    let (status, read) = get_stage(&emulator, target, PINNED_STAGE).await;
    assert_eq!(status, 200, "expected 200 from GetStage, got {status} {read}");
    assert_eq!(
        as_str(&read, "deploymentId"),
        next,
        "expected the patched stage to serve the DeploymentId the patch named, got {read}"
    );
}

#[tokio::test]
async fn a_deployment_id_that_addresses_a_deployment_is_still_a_not_found() {
    let emulator = emulator();
    let fixture = fixture(&emulator, "addressed").await;
    let target = &fixture.target;
    let expected = invalid_identifier_message(DEPLOYMENT_RESOURCE);

    // The same ids the stage writes refuse as VALUES, sent where the `DeploymentId`
    // ADDRESSES the deployment: the resource the call addresses is what resolved to
    // nothing, so each operation answers the deployment kind's own 404 sentence. The empty
    // string addresses the collection rather than one deployment, so it is not a row here.
    for (case, deployment_id) in fixture
        .rejected
        .iter()
        .filter(|(_, id)| !id.is_empty())
    {
        let uri = format!("/v2/apis/{target}/deployments/{deployment_id}");
        for (method, body) in [
            ("GET", None),
            ("PATCH", Some(json!({ "description": "unreachable" }))),
            ("DELETE", None),
        ] {
            let (status, answered) = call(&emulator, method, &uri, body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404 from {method} {uri}, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "NotFoundException",
                "case {case:?}: expected NotFoundException from {method} {uri}, got {answered}"
            );
            assert_eq!(
                as_str(&answered, "message"),
                expected,
                "case {case:?}: expected the refusal {expected:?} from {method} {uri}, \
                 got {answered}"
            );
        }
    }

    // And the deployment the api DOES hold still reads back through the same addressing,
    // so the rows above are refused for the id and not for the path.
    let (status, read) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{target}/deployments/{}", fixture.own_deployment),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from GetDeployment on the api's own deployment, got {status} {read}"
    );
}
