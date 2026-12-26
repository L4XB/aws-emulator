// SPDX-License-Identifier: CC0-1.0

//! The IAM ROLE an AppStream resource runs as, over the two services the check
//! spans — AppStream and IAM on one engine, each call made over the wire.
//!
//! RULE: an AppStream resource that RUNS AS a caller-supplied IAM role may only
//! be created under a role this account's IAM holds and whose trust policy lets
//! this service's own principal assume it; a role that fails either test is
//! refused with `InvalidRoleException` (HTTP 400) carrying AWS's sentence for
//! that class, before any state is written, so the read that follows reports the
//! resource missing with `ResourceNotFoundException`. Both resources that carry
//! such a role are asserted here — an app block builder
//! (`CreateAppBlockBuilder$IamRoleArn` is "the Amazon Resource Name (ARN) of the
//! IAM role to apply to the app block builder") and a fleet
//! (`CreateFleet$IamRoleArn`, the same member on the fleet) — because it is ONE
//! rule about the role and not two rules about two resources.
//!
//! The rows differ along what the rule generalises over: the form of the trust
//! policy the held role carries (which service principal it names, whether it
//! names several, whether it names one as a string rather than a list, whether
//! the grant is an `Allow`, whether an explicit `Deny` stands beside it, which
//! action it names — a wildcard included — and which KIND of principal it
//! names), whether IAM holds the role at all (a name nothing was created under,
//! a name under a path, a name that is a prefix of one that does exist), the
//! KIND of fleet the request asks for (each `FleetType` the model declares, with
//! the members that type carries), and whether the request names a role in the
//! first place.
//!
//! The role is created through IAM's own `CreateRole` on the engine that serves
//! AppStream, so what the check reads is the document IAM persisted and not a
//! copy. This suite therefore mounts IAM beside this service, exactly as the
//! stack suites mount the owners of VPC endpoints, buckets and keys.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_appstream_photonadminproxyservice::state::{
    APP_BLOCK_BUILDER_KIND, FLEET_KIND, SERVICE_PRINCIPAL,
};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

// The reading of a failure body is the target's own, written once: `error_code` in
// `tests/all/stack_fleet_lifecycle.rs` and `error_message` beside AWS's
// not-found sentence in `tests/all/refusal_messages.rs`, so every suite here
// reads a refusal the same way and states that sentence once.
use crate::refusal_messages::{error_message, not_found_sentence};
use crate::stack_fleet_lifecycle::error_code;

/// The region every AppStream request below is signed for.
const REGION: &str = "us-east-1";

/// The account every emulated resource belongs to.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// A service principal that is not this one, for a document that admits somebody
/// else.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// One emulator carrying both services over ONE shared engine, exactly as the
/// production router builds them, plus an IAM client over the router's own
/// in-process callback — the seam a role resolution reaches IAM through.
fn emulator_with_iam() -> (MultiServiceRouter, ::aws_sdk_iam::Client) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // This suite exercises service behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(engine),
    );
    let callback = EmbeddedEmulator::from_router(router.clone());
    let iam = ::aws_sdk_iam::Client::from_conf(
        ::aws_sdk_iam::Config::builder()
            .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
            .region(::aws_sdk_iam::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://iam.{REGION}.amazonaws.com"))
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
            )
            .build(),
    );
    (router, iam)
}

