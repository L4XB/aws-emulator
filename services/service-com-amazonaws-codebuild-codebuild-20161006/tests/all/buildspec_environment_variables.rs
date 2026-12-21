// SPDX-License-Identifier: CC0-1.0

//! What the variables a BUILDSPEC's own `env` block declares are worth inside the build, and
//! which declaration wins when two of them name the same variable.
//!
//! RULE under test: a build's shell holds one value per variable NAME, resolved in the order
//! AWS resolves the declarations — the buildspec's own `env` block first, then the project's
//! `environment.environmentVariables`, then the `environmentVariablesOverride` the start
//! carried, so the later declaration of a name replaces the earlier one and a name only the
//! buildspec declares keeps the buildspec's value. Every block of that `env` section declares a
//! variable: `variables` carries its value in the clear, while `parameter-store` and
//! `secrets-manager` name a value another service holds — "key is the name you use later in
//! your build commands to refer to this custom environment variable, and value is the name of
//! the custom environment variable stored in Amazon EC2 Systems Manager Parameter Store"
//! (the CodeBuild buildspec reference) — which is the same substitution the API's own
//! `EnvironmentVariable$type` states for `PARAMETER_STORE` and `SECRETS_MANAGER`
//! (`smithy_query(query="doc", shape="EnvironmentVariable", member="type")`), made for the
//! build before its first command runs and read as the project's service role.
//!
//! Four services have to agree for that to hold — Systems Manager holds the parameters,
//! Secrets Manager the secret, IAM the role whose documents permit the reads, CodeBuild runs
//! the build — so this suite mounts them on ONE engine, with CloudWatch Logs beside them
//! because every build's output is delivered there, the way the assembled emulator does. What
//! the build's shell held is read back off `exportedEnvironmentVariables`, the one channel the
//! buildspec itself asks for.
//!
//! The rows differ along what the rule generalises over: which block of the `env` section
//! declared the variable (a value in the clear, a parameter, a secret), whether the project's
//! environment declares the same name, and whether the start overrode it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::{codebuild, json_call, project_body, role_stating, LOG_ACTIONS};

/// Systems Manager's `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const SSM_TARGET: &str = "AmazonSSM";

/// Secrets Manager's `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const SECRETS_TARGET: &str = "secretsmanager";

/// The reads a build's service role needs for the substitutions below: the Parameter Store
/// reads AWS documents for a build variable of that type, and the secret retrieval for the
/// other one.
const READ_ACTIONS: [&str; 3] = [
    "ssm:GetParameter",
    "ssm:GetParameters",
    "secretsmanager:GetSecretValue",
];

/// The parameter the PROJECT's environment references, and the value it holds.
const PROJECT_PARAMETER: &str = "/codebuild/declarations/project-picked";
/// See [`PROJECT_PARAMETER`].
const PROJECT_VALUE: &str = "from-the-project-environment";

/// The parameter the BUILDSPEC references under the same variable name as the project's, and
/// the value it holds — different from [`PROJECT_VALUE`], so which declaration won is visible.
const SPEC_PARAMETER: &str = "/codebuild/declarations/spec-picked";
/// See [`SPEC_PARAMETER`].
const SPEC_PICKED_VALUE: &str = "from-the-buildspec-parameter";

/// The parameter the buildspec references under a name NO other declaration carries.
const SPEC_ONLY_PARAMETER: &str = "/codebuild/declarations/spec-only";
/// See [`SPEC_ONLY_PARAMETER`].
const SPEC_ONLY_VALUE: &str = "from-the-buildspec-only-parameter";

/// The secret the buildspec's `secrets-manager` block references, and the value it holds.
const SPEC_SECRET: &str = "codebuild/declarations/spec-secret";
/// See [`SPEC_SECRET`].
const SPEC_SECRET_VALUE: &str = "from-the-buildspec-secret";

/// The value the buildspec's `variables` block carries in the clear.
const SPEC_TEXT_VALUE: &str = "from-the-buildspec-text";

/// The version id the secret's first version is written under
/// (`CreateSecret$ClientRequestToken`), which Secrets Manager requires of a caller that mints
/// none itself. A fixed value: one secret is written per emulator here.
const SECRET_VERSION_TOKEN: &str = "6c4d8a2e-3f51-4a7b-9c2d-0e1f2a3b4c5d";

/// The parameter one `StartBuild` override references, and the value it holds.
const OVERRIDE_PARAMETER: &str = "/codebuild/declarations/override-picked";
/// See [`OVERRIDE_PARAMETER`].
const OVERRIDE_VALUE: &str = "from-the-start-build-override";

