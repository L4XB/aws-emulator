// SPDX-License-Identifier: CC0-1.0

//! How CodeBuild words a request whose build ENVIRONMENT it cannot read, driven over the wire
//! the router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on
//! awsJson1_1.
//!
//! Two rules are under test, each about a refusal whose only distinguishing payload is its
//! error class and its words:
//!
//! * a NESTED configuration structure of an input — the build environment, the source, the
//!   output artifacts — given no value for a member the model marks `@required` is refused
//!   `400 InvalidInputException` naming that member and the structure it belongs to, and
//!   nothing is created or started;
//! * an environment variable whose `type` is outside `EnvironmentVariableType`
//!   (`smithy_query(query="shape", shape="EnvironmentVariableType")`) is refused `400
//!   InvalidInputException` naming the kind of value CodeBuild could not read and quoting the
//!   rejected type exactly as the request wrote it — wherever such a variable arrives, on the
//!   project's own environment and on a start's override of it alike.
//!
//! A request refused for either reason leaves nothing behind: the project it would have created
//! is not there, and the build it would have started was not started.
//!
//! Each table spans the class the rule is about — several structures, several members, several
//! operations and several spellings of a type outside the enum — and its controls show what the
//! rule does NOT reword: a TOP-LEVEL member a request omits keeps the shared constraint
//! envelope.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, listed_ids,
};

/// How the shared constraint envelope — the wording the rules below do NOT replace — opens.
const ENVELOPE_PREFIX: &str = "1 validation error detected";

/// The `message` an error body carries — the member every error shape this service's own model
/// declares states its sentence in.
fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// Call `operation`, assert it was refused with HTTP 400 `InvalidInputException`, and hand back
/// the sentence it stated.
async fn invalid_input(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    message(&answer)
}

/// The environment a project is created with, as the members below leave it: every member the
/// request has to carry but `without`.
///
/// `computeType` is not one of them: CodeBuild SERVES an environment that names no compute and
/// resolves it to the compute an on-demand environment runs on, which is the project's own
/// suite to pin (`super::project_environment_compute_default`).
fn environment_without(without: &str) -> Value {
    let mut environment = json!({
        "type": "LINUX_CONTAINER",
        "image": "aws/codebuild/standard:7.0",
        "computeType": "BUILD_GENERAL1_SMALL",
    });
    if let Value::Object(members) = &mut environment {
        members.remove(without);
    }
    environment
}

/// RULE: a nested configuration structure given no value for a member the model requires is
/// refused naming that member and the structure it belongs to, and nothing is created.
///
/// The rows differ along what the rule generalises over: WHICH structure the member belongs to
/// (the build environment, the input source, the output artifacts), which of that structure's
/// required members is missing, how the request omits it (left out, or sent as `null`), and
/// which operation carries the structure.
#[tokio::test]
async fn a_required_member_of_a_nested_structure_is_refused_naming_it() {
    let router = emulator();

    // (case, operation, the members the request carries, the sentence expected)
    let rows: [(&str, &str, Value, &str); 6] = [
        (
            "the environment's type left out",
            "CreateProject",
            json!({"environment": environment_without("type")}),
            "Type is required for environment",
        ),
        (
            "the cache's type left out",
            "CreateProject",
            json!({"cache": {}}),
            "Type is required for cache",
        ),
        (
            "the environment's image left out",
            "CreateProject",
            json!({"environment": environment_without("image")}),
            "Image is required for environment",
        ),
        (
            "the source's type left out",
            "CreateProject",
            json!({"source": {"buildspec": "version: 0.2"}}),
            "Type is required for source",
        ),
        (
            "the artifacts' type left out",
            "CreateProject",
            json!({"artifacts": {}}),
            "Type is required for artifacts",
        ),
        // The same rule on the other operation that writes a project's configuration: the
        // sentence is keyed to the member the model gives the structure, not to the operation.
        (
            "the environment's type left out of an update",
            "UpdateProject",
            json!({"environment": environment_without("type")}),
            "Type is required for environment",
        ),
    ];

    for (case, operation, members, expected) in rows {
        let project = "codebuild-required-member-project";
        let stated = invalid_input(
            &router,
            case,
            operation,
            create_project_body(project, members),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
        );
        // Nothing was created for a request refused for what it asked for.
        let read = call(&router, "BatchGetProjects", json!({"names": [project]})).await;
        assert_eq!(
            read.1["projectsNotFound"],
            json!([project]),
            "case {case:?}: the project must not exist, got {}",
            read.1
        );
    }

    // The control: a TOP-LEVEL member a request omits belongs to no nested structure, so it
    // keeps the shared constraint envelope.
    for (case, omitted) in [
        ("the environment itself left out", "environment"),
        ("the artifacts themselves left out", "artifacts"),
        ("the source itself left out", "source"),
    ] {
        let mut body = create_project_body("codebuild-required-top-level", json!({}));
        if let Value::Object(members) = &mut body {
            members.remove(omitted);
        }
        let stated = invalid_input(&router, case, "CreateProject", body).await;
        assert!(
            stated.starts_with(ENVELOPE_PREFIX),
            "case {case:?}: expected the shared constraint envelope, got {stated:?}"
        );
    }
}