/// One awsJson1_1 call to AppStream, answered with the HTTP status and the JSON
/// body.
async fn appstream(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("appstream2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("PhotonAdminProxyService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appstream/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=abc"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// AWS's `InvalidRoleException` sentence for a role this service cannot assume:
/// the ARN is quoted in single quotes and the sentence carries no trailing
/// period. Spelled out here rather than read from the implementation, so a wrong
/// sentence in the handler cannot make this suite pass; the only variable part is
/// the ARN the REQUEST asked for.
fn invalid_role_sentence(role_arn: &str) -> String {
    format!(
        "WorkSpaces Applications encountered an error because your IAM role \
         '{role_arn}' is invalid"
    )
}

/// A trust policy naming `principals` in one `Allow` statement of
/// `sts:AssumeRole`.
fn trust_allowing(principals: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principals },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Create a role in IAM carrying `document`, through IAM's own `CreateRole`, and
/// hand back the ARN IAM minted for it.
async fn role_with_trust(iam: &::aws_sdk_iam::Client, name: &str, document: &str) -> String {
    iam.create_role()
        .role_name(name)
        .assume_role_policy_document(document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: IAM must create {name}: {error:?}"))
        .role()
        .map(|role| role.arn().to_string())
        .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {name}"))
}

/// A `CreateAppBlockBuilder` request for `name` that runs as `role_arn`, if any.
fn create_builder_body(name: &str, role_arn: Option<&str>) -> Value {
    let mut body = json!({
        "Name": name,
        "Platform": "WINDOWS_SERVER_2019",
        "InstanceType": "stream.standard.small",
        "VpcConfig": { "SubnetIds": ["subnet-00000000", "subnet-11111111"] },
    });
    if let Some(role_arn) = role_arn {
        body["IamRoleArn"] = json!(role_arn);
    }
    body
}

/// One fleet shape: a case word and the `CreateFleet` members that shape carries
/// beside the name and the role.
///
/// The shapes span the `FleetType` values the model declares (`ALWAYS_ON`,
/// `ELASTIC`, `ON_DEMAND`) plus the request that names no fleet type at all, so
/// the rule is asserted over the kinds of fleet a caller can ask for rather than
/// over one of them.
struct Shape {
    case: &'static str,
    members: fn() -> Value,
}

/// The fleet shapes every role row below is asked for under.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "no fleet type, the required members only",
            members: || json!({ "InstanceType": "stream.standard.small" }),
        },
        Shape {
            case: "an elastic fleet",
            members: || {
                json!({
                    "InstanceType": "stream.standard.small",
                    "FleetType": "ELASTIC",
                    "Platform": "WINDOWS_SERVER_2019",
                    "MaxConcurrentSessions": 5,
                    "VpcConfig": { "SubnetIds": ["subnet-00000000", "subnet-11111111"] },
                })
            },
        },
        Shape {
            case: "an always-on fleet",
            members: || {
                json!({
                    "InstanceType": "stream.standard.medium",
                    "FleetType": "ALWAYS_ON",
                    "ComputeCapacity": { "DesiredInstances": 2 },
                })
            },
        },
        Shape {
            case: "an on-demand fleet",
            members: || {
                json!({
                    "InstanceType": "stream.standard.large",
                    "FleetType": "ON_DEMAND",
                    "ComputeCapacity": { "DesiredInstances": 1 },
                    "MaxUserDurationInSeconds": 3600,
                })
            },
        },
    ]
}

/// A `CreateFleet` request for `name` of `shape` that runs as `role_arn`, if any.
fn create_fleet_body(shape: &Shape, name: &str, role_arn: Option<&str>) -> Value {
    let mut body = (shape.members)();
    body["Name"] = json!(name);
    if let Some(role_arn) = role_arn {
        body["IamRoleArn"] = json!(role_arn);
    }
    body
}

/// Assert that this account holds no resource of `kind` under `name`, which is
/// what a refused create leaves behind.
async fn assert_absent(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    kind: &str,
    name: &str,
) {
    let (status, payload) = appstream(router, operation, json!({ "Names": [name] })).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a refused create must leave no {kind} to describe, got {status} {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "ResourceNotFoundException",
        "case {case:?}: expected the read to report the {kind} missing, got {payload}"
    );
    assert_eq!(
        error_message(&payload),
        not_found_sentence(kind, name),
        "case {case:?}: expected AWS's sentence for a {kind} that does not exist, got {payload}"
    );
}

/// The resource of `kind` this account holds under `name`, as the Describe that
/// reports it answers — the STORED record, which is what an accepted create has
/// to be read back through rather than the create's own echo.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    member: &str,
    name: &str,
) -> Value {
    let (status, payload) = appstream(router, operation, json!({ "Names": [name] })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation}({name}): expected 200, got {status} {payload}"
    );
    let reported = payload[member].as_array().cloned().unwrap_or_default();
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected {operation} to report exactly the one resource created, got \
         {payload}"
    );
    reported[0].clone()
}

/// Assert the modelled role refusal: 400 `InvalidRoleException` carrying AWS's
/// sentence for the role the request named, and nothing created.
fn assert_refused_role(case: &str, status: u16, payload: &Value, role_arn: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: a role this service cannot assume must be refused, got {status} {payload}"
    );
    assert_eq!(
        error_code(payload),
        "InvalidRoleException",
        "case {case:?}: expected the modelled role refusal, got {payload}"
    );
    assert_eq!(
        error_message(payload),
        invalid_role_sentence(role_arn),
        "case {case:?}: expected AWS's sentence for an invalid role, got {payload}"
    );
}

/// One trust-document row: the document a held role carries, and whether a
/// resource that runs as it is created.
struct Row {
    case: &'static str,
    document: String,
    accepted: bool,
}

