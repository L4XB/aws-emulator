// SPDX-License-Identifier: CC0-1.0

//! IAM authorization of the calls that ATTACH LAYER VERSIONS to a function, over the restJson1
//! wire.
//!
//! RULE under test: a request whose input binds the layer versions a function mounts —
//! `CreateFunction$Layers` and `UpdateFunctionConfigurationRequest$Layers`, "a list of function
//! layers to add to the function's execution environment. Specify each layer by its ARN,
//! including the version" (`smithy_query(query="operation",
//! operation="CreateFunction,UpdateFunctionConfiguration")`) — is decided on two things before
//! anything is created or replaced:
//!
//! 1. the caller must hold the layer-read action `lambda:GetLayerVersion` on EVERY layer version
//!    the request names, judged against that version's own ARN, because mounting a layer reads
//!    it; a call naming one the caller may not read is refused `AccessDeniedException` (HTTP
//!    403) naming that action and that version, and attaches nothing;
//! 2. the versions named travel as this service's own request condition key `lambda:Layer`, one
//!    value per version, MODELLED whether or not the request named any — so a statement whose
//!    `Condition` is written over that key decides the call on the versions it asks for,
//!    including on the ABSENCE of any (IAM's `Null` guard and its empty-set reading of
//!    `ForAllValues:`), instead of being treated as absent and allowing nothing.
//!
//! The decision is the real one: the caller's role and its inline policy are made with IAM's and
//! STS's OWN operations over the same engine (`CreateRole`, `PutRolePolicy`, `AssumeRole`), so
//! the documents the gate reads are the ones those calls wrote, and the caller signs with the
//! access key id `AssumeRole` answered. Every layer version a row names was PUBLISHED by this
//! service's own `PublishLayerVersion`, so the ARNs are the ones the store minted; and every
//! claim about what the store holds is read back through `GetFunction` with the account's own
//! credential, so an answer that was never persisted — or a write that landed in spite of a
//! refusal — fails here.
//!
//! The rows differ along what the rule generalises over: WHICH operation attaches the layers
//! (the create and the configuration update), the CONDITION OPERATOR a grant is written under
//! (IAM's two set qualifiers, an unqualified equality, its `IfExists` spelling, both directions
//! of the existence operator, and no condition at all), how many versions the request names
//! (two, one, none), and at which width the read grant is written (one version, several, a
//! wildcard over a layer's versions, another layer entirely).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The `awsQuery` form encoder and the XML element reader this target already carries: the IAM
// and STS fixtures below are written on those readings rather than on fresh copies of them.
use crate::capacity_provider_authorization::xml_element;
use crate::event_source_mapping_role_access::form_encode;
use crate::function_lifecycle::{
    make_update_due, package_bytes, zip_file, ACCOUNT, REGION,
};

/// Where `CreateFunction` and the layer publication are bound
/// (`smithy_query(query="digest")`: `POST /2015-03-31/functions`, `POST
/// /2018-10-31/layers/{LayerName}/versions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The access key id standing for the account's own published credential: neither STS nor IAM
/// holds a record for it, so it resolves to the account's own identity, which holds no IAM
/// policies — the position AWS account root credentials are in. The fixtures are built with it,
/// because this gate serves it.
const ACCOUNT_KEY_ID: &str = "AKIDTESTONLYACCOUNT1";

/// The name of the inline policy the caller's role carries. `iam:PutRolePolicy` REPLACES the
/// policy of that name, so one role can be re-judged row by row.
const POLICY_NAME: &str = "inline";

/// The session name the caller's role is assumed under.
const SESSION: &str = "probe";

/// The role the rows below sign as, and the execution role every function is created with.
const CALLER_ROLE: &str = "layer-deployer";
const EXECUTION_ROLE: &str = "layer-exec";

/// The service principal a function's execution role is assumed by.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The condition key a call that attaches layer versions publishes values for, as the IAM
/// Service Authorization Reference spells this service's own keys (`lambda:<Value>`). Written
/// out here rather than taken from the crate, so the assertions are independent of the constants
/// the implementation carries.
const LAYER_KEY: &str = "lambda:Layer";

