// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the runtime version a `PutRuntimeManagementConfig` may pin a
//! function to.
//!
//! RULE: a runtime version is a BUILD Lambda itself publishes, addressed by the ARN Lambda
//! mints for it — the partition's `lambda` namespace, the Region the build is published in,
//! NO account, and the build's digest as its resource — so a `RuntimeVersionArn` is a
//! reference this service RESOLVES before it stores anything. A reference that names no
//! runtime version it serves is refused `InvalidParameterValueException` (HTTP 400) with
//! "Invalid runtime version ARN (<arn>). Check the runtime version ARN and retry the
//! request.", and the version keeps the configuration it had; the account-scoped
//! `runtime/<name>/version/<version>` branch of the member's pattern names a version of a
//! CUSTOMER-MANAGED runtime (`FunctionRuntimeConfig$RuntimeArn` is the ARN of one), of which
//! this service holds no registry, so no such reference resolves.
//!
//! The rows differ along what the rule generalises over: which branch of the member's
//! pattern the reference is written in, the Region and the partition it names, whether it
//! carries an account, and the width and the alphabet of its resource — with the accepted
//! rows read back through `GetRuntimeManagementConfig`, so a value that was answered but
//! never stored fails here.
//!
//! The source of the two branches is the member's own shape
//! (`smithy_query(query="shape", shape="RuntimeVersionArn")`); every row satisfies that
//! pattern, so each one is judged by this rule rather than by the boundary validator.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The runtime the functions under test are created with.
const RUNTIME: &str = "python3.12";

/// The only `UpdateRuntimeOn` mode that pins a runtime version: "This is only required if
/// you're using the Manual runtime update mode."
const MANUAL: &str = "Manual";

/// The mode a version carries before anyone pins one, which `UpdateRuntimeOn`'s own
/// documentation states: "Auto (default)".
const AUTO: &str = "Auto";

/// The error the model declares for a request member that names no configuration the
/// function can be in (`smithy_query(query="operation",
/// operation="PutRuntimeManagementConfig")`: `InvalidParameterValueException`, `httpError`
/// 400).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// Where both runtime-management operations are bound, for the unpublished version of
/// `name`.
fn runtime_management_uri(name: &str) -> String {
    format!("/2021-07-20/functions/{name}/runtime-management-config")
}

/// Create the function `name` and settle it, so each row writes to a function that admits a
/// modification.
async fn given_function(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>, name: &str) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// The runtime version ARN a read of `name` reports for it, which is the version this
/// Region publishes for the runtime the function is configured with.
async fn published_version_arn(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let read = json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await;
    read.json()["RuntimeVersionConfig"]["RuntimeVersionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {name:?} to report a runtime version ARN, got {}",
                String::from_utf8_lossy(&read.body)
            )
        })
        .to_string()
}

/// `PutRuntimeManagementConfig` on the unpublished version of `name`, pinning `arn`.
async fn pin(router: &MultiServiceRouter, name: &str, arn: &str) -> Answer {
    json_call(
        router,
        "PUT",
        &runtime_management_uri(name),
        &json!({ "UpdateRuntimeOn": MANUAL, "RuntimeVersionArn": arn }),
    )
    .await
}

/// `GetRuntimeManagementConfig` on the unpublished version of `name`.
async fn read_pin(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &runtime_management_uri(name),
        &Value::Null,
    )
    .await
}

/// The `message` member an `InvalidParameterValueException` body carries.
fn message(answer: &Answer) -> Option<String> {
    answer.string("message").or_else(|| answer.string("Message"))
}

/// A digest-shaped resource of `digits` lowercase hexadecimal digits.
fn digest_of_width(digits: usize) -> String {
    "0123456789abcdef".chars().cycle().take(digits).collect()
}

/// How a row writes the reference it offers.
enum Reference {
    /// The ARN this Region publishes for the function's own runtime, read back off the
    /// function rather than spelled here.
    Published,
    /// A reference spelled by the row.
    Literal(String),
}

/// One row: the reference offered and whether this service serves it.
struct Row {
    case: &'static str,
    reference: Reference,
    served: bool,
}

