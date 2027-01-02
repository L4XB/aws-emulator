// SPDX-License-Identifier: CC0-1.0

//! The destination image of an AWS HealthOmics container registry map, composed on the very
//! repository URI Amazon ECR handed the caller.
//!
//! The rule under test: **a container registry map's `destinationImage` addresses an image of
//! the account's own private Amazon ECR registry — a registry named by its documented labels,
//! or one this emulator PUBLISHED at the address the destination carries — and a destination
//! written on any other registry is refused.** `ImageMapping$destinationImage` is "the URI of
//! the corresponding image in the private ECR registry", and `Repository$repositoryUri` is "The
//! URI for the repository. You can use this URI for container image `push` and `pull`
//! operations" — so the documented thing for a client to do is create a repository, read its
//! URI and map an upstream image onto `<that URI>:<tag>`. Whatever authority Amazon ECR
//! publishes a repository at, the service that consumes the value has to accept it: the two
//! halves of one emulator cannot disagree about which registry is the account's own.
//!
//! Two crates have to agree for that, and BOTH are mounted here: Amazon ECR is this crate's own
//! dependency (`crate::state::container_registry_map` reads the registries that service
//! publishes), so the hand-off is driven end to end in this target — the suite needs no service
//! only the router assembles, and the router's one test target, which links every service crate
//! of the workspace, is spared its compiled code.
//!
//! The rows differ along what the rule generalises over: the Region whose registry publishes
//! the repository (one socket per registry, so the published authority differs per Region),
//! the repository-name form (a plain name and a namespaced one) and the way the destination
//! qualifies the image in it (a tag, no qualifier at all, a digest, and a tag with a digest).

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    DEFINITION_SOURCE_REQUIRED, DESTINATION_IMAGE_FORMAT,
};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix Amazon ECR's model fixes (service shape
/// `AmazonEC2ContainerRegistry_V20150921`, `sigv4Name: ecr`, awsJson1.1).
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// How a read waits for the clock-owed move out of `CREATING`: look again until the status
/// settles, with a deadline generous enough that a loaded host still reaches it.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_ATTEMPTS: usize = 300;

/// The status a workflow settles in once the create's clock-owed span comes due.
const ACTIVE: &str = "ACTIVE";

/// The upstream image every mapping below maps FROM, which is the kind of image a container
/// registry map exists for: one of a registry that is not the account's own.
const UPSTREAM_IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023-minimal";