/// The actions the rows are written for: the two that attach layers, the read action attaching
/// one performs, and the hand-over of the execution role a create makes.
const CREATE_ACTION: &str = "lambda:CreateFunction";
const UPDATE_ACTION: &str = "lambda:UpdateFunctionConfiguration";
const READ_LAYER_ACTION: &str = "lambda:GetLayerVersion";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The wire name and status of the refusal, which no operation of this service models: the
/// service answers the AWS common `AccessDeniedException` at HTTP 403.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The layers published for the rows: the one a narrow read grant covers, the one it does not,
/// and a third the condition rows name beside the first.
const HELD_LAYER: &str = "layer-held";
const DENIED_LAYER: &str = "layer-denied";

/// The ARN the account holds the role `role` under.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{role}")
}

/// The principal ARN the session assumed from `role` speaks for — what a refusal must name.
fn session_arn(role: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION}")
}

/// The ARN of the function `name`, as the model's `FunctionArn` pattern spells it — the resource
/// a call addressed at that function is judged against.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// The LAYER a version ARN names: the ARN without the version it ends with, which is what a
/// grant written over a layer's versions wildcards.
fn layer_of(layer_version_arn: &str) -> &str {
    layer_version_arn
        .rsplit_once(':')
        .expect("a layer version ARN carries its version")
        .0
}

/// What a dispatched Lambda request answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
    error_type: Option<String>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn error_code(&self) -> String {
        self.error_type
            .clone()
            .or_else(|| {
                self.json()
                    .get("__type")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| self.text())
    }

    /// The `Message` an error body carries — this service spells the member with a capital, as
    /// every error structure it models does.
    fn message(&self) -> String {
        let document = self.json();
        document
            .get("Message")
            .or_else(|| document.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Lambda beside the IAM and STS services over ONE shared engine, which is what `core/router`
/// assembles, with the engine itself so a row can bring the clock's own work forward.
fn router_with_identity() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pinned off so the suite does not depend on how the emulator process was started; these
    // rows assert the authorization decision, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (engine, router)
}

/// One Lambda request signed with `access_key_id`.
async fn lambda(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        error_type: parts
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body,
    }
}

/// One `awsQuery` call to IAM or STS, signed with the account's own credential.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Put `document` on `role` as its inline policy through `iam:PutRolePolicy`, which REPLACES the
/// policy of that name — so the next request judged on that role sees exactly this document.
async fn given_role_policy(router: &MultiServiceRouter, case: &str, role: &str, document: &Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status} {body}"
    );
}

/// Create the execution role every function below runs as: it admits the Lambda service
/// principal, which is what a create hands over.
async fn given_execution_role(router: &MultiServiceRouter) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": LAMBDA_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole {EXECUTION_ROLE:?} must succeed, got {status} {body}"
    );
}

/// Create the role `role` with a trust policy the account itself satisfies and assume it through
/// `sts:AssumeRole`: the answer is the access key id of the session, which is the credential
/// every row signs its own call with.
async fn given_assumed_role(router: &MultiServiceRouter, role: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole {role:?} must succeed, got {status} {body}"
    );
    let (status, body) = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(role)),
            ("RoleSessionName", SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: AssumeRole on {role:?} must succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup: AssumeRole must answer an AccessKeyId, got {body}"))
}

/// Publish one version of the layer `name` with the account's own credential, and answer the
/// `LayerVersionArn` the store minted for it — the value a function's `Layers` entry carries.
async fn given_layer_version(router: &MultiServiceRouter, name: &str) -> String {
    let published = lambda(
        router,
        ACCOUNT_KEY_ID,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &json!({ "Content": { "ZipFile": zip_file(&package_bytes(48)) } }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "setup: PublishLayerVersion({name:?}) must succeed, got {} {}",
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: PublishLayerVersion({name:?}) must report the version ARN, got {}",
                published.text()
            )
        })
        .to_string()
}