/// The rows. Between them they cover both branches of the member's pattern, two Regions,
/// two partitions, an account-carrying reference, and resources that are no digest.
fn rows() -> Vec<Row> {
    let digest = digest_of_width(64);
    vec![
        Row {
            case: "the version this Region publishes for the function's runtime",
            reference: Reference::Published,
            served: true,
        },
        Row {
            case: "a build of this Region this emulator mints for no runtime",
            reference: Reference::Literal(format!("arn:aws:lambda:{REGION}::runtime:{digest}")),
            served: true,
        },
        Row {
            case: "the account-scoped form naming the function's own runtime",
            reference: Reference::Literal(format!(
                "arn:aws:lambda:{REGION}:{ACCOUNT}:runtime/{RUNTIME}/version/1"
            )),
            served: false,
        },
        Row {
            case: "the account-scoped form naming another runtime and version label",
            reference: Reference::Literal(format!(
                "arn:aws:lambda:{REGION}:{ACCOUNT}:runtime/custom-base/version/a1b2c3d4e5"
            )),
            served: false,
        },
        Row {
            case: "a build another Region publishes",
            reference: Reference::Literal(format!("arn:aws:lambda:eu-west-2::runtime:{digest}")),
            served: false,
        },
        Row {
            case: "a build of another partition",
            reference: Reference::Literal(format!(
                "arn:aws-us-gov:lambda:{REGION}::runtime:{digest}"
            )),
            served: false,
        },
        Row {
            case: "a resource one digit short of a digest",
            reference: Reference::Literal(format!(
                "arn:aws:lambda:{REGION}::runtime:{}",
                digest_of_width(63)
            )),
            served: false,
        },
        Row {
            case: "a resource one digit longer than a digest",
            reference: Reference::Literal(format!(
                "arn:aws:lambda:{REGION}::runtime:{}",
                digest_of_width(65)
            )),
            served: false,
        },
        Row {
            case: "a digest in upper case",
            reference: Reference::Literal(format!(
                "arn:aws:lambda:{REGION}::runtime:{}",
                digest.to_uppercase()
            )),
            served: false,
        },
        Row {
            case: "a resource that is no digest at all",
            reference: Reference::Literal(format!("arn:aws:lambda:{REGION}::runtime:latest")),
            served: false,
        },
    ]
}

#[tokio::test]
async fn only_a_runtime_version_this_service_serves_can_be_pinned() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let name = format!("runtime-reference-{index}");
        given_function(&router, &engine, &name).await;

        let offered = match row.reference {
            Reference::Published => published_version_arn(&router, case, &name).await,
            Reference::Literal(reference) => reference,
        };

        let written = pin(&router, &name, &offered).await;
        if row.served {
            assert_eq!(
                written.status,
                200,
                "case {case:?} ({offered:?}): expected the pin to be stored, got {} {}",
                written.status,
                String::from_utf8_lossy(&written.body)
            );
            let read = read_pin(&router, &name).await;
            assert_eq!(
                (
                    read.string("UpdateRuntimeOn"),
                    read.string("RuntimeVersionArn")
                ),
                (Some(MANUAL.to_string()), Some(offered.clone())),
                "case {case:?}: expected the stored pin to be reported, got {}",
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }

        assert_eq!(
            written.status,
            400,
            "case {case:?} ({offered:?}): expected the reference to be refused 400, got {} {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        assert!(
            written.error_code().contains(INVALID_PARAMETER),
            "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
            written.error_code()
        );
        let expected = format!(
            "Invalid runtime version ARN ({offered}). Check the runtime version ARN and retry \
             the request."
        );
        assert_eq!(
            message(&written).as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {}",
            String::from_utf8_lossy(&written.body)
        );
        // This refusal is recorded with its message ALONE: it names no class of fault, which
        // is how this service answers it (`src/service/fault_class.rs`).
        assert_eq!(
            written.string("Type"),
            None,
            "case {case:?}: expected the refusal to carry its message alone, got {}",
            String::from_utf8_lossy(&written.body)
        );
        // The refusal stored nothing: the version is still on the documented default and
        // carries no pin at all.
        let read = read_pin(&router, &name).await;
        assert_eq!(
            (
                read.status,
                read.string("UpdateRuntimeOn"),
                read.string("RuntimeVersionArn")
            ),
            (200, Some(AUTO.to_string()), None),
            "case {case:?}: expected the refusal to store nothing, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[tokio::test]
async fn a_refused_reference_leaves_the_pin_a_served_one_stored() {
    // The version starts on a pin this service serves, so a refusal that stored anything —
    // or that dropped what was stored — shows up as a change to this configuration.
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "runtime-reference-kept";
    given_function(&router, &engine, name).await;
    let served = published_version_arn(&router, "a served pin", name).await;
    let stored = pin(&router, name, &served).await;
    assert_eq!(
        stored.status,
        200,
        "setup: pinning {served:?} must answer 200, got {} {}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
    // Storing a configuration is an update of the function, so the next write waits for
    // that update the way a client does.
    crate::function_lifecycle::make_update_due(&engine);

    for offered in [
        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:runtime/{RUNTIME}/version/1"),
        format!("arn:aws:lambda:eu-west-2::runtime:{}", digest_of_width(64)),
    ] {
        let refused = pin(&router, name, &offered).await;
        assert_eq!(
            refused.status,
            400,
            "case {offered:?}: expected 400, got {} {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        let read = read_pin(&router, name).await;
        assert_eq!(
            (
                read.string("UpdateRuntimeOn"),
                read.string("RuntimeVersionArn")
            ),
            (Some(MANUAL.to_string()), Some(served.clone())),
            "case {offered:?}: expected the served pin to be untouched, got {}",
            String::from_utf8_lossy(&read.body)
        );
    }
}