/// The variable every declaration below names, which is where the precedence shows.
const PICKED: &str = "PICKED_FROM";
/// The variable only the buildspec's `parameter-store` block declares.
const SPEC_ONLY: &str = "SPEC_ONLY_FROM";
/// The variable only the buildspec's `variables` block declares.
const SPEC_TEXT: &str = "SPEC_TEXT_FROM";
/// The variable only the buildspec's `secrets-manager` block declares.
const SPEC_SECRET_VARIABLE: &str = "SPEC_SECRET_FROM";

/// How long a wait for a build to settle may take before the suite calls it stalled. Generous
/// on purpose: the wait ends on the CONDITION, and the deadline is only there so a build that
/// never settles fails the test instead of hanging it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the wait below leaves before it looks again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// One emulator carrying IAM, Systems Manager, Secrets Manager, CloudWatch Logs and CodeBuild
/// over ONE shared engine: every read a build's environment makes is dispatched back into this
/// same emulator, so what it substitutes is what this suite wrote.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// Write the parameter `name` holding `value`, through Systems Manager's own `PutParameter`.
async fn put_parameter(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, written) = json_call(
        router,
        "ssm",
        SSM_TARGET,
        "PutParameter",
        &json!({"Name": name, "Type": "String", "Value": value, "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: PutParameter({name:?}) must succeed, got {status} with {written}"
    );
}

/// Write the secret `name` holding `value`, through Secrets Manager's own `CreateSecret`.
///
/// `ClientRequestToken` is the version id that call mints the first version under, which that
/// service requires of a caller that is not an SDK minting one for it.
async fn create_secret(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, written) = json_call(
        router,
        "secretsmanager",
        SECRETS_TARGET,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": value,
            "ClientRequestToken": SECRET_VERSION_TOKEN,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSecret({name:?}) must succeed, got {status} with {written}"
    );
}

/// The buildspec every project below runs: it declares one variable in each block of its `env`
/// section and exports every one of them, so what the build's shell held is readable.
fn buildspec() -> String {
    [
        "version: 0.2",
        "env:",
        "  variables:",
        &format!("    {SPEC_TEXT}: {SPEC_TEXT_VALUE}"),
        "  parameter-store:",
        &format!("    {PICKED}: {SPEC_PARAMETER}"),
        &format!("    {SPEC_ONLY}: {SPEC_ONLY_PARAMETER}"),
        "  secrets-manager:",
        &format!("    {SPEC_SECRET_VARIABLE}: {SPEC_SECRET}"),
        "  exported-variables:",
        &format!("    - {SPEC_TEXT}"),
        &format!("    - {PICKED}"),
        &format!("    - {SPEC_ONLY}"),
        &format!("    - {SPEC_SECRET_VARIABLE}"),
        "phases:",
        "  build:",
        "    commands:",
        "      - 'echo reading the build environment'",
        "",
    ]
    .join("\n")
}

/// Write every value the declarations below reference, create the role the builds run as and
/// the project that declares them, and answer that project's name.
async fn provisioned(router: &MultiServiceRouter, project: &str) -> String {
    for (name, value) in [
        (PROJECT_PARAMETER, PROJECT_VALUE),
        (SPEC_PARAMETER, SPEC_PICKED_VALUE),
        (SPEC_ONLY_PARAMETER, SPEC_ONLY_VALUE),
        (OVERRIDE_PARAMETER, OVERRIDE_VALUE),
    ] {
        put_parameter(router, name, value).await;
    }
    create_secret(router, SPEC_SECRET, SPEC_SECRET_VALUE).await;
    // Every value of the account, so what decides these builds is never the grant.
    let role = role_stating(
        router,
        &format!("{project}-role"),
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": READ_ACTIONS, "Resource": "*"},
        ]),
    )
    .await;
    codebuild(
        router,
        project,
        "CreateProject",
        &project_body(
            project,
            &role,
            &buildspec(),
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "environmentVariables": [
                    {"name": PICKED, "value": PROJECT_PARAMETER, "type": "PARAMETER_STORE"},
                ],
            }}),
        ),
    )
    .await;
    project.to_string()
}