/// Create the function `name` with the account's own credential, mounting no layer, and bring
/// its activation and its last update forward so the next configuration update is accepted.
async fn given_function(
    engine: &Arc<engine::InMemoryEngine>,
    router: &MultiServiceRouter,
    name: &str,
) {
    let created = lambda(
        router,
        ACCOUNT_KEY_ID,
        "POST",
        FUNCTIONS_URI,
        &create_body(name, None),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction({name:?}) must succeed, got {} {}",
        created.status,
        created.text()
    );
    make_update_due(engine);
}

/// The `CreateFunction` body for `name`, carrying the `Layers` list the row asks for and no such
/// member at all when it asks for none.
fn create_body(name: &str, layers: Option<&[String]>) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": role_arn(EXECUTION_ROLE),
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(layers) = layers {
        body["Layers"] = json!(layers);
    }
    body
}

/// An identity-based document allowing both attaching operations on every resource under the
/// `Condition` block `condition` (no block at all for `Value::Null`), beside the unconditioned
/// grants the attachment itself takes: the read of every layer version
/// ([`READ_LAYER_ACTION`], which the second test below varies instead) and the hand-over of the
/// execution role a create makes ([`PASS_ROLE_ACTION`], whose own decision
/// `tests/all/create_function_pass_role_condition.rs` owns).
fn grant(condition: Value) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Action": [CREATE_ACTION, UPDATE_ACTION],
        "Resource": "*",
    });
    if !condition.is_null() {
        statement["Condition"] = condition;
    }
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement,
            {
                "Effect": "Allow",
                "Action": [READ_LAYER_ACTION, PASS_ROLE_ACTION],
                "Resource": "*",
            },
        ],
    })
}

/// An identity-based document allowing both attaching operations on every resource, the
/// execution-role hand-over, and the layer read on `readable` ALONE — the width a row varies.
fn read_grant(readable: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": [CREATE_ACTION, UPDATE_ACTION, PASS_ROLE_ACTION],
                "Resource": "*",
            },
            { "Effect": "Allow", "Action": READ_LAYER_ACTION, "Resource": readable },
        ],
    })
}