/// RULE: an environment variable whose type is outside `EnvironmentVariableType` is refused
/// naming the kind of value CodeBuild could not read and quoting the rejected type as the
/// request wrote it, wherever such a variable arrives — and nothing is created or started.
///
/// The rows differ along what the rule generalises over: the FORM the undeclared type takes (a
/// token of the right shape, a declared value in the wrong case, a declared value with its
/// separator dropped, one with a trailing space, a prefix of one), and WHERE the variable
/// arrives (a project's own environment, a start's override, a batch start's override).
#[tokio::test]
async fn an_environment_variable_type_outside_the_enum_is_refused_quoting_it() {
    let router = emulator();
    let project = "codebuild-variable-type-project";
    create_project(&router, project, json!({})).await;

    // Every spelling a request may carry that the model does not declare.
    let rejected = [
        "PARAMETERSTORE",
        "parameter_store",
        "SECRETSMANAGER",
        "PLAINTEXT ",
        "PLAIN",
    ];

    for kind in rejected {
        // (case, operation, the request that carries the variable)
        let forms: [(&str, &str, Value); 3] = [
            (
                "a project's own environment",
                "CreateProject",
                create_project_body(
                    "codebuild-variable-type-refused",
                    json!({"environment": {
                        "type": "LINUX_CONTAINER",
                        "image": "aws/codebuild/standard:7.0",
                        "computeType": "BUILD_GENERAL1_SMALL",
                        "environmentVariables": [{"name": "PICKED", "value": "/p", "type": kind}],
                    }}),
                ),
            ),
            (
                "a start's override",
                "StartBuild",
                json!({
                    "projectName": project,
                    "environmentVariablesOverride": [
                        {"name": "PICKED", "value": "/p", "type": kind},
                    ],
                }),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                json!({
                    "projectName": project,
                    "environmentVariablesOverride": [
                        {"name": "PICKED", "value": "/p", "type": kind},
                    ],
                }),
            ),
        ];
        for (where_it_arrived, operation, body) in forms {
            let case = format!("{kind:?} on {where_it_arrived}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated,
                format!("Invalid environment variable type provided: {kind}"),
                "case {case:?}: expected CodeBuild's own sentence quoting the type, got \
                 {stated:?}"
            );
            for leaked in ["constraint", "environmentVariables", "member"] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing the refused requests asked for happened: no project was created, and no build
    // was started for the project they named.
    let read = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["codebuild-variable-type-refused"]}),
    )
    .await;
    assert_eq!(
        read.1["projectsNotFound"],
        json!(["codebuild-variable-type-refused"]),
        "a refused create must leave no project, got {}",
        read.1
    );
    let listed = call(
        &router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );

    // The control: a type the model DOES declare is accepted on the same members.
    for declared in ENVIRONMENT_VARIABLE_TYPE_VALUES {
        let case = format!("the declared type {declared:?}");
        let (status, answer) = call(
            &router,
            "StartBuild",
            json!({
                "projectName": project,
                "environmentVariablesOverride": [
                    {"name": "PICKED", "value": "/p", "type": declared},
                ],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a declared type must be accepted, got {status} with {answer}"
        );
    }
}
