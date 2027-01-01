// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of the Device Farm **Project** lifecycle: `CreateProject`,
//! `GetProject`, `ListProjects`, `UpdateProject`, `DeleteProject`.
//!
//! Every case drives the real wire path — `POST /` with
//! `X-Amz-Target: DeviceFarm_20150623.<Operation>` through the multi-service router —
//! so what is asserted is what an SDK client sees, not a handler's return value.
//!
//! The tables below span the classes the handlers generalise over (name length,
//! presence/absence of each optional member, list size at both modelled bounds, signing
//! region, page count), rather than re-asserting one recorded request.
//!
//! The wire harness here ([`Emulator`] and the small helpers beside it) is this crate's
//! one test harness: a sibling suite under `tests/all/` reaches it as
//! `crate::projects::<item>`.
//!
//! Two rules about the values the service MINTS are pinned here as well, because the
//! helpers that mint them are shared by every resource this service holds rather than
//! owned by one operation: a minted resource id is a GUID, distinct per resource
//! ([`minted_resource_ids_are_guids_distinct_per_resource`]), and a minted instant is
//! reported at millisecond resolution by every operation that reports it
//! ([`minted_timestamps_are_reported_at_millisecond_resolution`]).
//!
//! The TAGS a resource carries are pinned here too
//! ([`tags_written_on_a_resource_merge_by_key_and_read_back_in_key_order`] and the two
//! suites beside it), for the same reason: `TagResource`, `UntagResource` and
//! `ListTagsForResource` address EVERY resource type this service holds by its ARN, so the
//! rule belongs to no single resource's lifecycle, and the cases need the project, the
//! network profile, the device pool and the published device side by side on one emulator.
//!
//! For the same reason the SURFACE of the whole service is pinned here: every operation the
//! model binds is answered by this service
//! ([`every_operation_the_model_binds_is_answered_by_this_service`]), and the operations that
//! report a `RemoteAccessSession` answer the scaffold's 501 rather than a session nothing
//! opened ([`remote_access_session_operations_answer_the_scaffold_501`]). Both are statements
//! about the crate's rendered surface rather than about one resource, and both are driven
//! through the harness this suite owns.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devicefarm_devicefarm_20150623::state::{
    PROJECTS_PAGE_SIZE, PROJECT_QUOTA,
};
use service_com_amazonaws_devicefarm_devicefarm_20150623::EmulatedService;

/// The signing region most cases use; the create table varies it deliberately.
pub(crate) const REGION: Option<&str> = Some("us-west-2");

/// The region an unsigned request's resources land in, per `state::request_region`.
pub(crate) const DEFAULT_REGION: &str = "us-east-1";

/// One emulator: a shared engine, the Device Farm service, and the router that
/// dispatches to it — the same path `core/router` boots in production.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise handler behaviour, not SigV4 verification, so requests
        // are not signed for real; the `authorization` header is still the only place a
        // request carries its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// As [`Emulator::new`], with Amazon EC2 mounted beside this service on the SAME
    /// engine, and the in-process callback a suite drives EC2's own operations through.
    ///
    /// A project's `vpcConfig` names EC2's resources, so a suite covering it needs the
    /// owner of those resources answering beside this service — which is why that case
    /// reaches for this constructor rather than a harness of its own.
    pub(crate) fn with_ec2() -> (Self, ::smithy_server_runtime::EmbeddedEmulator) {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
        (Self { router }, callback)
    }

    /// As [`Emulator::new`], with AWS IAM mounted beside this service on the SAME engine,
    /// and the in-process callback a suite drives IAM's own operations through.
    ///
    /// A project's `executionRoleArn` names an IAM role whose session duration is IAM's to
    /// report, so a suite covering that judgement needs the OWNER of the role answering
    /// beside this service — which is why that case reaches for this constructor rather than
    /// a harness of its own.
    pub(crate) fn with_iam() -> (Self, ::smithy_server_runtime::EmbeddedEmulator) {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
        (Self { router }, callback)
    }

    /// As [`Emulator::new`], with Amazon S3 mounted beside this service on the SAME engine.
    ///
    /// An upload's content lives in an object of this emulator's own Amazon S3 — the
    /// locator `CreateUpload` publishes is a presigned Amazon S3 address — so the OWNER of
    /// that object has to be answering beside this service for the content round trip to be
    /// driven at all.
    pub(crate) fn with_object_store() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// Call `op` with `body`, signed for `region` (`None` sends it unsigned).
    pub(crate) async fn call(&self, op: &str, region: Option<&str>, body: &Value) -> (u16, Value) {
        let mut builder = ::http::Request::builder()
            .method("POST")
            .uri("/")
            // Every client addresses the emulator by host, and a handler that publishes a
            // URL on the endpoint the request arrived at reads it from here.
            .header("host", EMULATOR_HOST)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("DeviceFarm_20150623.{op}"));
        if let Some(region) = region {
            builder = builder.header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{region}/devicefarm/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            );
        }
        let request = builder
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the test body serializes"),
            ))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a project and return its stored `project` object.
    pub(crate) async fn create(&self, body: &Value) -> Value {
        let (status, response) = self.call("CreateProject", REGION, body).await;
        assert_eq!(status, 200, "CreateProject({body}) answered {status}: {response}");
        response["project"].clone()
    }

    /// Dispatch one request to a URL this emulator PUBLISHED, the way a client follows it:
    /// at the address the URL names, the method and body of its own choosing, no
    /// `X-Amz-Target`, and no credential of its own — which is how a presigned URL is
    /// followed, the signature it already carries being its whole credential.
    ///
    /// `declared` overrides the `Content-Length` the request states, so a case can state a
    /// length other than the one it sends; `None` states the body's own length.
    pub(crate) async fn request_url(
        &self,
        method: &str,
        url: &str,
        body: Vec<u8>,
        declared: Option<u64>,
    ) -> (u16, Vec<u8>) {
        let length = declared.unwrap_or(body.len() as u64);
        let request = ::http::Request::builder()
            .method(method)
            .uri(url)
            // The host the published URL names, which is the host its signature covers.
            .header("host", url_authority(url))
            .header("content-length", length.to_string())
            .header("content-type", "application/octet-stream")
            .body(Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// One request to the Amazon S3 mounted beside this service
    /// ([`Emulator::with_object_store`]), addressed path-style and scoped to `s3` so the
    /// router resolves it to the object store — what a suite asks when it wants the OWNER
    /// of an upload's content to answer for the object itself.
    pub(crate) async fn object_store(&self, method: &str, path: &str) -> u16 {
        let request = ::http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", EMULATOR_HOST)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/us-west-2/s3/aws4_request, \
                 SignedHeaders=host, Signature=abc",
            )
            .body(Bytes::new())
            .expect("the test request is well formed");
        self.router.dispatch(request).await.status().as_u16()
    }
}

/// The authority a published URL names, for the `Host` header a client sends when it
/// follows that URL.
fn url_authority(url: &str) -> String {
    url.split_once("://")
        .and_then(|(_scheme, rest)| rest.split('/').next())
        .unwrap_or_default()
        .to_string()
}

/// The endpoint every request in this crate's suites is addressed to, and therefore the
/// host a URL this emulator publishes carries.
pub(crate) const EMULATOR_HOST: &str = "devicefarm.us-west-2.emulator.test";

/// The wire error code of an awsJson1_1 error body (`__type`).
pub(crate) fn error_code(body: &Value) -> String {
    body["__type"].as_str().unwrap_or_default().to_string()
}

/// `n` distinct environment variables, for the list-size rows.
fn env_vars(n: usize) -> Value {
    Value::Array(
        (0..n)
            .map(|i| json!({ "name": format!("VAR_{i}"), "value": format!("value-{i}") }))
            .collect(),
    )
}