/// The sentence IAM refuses a call no readable identity-based document allows with, as
/// `service_common::iam_authorization` words it: the principal that signed, the action, the
/// resource and IAM's default-deny clause.
fn default_deny_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The layer version ARNs the stored function mounts, as `GetFunction` reports them with the
/// account's own credential — `None` when this account holds no function of that name.
async fn attached_layers(router: &MultiServiceRouter, name: &str) -> Option<Vec<String>> {
    let read = lambda(
        router,
        ACCOUNT_KEY_ID,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    if read.status == 404 {
        return None;
    }
    assert_eq!(
        read.status,
        200,
        "GetFunction {name:?} as the account must be served, got {} {}",
        read.status,
        read.text()
    );
    let configuration = read.json()["Configuration"].clone();
    Some(
        configuration["Layers"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["Arn"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// Which operation a row attaches its layers through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attach {
    Create,
    Update,
}

impl Attach {
    /// The IAM action the call is performed under.
    fn action(self) -> &'static str {
        match self {
            Self::Create => CREATE_ACTION,
            Self::Update => UPDATE_ACTION,
        }
    }

    /// The status a SERVED call answers, from the operation's own modelled success code.
    fn served_status(self) -> u16 {
        match self {
            Self::Create => 201,
            Self::Update => 200,
        }
    }
}

/// Make the call `attach` on the function `name` with the layers `layers`, as the caller
/// `access_key_id`: a create of a function that does not exist yet, or an update of one this
/// helper first has the account create.
async fn attach_layers(
    engine: &Arc<engine::InMemoryEngine>,
    router: &MultiServiceRouter,
    access_key_id: &str,
    attach: Attach,
    name: &str,
    layers: Option<&[String]>,
) -> Answer {
    match attach {
        Attach::Create => {
            lambda(
                router,
                access_key_id,
                "POST",
                FUNCTIONS_URI,
                &create_body(name, layers),
            )
            .await
        }
        Attach::Update => {
            given_function(engine, router, name).await;
            let mut body = json!({});
            if let Some(layers) = layers {
                body["Layers"] = json!(layers);
            }
            lambda(
                router,
                access_key_id,
                "PUT",
                &format!("{FUNCTIONS_URI}/{name}/configuration"),
                &body,
            )
            .await
        }
    }
}

/// One row of the condition table: what the grant is conditioned on, the layers the call names,
/// and whether the grant covers it.
struct ConditionRow {
    case: &'static str,
    condition: Value,
    layers: Option<Vec<String>>,
    served: bool,
}

/// RULE: both calls that attach layers publish the layer versions they name as this service's
/// `lambda:Layer` request condition key — one value per version, modelled whether or not the
/// request named any — so a grant conditioned on that key serves exactly the calls whose layers
/// satisfy the condition and refuses every other one before anything is written.
#[tokio::test]
async fn an_attachment_is_decided_by_the_layer_versions_it_names() {
    let (engine, router) = router_with_identity();
    given_execution_role(&router).await;
    let caller_key = given_assumed_role(&router, CALLER_ROLE).await;
    let listed = given_layer_version(&router, HELD_LAYER).await;
    let unlisted = given_layer_version(&router, DENIED_LAYER).await;
    // The layer part of the listed version's ARN, which a grant written over a layer's versions
    // wildcards: `arn:…:layer:<name>:<version>` without its version.
    let listed_versions = format!("{}:*", layer_of(&listed));

    let rows: Vec<ConditionRow> = vec![
        ConditionRow {
            case: "every layer must be the listed one, and it alone is named",
            condition: json!({ "ForAllValues:StringEquals": { LAYER_KEY: [&listed] } }),
            layers: Some(vec![listed.clone()]),
            served: true,
        },
        ConditionRow {
            // The recorded control: an attachment adding a layer the grant does not list.
            case: "every layer must be the listed one, and an unlisted one is added",
            condition: json!({ "ForAllValues:StringEquals": { LAYER_KEY: [&listed] } }),
            layers: Some(vec![listed.clone(), unlisted.clone()]),
            served: false,
        },
        ConditionRow {
            // IAM's own empty-set rule: `ForAllValues:` "returns true if there are no request
            // values", which is decidable only because the key is MODELLED by this call.
            case: "every layer must be the listed one, and the call names no layer at all",
            condition: json!({ "ForAllValues:StringEquals": { LAYER_KEY: [&listed] } }),
            layers: None,
            served: true,
        },
        ConditionRow {
            case: "one layer must be the listed one, which is named beside another",
            condition: json!({ "ForAnyValue:StringEquals": { LAYER_KEY: [&listed] } }),
            layers: Some(vec![unlisted.clone(), listed.clone()]),
            served: true,
        },
        ConditionRow {
            case: "one layer must be the listed one, and only another is named",
            condition: json!({ "ForAnyValue:StringEquals": { LAYER_KEY: [&listed] } }),
            layers: Some(vec![unlisted.clone()]),
            served: false,
        },
        ConditionRow {
            case: "an unqualified equality over the listed layer, that one named",
            condition: json!({ "StringEquals": { LAYER_KEY: &listed } }),
            layers: Some(vec![listed.clone()]),
            served: true,
        },
        ConditionRow {
            case: "an unqualified equality over the listed layer, another named",
            condition: json!({ "StringEquals": { LAYER_KEY: &listed } }),
            layers: Some(vec![unlisted.clone()]),
            served: false,
        },
        ConditionRow {
            case: "a wildcard over the listed layer's versions, that layer's version named",
            condition: json!({ "StringLike": { LAYER_KEY: &listed_versions } }),
            layers: Some(vec![listed.clone()]),
            served: true,
        },
        ConditionRow {
            case: "the existence operator asking for no layer, and none is named",
            condition: json!({ "Null": { LAYER_KEY: "true" } }),
            layers: None,
            served: true,
        },
        ConditionRow {
            case: "the existence operator asking for no layer, and one is named",
            condition: json!({ "Null": { LAYER_KEY: "true" } }),
            layers: Some(vec![listed.clone()]),
            served: false,
        },
        ConditionRow {
            case: "the existence operator asking for a layer, and none is named",
            condition: json!({ "Null": { LAYER_KEY: "false" } }),
            layers: None,
            served: false,
        },
        ConditionRow {
            case: "the existence operator asking for a layer, and one is named",
            condition: json!({ "Null": { LAYER_KEY: "false" } }),
            layers: Some(vec![listed.clone()]),
            served: true,
        },
        ConditionRow {
            case: "the IfExists spelling of the equality, no layer named",
            condition: json!({ "StringEqualsIfExists": { LAYER_KEY: &listed } }),
            layers: None,
            served: true,
        },
        ConditionRow {
            case: "the IfExists spelling of the equality, another layer named",
            condition: json!({ "StringEqualsIfExists": { LAYER_KEY: &listed } }),
            layers: Some(vec![unlisted.clone()]),
            served: false,
        },
        ConditionRow {
            case: "no condition at all, an unlisted layer named",
            condition: Value::Null,
            layers: Some(vec![unlisted.clone()]),
            served: true,
        },
        ConditionRow {
            case: "no condition at all, no layer named",
            condition: Value::Null,
            layers: None,
            served: true,
        },
    ];

    for attach in [Attach::Create, Attach::Update] {
        for (index, row) in rows.iter().enumerate() {
            let case = format!("{attach:?}: {}", row.case);
            given_role_policy(
                &router,
                &case,
                CALLER_ROLE,
                &grant(row.condition.clone()),
            )
            .await;
            let name = format!("layered-{attach:?}-{index:02}").to_lowercase();
            let answered = attach_layers(
                &engine,
                &router,
                &caller_key,
                attach,
                &name,
                row.layers.as_deref(),
            )
            .await;

            if row.served {
                assert_eq!(
                    answered.status,
                    attach.served_status(),
                    "case {case:?}: the grant covers this call, so it must be served, got {} {}",
                    answered.status,
                    answered.text()
                );
                let stored = attached_layers(&router, &name).await.unwrap_or_else(|| {
                    panic!("case {case:?}: a served call must leave the function readable")
                });
                let expected: Vec<String> = row.layers.clone().unwrap_or_default();
                assert_eq!(
                    stored, expected,
                    "case {case:?}: expected the function to mount {expected:?}, got {stored:?}"
                );
                continue;
            }

            assert_eq!(
                answered.status,
                ACCESS_DENIED_STATUS,
                "case {case:?}: the grant does not cover this call, so it must be refused, got \
                 {} {}",
                answered.status,
                answered.text()
            );
            assert_eq!(
                answered.error_code(),
                ACCESS_DENIED,
                "case {case:?}: expected {ACCESS_DENIED}, got {}",
                answered.text()
            );
            assert_eq!(
                answered.message(),
                default_deny_message(
                    &session_arn(CALLER_ROLE),
                    attach.action(),
                    &function_arn(&name)
                ),
                "case {case:?}: expected IAM's default-deny sentence, got {:?}",
                answered.message()
            );
            // A refused create leaves no function at all, and a refused update leaves the
            // function the fixture created mounting nothing.
            let stored = attached_layers(&router, &name).await;
            assert!(
                stored.clone().unwrap_or_default().is_empty(),
                "case {case:?}: a refused call must attach nothing, got {stored:?}"
            );
            if attach == Attach::Create {
                assert!(
                    stored.is_none(),
                    "case {case:?}: a refused create must leave nothing a later caller can read"
                );
            }
        }
    }
}

/// One row of the read table: the width the layer-read grant is written at, the layers the call
/// names, and the version the refusal must name when the caller may not read one of them.
struct ReadRow {
    case: &'static str,
    attach: Attach,
    readable: Value,
    layers: Vec<String>,
    unreadable: Option<usize>,
}

/// RULE: attaching a layer version READS it, so both calls are refused unless the caller holds
/// `lambda:GetLayerVersion` on every version they name — the refusal naming that action and the
/// version's own ARN — and a refused call attaches nothing.
#[tokio::test]
async fn attaching_a_layer_version_the_caller_may_not_read_is_refused() {
    let (engine, router) = router_with_identity();
    given_execution_role(&router).await;
    let caller_key = given_assumed_role(&router, CALLER_ROLE).await;
    let held = given_layer_version(&router, HELD_LAYER).await;
    let denied = given_layer_version(&router, DENIED_LAYER).await;
    // The layer part of a version ARN, which a grant written at a layer's versions wildcards.
    let held_layer = layer_of(&held).to_string();

    let rows: Vec<ReadRow> = vec![
        ReadRow {
            case: "the read grant names the version, which is the one mounted",
            attach: Attach::Create,
            readable: json!(&held),
            layers: vec![held.clone()],
            unreadable: None,
        },
        ReadRow {
            // The recorded control: a create naming the layer the caller may not read.
            case: "the read grant names another version, and the one mounted is not it",
            attach: Attach::Create,
            readable: json!(&held),
            layers: vec![denied.clone()],
            unreadable: Some(0),
        },
        ReadRow {
            case: "two versions mounted, the read grant naming only the first",
            attach: Attach::Create,
            readable: json!(&held),
            layers: vec![held.clone(), denied.clone()],
            unreadable: Some(1),
        },
        ReadRow {
            case: "two versions mounted, the read grant naming both",
            attach: Attach::Create,
            readable: json!([&held, &denied]),
            layers: vec![held.clone(), denied.clone()],
            unreadable: None,
        },
        ReadRow {
            case: "the read grant written at the layer's versions, one of them mounted",
            attach: Attach::Create,
            readable: json!(format!("{held_layer}:*")),
            layers: vec![held.clone()],
            unreadable: None,
        },
        ReadRow {
            case: "the read grant written about a layer nothing mounts",
            attach: Attach::Create,
            readable: json!(format!("{held_layer}-elsewhere:1")),
            layers: vec![held.clone()],
            unreadable: Some(0),
        },
        ReadRow {
            case: "an update adding the version the caller may not read",
            attach: Attach::Update,
            readable: json!(&held),
            layers: vec![denied.clone()],
            unreadable: Some(0),
        },
        ReadRow {
            case: "an update adding the version the read grant names",
            attach: Attach::Update,
            readable: json!(&held),
            layers: vec![held.clone()],
            unreadable: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        given_role_policy(
            &router,
            case,
            CALLER_ROLE,
            &read_grant(row.readable.clone()),
        )
        .await;
        let name = format!("read-gated-{index:02}");
        let answered = attach_layers(
            &engine,
            &router,
            &caller_key,
            row.attach,
            &name,
            Some(&row.layers),
        )
        .await;

        let Some(unreadable) = row.unreadable else {
            assert_eq!(
                answered.status,
                row.attach.served_status(),
                "case {case:?}: the caller may read every version named, so the call must be \
                 served, got {} {}",
                answered.status,
                answered.text()
            );
            let stored = attached_layers(&router, &name).await.unwrap_or_else(|| {
                panic!("case {case:?}: a served call must leave the function readable")
            });
            assert_eq!(
                stored, row.layers,
                "case {case:?}: expected the function to mount {:?}, got {stored:?}",
                row.layers
            );
            continue;
        };

        assert_eq!(
            answered.status, ACCESS_DENIED_STATUS,
            "case {case:?}: a version the caller may not read must have the call refused, got {} \
             {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.error_code(),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {}",
            answered.text()
        );
        assert_eq!(
            answered.message(),
            default_deny_message(
                &session_arn(CALLER_ROLE),
                READ_LAYER_ACTION,
                &row.layers[unreadable]
            ),
            "case {case:?}: expected the refusal to name the read action on the version the \
             caller may not read, got {:?}",
            answered.message()
        );
        let stored = attached_layers(&router, &name).await;
        assert!(
            stored.clone().unwrap_or_default().is_empty(),
            "case {case:?}: a refused call must attach nothing, got {stored:?}"
        );
        if row.attach == Attach::Create {
            assert!(
                stored.is_none(),
                "case {case:?}: a refused create must leave nothing a later caller can read"
            );
        }
    }
}