/// The documents every row below is asked under.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "this service alone",
            document: trust_allowing(&[SERVICE_PRINCIPAL]),
            accepted: true,
        },
        Row {
            case: "this service among several",
            document: trust_allowing(&[OTHER_PRINCIPAL, SERVICE_PRINCIPAL]),
            accepted: true,
        },
        Row {
            case: "this service named as a single string rather than a list",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:AssumeRole",
                }],
            })
            .to_string(),
            accepted: true,
        },
        Row {
            case: "this service allowed through an sts wildcard",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:*",
                }],
            })
            .to_string(),
            accepted: true,
        },
        Row {
            case: "another service only",
            document: trust_allowing(&[OTHER_PRINCIPAL]),
            accepted: false,
        },
        Row {
            case: "this service denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:AssumeRole",
                }],
            })
            .to_string(),
            accepted: false,
        },
        Row {
            // IAM's deny precedence: an explicit `Deny` wins over any `Allow`.
            case: "this service both allowed and denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": { "Service": SERVICE_PRINCIPAL },
                        "Action": "sts:AssumeRole",
                    },
                    {
                        "Effect": "Deny",
                        "Principal": { "Service": SERVICE_PRINCIPAL },
                        "Action": "sts:AssumeRole",
                    },
                ],
            })
            .to_string(),
            accepted: false,
        },
        Row {
            // The statement names this service, but for an action that is not
            // assuming the role, so it grants nothing: a trust policy governs
            // `sts:AssumeRole`. The other action is one of STS's role-session
            // ones, the only actions such a document may name.
            case: "this service allowed an action that is not assuming the role",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:TagSession",
                }],
            })
            .to_string(),
            accepted: false,
        },
        Row {
            case: "an account principal rather than a service one",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
                    "Action": "sts:AssumeRole",
                }],
            })
            .to_string(),
            accepted: false,
        },
    ]
}

/// The role ARNs that are well formed and name no role this account's IAM holds:
/// a name nothing was created under, one under a path, and one that is a PREFIX
/// of a role that does exist (`held_role` is the role the caller really created),
/// because resolving a role by name is not resolving it by prefix.
fn absent_roles(held_role: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a role nothing was created under",
            format!("arn:aws:iam::{ACCOUNT}:role/does-not-exist"),
        ),
        (
            "a role under a path",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role/does-not-exist"),
        ),
        (
            "a role name that is a prefix of one that exists",
            format!(
                "arn:aws:iam::{ACCOUNT}:role/{}",
                &held_role[..held_role.len() - 1]
            ),
        ),
        (
            "a role name that EXTENDS one that exists",
            format!("arn:aws:iam::{ACCOUNT}:role/{held_role}-2"),
        ),
    ]
}

/// Rule, on the app block builder: the trust document IAM persisted decides
/// whether the builder may run as the role, and a refused create leaves no
/// builder behind.
#[tokio::test]
async fn an_app_block_builder_runs_only_as_a_role_whose_document_admits_this_service() {
    let (router, iam) = emulator_with_iam();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let role_arn =
            role_with_trust(&iam, &format!("appstream-trust-{index}"), &row.document).await;
        let name = format!("trust-builder-{index}");

        let (status, payload) = appstream(
            &router,
            "CreateAppBlockBuilder",
            create_builder_body(&name, Some(&role_arn)),
        )
        .await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: a role this service may assume must be accepted, got {status} \
                 {payload}"
            );
            assert_eq!(
                payload
                    .pointer("/AppBlockBuilder/IamRoleArn")
                    .and_then(Value::as_str),
                Some(role_arn.as_str()),
                "case {case:?}: the created builder must carry the role it runs as, got {payload}"
            );
            // Read back through the service's own reader: what was STORED, not
            // what the acknowledgement happened to say.
            let stored = described(
                &router,
                case,
                "DescribeAppBlockBuilders",
                "AppBlockBuilders",
                &name,
            )
            .await;
            assert_eq!(
                stored["IamRoleArn"].as_str(),
                Some(role_arn.as_str()),
                "case {case:?}: the stored builder must run as {role_arn}, got {stored}"
            );
            continue;
        }

        assert_refused_role(case, status, &payload, &role_arn);
        assert_absent(
            &router,
            case,
            "DescribeAppBlockBuilders",
            APP_BLOCK_BUILDER_KIND,
            &name,
        )
        .await;
    }
}