/// Start a build of `project` carrying `overrides` and look again until the transition the
/// clock owes it has fallen due, answering the settled record `BatchGetBuilds` reports.
async fn settled_build(
    router: &MultiServiceRouter,
    case: &str,
    project: &str,
    overrides: Value,
) -> Value {
    let mut body = json!({"projectName": project});
    if let (Value::Object(target), Value::Object(members)) = (&mut body, overrides) {
        target.extend(members);
    }
    let started = codebuild(router, case, "StartBuild", &body).await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id, got {started}"))
        .to_string();
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild(router, case, "BatchGetBuilds", &json!({"ids": [id.clone()]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The variables a build reports as exported, by name.
fn exported(build: &Value) -> BTreeMap<String, String> {
    build["exportedEnvironmentVariables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|variable| {
            Some((
                variable["name"].as_str()?.to_string(),
                variable["value"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// RULE: every block of a buildspec's `env` section declares a variable of the build — a value
/// in the clear, a parameter of Systems Manager, a secret of Secrets Manager — and the build's
/// shell holds what each one resolves to, while a name the project's environment declares too
/// takes the project's value.
#[tokio::test]
async fn every_env_block_of_a_buildspec_declares_a_variable_of_the_build() {
    let router = emulator();
    let project = provisioned(&router, "codebuild-spec-declarations").await;

    let case = "a build started with no override";
    let build = settled_build(&router, case, &project, json!({})).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build must succeed, got {build}"
    );
    let reported = exported(&build);

    // (case, the variable, the value the build's shell must have held)
    let rows: [(&str, &str, &str); 4] = [
        (
            "a value the buildspec carries in the clear",
            SPEC_TEXT,
            SPEC_TEXT_VALUE,
        ),
        (
            "a parameter only the buildspec declares",
            SPEC_ONLY,
            SPEC_ONLY_VALUE,
        ),
        (
            "a secret only the buildspec declares",
            SPEC_SECRET_VARIABLE,
            SPEC_SECRET_VALUE,
        ),
        (
            "a name the project's environment declares too",
            PICKED,
            PROJECT_VALUE,
        ),
    ];
    for (row, variable, expected) in rows {
        assert_eq!(
            reported.get(variable).map(String::as_str),
            Some(expected),
            "case {row:?}: expected {variable} to hold {expected:?}, got {reported:?}"
        );
    }

    // The reference stays the reference: the project keeps the typed value the caller gave, and
    // the buildspec keeps the name it referenced, whatever the build resolved them to.
    let projects = codebuild(
        &router,
        case,
        "BatchGetProjects",
        &json!({"names": [project.clone()]}),
    )
    .await;
    let stored = projects["projects"][0]["environment"]["environmentVariables"][0].clone();
    assert_eq!(
        stored,
        json!({"name": PICKED, "value": PROJECT_PARAMETER, "type": "PARAMETER_STORE"}),
        "case {case:?}: the project keeps the typed reference, got {stored}"
    );
    assert!(
        !projects.to_string().contains(PROJECT_VALUE),
        "case {case:?}: the project must carry no value of the parameter, got {projects}"
    );
}

/// RULE: the declarations are resolved in AWS's order, so a `StartBuild` override beats the
/// project's environment, which beats the buildspec's own `env` block — and a variable no later
/// declaration names keeps the value its own declaration resolved to.
#[tokio::test]
async fn a_start_build_override_beats_the_project_which_beats_the_buildspec() {
    let router = emulator();
    let project = provisioned(&router, "codebuild-spec-precedence").await;

    let case = "a start that overrides the name every declaration carries";
    let build = settled_build(
        &router,
        case,
        &project,
        json!({"environmentVariablesOverride": [
            {"name": PICKED, "value": OVERRIDE_PARAMETER, "type": "PARAMETER_STORE"},
        ]}),
    )
    .await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "case {case:?}: the build must succeed, got {build}"
    );
    let reported = exported(&build);

    // (case, the variable, the declaration that wins it)
    let rows: [(&str, &str, &str); 4] = [
        (
            "the name the override, the project and the buildspec all declare",
            PICKED,
            OVERRIDE_VALUE,
        ),
        (
            "the parameter only the buildspec declares",
            SPEC_ONLY,
            SPEC_ONLY_VALUE,
        ),
        (
            "the value only the buildspec carries in the clear",
            SPEC_TEXT,
            SPEC_TEXT_VALUE,
        ),
        (
            "the secret only the buildspec declares",
            SPEC_SECRET_VARIABLE,
            SPEC_SECRET_VALUE,
        ),
    ];
    for (row, variable, expected) in rows {
        assert_eq!(
            reported.get(variable).map(String::as_str),
            Some(expected),
            "case {row:?}: expected {variable} to hold {expected:?}, got {reported:?}"
        );
    }
}