/// The `arn` of a returned resource object, as a `String`.
pub(crate) fn arn_of(resource: &Value) -> String {
    resource["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("resource carries no arn: {resource}"))
        .to_string()
}

/// The resource id a Device Farm ARN carries, which the ARN of a resource living inside a
/// project embeds ahead of its own id (`<type>:<project-id>/<resource-id>`).
pub(crate) fn resource_id(arn: &str) -> String {
    arn.split(':')
        .next_back()
        .unwrap_or_else(|| panic!("ARN carries no resource id: {arn}"))
        .to_string()
}

/// A Device Farm ARN this emulator never minted, of resource type `resource_type`.
///
/// The resource id has the FORM an ARN of that type carries: a resource that lives inside
/// a project embeds the owning project's id ahead of its own
/// (`<type>:<project-id>/<resource-id>`), while a project's id stands alone. An ARN whose
/// resource id is not of its type's form is a malformed ARN rather than one that resolves
/// to nothing, which is what [`crate::reference_checks`] covers.
pub(crate) fn foreign_arn(resource_type: &str) -> String {
    let id = if resource_type == "project" {
        "11111111-2222-3333-4444-555555555555".to_string()
    } else {
        "99999999-8888-7777-6666-555555555555/11111111-2222-3333-4444-555555555555".to_string()
    };
    format!(
        "arn:aws:devicefarm:us-west-2:{}:{resource_type}:{id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// CreateProject accepts every shape of input the model allows, mints an ARN in the
/// request's own region, defaults the job timeout to the model's documented 150, and
/// GetProject answers with the IDENTICAL stored project.
///
/// The rows differ along what the rule generalises over: which optional members are
/// present, the name's length at both modelled bounds, the environment-variable list's
/// size at both modelled bounds, and the region the request is signed for (including
/// none at all).
#[tokio::test]
async fn created_projects_are_persisted_and_read_back_identically() {
    let emu = Emulator::new();

    // (case, signing region, CreateProject input, expected defaultJobTimeoutMinutes)
    let cases: Vec<(String, Option<&str>, Value, i64)> = vec![
        (
            "only the required name; timeout defaults".to_string(),
            REGION,
            json!({ "name": "bootstrap-demo" }),
            150,
        ),
        (
            "explicit defaultJobTimeoutMinutes".to_string(),
            REGION,
            json!({ "name": "explicit-timeout", "defaultJobTimeoutMinutes": 30 }),
            30,
        ),
        (
            "empty name (modelled Name length minimum of 0)".to_string(),
            REGION,
            json!({ "name": "" }),
            150,
        ),
        (
            "256-character name (modelled Name length maximum)".to_string(),
            Some("eu-west-1"),
            json!({ "name": "p".repeat(256) }),
            150,
        ),
        (
            "one environment variable (modelled list minimum of 1)".to_string(),
            Some("ap-south-1"),
            json!({ "name": "one-env", "environmentVariables": env_vars(1) }),
            150,
        ),
        (
            "32 environment variables (modelled list maximum)".to_string(),
            REGION,
            json!({ "name": "many-env", "environmentVariables": env_vars(32) }),
            150,
        ),
        (
            "vpcConfig and executionRoleArn together".to_string(),
            REGION,
            json!({
                "name": "fully-configured",
                "defaultJobTimeoutMinutes": 600,
                "vpcConfig": {
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0", "subnet-0123456789abcdef1"],
                    "securityGroupIds": ["sg-0123456789abcdef0"]
                },
                "executionRoleArn": format!(
                    "arn:aws:iam::{}:role/DeviceFarmTestHost", engine::EMULATOR_ACCOUNT_ID
                )
            }),
            600,
        ),
        (
            "unsigned request: the ARN carries the default region".to_string(),
            None,
            json!({ "name": "unsigned-caller" }),
            150,
        ),
    ];

    for (case, region, input, expected_timeout) in &cases {
        let (status, response) = emu.call("CreateProject", *region, input).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateProject to answer 200, got {status:?} with {response}"
        );

        let project = response["project"].clone();
        let arn = arn_of(&project);
        let expected_prefix = format!(
            "arn:aws:devicefarm:{}:{}:project:",
            region.unwrap_or(DEFAULT_REGION),
            engine::EMULATOR_ACCOUNT_ID
        );
        assert!(
            arn.starts_with(&expected_prefix),
            "case {case:?}: expected an ARN starting {expected_prefix:?}, got {arn:?}"
        );
        assert!(
            arn.len() >= 32 && arn.len() <= 1011,
            "case {case:?}: expected the ARN within the modelled length 32..1011, got {:?}",
            arn.len()
        );
        assert_eq!(
            project["name"], input["name"],
            "case {case:?}: expected the stored name {:?}, got {:?}",
            input["name"], project["name"]
        );
        assert_eq!(
            project["defaultJobTimeoutMinutes"].as_i64(),
            Some(*expected_timeout),
            "case {case:?}: expected defaultJobTimeoutMinutes {expected_timeout:?}, got {:?}",
            project["defaultJobTimeoutMinutes"]
        );
        assert!(
            project["created"].as_f64().is_some_and(|secs| secs > 0.0),
            "case {case:?}: expected a created timestamp, got {:?}",
            project["created"]
        );
        for member in ["vpcConfig", "environmentVariables", "executionRoleArn"] {
            assert_eq!(
                project[member], input[member],
                "case {case:?}: expected {member} {:?}, got {:?}",
                input[member], project[member]
            );
        }

        // The round trip: GetProject reports the persisted record, byte for byte —
        // same ARN, same name, same created instant.
        let (status, response) = emu.call("GetProject", REGION, &json!({ "arn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetProject to answer 200, got {status:?} with {response}"
        );
        assert_eq!(
            response["project"], project,
            "case {case:?}: expected GetProject to return {project}, got {}",
            response["project"]
        );
    }

    // Every created project is listed, each ARN distinct.
    let (status, response) = emu.call("ListProjects", REGION, &json!({})).await;
    assert_eq!(status, 200, "ListProjects answered {status}: {response}");
    let listed: BTreeSet<String> = response["projects"]
        .as_array()
        .unwrap_or_else(|| panic!("ListProjects returned no projects array: {response}"))
        .iter()
        .map(arn_of)
        .collect();
    assert_eq!(
        listed.len(),
        cases.len(),
        "expected {} distinct listed projects, got {:?}",
        cases.len(),
        listed
    );
}

/// The `arn` filter selects exactly the named project, and never the others.
#[tokio::test]
async fn list_projects_filters_by_arn() {
    let emu = Emulator::new();
    let mut projects = Vec::new();
    for name in ["alpha", "beta", "gamma"] {
        projects.push(emu.create(&json!({ "name": name })).await);
    }

    for project in &projects {
        let arn = arn_of(project);
        let (status, response) = emu
            .call("ListProjects", REGION, &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {arn:?}: expected ListProjects to answer 200, got {status:?} with {response}"
        );
        assert_eq!(
            response["projects"],
            json!([project]),
            "case {arn:?}: expected exactly that project, got {}",
            response["projects"]
        );
        assert!(
            response["nextToken"].is_null(),
            "case {arn:?}: a single-project answer is not truncated, got nextToken {:?}",
            response["nextToken"]
        );
    }
}

/// ListProjects emits `nextToken` only on a truncated page, honours the token it handed
/// back, walks every stored project exactly once, and does so in ARN order.
#[tokio::test]
async fn list_projects_pages_through_every_project_and_resumes_from_its_token() {
    let emu = Emulator::new();

    // One more than a full page, so at least one page is truncated and the last is not.
    let total = PROJECTS_PAGE_SIZE + 3;
    let mut created = BTreeSet::new();
    for i in 0..total {
        let project = emu.create(&json!({ "name": format!("project-{i}") })).await;
        created.insert(arn_of(&project));
    }

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut request = json!({});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let (status, response) = emu.call("ListProjects", REGION, &request).await;
        assert_eq!(
            status, 200,
            "case page {pages}: expected 200, got {status:?} with {response}"
        );
        let page: Vec<String> = response["projects"]
            .as_array()
            .unwrap_or_else(|| panic!("page {pages} returned no projects array: {response}"))
            .iter()
            .map(arn_of)
            .collect();
        assert!(
            page.len() <= PROJECTS_PAGE_SIZE,
            "case page {pages}: expected at most {PROJECTS_PAGE_SIZE} projects, got {}",
            page.len()
        );
        seen.extend(page);
        pages += 1;
        token = response["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            pages <= total,
            "case page {pages}: pagination did not terminate after {pages} pages"
        );
    }

    assert_eq!(
        pages, 2,
        "expected {total} projects to span 2 pages of {PROJECTS_PAGE_SIZE}, got {pages}"
    );
    assert_eq!(
        seen.len(),
        total,
        "expected every project exactly once, got {} entries",
        seen.len()
    );
    assert_eq!(
        seen.iter().cloned().collect::<BTreeSet<_>>(),
        created,
        "expected the paged ARNs to be exactly the created ones, got {seen:?}"
    );
    let mut ordered = seen.clone();
    ordered.sort();
    assert_eq!(
        seen, ordered,
        "expected the pages in ARN order, got {seen:?}"
    );
}

/// UpdateProject writes the members the request carries and leaves every other stored
/// member — including the ARN and the creation instant — exactly as it was; the next
/// read shows the update.
#[tokio::test]
async fn update_project_changes_only_the_members_the_request_carries() {
    let emu = Emulator::new();
    let base = json!({
        "name": "base",
        "defaultJobTimeoutMinutes": 45,
        "environmentVariables": [{ "name": "E1", "value": "v1" }],
        "vpcConfig": {
            "vpcId": "vpc-0123456789abcdef0",
            "subnetIds": ["subnet-0123456789abcdef0"],
            "securityGroupIds": ["sg-0123456789abcdef0"]
        },
        "executionRoleArn": format!(
            "arn:aws:iam::{}:role/BaseRole", engine::EMULATOR_ACCOUNT_ID
        )
    });

    // Each row is the patch UpdateProject is called with; the expected answer is the
    // stored project with exactly those members overwritten.
    let patches: Vec<(&str, Value)> = vec![
        ("name only", json!({ "name": "renamed" })),
        ("name emptied to the modelled minimum length", json!({ "name": "" })),
        (
            "defaultJobTimeoutMinutes only",
            json!({ "defaultJobTimeoutMinutes": 600 }),
        ),
        (
            "environmentVariables replaced wholesale",
            json!({ "environmentVariables": env_vars(32) }),
        ),
        (
            "vpcConfig replaced",
            json!({ "vpcConfig": {
                "vpcId": "vpc-0fedcba9876543210",
                "subnetIds": ["subnet-0fedcba9876543210", "subnet-0fedcba9876543211"],
                "securityGroupIds": ["sg-0fedcba9876543210", "sg-0fedcba9876543211"]
            }}),
        ),
        (
            "executionRoleArn replaced",
            json!({ "executionRoleArn": format!(
                "arn:aws:iam::{}:role/OtherRole", engine::EMULATOR_ACCOUNT_ID
            )}),
        ),
        (
            "every member at once",
            json!({
                "name": "everything",
                "defaultJobTimeoutMinutes": 1,
                "environmentVariables": env_vars(2),
                "vpcConfig": {
                    "vpcId": "vpc-0aaaaaaaaaaaaaaaa",
                    "subnetIds": ["subnet-0aaaaaaaaaaaaaaaa"],
                    "securityGroupIds": ["sg-0aaaaaaaaaaaaaaaa"]
                },
                "executionRoleArn": format!(
                    "arn:aws:iam::{}:role/EveryRole", engine::EMULATOR_ACCOUNT_ID
                )
            }),
        ),
        ("no updatable member at all", json!({})),
    ];

    for (case, patch) in &patches {
        // A fresh project per row, so the rows cannot influence one another.
        let stored = emu.create(&base).await;
        let arn = arn_of(&stored);

        let mut expected = stored.clone();
        for (member, value) in patch
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the patch must be an object"))
        {
            expected[member.as_str()] = value.clone();
        }

        let mut request = patch.clone();
        request["arn"] = json!(arn);
        let (status, response) = emu.call("UpdateProject", REGION, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateProject to answer 200, got {status:?} with {response}"
        );
        assert_eq!(
            response["project"], expected,
            "case {case:?}: expected {expected}, got {}",
            response["project"]
        );

        let (status, response) = emu.call("GetProject", REGION, &json!({ "arn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetProject to answer 200, got {status:?} with {response}"
        );
        assert_eq!(
            response["project"], expected,
            "case {case:?}: expected the update to persist as {expected}, got {}",
            response["project"]
        );
    }
}

/// DeleteProject removes the record: the delete answers an empty success, a later read
/// is not found, the list no longer carries it, and the projects beside it are untouched.
#[tokio::test]
async fn delete_project_removes_it_from_every_later_read() {
    let emu = Emulator::new();
    let mut projects = Vec::new();
    for name in ["first", "second", "third"] {
        projects.push(emu.create(&json!({ "name": name })).await);
    }

    // Delete each in turn, checking the survivors after every step.
    for (index, project) in projects.iter().enumerate() {
        let arn = arn_of(project);
        let (status, response) = emu
            .call("DeleteProject", REGION, &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {arn:?}: expected DeleteProject to answer 200, got {status:?} with {response}"
        );
        assert_eq!(
            response,
            json!({}),
            "case {arn:?}: expected an empty DeleteProject body, got {response}"
        );

        let (status, response) = emu.call("GetProject", REGION, &json!({ "arn": arn })).await;
        assert_eq!(
            status, 400,
            "case {arn:?}: expected GetProject on a deleted project to answer 400, got \
             {status:?} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "NotFoundException",
            "case {arn:?}: expected NotFoundException, got {response}"
        );

        // Deleting it again is itself a not-found.
        let (status, response) = emu
            .call("DeleteProject", REGION, &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 400,
            "case {arn:?}: expected a repeated DeleteProject to answer 400, got {status:?} \
             with {response}"
        );
        assert_eq!(
            error_code(&response),
            "NotFoundException",
            "case {arn:?}: expected NotFoundException, got {response}"
        );

        let (status, response) = emu.call("ListProjects", REGION, &json!({})).await;
        assert_eq!(status, 200, "case {arn:?}: ListProjects answered {status}: {response}");
        let survivors: Vec<Value> = response["projects"]
            .as_array()
            .unwrap_or_else(|| panic!("ListProjects returned no projects array: {response}"))
            .clone();
        let expected: Vec<Value> = projects[index + 1..].to_vec();
        let expected_arns: BTreeSet<String> = expected.iter().map(arn_of).collect();
        let survivor_arns: BTreeSet<String> = survivors.iter().map(arn_of).collect();
        assert_eq!(
            survivor_arns, expected_arns,
            "case {arn:?}: expected the survivors {expected_arns:?}, got {survivor_arns:?}"
        );
        for survivor in &survivors {
            let original = expected
                .iter()
                .find(|p| arn_of(p) == arn_of(survivor))
                .unwrap_or_else(|| panic!("case {arn:?}: unexpected survivor {survivor}"));
            assert_eq!(
                survivor, original,
                "case {arn:?}: expected the survivor unchanged as {original}, got {survivor}"
            );
        }
    }
}

/// Every ARN-addressed Project operation answers the modelled Device Farm errors, with
/// the modelled HTTP 400, rather than a 501 or a generic framework failure:
/// `ArgumentException` for an ARN that does not name a project at all, and
/// `NotFoundException` for a project ARN no project has.
#[tokio::test]
async fn arn_addressed_operations_answer_the_modelled_device_farm_errors() {
    let emu = Emulator::new();
    // A live project, so a wrong ARN cannot be "not found" merely because the store is empty.
    emu.create(&json!({ "name": "bystander" })).await;

    // Device Farm ARNs the model's `^arn:aws:devicefarm:.+$` pattern accepts and that
    // therefore reach the handler, but which name no project.
    let not_a_project = [
        ("another resource type", foreign_arn("upload")),
        ("a run", foreign_arn("run")),
        ("a device pool", foreign_arn("devicepool")),
    ];
    let unknown_project = foreign_arn("project");

    for op in ["GetProject", "ListProjects", "UpdateProject", "DeleteProject"] {
        for (kind, arn) in &not_a_project {
            let (status, response) = emu.call(op, REGION, &json!({ "arn": arn })).await;
            assert_eq!(
                status, 400,
                "case {op} with {kind}: expected 400, got {status:?} with {response}"
            );
            assert_eq!(
                error_code(&response),
                "ArgumentException",
                "case {op} with {kind}: expected ArgumentException, got {response}"
            );
        }

        let (status, response) = emu
            .call(op, REGION, &json!({ "arn": unknown_project }))
            .await;
        assert_eq!(
            status, 400,
            "case {op} with an unknown project ARN: expected 400, got {status:?} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "NotFoundException",
            "case {op} with an unknown project ARN: expected NotFoundException, got {response}"
        );
    }
}

/// The store carries its own bound: `CreateProject` refuses with the modelled
/// `LimitExceededException` once the store holds `PROJECT_QUOTA` projects, and the bound
/// is on the store rather than on the number of calls — deleting one makes room again.
#[tokio::test]
async fn create_project_refuses_once_the_store_quota_is_reached() {
    let emu = Emulator::new();

    let mut first = None;
    for i in 0..PROJECT_QUOTA {
        let (status, response) = emu
            .call("CreateProject", REGION, &json!({ "name": format!("p-{i}") }))
            .await;
        assert_eq!(
            status, 200,
            "case project {i} of the quota {PROJECT_QUOTA}: expected 200, got {status:?} with \
             {response}"
        );
        if first.is_none() {
            first = Some(arn_of(&response["project"]));
        }
    }
    let first = first.unwrap_or_else(|| panic!("the quota must be at least one project"));

    // One past the bound.
    let (status, response) = emu
        .call("CreateProject", REGION, &json!({ "name": "one-too-many" }))
        .await;
    assert_eq!(
        status, 400,
        "case one past the quota of {PROJECT_QUOTA}: expected 400, got {status:?} with {response}"
    );
    assert_eq!(
        error_code(&response),
        "LimitExceededException",
        "case one past the quota of {PROJECT_QUOTA}: expected LimitExceededException, got \
         {response}"
    );

    // The refused call stored nothing, and the projects already stored are untouched.
    let (status, response) = emu
        .call("GetProject", REGION, &json!({ "arn": first }))
        .await;
    assert_eq!(
        status, 200,
        "case after the refusal: expected the stored projects to still be readable, got \
         {status:?} with {response}"
    );

    // The bound is on the store: releasing a record makes room for another.
    let (status, response) = emu
        .call("DeleteProject", REGION, &json!({ "arn": first }))
        .await;
    assert_eq!(
        status, 200,
        "case freeing a slot: expected DeleteProject to answer 200, got {status:?} with {response}"
    );
    let (status, response) = emu
        .call("CreateProject", REGION, &json!({ "name": "back-under-the-quota" }))
        .await;
    assert_eq!(
        status, 200,
        "case back under the quota: expected 200, got {status:?} with {response}"
    );
    // A released id is never handed out again: the replacement project gets a fresh ARN,
    // so a client holding the deleted one can never reach the new record.
    let replacement = arn_of(&response["project"]);
    assert_ne!(
        replacement, first,
        "case reusing a released slot: expected a fresh ARN, got the deleted {first:?}"
    );
    let (status, response) = emu
        .call("GetProject", REGION, &json!({ "arn": first }))
        .await;
    assert_eq!(
        status, 400,
        "case the deleted ARN after a replacement was created: expected 400, got {status:?} \
         with {response}"
    );
    assert_eq!(
        error_code(&response),
        "NotFoundException",
        "case the deleted ARN after a replacement was created: expected NotFoundException, got \
         {response}"
    );
}

/// The modelled constraints on CreateProject's members are refused at the boundary with
/// HTTP 400 — never answered, and never a 501 — while each published bound itself is
/// accepted.
#[tokio::test]
async fn create_project_refuses_input_outside_the_modelled_constraints() {
    let emu = Emulator::new();

    // Bounds from `smithy_query(query="operation", operation="CreateProject")`:
    // name len 0..256, environmentVariables len 1..32,
    // executionRoleArn len 20..2048 pattern ^arn:aws:iam::[0-9]{12}:role/.+$
    let refused: Vec<(&str, Value)> = vec![
        (
            "name one past the modelled maximum of 256",
            json!({ "name": "p".repeat(257) }),
        ),
        (
            "environmentVariables one below the modelled minimum of 1",
            json!({ "name": "x", "environmentVariables": env_vars(0) }),
        ),
        (
            "environmentVariables one past the modelled maximum of 32",
            json!({ "name": "x", "environmentVariables": env_vars(33) }),
        ),
        (
            "executionRoleArn outside the modelled role-ARN pattern",
            json!({ "name": "x", "executionRoleArn": "arn:aws:iam::000000000000:user/not-a-role" }),
        ),
        ("the required name absent", json!({})),
    ];

    for (case, body) in &refused {
        let (status, response) = emu.call("CreateProject", REGION, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
        );
    }

    let accepted: Vec<(&str, Value)> = vec![
        (
            "name at the modelled minimum length of 0",
            json!({ "name": "" }),
        ),
        (
            "name at the modelled maximum length of 256",
            json!({ "name": "p".repeat(256) }),
        ),
        (
            "environmentVariables at the modelled minimum of 1",
            json!({ "name": "x", "environmentVariables": env_vars(1) }),
        ),
        (
            "environmentVariables at the modelled maximum of 32",
            json!({ "name": "x", "environmentVariables": env_vars(32) }),
        ),
    ];

    for (case, body) in &accepted {
        let (status, response) = emu.call("CreateProject", REGION, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the modelled bound to be accepted, got {status:?} with \
             {response}"
        );
    }
}

/// A pagination token `ListProjects` never issued is refused as a bad argument rather
/// than answered from an arbitrary point in the store; a token it did issue is a project
/// ARN and resumes from where that ARN sorts, even once that project is deleted.
#[tokio::test]
async fn list_projects_refuses_a_token_it_never_issued() {
    let emu = Emulator::new();
    let mut arns: Vec<String> = Vec::new();
    for i in 0..3 {
        arns.push(arn_of(&emu.create(&json!({ "name": format!("p-{i}") })).await));
    }
    arns.sort();

    // The rows differ along the FORM of the token. The model constrains
    // `PaginationToken` to length 4..1024, so every row is at least four characters and
    // therefore reaches the handler rather than the framework's length check.
    let refused: Vec<(&str, String)> = vec![
        ("not an ARN at all", "page-2".to_string()),
        ("another Device Farm resource type", foreign_arn("upload")),
        (
            "a project ARN with an empty resource id",
            format!(
                "arn:aws:devicefarm:us-west-2:{}:project:",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "another service's ARN",
            format!("arn:aws:iam::{}:role/SomeRole", engine::EMULATOR_ACCOUNT_ID),
        ),
        ("an opaque base64-looking token", "eyJhIjoxfQ==".to_string()),
    ];

    for (case, token) in &refused {
        let (status, response) = emu
            .call("ListProjects", REGION, &json!({ "nextToken": token }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status:?} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ArgumentException",
            "case {case:?}: expected ArgumentException, got {response}"
        );
    }

    // A token this operation issues is a project ARN: it resumes from that ARN.
    let (status, response) = emu
        .call("ListProjects", REGION, &json!({ "nextToken": arns[1] }))
        .await;
    assert_eq!(
        status, 200,
        "case a token ListProjects issued: expected 200, got {status:?} with {response}"
    );
    let listed: Vec<String> = response["projects"]
        .as_array()
        .unwrap_or_else(|| panic!("ListProjects returned no projects array: {response}"))
        .iter()
        .map(arn_of)
        .collect();
    assert_eq!(
        listed,
        arns[1..].to_vec(),
        "case a token ListProjects issued: expected the page {:?}, got {listed:?}",
        &arns[1..]
    );

    // The token names an ARN, not a live record: once that project is deleted the same
    // token still resumes, from where its ARN sorts.
    let (status, response) = emu
        .call("DeleteProject", REGION, &json!({ "arn": arns[1] }))
        .await;
    assert_eq!(
        status, 200,
        "case freeing the token's project: expected 200, got {status:?} with {response}"
    );
    let (status, response) = emu
        .call("ListProjects", REGION, &json!({ "nextToken": arns[1] }))
        .await;
    assert_eq!(
        status, 200,
        "case a token naming a deleted project: expected 200, got {status:?} with {response}"
    );
    let listed: Vec<String> = response["projects"]
        .as_array()
        .unwrap_or_else(|| panic!("ListProjects returned no projects array: {response}"))
        .iter()
        .map(arn_of)
        .collect();
    assert_eq!(
        listed,
        arns[2..].to_vec(),
        "case a token naming a deleted project: expected the page {:?}, got {listed:?}",
        &arns[2..]
    );
}

/// The lengths of the five hyphen-separated hexadecimal groups a GUID is written in,
/// `8-4-4-4-12`.
///
/// Device Farm names every resource it mints by a GUID in that form — the form its own ARN
/// documentation examples are written in — and that id is the handle a client hands back to
/// every later call, so it has to be a token a client can persist, index and re-parse as
/// the GUID it is. Spelled out here as a literal: this suite is what pins the form, so it
/// may not ask the implementation what it is.
const GUID_GROUP_LENGTHS: [usize; 5] = [8, 4, 4, 4, 12];

/// Whether `text` is one GUID: five hyphen-separated groups of LOWERCASE hexadecimal with
/// the lengths [`GUID_GROUP_LENGTHS`] names, and nothing besides.
fn is_guid(text: &str) -> bool {
    let mut groups = text.split('-');
    GUID_GROUP_LENGTHS.iter().all(|length| {
        groups.next().is_some_and(|group| {
            group.len() == *length
                && group
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
    }) && groups.next().is_none()
}

/// Every resource id this service mints is a GUID, distinct per resource, and a resource
/// that lives inside a project carries its project's id ahead of its own.
///
/// The rows span the resource types the service mints — the one top-level type and all
/// three project-scoped ones — because the id's form belongs to the service rather than to
/// any one operation; each row is minted twice, so the ids are asserted distinct as well as
/// well formed, and each minted resource is read back through its own reader to prove the
/// ARN the create reported is the one the store holds.
#[tokio::test]
async fn minted_resource_ids_are_guids_distinct_per_resource() {
    let emu = Emulator::new();

    // The project every project-scoped row below is minted in. Its own id is a GUID too:
    // a child's ARN embeds it, so the whole ARN is only well formed if this one is.
    let owner = emu.create(&json!({ "name": "minted-identity" })).await;
    let owner_arn = arn_of(&owner);
    let owner_id = resource_id(&owner_arn);
    assert!(
        is_guid(&owner_id),
        "case the owning project: expected a GUID resource id, got {owner_id:?}"
    );

    // (case, resource type as the ARN spells it, minting operation, input, the output
    // member the resource arrives in, its reader, whether the id embeds the project's)
    let cases: Vec<(&str, &str, &str, Value, &str, &str, bool)> = vec![
        (
            "a project",
            "project",
            "CreateProject",
            json!({ "name": "minted-{index}" }),
            "project",
            "GetProject",
            false,
        ),
        (
            "a device pool",
            "devicepool",
            "CreateDevicePool",
            json!({
                "projectArn": owner_arn,
                "name": "minted-{index}",
                "rules": [{ "attribute": "PLATFORM", "operator": "EQUALS", "value": "\"ANDROID\"" }]
            }),
            "devicePool",
            "GetDevicePool",
            true,
        ),
        (
            "a network profile",
            "networkprofile",
            "CreateNetworkProfile",
            json!({ "projectArn": owner_arn, "name": "minted-{index}" }),
            "networkProfile",
            "GetNetworkProfile",
            true,
        ),
        (
            "an upload",
            "upload",
            "CreateUpload",
            json!({ "projectArn": owner_arn, "name": "minted-{index}.apk", "type": "ANDROID_APP" }),
            "upload",
            "GetUpload",
            true,
        ),
    ];

    let mut minted: BTreeSet<String> = BTreeSet::new();
    let mut mints = 0_usize;
    for (case, resource_type, operation, input, member, reader, scoped) in &cases {
        // Twice per row: two resources of one type share no id, whatever else they share.
        // `{index}` in a row's name is what tells the two apart; an upload's name has to
        // keep its documented extension last, so the index goes where the row puts it.
        for index in 0..2 {
            let mut body = input.clone();
            body["name"] = json!(input["name"]
                .as_str()
                .unwrap_or_default()
                .replace("{index}", &index.to_string()));
            let (status, response) = emu.call(operation, REGION, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?} #{index}: expected {operation} to answer 200, got {status:?} with \
                 {response}"
            );

            let resource = response[*member].clone();
            let arn = arn_of(&resource);
            let expected_prefix = format!(
                "arn:aws:devicefarm:{}:{}:{resource_type}:",
                REGION.unwrap_or(DEFAULT_REGION),
                engine::EMULATOR_ACCOUNT_ID
            );
            assert!(
                arn.starts_with(&expected_prefix),
                "case {case:?} #{index}: expected an ARN starting {expected_prefix:?}, got {arn:?}"
            );

            let id = resource_id(&arn);
            let own_id = if *scoped {
                let mut segments = id.split('/');
                let project_id = segments.next().unwrap_or_default().to_string();
                let own = segments.next().unwrap_or_default().to_string();
                assert_eq!(
                    segments.next(), None,
                    "case {case:?} #{index}: expected the id as <project-id>/<own-id>, got {id:?}"
                );
                assert_eq!(
                    project_id, owner_id,
                    "case {case:?} #{index}: expected the owning project's id {owner_id:?} ahead \
                     of the resource's own, got {project_id:?}"
                );
                own
            } else {
                id.clone()
            };
            assert!(
                is_guid(&own_id),
                "case {case:?} #{index}: expected a GUID resource id, got {own_id:?}"
            );
            minted.insert(own_id);
            mints += 1;

            // The round trip: the ARN the create reported names the stored resource.
            let (status, response) = emu.call(reader, REGION, &json!({ "arn": arn })).await;
            assert_eq!(
                status, 200,
                "case {case:?} #{index}: expected {reader} to answer 200, got {status:?} with \
                 {response}"
            );
            assert_eq!(
                response[*member], resource,
                "case {case:?} #{index}: expected {reader} to return {resource}, got {}",
                response[*member]
            );
        }
    }

    assert_eq!(
        minted.len(),
        mints,
        "case every minted id: expected {mints} distinct ids, got {minted:?}"
    );
}

/// The most fractional digits an epoch-seconds timestamp carries: Device Farm speaks
/// awsJson1_1 and none of its `DateTime` members declares a `@timestampFormat`, so every
/// one of them goes on the wire as an epoch-seconds JSON number, and the finest resolution
/// AWS reports there is the millisecond.
const MAX_TIMESTAMP_FRACTIONAL_DIGITS: usize = 3;

/// How far from a whole millisecond an epoch-seconds number may land. A 64-bit float
/// resolves a millisecond at epoch-second magnitude far more finely than this, so a value
/// outside the slack carries sub-millisecond precision of its own rather than rounding from
/// the serializer.
const WHOLE_MILLISECOND_SLACK: f64 = 1e-3;

/// Every timestamp this service mints is reported at millisecond resolution, by each
/// operation that reports it.
///
/// The rows span the two record types that carry a minted instant and every reader of each
/// — the create's own answer, the single-resource read and the list — because the instant
/// comes from one helper the whole service mints through, so the resolution is the
/// service's and not any one operation's.
#[tokio::test]
async fn minted_timestamps_are_reported_at_millisecond_resolution() {
    let emu = Emulator::new();

    let project = emu.create(&json!({ "name": "minted-timestamps" })).await;
    let project_arn = arn_of(&project);
    let (status, response) = emu
        .call(
            "CreateUpload",
            REGION,
            &json!({
                "projectArn": project_arn,
                "name": "minted-timestamps.apk",
                "type": "ANDROID_APP"
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the upload under test: expected CreateUpload to answer 200, got {status:?} with \
         {response}"
    );
    let upload = response["upload"].clone();
    let upload_arn = arn_of(&upload);

    // (case, the reported timestamp, the instant it has to agree with)
    let mut reported: Vec<(String, Value, Value)> = vec![
        (
            "CreateProject project.created".to_string(),
            project["created"].clone(),
            project["created"].clone(),
        ),
        (
            "CreateUpload upload.created".to_string(),
            upload["created"].clone(),
            upload["created"].clone(),
        ),
    ];

    // (case, reader, input, the member the single record arrives in, the instant every
    // reported value has to agree with)
    let single_readers: Vec<(&str, &str, Value, &str, Value)> = vec![
        (
            "GetProject project.created",
            "GetProject",
            json!({ "arn": project_arn }),
            "project",
            project["created"].clone(),
        ),
        (
            "GetUpload upload.created",
            "GetUpload",
            json!({ "arn": upload_arn }),
            "upload",
            upload["created"].clone(),
        ),
    ];
    for (case, reader, input, member, expected) in &single_readers {
        let (status, response) = emu.call(reader, REGION, input).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {reader} to answer 200, got {status:?} with {response}"
        );
        reported.push((
            (*case).to_string(),
            response[*member]["created"].clone(),
            expected.clone(),
        ));
    }

    // (case, reader, input, the list the records arrive in, the instant every reported
    // value has to agree with)
    let list_readers: Vec<(&str, &str, Value, &str, Value)> = vec![
        (
            "ListProjects project.created",
            "ListProjects",
            json!({}),
            "projects",
            project["created"].clone(),
        ),
        (
            "ListUploads upload.created",
            "ListUploads",
            json!({ "arn": project_arn }),
            "uploads",
            upload["created"].clone(),
        ),
    ];
    for (case, reader, input, list, expected) in &list_readers {
        let (status, response) = emu.call(reader, REGION, input).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {reader} to answer 200, got {status:?} with {response}"
        );
        let records = response[*list]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: {reader} returned no list: {response}"))
            .clone();
        assert!(
            !records.is_empty(),
            "case {case:?}: expected {reader} to report the record under test, got {response}"
        );
        for record in &records {
            reported.push((
                (*case).to_string(),
                record["created"].clone(),
                expected.clone(),
            ));
        }
    }

    for (case, value, expected) in &reported {
        let secs = value.as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: expected an epoch-seconds number, got {value}")
        });
        assert!(
            secs > 0.0,
            "case {case:?}: expected an instant after the epoch, got {value}"
        );
        let rendered = value.to_string();
        let fractional_digits = rendered.split_once('.').map_or(0, |(_, part)| part.len());
        assert!(
            fractional_digits <= MAX_TIMESTAMP_FRACTIONAL_DIGITS,
            "case {case:?}: expected at most {MAX_TIMESTAMP_FRACTIONAL_DIGITS} fractional \
             digits, got {rendered} with {fractional_digits}"
        );
        let millis = secs * 1000.0;
        assert!(
            (millis - millis.round()).abs() < WHOLE_MILLISECOND_SLACK,
            "case {case:?}: expected a whole number of milliseconds, got {rendered}"
        );
        // The instant is stored once: every reader reports the SAME value, so the
        // resolution is the record's and not each response's own rounding.
        assert_eq!(
            value, expected,
            "case {case:?}: expected the stored instant {expected}, got {value}"
        );
    }
}

/// Every operation this service's model binds, from
/// `smithy_query(query="list_operations")` on
/// `services/service-com-amazonaws-devicefarm-devicefarm-20150623/smithy-model/com-amazonaws-devicefarm-devicefarm-20150623.json`.
///
/// The census is the subject of the suite below, so it is written out here rather than asked
/// of the implementation: an operation that leaves the model is a row that has to be removed
/// from this list, and one that joins it is a row that has to be added.
const OPERATIONS: [&str; 77] = [
    "CreateDevicePool",
    "CreateInstanceProfile",
    "CreateNetworkProfile",
    "CreateProject",
    "CreateRemoteAccessSession",
    "CreateTestGridProject",
    "CreateTestGridUrl",
    "CreateUpload",
    "CreateVPCEConfiguration",
    "DeleteDevicePool",
    "DeleteInstanceProfile",
    "DeleteNetworkProfile",
    "DeleteProject",
    "DeleteRemoteAccessSession",
    "DeleteRun",
    "DeleteTestGridProject",
    "DeleteUpload",
    "DeleteVPCEConfiguration",
    "GetAccountSettings",
    "GetDevice",
    "GetDeviceInstance",
    "GetDevicePool",
    "GetDevicePoolCompatibility",
    "GetInstanceProfile",
    "GetJob",
    "GetNetworkProfile",
    "GetOfferingStatus",
    "GetProject",
    "GetRemoteAccessSession",
    "GetRun",
    "GetSuite",
    "GetTest",
    "GetTestGridProject",
    "GetTestGridSession",
    "GetUpload",
    "GetVPCEConfiguration",
    "InstallToRemoteAccessSession",
    "ListArtifacts",
    "ListDeviceInstances",
    "ListDevicePools",
    "ListDevices",
    "ListInstanceProfiles",
    "ListJobs",
    "ListNetworkProfiles",
    "ListOfferingPromotions",
    "ListOfferingTransactions",
    "ListOfferings",
    "ListProjects",
    "ListRemoteAccessSessions",
    "ListRuns",
    "ListSamples",
    "ListSuites",
    "ListTagsForResource",
    "ListTestGridProjects",
    "ListTestGridSessionActions",
    "ListTestGridSessionArtifacts",
    "ListTestGridSessions",
    "ListTests",
    "ListUniqueProblems",
    "ListUploads",
    "ListVPCEConfigurations",
    "PurchaseOffering",
    "RenewOffering",
    "ScheduleRun",
    "StopJob",
    "StopRemoteAccessSession",
    "StopRun",
    "TagResource",
    "UntagResource",
    "UpdateDeviceInstance",
    "UpdateDevicePool",
    "UpdateInstanceProfile",
    "UpdateNetworkProfile",
    "UpdateProject",
    "UpdateTestGridProject",
    "UpdateUpload",
    "UpdateVPCEConfiguration",
];

/// The ROUTER's own refusals, which belong to no service's model: no row of the census below
/// may be answered with one.
const ROUTER_REFUSALS: [&str; 2] = ["AmbiguousService", "UnknownService"];

/// The wire error code of the scaffold's "generated but not written yet" signal.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// RULE: a service's wire surface is the one its OWN Smithy model declares, so every
/// operation that model binds is answered by THIS service — its modelled success, its modelled
/// error with that error's status and code, or the scaffold's `501` `NotImplemented` for an
/// operation nobody has written yet — and never by a router-level refusal (`UnknownService`,
/// `AmbiguousService`) or the framework's unknown-operation `404`, neither of which is a shape
/// of any model.
///
/// The crate renders that surface from the model file it ships, so the surface is exactly what
/// re-rendering the crate from a refreshed model can break: an operation the refresh renames
/// or drops stops being answered at all, and the service's whole census is the only way to see
/// it. Each row's input is EMPTY, so what each operation answers is its own: a success for one
/// whose input needs nothing, its refusal of the missing members otherwise, or the scaffold's
/// 501.
#[tokio::test]
async fn every_operation_the_model_binds_is_answered_by_this_service() {
    let emu = Emulator::new();

    for operation in OPERATIONS {
        let (status, body) = emu.call(operation, REGION, &json!({})).await;
        // An awsJson error code may be namespaced (`com.amazonaws.devicefarm#Argument…`); the
        // code a client matches on is the last segment.
        let reported = error_code(&body);
        let code = reported.rsplit(['#', '/']).next().unwrap_or_default();
        assert!(
            !ROUTER_REFUSALS.contains(&code),
            "case {operation:?}: expected this service's own answer, got the router's {code:?} \
             with HTTP {status} and {body}"
        );
        assert_ne!(
            status, 404,
            "case {operation:?}: expected the target to resolve to this service, got HTTP 404 \
             with {body}"
        );
        assert!(
            matches!(status, 200 | 400 | 501),
            "case {operation:?}: expected a modelled success, a modelled refusal or the \
             scaffold's 501, got HTTP {status} with {body}"
        );
    }
}

/// RULE: every operation that reports a `RemoteAccessSession` answers the scaffold's 501 to a
/// WELL-FORMED request and carries no session, because this emulator opens no remote access
/// session and serves no endpoint for one — a scaffolded operation says so rather than
/// answering an empty success a client cannot tell from a session that was really opened.
///
/// `RemoteAccessSession` is the shape the model refresh changed: its single `endpoint` is
/// deprecated in favour of an `endpoints` structure naming the endpoint a client views the
/// device through and the one a WebDriver client drives it through.
///
/// Each row is well formed: every required member is present and every ARN has the modelled
/// form, so the answer is the handler's own and not the boundary validator's.
#[tokio::test]
async fn remote_access_session_operations_answer_the_scaffold_501() {
    let emu = Emulator::new();

    // The owning project really exists, so no row is answered 501 for want of a project.
    let project_arn = arn_of(&emu.create(&json!({ "name": "remote-access-owner" })).await);
    let session_arn = foreign_arn("session");
    let device_arn = foreign_arn("device");
    let upload_arn = foreign_arn("upload");

    // (case, operation, well-formed input)
    let rows: [(&str, &str, Value); 6] = [
        (
            "opening a session on a device of an existing project",
            "CreateRemoteAccessSession",
            json!({ "projectArn": project_arn, "deviceArn": device_arn }),
        ),
        (
            "reading one session",
            "GetRemoteAccessSession",
            json!({ "arn": session_arn }),
        ),
        (
            "listing the sessions of a project",
            "ListRemoteAccessSessions",
            json!({ "arn": project_arn }),
        ),
        (
            "stopping one session",
            "StopRemoteAccessSession",
            json!({ "arn": session_arn }),
        ),
        (
            "installing an app into one session",
            "InstallToRemoteAccessSession",
            json!({ "remoteAccessSessionArn": session_arn, "appArn": upload_arn }),
        ),
        (
            "releasing one session",
            "DeleteRemoteAccessSession",
            json!({ "arn": session_arn }),
        ),
    ];

    for (case, operation, input) in &rows {
        let (status, body) = emu.call(operation, REGION, input).await;
        assert_eq!(
            status, 501,
            "case {case:?} ({operation}): expected the scaffold's 501, got HTTP {status} with \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            NOT_IMPLEMENTED,
            "case {case:?} ({operation}): expected the error code {NOT_IMPLEMENTED}, got {body}"
        );
        for member in ["remoteAccessSession", "remoteAccessSessions", "appUpload"] {
            assert!(
                body.get(member).is_none(),
                "case {case:?} ({operation}): expected no {member} in a refusal, got {body}"
            );
        }
    }

    // The refused calls wrote nothing a later caller can see: the project they named is
    // still read back, and the listing is still the scaffold's refusal.
    let (status, body) = emu
        .call("GetProject", REGION, &json!({ "arn": project_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case the owning project after six refusals: expected 200, got HTTP {status} with \
         {body}"
    );
    let (status, body) = emu
        .call(
            "ListRemoteAccessSessions",
            REGION,
            &json!({ "arn": project_arn }),
        )
        .await;
    assert_eq!(
        status, 501,
        "case listing after six refusals: expected the scaffold's 501, got HTTP {status} with \
         {body}"
    );
}

// ---------------------------------------------------------------------------------------
// The TAGS a Device Farm resource carries: `TagResource`, `UntagResource` and
// `ListTagsForResource`, over every resource type this service holds.
// ---------------------------------------------------------------------------------------

/// The most tags one Device Farm resource carries.
///
/// The bound `TooManyTagsException` documents: "The list of tags on the repository is over
/// the limit. The maximum number of tags that can be applied to a repository is 50"
/// (`smithy_query(query="shape",shape="TooManyTagsException")`). Spelled out here as a
/// literal: these suites are what pin the bound, so they may not ask the implementation
/// what it is.
const MAX_TAGS: usize = 50;

/// The longest key a tag may carry, from `smithy_query(query="shape",shape="Tag")`:
/// `Tag$Key` is `@length` min 1 max 128.
const MAX_TAG_KEY_LENGTH: usize = 128;

/// The longest value a tag may carry, from the same shape: `Tag$Value` is `@length` min 0
/// max 256.
const MAX_TAG_VALUE_LENGTH: usize = 256;

/// The `Tags` list a tagging request carries, as the model spells a tag's two members
/// (`Key` and `Value`).
fn tag_list(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// `(key, value)` pairs from borrowed text, for a table row's expectation.
fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Call `TagResource` for `arn` with `pairs`.
async fn tag_resource(emu: &Emulator, arn: &str, pairs: &[(String, String)]) -> (u16, Value) {
    emu.call(
        "TagResource",
        REGION,
        &json!({ "ResourceARN": arn, "Tags": tag_list(pairs) }),
    )
    .await
}

/// Call `UntagResource` for `arn`, naming `keys`.
async fn untag_resource(emu: &Emulator, arn: &str, keys: &[&str]) -> (u16, Value) {
    emu.call(
        "UntagResource",
        REGION,
        &json!({ "ResourceARN": arn, "TagKeys": keys }),
    )
    .await
}

/// The tags `ListTagsForResource` reports for `arn`, in the order it reported them.
async fn reported_tags(emu: &Emulator, case: &str, arn: &str) -> Vec<(String, String)> {
    let (status, body) = emu
        .call("ListTagsForResource", REGION, &json!({ "ResourceARN": arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got HTTP {status} with \
         {body}"
    );
    body["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListTagsForResource reported no Tags: {body}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every kind of resource this emulator holds that a tagging call can address: the resource
/// type its ARN carries, and the ARN itself.
///
/// `TagResource$resourceARN` documents the kinds Device Farm tags — "PROJECT,
/// TESTGRID_PROJECT, RUN, NETWORK_PROFILE, INSTANCE_PROFILE, DEVICE_INSTANCE, SESSION,
/// DEVICE_POOL, DEVICE, and VPCE_CONFIGURATION" — and these four are the ones this emulator
/// mints or publishes today, three of them records it created and one a device of the fleet
/// it publishes.
async fn taggable_resources(emu: &Emulator) -> Vec<(&'static str, String)> {
    let project = arn_of(&emu.create(&json!({ "name": "tagged-project" })).await);

    let (status, body) = emu
        .call(
            "CreateNetworkProfile",
            REGION,
            &json!({ "projectArn": project, "name": "tagged-profile" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the network profile a tag row addresses: expected 200, got HTTP {status} with {body}"
    );
    let profile = arn_of(&body["networkProfile"]);

    let (status, body) = emu
        .call(
            "CreateDevicePool",
            REGION,
            &json!({ "projectArn": project, "name": "tagged-pool", "rules": [] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the device pool a tag row addresses: expected 200, got HTTP {status} with {body}"
    );
    let pool = arn_of(&body["devicePool"]);

    let (status, body) = emu.call("ListDevices", REGION, &json!({})).await;
    assert_eq!(
        status, 200,
        "the fleet a tag row addresses: expected 200, got HTTP {status} with {body}"
    );
    let device = arn_of(&body["devices"][0]);

    vec![
        ("project", project),
        ("networkprofile", profile),
        ("devicepool", pool),
        ("device", device),
    ]
}

/// One tag write of the table below: the case it names, the `Tags` the request carries, and
/// the set the resource holds once the write has been applied.
type TagWriteRow<'s> = (&'s str, Vec<(String, String)>, Vec<(String, String)>);

/// RULE: a tag is a KEY carrying one value on the resource its ARN names, so a tag write
/// merges with the keys the resource already holds — a key the request repeats takes its
/// last value, a key the resource already carries is replaced, and every other key it
/// carries is left as it was — a removal takes only the keys it names, and a read reports
/// one tag per key in key order. Tagging one resource changes no other resource's tags.
///
/// The rows differ along what the rule generalises over: which resource type is addressed
/// (every kind this service holds, minted records and a published device alike), how many
/// tags one request carries (none, one, several), the order the keys arrive in, whether a
/// key is written twice in one list, and the value at both ends of the modelled lengths.
#[tokio::test]
async fn tags_written_on_a_resource_merge_by_key_and_read_back_in_key_order() {
    let emu = Emulator::new();
    let resources = taggable_resources(&emu).await;

    // (case, the tags one request carries, the set the resource holds afterwards)
    let writes: Vec<TagWriteRow<'_>> = vec![
        (
            "an empty list, which the modelled minimum admits: nothing changes",
            Vec::new(),
            Vec::new(),
        ),
        (
            "two keys, arriving out of key order",
            pairs(&[("owner", "mobile-team"), ("env", "prod")]),
            pairs(&[("env", "prod"), ("owner", "mobile-team")]),
        ),
        (
            "one of those keys rewritten, and one new key beside it",
            pairs(&[("env", "staging"), ("cost-centre", "4711")]),
            pairs(&[
                ("cost-centre", "4711"),
                ("env", "staging"),
                ("owner", "mobile-team"),
            ]),
        ),
        (
            "one key twice in the SAME list: the last value it carries wins",
            pairs(&[("env", "ignored"), ("env", "canary")]),
            pairs(&[
                ("cost-centre", "4711"),
                ("env", "canary"),
                ("owner", "mobile-team"),
            ]),
        ),
        (
            "a key at the modelled maximum length, and an empty value, which the modelled \
             minimum admits",
            vec![("k".repeat(MAX_TAG_KEY_LENGTH), String::new())],
            {
                let mut expected = pairs(&[
                    ("cost-centre", "4711"),
                    ("env", "canary"),
                    ("owner", "mobile-team"),
                ]);
                expected.push(("k".repeat(MAX_TAG_KEY_LENGTH), String::new()));
                expected.sort();
                expected
            },
        ),
        (
            "a value at the modelled maximum length",
            vec![("note".to_string(), "v".repeat(MAX_TAG_VALUE_LENGTH))],
            {
                let mut expected = pairs(&[
                    ("cost-centre", "4711"),
                    ("env", "canary"),
                ]);
                expected.push(("k".repeat(MAX_TAG_KEY_LENGTH), String::new()));
                expected.push(("note".to_string(), "v".repeat(MAX_TAG_VALUE_LENGTH)));
                expected.push(("owner".to_string(), "mobile-team".to_string()));
                expected.sort();
                expected
            },
        ),
    ];

    for (resource_type, arn) in &resources {
        let empty = reported_tags(&emu, &format!("{resource_type} before any tag"), arn).await;
        assert!(
            empty.is_empty(),
            "case {resource_type:?} before any tag: expected no tags, got {empty:?}"
        );

        for (write, submitted, held) in &writes {
            let case = format!("{resource_type}: {write}");
            let (status, body) = tag_resource(&emu, arn, submitted).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected TagResource to answer 200, got HTTP {status} with \
                 {body}"
            );

            let reported = reported_tags(&emu, &case, arn).await;
            assert_eq!(
                &reported, held,
                "case {case:?}: expected the resource to hold {held:?}, got {reported:?}"
            );
        }

        // A removal takes the keys it names and nothing else: one key the resource holds,
        // beside one it never held.
        let case = format!("{resource_type}: removing one held key and one it never held");
        let (status, body) = untag_resource(&emu, arn, &["env", "never-written"]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UntagResource to answer 200, got HTTP {status} with {body}"
        );
        let reported = reported_tags(&emu, &case, arn).await;
        let mut expected = pairs(&[("cost-centre", "4711"), ("owner", "mobile-team")]);
        expected.push(("k".repeat(MAX_TAG_KEY_LENGTH), String::new()));
        expected.push(("note".to_string(), "v".repeat(MAX_TAG_VALUE_LENGTH)));
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the resource to hold {expected:?}, got {reported:?}"
        );
    }

    // Each resource carries its OWN set: a key written on one is not reported by another,
    // so one more write on the first resource leaves the rest exactly as they were.
    let (first_type, first_arn) = &resources[0];
    let (status, body) = tag_resource(
        &emu,
        first_arn,
        &pairs(&[("only-on-the-first", "yes")]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a key written on {first_type:?} alone: expected 200, got HTTP {status} with {body}"
    );
    for (resource_type, arn) in &resources {
        let case = format!("{resource_type} after a key was written on {first_type} alone");
        let reported = reported_tags(&emu, &case, arn).await;
        let carries = reported
            .iter()
            .any(|(key, _)| key == "only-on-the-first");
        assert_eq!(
            carries,
            resource_type == first_type,
            "case {case:?}: expected the key to be carried only by {first_type:?}, got \
             {reported:?}"
        );
    }

    // Removing every key a resource holds leaves it reporting none, which is the answer a
    // resource that was never tagged gives.
    let (resource_type, arn) = &resources[0];
    let held: Vec<String> = reported_tags(&emu, resource_type, arn)
        .await
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let keys: Vec<&str> = held.iter().map(String::as_str).collect();
    let (status, body) = untag_resource(&emu, arn, &keys).await;
    assert_eq!(
        status, 200,
        "case {resource_type:?}: removing every key: expected 200, got HTTP {status} with {body}"
    );
    let reported = reported_tags(&emu, resource_type, arn).await;
    assert!(
        reported.is_empty(),
        "case {resource_type:?} with every key removed: expected no tags, got {reported:?}"
    );
}

/// RULE: a resource carries at most the `MAX_TAGS` tags `TooManyTagsException` documents,
/// counted by KEY over the set the write would leave — so rewriting a key the resource
/// already holds always has room, and a write that would take it past the bound is refused
/// IN FULL with HTTP 400 `TooManyTagsException` naming the resource, storing none of the
/// tags it carried.
///
/// The rows differ along what the rule generalises over: which resource type is addressed,
/// whether the bound is reached in one request or across several, whether the request
/// rewrites keys already held or adds new ones, and the bound itself against one past it.
#[tokio::test]
async fn a_tag_write_past_the_documented_bound_is_refused_and_stores_nothing() {
    let emu = Emulator::new();

    for (resource_type, arn) in taggable_resources(&emu).await {
        // One request carrying one more tag than a resource may hold is refused whole: the
        // resource is left carrying nothing at all.
        let past: Vec<(String, String)> = (0..=MAX_TAGS)
            .map(|i| (format!("key-{i:03}"), format!("value-{i:03}")))
            .collect();
        let case = format!("{resource_type}: {} tags in one request", past.len());
        let (status, body) = tag_resource(&emu, &arn, &past).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "TooManyTagsException",
            "case {case:?}: expected TooManyTagsException, got {body}"
        );
        assert_eq!(
            body["resourceName"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the refusal to name the resource {arn:?}, got {body}"
        );
        assert!(
            body["message"]
                .as_str()
                .unwrap_or_default()
                .contains(&MAX_TAGS.to_string()),
            "case {case:?}: expected the refusal to state the limit of {MAX_TAGS}, got {body}"
        );
        let reported = reported_tags(&emu, &case, &arn).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected the refused write to store nothing, got {reported:?}"
        );

        // The bound itself is accepted, in one request.
        let full: Vec<(String, String)> = past[..MAX_TAGS].to_vec();
        let case = format!("{resource_type}: exactly {MAX_TAGS} tags");
        let (status, body) = tag_resource(&emu, &arn, &full).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected TagResource to answer 200, got HTTP {status} with {body}"
        );
        let reported = reported_tags(&emu, &case, &arn).await;
        assert_eq!(
            reported.len(),
            MAX_TAGS,
            "case {case:?}: expected {MAX_TAGS} tags, got {reported:?}"
        );

        // A key the resource already holds needs no new room, however many it already has.
        let case = format!("{resource_type}: rewriting a key a full resource already holds");
        let rewritten = pairs(&[("key-000", "rewritten")]);
        let (status, body) = tag_resource(&emu, &arn, &rewritten).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected TagResource to answer 200, got HTTP {status} with {body}"
        );
        let reported = reported_tags(&emu, &case, &arn).await;
        assert_eq!(
            reported.len(),
            MAX_TAGS,
            "case {case:?}: expected the set to stay at {MAX_TAGS} tags, got {reported:?}"
        );
        assert_eq!(
            reported.first().map(|(_, value)| value.as_str()),
            Some("rewritten"),
            "case {case:?}: expected the rewritten value, got {reported:?}"
        );

        // One NEW key beyond the bound is refused, and the full set is untouched.
        let case = format!("{resource_type}: one new key past a full resource");
        let (status, body) = tag_resource(&emu, &arn, &pairs(&[("one-too-many", "x")])).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "TooManyTagsException",
            "case {case:?}: expected TooManyTagsException, got {body}"
        );
        let reported = reported_tags(&emu, &case, &arn).await;
        assert_eq!(
            reported.len(),
            MAX_TAGS,
            "case {case:?}: expected the stored set to be untouched, got {reported:?}"
        );
        assert!(
            !reported.iter().any(|(key, _)| key == "one-too-many"),
            "case {case:?}: expected the refused key to be stored nowhere, got {reported:?}"
        );

        // Releasing one key makes room for one again, so the bound is on the SET the
        // resource holds rather than on how many calls were made.
        let case = format!("{resource_type}: a key released makes room for a new one");
        let (status, body) = untag_resource(&emu, &arn, &["key-000"]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UntagResource to answer 200, got HTTP {status} with {body}"
        );
        let (status, body) = tag_resource(&emu, &arn, &pairs(&[("one-too-many", "x")])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected TagResource to answer 200, got HTTP {status} with {body}"
        );
        let reported = reported_tags(&emu, &case, &arn).await;
        assert_eq!(
            reported.len(),
            MAX_TAGS,
            "case {case:?}: expected {MAX_TAGS} tags, got {reported:?}"
        );
        assert!(
            reported.iter().any(|(key, _)| key == "one-too-many"),
            "case {case:?}: expected the accepted key to be stored, got {reported:?}"
        );
    }
}

/// A Device Farm ARN of `resource_type` whose resource id is of that type's form and that
/// no resource this emulator holds was minted under.
///
/// A device is a TOP-LEVEL resource, so its id stands alone, which is the one form
/// [`foreign_arn`] does not mint.
fn absent_device_arn() -> String {
    format!(
        "arn:aws:devicefarm:us-west-2:{}:device:11111111-2222-3333-4444-555555555555",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// RULE: a tagging call addresses a resource by the ARN this service published for it, so an
/// ARN that names no resource this service holds is refused rather than tagged: a well-formed
/// ARN of a type Device Farm tags that resolves to nothing answers HTTP 400
/// `NotFoundException` with that resource type's own sentence, and a value that is not a
/// well-formed ARN of such a type — a resource type Device Farm does not tag, or a resource
/// id that is not of its type's form — answers HTTP 400 `ArgumentException` with `Invalid arn
/// <arn>`. Every tagging operation refuses the same value the same way, and a refused write
/// stores nothing.
///
/// The rows differ along what the rule generalises over: which of the three operations is
/// called, which resource type the ARN names, and HOW the ARN fails to name a resource —
/// absent, released, a type this surface does not address, and an id that is not of its
/// type's form.
#[tokio::test]
async fn tag_operations_refuse_an_arn_that_names_no_taggable_resource() {
    let emu = Emulator::new();

    // A tagged project that is then released: "when a resource is deleted, the tags
    // associated with that resource are also deleted", so its ARN names nothing afterwards.
    let released = arn_of(&emu.create(&json!({ "name": "released-while-tagged" })).await);
    let (status, body) = tag_resource(&emu, &released, &pairs(&[("env", "prod")])).await;
    assert_eq!(
        status, 200,
        "case tagging the project to be released: expected 200, got HTTP {status} with {body}"
    );
    let (status, body) = emu
        .call("DeleteProject", REGION, &json!({ "arn": released }))
        .await;
    assert_eq!(
        status, 200,
        "case releasing the tagged project: expected 200, got HTTP {status} with {body}"
    );

    // A live project, so no refusal below is a refusal merely because the store is empty.
    let live = arn_of(&emu.create(&json!({ "name": "bystander" })).await);

    // (case, the ARN, the error code, the whole message the refusal carries)
    let rows: Vec<(String, String, &str, String)> = vec![
        (
            "a project ARN no project has".to_string(),
            foreign_arn("project"),
            "NotFoundException",
            format!("No project was found for arn {}", foreign_arn("project")),
        ),
        (
            "a project ARN this emulator minted and then released".to_string(),
            released.clone(),
            "NotFoundException",
            format!("No project was found for arn {released}"),
        ),
        (
            "a network-profile ARN no profile has".to_string(),
            foreign_arn("networkprofile"),
            "NotFoundException",
            format!(
                "No networkprofile found for arn {}",
                foreign_arn("networkprofile")
            ),
        ),
        (
            "a device-pool ARN no pool has".to_string(),
            foreign_arn("devicepool"),
            "NotFoundException",
            format!("No devicepool found for arn {}", foreign_arn("devicepool")),
        ),
        (
            "a device ARN the fleet does not publish".to_string(),
            absent_device_arn(),
            "NotFoundException",
            format!("No device found for arn {}", absent_device_arn()),
        ),
        (
            "an upload ARN, a resource type Device Farm does not tag".to_string(),
            foreign_arn("upload"),
            "ArgumentException",
            format!("Invalid arn {}", foreign_arn("upload")),
        ),
        (
            "a project ARN whose id is not of a project's form".to_string(),
            format!("{live}/11111111-2222-3333-4444-555555555555"),
            "ArgumentException",
            format!("Invalid arn {live}/11111111-2222-3333-4444-555555555555"),
        ),
        (
            "a device-pool ARN whose id is missing the owning project".to_string(),
            format!(
                "arn:aws:devicefarm:us-west-2:{}:devicepool:11111111-2222-3333-4444-555555555555",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "ArgumentException",
            format!(
                "Invalid arn arn:aws:devicefarm:us-west-2:{}:devicepool:11111111-2222-3333-4444-555555555555",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
    ];

    for (form, arn, code, message) in &rows {
        for (operation, body) in [
            (
                "TagResource",
                json!({ "ResourceARN": arn, "Tags": [{ "Key": "env", "Value": "prod" }] }),
            ),
            (
                "UntagResource",
                json!({ "ResourceARN": arn, "TagKeys": ["env"] }),
            ),
            ("ListTagsForResource", json!({ "ResourceARN": arn })),
        ] {
            let case = format!("{operation} with {form}");
            let (status, response) = emu.call(operation, REGION, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {response}"
            );
            assert_eq!(
                error_code(&response),
                *code,
                "case {case:?}: expected {code}, got {response}"
            );
            assert_eq!(
                response["message"].as_str(),
                Some(message.as_str()),
                "case {case:?}: expected the message {message:?}, got {:?}",
                response["message"]
            );
        }
    }

    // None of those refusals stored a tag anywhere: the live project carries none.
    let reported = reported_tags(&emu, "the live project after every refusal", &live).await;
    assert!(
        reported.is_empty(),
        "case the live project after every refusal: expected no tags, got {reported:?}"
    );
}

/// The IAM client a case below creates the account's roles with: the AWS SDK driven over
/// this emulator's own in-process callback, so every role a row names exists only because
/// IAM minted it.
fn iam_client(callback: &::smithy_server_runtime::EmbeddedEmulator) -> ::aws_sdk_iam::Client {
    ::aws_sdk_iam::Client::from_conf(
        ::aws_sdk_iam::Config::builder()
            .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
            .region(::aws_sdk_iam::config::Region::new(
                REGION.unwrap_or(DEFAULT_REGION).to_string(),
            ))
            .endpoint_url("https://iam.amazonaws.com")
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
            )
            .build(),
    )
}

/// A role of the account, created by IAM itself, whose `MaxSessionDuration` is `seconds`
/// when the row states one — answered as the ARN IAM reports for it.
async fn held_role(
    iam: &::aws_sdk_iam::Client,
    name: &str,
    seconds: Option<i32>,
) -> String {
    // The trust document every Device Farm execution role carries: the test host assumes it.
    let trust = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"devicefarm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
    iam.create_role()
        .role_name(name)
        .assume_role_policy_document(trust)
        .set_max_session_duration(seconds)
        .send()
        .await
        .expect("setup: IAM must create the role")
        .role()
        .expect("setup: IAM must report the created role")
        .arn()
        .to_string()
}

/// RULE: a project's runs are executed under the IAM role its `executionRoleArn` names, so
/// the job timeout the project carries may not exceed the session that role admits — the
/// `MaxSessionDuration` IAM reports for it, or IAM's documented default of one hour for a
/// role the account holds no record of. A project whose timeout exceeds it is refused with
/// HTTP 400 `ArgumentException`, naming the role the request sent, and nothing is stored.
///
/// The rows differ along what the rule generalises over: the session duration the role
/// admits (the IAM default, a raised one, and a role IAM holds no record of at all), the
/// timeout the request states (under the bound, exactly at it, one minute past it, and none
/// at all, where the project's documented default of 150 minutes is what has to fit), the
/// FORM of the role ARN (a role at the account root, one under a path, and a name longer
/// than any role IAM can hold), and whether the project names an execution role at all.
///
/// IAM is mounted beside Device Farm on ONE engine and every role a row names exists only
/// because IAM minted it, so the reading under test runs over the same in-process callback
/// as in production.
#[tokio::test]
async fn a_projects_job_timeout_must_fit_the_session_its_execution_role_admits() {
    let (emu, callback) = Emulator::with_iam();
    let iam = iam_client(&callback);

    // One role per session duration a row needs, each minted by IAM's own CreateRole.
    let hourly = held_role(&iam, "DeviceFarmHourly", None).await;
    let raised = held_role(&iam, "DeviceFarmRaised", Some(9000)).await;
    let under_a_path = held_role(&iam, "DeviceFarmPathed", Some(12 * 3600)).await;
    // A value no role of the account can be named by: IAM bounds `RoleName` at 64
    // characters (`smithy_query(query="operation", operation="GetRole")`), so this names no
    // role IAM could ever hold.
    let unholdable = format!(
        "arn:aws:iam::{}:role/{}",
        engine::EMULATOR_ACCOUNT_ID,
        "r".repeat(100)
    );
    let absent = format!(
        "arn:aws:iam::{}:role/DeviceFarmNeverCreated",
        engine::EMULATOR_ACCOUNT_ID
    );

    // (case, executionRoleArn, defaultJobTimeoutMinutes, expected to be served)
    let rows: Vec<(&str, Option<&str>, Option<i64>, bool)> = vec![
        (
            "the IAM default of one hour, a timeout exactly at it",
            Some(&hourly),
            Some(60),
            true,
        ),
        (
            "the IAM default of one hour, a timeout one minute past it",
            Some(&hourly),
            Some(61),
            false,
        ),
        (
            "the IAM default of one hour, the project's own default timeout of 150",
            Some(&hourly),
            None,
            false,
        ),
        (
            "a role raised to 9000 seconds, a timeout exactly at it",
            Some(&raised),
            Some(150),
            true,
        ),
        (
            "a role raised to 9000 seconds, a timeout one minute past it",
            Some(&raised),
            Some(151),
            false,
        ),
        (
            "a role under a path, raised well past the timeout",
            Some(&under_a_path),
            Some(600),
            true,
        ),
        (
            "a role the account holds no record of, a timeout past the default",
            Some(&absent),
            Some(61),
            false,
        ),
        (
            "a role the account holds no record of, a timeout under the default",
            Some(&absent),
            Some(59),
            true,
        ),
        (
            "a name no role of the account could be held under",
            Some(&unholdable),
            Some(61),
            false,
        ),
        (
            "no execution role at all: there is no session to fit",
            None,
            Some(10_000),
            true,
        ),
    ];

    for (index, (case, role, minutes, served)) in rows.iter().enumerate() {
        let mut body = json!({ "name": format!("timeout-case-{index}") });
        if let Some(role) = role {
            body["executionRoleArn"] = json!(role);
        }
        if let Some(minutes) = minutes {
            body["defaultJobTimeoutMinutes"] = json!(minutes);
        }
        let (status, response) = emu.call("CreateProject", REGION, &body).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {response}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ArgumentException",
            "case {case:?}: expected ArgumentException, got {response}"
        );
        let expected = format!(
            "The value of JobTimeoutMinutes in your project or job exceeds the \
             MaxSessionDuration set for role: {}",
            role.unwrap_or_default()
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {:?}",
            response["message"]
        );
    }

    // Every refused create stored nothing: only the served rows are projects of the account.
    let served = rows.iter().filter(|(_, _, _, served)| *served).count();
    let (status, response) = emu.call("ListProjects", REGION, &json!({})).await;
    assert_eq!(status, 200, "ListProjects answered {status}: {response}");
    let listed = response["projects"]
        .as_array()
        .unwrap_or_else(|| panic!("ListProjects returned no projects array: {response}"))
        .len();
    assert_eq!(
        listed, served,
        "expected only the {served} served creates to be stored, got {listed}"
    );
}

/// RULE: the same bound holds for an UPDATE, over the pair the project will carry once it
/// lands — the role it sets or the one already stored, and the timeout it sets or the one
/// already stored — and a refused update leaves the record exactly as it was.
#[tokio::test]
async fn an_updated_job_timeout_must_fit_the_session_the_execution_role_admits() {
    let (emu, callback) = Emulator::with_iam();
    let iam = iam_client(&callback);
    let hourly = held_role(&iam, "DeviceFarmHourly", None).await;
    let raised = held_role(&iam, "DeviceFarmRaised", Some(9000)).await;

    // A project the raised role admits: 150 minutes fits its 9000-second session exactly.
    let project = emu
        .create(&json!({
            "name": "updated-timeouts",
            "defaultJobTimeoutMinutes": 150,
            "executionRoleArn": raised,
        }))
        .await;
    let arn = arn_of(&project);

    // (case, update body, expected to be served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a timeout one minute past the stored role's session",
            json!({ "arn": arn, "defaultJobTimeoutMinutes": 151 }),
            false,
        ),
        (
            "a role whose session is shorter than the stored timeout",
            json!({ "arn": arn, "executionRoleArn": hourly }),
            false,
        ),
        (
            "a role and a timeout that fit each other",
            json!({ "arn": arn, "executionRoleArn": hourly, "defaultJobTimeoutMinutes": 60 }),
            true,
        ),
        (
            "an update that moves neither member",
            json!({ "arn": arn, "name": "renamed" }),
            true,
        ),
    ];

    for (case, body, served) in &rows {
        let (status, response) = emu.call("UpdateProject", REGION, body).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {response}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ArgumentException",
            "case {case:?}: expected ArgumentException, got {response}"
        );
        assert!(
            response["message"]
                .as_str()
                .is_some_and(|message| message.starts_with(
                    "The value of JobTimeoutMinutes in your project or job exceeds the \
                     MaxSessionDuration set for role: "
                )),
            "case {case:?}: expected the session-duration sentence, got {:?}",
            response["message"]
        );

        // The refused update wrote nothing: the project still carries what it had.
        let (status, response) = emu.call("GetProject", REGION, &json!({ "arn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the project to still be readable, got {status} with \
             {response}"
        );
        assert_eq!(
            (
                response["project"]["defaultJobTimeoutMinutes"].as_i64(),
                response["project"]["executionRoleArn"].as_str(),
            ),
            (Some(150), Some(raised.as_str())),
            "case {case:?}: expected the stored pair to be untouched, got {}",
            response["project"]
        );
    }
}