/// Rule, on the app block builder, for the other half of the question: a role
/// this account's IAM holds nothing under is refused the same way — and a
/// request that names no role at all is created, because there is no role to
/// resolve.
#[tokio::test]
async fn an_app_block_builder_is_refused_a_role_this_account_does_not_hold() {
    let (router, iam) = emulator_with_iam();
    let held = "held-role";
    role_with_trust(&iam, held, &trust_allowing(&[SERVICE_PRINCIPAL])).await;

    for (index, (case, role_arn)) in absent_roles(held).into_iter().enumerate() {
        let name = format!("absent-role-builder-{index}");
        let (status, payload) = appstream(
            &router,
            "CreateAppBlockBuilder",
            create_builder_body(&name, Some(&role_arn)),
        )
        .await;
        assert_refused_role(case, status, &payload, &role_arn);
        assert_absent(
            &router,
            case,
            "DescribeAppBlockBuilders",
            APP_BLOCK_BUILDER_KIND,
            &name,
        )
        .await;
    }

    let (status, payload) = appstream(
        &router,
        "CreateAppBlockBuilder",
        create_builder_body("no-role", None),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"no role at all\": a request that names no role must be created, got {status} \
         {payload}"
    );
    assert_eq!(
        payload.pointer("/AppBlockBuilder/IamRoleArn"),
        None,
        "case \"no role at all\": the created builder carries no role, got {payload}"
    );
    let stored = described(
        &router,
        "no role at all",
        "DescribeAppBlockBuilders",
        "AppBlockBuilders",
        "no-role",
    )
    .await;
    assert_eq!(
        stored.get("IamRoleArn"),
        None,
        "case \"no role at all\": the stored builder carries no role, got {stored}"
    );
}

/// Rule, on the fleet — the SAME rule, on the other resource that runs as a
/// caller-supplied role, over every kind of fleet a caller can ask for: the
/// trust document decides, a role IAM holds nothing under is refused, the
/// refusal leaves no fleet behind, and a request naming no role is created.
#[tokio::test]
async fn a_fleet_runs_only_as_a_role_whose_document_admits_this_service() {
    let (router, iam) = emulator_with_iam();
    let held = "fleet-held-role";
    let assumable = role_with_trust(&iam, held, &trust_allowing(&[SERVICE_PRINCIPAL])).await;
    let withheld = role_with_trust(
        &iam,
        "fleet-other-service-role",
        &trust_allowing(&[OTHER_PRINCIPAL]),
    )
    .await;

    for (shape_index, shape) in shapes().into_iter().enumerate() {
        // The role this service may assume: the fleet is created and carries it.
        let name = format!("role-fleet-{shape_index}");
        let (status, payload) = appstream(
            &router,
            "CreateFleet",
            create_fleet_body(&shape, &name, Some(&assumable)),
        )
        .await;
        let case = shape.case;
        assert_eq!(
            status, 200,
            "case {case:?}: a role this service may assume must be accepted, got {status} \
             {payload}"
        );
        assert_eq!(
            payload.pointer("/Fleet/IamRoleArn").and_then(Value::as_str),
            Some(assumable.as_str()),
            "case {case:?}: the created fleet must carry the role it runs as, got {payload}"
        );
        // Read back through the service's own reader: what was STORED, not what
        // the acknowledgement happened to say.
        let stored = described(&router, case, "DescribeFleets", "Fleets", &name).await;
        assert_eq!(
            stored["IamRoleArn"].as_str(),
            Some(assumable.as_str()),
            "case {case:?}: the stored fleet must run as {assumable}, got {stored}"
        );

        // The role whose document admits somebody else, and every role IAM holds
        // nothing under: refused, with no fleet left behind.
        let mut refused: Vec<(String, String)> = vec![(
            format!("{case}, a role whose document names another service"),
            withheld.clone(),
        )];
        refused.extend(
            absent_roles(held)
                .into_iter()
                .map(|(row, role_arn)| (format!("{case}, {row}"), role_arn)),
        );
        for (index, (case, role_arn)) in refused.into_iter().enumerate() {
            let name = format!("refused-fleet-{shape_index}-{index}");
            let (status, payload) = appstream(
                &router,
                "CreateFleet",
                create_fleet_body(&shape, &name, Some(&role_arn)),
            )
            .await;
            assert_refused_role(&case, status, &payload, &role_arn);
            assert_absent(&router, &case, "DescribeFleets", FLEET_KIND, &name).await;
        }

        // And the same request naming NO role is created, because there is no
        // role to resolve.
        let name = format!("no-role-fleet-{shape_index}");
        let (status, payload) = appstream(
            &router,
            "CreateFleet",
            create_fleet_body(&shape, &name, None),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a request that names no role must be created, got {status} {payload}"
        );
        assert_eq!(
            payload.pointer("/Fleet/IamRoleArn"),
            None,
            "case {case:?}: the created fleet carries no role, got {payload}"
        );
        let stored = described(&router, case, "DescribeFleets", "Fleets", &name).await;
        assert_eq!(
            stored.get("IamRoleArn"),
            None,
            "case {case:?}: the stored fleet carries no role, got {stored}"
        );
    }
}