/// Both services on ONE engine, exactly as `core/router/src/lib.rs` mounts them, so the
/// registry Amazon ECR publishes is the registry AWS HealthOmics reads. Request authentication
/// is off, as in every other suite here; the credential scope is what routes a request and
/// names its Region.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_omics_omics::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region` — what
/// routes the request and which Region it is made in. The signature is never checked: this
/// router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one Amazon ECR operation over its awsJson1.1 wire, in `region`.
async fn ecr(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecr.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECR_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecr", region))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one AWS HealthOmics operation over its restJson1 wire, in `region`. The modelled error
/// shape travels in `__type`, which the framework also sets as `x-amzn-errortype`; the header
/// is folded in so one accessor reads either.
async fn omics(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("omics.{region}.amazonaws.com"))
        .header("authorization", authorization("omics", region));
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Bytes::from(value.to_string())
        }
        None => Bytes::new(),
    };
    let response = router
        .dispatch(builder.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The modelled error shape a failed AWS HealthOmics call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` a modelled error carried.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// A container registry map with one image mapping in it.
fn map_to(destination: &str) -> Value {
    json!({
        "imageMappings": [ { "sourceImage": UPSTREAM_IMAGE, "destinationImage": destination } ]
    })
}

/// The refusal a destination outside a private registry is answered with, as the service words
/// this error class: the mapping's own source image and the destination it carried, around
/// fixed text ending in the literal format a destination must be written in.
fn expected_refusal(destination: &str) -> String {
    format!(
        "Invalid ECR URI format for destination image in {UPSTREAM_IMAGE} mapping: \
         '{destination}'. Destination image must be in the format: '{DESTINATION_IMAGE_FORMAT}'"
    )
}

/// Create `repository` in `region`'s registry and answer the URI Amazon ECR publishes it at.
async fn published_repository_uri(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    repository: &str,
) -> String {
    let (status, body) = ecr(
        router,
        region,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ecr CreateRepository on {repository:?} to answer 200, got \
         {status} with body {body}"
    );
    let uri = body["repository"]["repositoryUri"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        uri.ends_with(&format!("/{repository}")),
        "case {case:?}: expected the published URI to end in the repository's own name, got \
         {uri:?}"
    );
    uri
}

/// Read the workflow `id` until its status settles out of the create's non-terminal
/// `CREATING`, and answer that read's body.
async fn workflow_settled(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    id: &str,
) -> Value {
    let mut read = Value::Null;
    for _ in 0..POLL_ATTEMPTS {
        let (status, body) = omics(router, region, "GET", &format!("/workflow/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetWorkflow on {id:?} to answer 200, got {status} with body \
             {body}"
        );
        let settled = body["status"].as_str() == Some(ACTIVE);
        read = body;
        if settled {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    read
}

/// One repository published by one registry, and the way a destination qualifies the image in
/// it.
struct Row {
    case: &'static str,
    /// The Region whose registry publishes the repository — one socket per registry, so the
    /// published authority is that registry's own.
    region: &'static str,
    /// The repository name, in a form Amazon ECR's own `RepositoryName` admits.
    repository: &'static str,
    /// What the destination appends to the published URI: a tag, a digest, both, or nothing.
    qualifier: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a tagged image of a plain repository",
        region: "us-west-2",
        repository: "omics-mapped-images",
        qualifier: ":task",
    },
    Row {
        case: "an untagged repository of another Region's registry",
        region: "eu-west-1",
        repository: "omics-untagged",
        qualifier: "",
    },
    Row {
        case: "an image addressed by digest",
        region: "us-west-2",
        repository: "omics-by-digest",
        qualifier: "@sha256:9b2aa5c9e0ff",
    },
    Row {
        case: "a namespaced repository addressed by tag and digest",
        region: "ap-southeast-2",
        repository: "genomics/aligner",
        qualifier: ":v1@sha256:9b2aa5c9e0ff",
    },
];

/// A workflow create whose mapping destination is composed on the repository URI this
/// emulator's own Amazon ECR published is ACCEPTED, settles in `ACTIVE`, and reads its map back
/// verbatim.
#[tokio::test]
async fn a_destination_composed_on_a_published_repository_uri_is_accepted() {
    let router = build_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let uri = published_repository_uri(&router, case, row.region, row.repository).await;
        let destination = format!("{uri}{}", row.qualifier);
        let map = map_to(&destination);
        let (status, body) = omics(
            &router,
            row.region,
            "POST",
            "/workflow",
            Some(&json!({
                "requestId": format!("published-destination-{index}"),
                "name": format!("published-destination-{index}"),
                "engine": "WDL",
                "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
                "containerRegistryMap": map,
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateWorkflow to accept {destination:?}, got {status} with \
             body {body}"
        );
        let id = body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create carried no id, got {body}"))
            .to_string();

        let read = workflow_settled(&router, case, row.region, &id).await;
        assert_eq!(
            read["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the workflow to settle in {ACTIVE}, got {read}"
        );
        assert_eq!(
            read.get("containerRegistryMap")
                .and_then(|stored| stored.get("imageMappings")),
            map.get("imageMappings"),
            "case {case:?}: expected the stored mapping back, got {read}"
        );
    }
}

/// A version carrying ONLY that map and no definition is refused for the definition source it
/// does not name — the refusal the map no longer masks.
#[tokio::test]
async fn a_version_carrying_only_a_published_destination_map_needs_a_definition_source() {
    let router = build_router();
    let case = "a version with only a container registry map";
    let region = ROWS[0].region;
    let uri = published_repository_uri(&router, case, region, "omics-version-map").await;
    let map = map_to(&format!("{uri}:marker"));

    let (status, body) = omics(
        &router,
        region,
        "POST",
        "/workflow",
        Some(&json!({
            "requestId": "version-map-owner",
            "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
        })),
    )
    .await;
    assert_eq!(status, 201, "case {case:?}: expected 201, got {body}");
    let workflow_id = body["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create carried no id, got {body}"))
        .to_string();

    let (status, body) = omics(
        &router,
        region,
        "POST",
        &format!("/workflow/{workflow_id}/version"),
        Some(&json!({
            "versionName": "only-a-map",
            "requestId": "only-a-map",
            "containerRegistryMap": map,
        })),
    )
    .await;
    assert_eq!(status, 400, "case {case:?}: expected 400, got {body}");
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {body}"
    );
    assert_eq!(
        error_message(&body),
        DEFINITION_SOURCE_REQUIRED,
        "case {case:?}: the refusal must be the one this error class carries"
    );

    // And nothing was created: the version it asked for is in no listing.
    let (status, page) = omics(
        &router,
        region,
        "GET",
        &format!("/workflow/{workflow_id}/version"),
        None,
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: expected 200, got {page}");
    assert_eq!(
        page["items"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused create must leave no version, got {page}"
    );
}

/// A destination on a registry that is NOT the account's own is still refused, published
/// addresses notwithstanding: the public registry, another registry entirely, an unqualified
/// image, a host that only looks like a registry's, and an address of this emulator no
/// registry is published at.
#[tokio::test]
async fn a_destination_on_another_registry_is_still_refused() {
    let router = build_router();
    let region = ROWS[0].region;
    // One repository is published first, so the refusals below are decided with published
    // addresses on the record rather than against an empty registry.
    let _ = published_repository_uri(&router, "the published repository", region, "omics-refusals")
        .await;
    // A BARE address of this emulator — one carrying none of the labels that name a private
    // registry — on a port no registry of this emulator answers on: the core binds its listeners
    // on ephemeral ports, so this low one is never one of them. Such an authority names a private
    // registry only while one is published there, which is the refusal this row holds.
    let unpublished = "127.0.0.1:9/omics-refusals:task".to_string();

    for (case, destination) in [
        ("the public registry", UPSTREAM_IMAGE.to_string()),
        (
            "another registry entirely",
            "quay.io/biocontainers/samtools:1.19".to_string(),
        ),
        (
            "an unqualified upstream image",
            "amazonlinux:2023".to_string(),
        ),
        (
            "a host that only looks like a registry's",
            "registry.dkr.ecr.us-east-1.amazonaws.com/aligner:1".to_string(),
        ),
        (
            "an address of this emulator no registry is published at",
            unpublished,
        ),
    ] {
        let (status, body) = omics(
            &router,
            region,
            "POST",
            "/workflow",
            Some(&json!({
                "requestId": format!("refused-{case}"),
                "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
                "containerRegistryMap": map_to(&destination),
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {destination:?}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_refusal(&destination),
            "case {case:?}: the refusal must name the mapping and the destination"
        );
    }
}
