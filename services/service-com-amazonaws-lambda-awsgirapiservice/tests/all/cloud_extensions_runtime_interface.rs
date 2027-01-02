// SPDX-License-Identifier: CC0-1.0

//! The extension interface the AWS Cloud Extensions Runtime serves INSIDE the execution
//! environment of a function that mounts its layer: Lambda, the Cloud Extensions control plane,
//! Systems Manager, IAM and the token service over ONE engine, a `python3.x` function whose
//! `Layers` carry the runtime version AWS advertises and whose environment names a profile, and
//! a handler that calls the interface on `localhost:5333` the documented way — a SigV4-signed
//! `POST` carrying `X-Amz-Target: AmazonSSM.<operation>` under `application/x-amz-json-1.1`.
//!
//! RULE: an execution environment whose mounted layers include the version Lambda publishes the
//! Cloud Extensions runtime as serves, on the sandbox's loopback port 5333, the interfaces the
//! entries of the profile its environment names bind — each under the base path the control
//! plane assigns that extension's interface, serving exactly the AWS calls the entry's approved
//! capabilities name, admitting a client exactly as the authentication in force for that
//! interface says, and performing every call it serves against the service that holds the value,
//! whose own answer — the output document, or that service's own refusal of a request outside the
//! called operation's modelled shape — is what the caller reads.
//!
//! What grounds it: the runtime is a layer, advertised in the public parameter
//! `/aws/service/aws-cloudextensions/lambda-layer-x86_64`
//! (`crate::state::published_layers`), and the three things the interface resolves are the
//! control plane's own (`CreateProfileEntry`/`GetProfileEntry`): the `basePath` the service
//! assigns an interface, the approved capability's `aws.services` — "A map of AWS service names
//! to the list of API operations the extension is allowed to invoke" — and the `authentication`
//! in force, whose `none` member is "Whether clients may interact with the extension interface
//! without authenticating" and whose `runtimeCredentials` member has clients "sign requests with
//! SigV4 using the AWS credentials the Cloud Extensions Runtime gets from its environment". The
//! batch read it serves is `GetParameters`, whose `Names` list Systems Manager's own model bounds
//! at ten, so a batch over that bound is refused by that service with no parameter served.
//!
//! The rows differ along what the rule generalises over: WHICH call is made (a single-name read,
//! a batch inside the bound, a batch past it, a call no approved capability names), HOW the
//! client presented itself (signed with the environment's own credential by the handler itself,
//! signed through the SDK's own signer, signed for one body and sent with another, unsigned),
//! WHICH authentication the profile puts in force (the default the control plane reports, and
//! `none`), and WHICH path is addressed (one an entry binds, one no entry binds).
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{element, given_role, iam};
use crate::event_source_mappings::{await_function_active, call, router_on};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// The Region every request below is addressed to.
const REGION: &str = "us-east-1";

/// Where `CreateFunction`, `GetFunctionConfiguration` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The module and attribute every package below carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The runtime every function below is created with.
const RUNTIME: &str = "python3.12";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run needs
/// on any host, because what is under test is what the environment serves and not how fast an
/// interpreter gets through the handler.
const FUNCTION_TIMEOUT: i64 = 120;

/// The public parameter the runtime's 64-bit x86 layer version is advertised under, as the
/// published catalog spells it.
const RUNTIME_PARAMETER: &str = "/aws/service/aws-cloudextensions/lambda-layer-x86_64";

/// The extension the profiles below bind, and the capability its reads need — both the catalog's
/// own (`aws:parameterstore` declares `parameterStoreRead`, whose definition names `ssm` with
/// `GetParameter` and `GetParameters`).
const PARAMETER_STORE_EXTENSION: &str = "aws:parameterstore";
/// See [`PARAMETER_STORE_EXTENSION`].
const PARAMETER_STORE_CAPABILITY: &str = "parameterStoreRead";

/// The path the extension's interface is served under: the base path the control plane assigns
/// it, which is the extension's own name.
const INTERFACE_PATH: &str = "/parameterstore";

/// A path no entry of either profile binds anything under.
const UNBOUND_PATH: &str = "/secretsmanager";

/// The prefix the parameters of this suite are written under, and how many of them the batch
/// inside the bound reads — the maximum the `GetParameters` model admits.
const PARAMETER_PREFIX: &str = "/cxprobe/batch";
/// See [`PARAMETER_PREFIX`].
const BATCH_LIMIT: usize = 10;

/// A name no parameter of this suite was ever written under, which the batch PAST the bound adds
/// as its eleventh name.
const ABSENT_PARAMETER: &str = "/cxprobe/batch/never-written";

/// The statuses the interface answers with: a served call carries the called service's own, and
/// every refusal below carries the one its class earns.
const SERVED_STATUS: u64 = 200;
/// See [`SERVED_STATUS`].
const REFUSED_STATUS: u64 = 400;

/// The classes and the sentences the interface words its refusals with, written out here rather
/// than read off the implementation so the wording has something to be wrong about.
const MISSING_AUTHENTICATION_TYPE: &str = "MissingAuthenticationTokenException";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const MISSING_AUTHENTICATION_MESSAGE: &str =
    "The request isn't signed. Sign it with the extension's access key id and secret key.";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const INVALID_SIGNATURE_TYPE: &str = "InvalidSignatureException";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const INVALID_SIGNATURE_MESSAGE: &str = "The request signature we calculated does not match the \
                                         signature you provided. Check your AWS Secret Access \
                                         Key and signing method.";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const UNKNOWN_OPERATION_TYPE: &str = "ValidationException";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const UNKNOWN_OPERATION_MESSAGE: &str = "No operation matches the request";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const PROFILE_NOT_FOUND_TYPE: &str = "BadGatewayException";
/// See [`MISSING_AUTHENTICATION_TYPE`].
const PROFILE_NOT_FOUND_MESSAGE: &str =
    "The runtime's profile doesn't exist. Check the profile the runtime is configured with.";

/// The handler every row runs: it builds the ONE request the event names — the target, the body
/// to SEND and, where the event names a different one, the body to SIGN — signs it with the
/// credential the execution environment publishes to the code running in it unless the event says
/// not to, sends it to the interface on the sandbox's loopback port, and reports what the client
/// was answered.
///
/// The signature is computed in the handler out of the standard library (`hashlib`, `hmac`),
/// which is what a client that signs a request of its own does: the canonical request, the string
/// to sign and the key schedule of SigV4, over exactly the headers it names as signed.
const HANDLER_SOURCE: &str = r#"
import datetime
import hashlib
import hmac
import json
import os
import urllib.error
import urllib.request

ALGORITHM = "AWS4-HMAC-SHA256"
CONTENT_TYPE = "application/x-amz-json-1.1"
PORT = 5333
SERVICE = "ssm"


def _derived(secret, stamp, region, service):
    key = ("AWS4" + secret).encode("utf-8")
    for part in (stamp, region, service, "aws4_request"):
        key = hmac.new(key, part.encode("utf-8"), hashlib.sha256).digest()
    return key


def _signed(headers, method, path, signed_body, region):
    now = datetime.datetime.now(datetime.timezone.utc)
    amz_date = now.strftime("%Y%m%dT%H%M%SZ")
    stamp = amz_date[:8]
    digest = hashlib.sha256(signed_body).hexdigest()
    headers["X-Amz-Date"] = amz_date
    token = os.environ.get("AWS_SESSION_TOKEN", "")
    if token:
        headers["X-Amz-Security-Token"] = token
    lowered = {name.lower(): str(value).strip() for name, value in headers.items()}
    names = sorted(lowered)
    canonical = "\n".join(
        [
            method,
            path,
            "",
            "".join("%s:%s\n" % (name, lowered[name]) for name in names),
            ";".join(names),
            digest,
        ]
    )
    scope = "%s/%s/%s/aws4_request" % (stamp, region, SERVICE)
    to_sign = "\n".join(
        [
            ALGORITHM,
            amz_date,
            scope,
            hashlib.sha256(canonical.encode("utf-8")).hexdigest(),
        ]
    )
    signature = hmac.new(
        _derived(os.environ.get("AWS_SECRET_ACCESS_KEY", ""), stamp, region, SERVICE),
        to_sign.encode("utf-8"),
        hashlib.sha256,
    ).hexdigest()
    headers["Authorization"] = "%s Credential=%s/%s, SignedHeaders=%s, Signature=%s" % (
        ALGORITHM,
        os.environ.get("AWS_ACCESS_KEY_ID", ""),
        scope,
        ";".join(names),
        signature,
    )
    return headers


def _through_the_sdk(event, region, url):
    """The same read, made by an SDK CLIENT built with the interface's own endpoint.

    Every AWS SDK sends the calls of a client built with an endpoint to THAT endpoint, so this
    is how a handler reaches the extension without building or signing a request itself. The
    answer is reported in the same two fields the request above reports, so one reader serves
    both: the document a served call carries, and the class and sentence of a refusal.
    """
    import boto3
    from botocore.exceptions import ClientError

    answered = {"profile": os.environ.get("AWS_CLOUDEXTENSIONS_PROFILE", "")}
    client = boto3.client("ssm", region_name=region, endpoint_url=url)
    try:
        if event.get("target") == "GetParameters":
            read = client.get_parameters(Names=event["body"]["Names"])
        else:
            read = client.get_parameter(Name=event["body"]["Name"])
        answered["served"] = True
        answered["status"] = read["ResponseMetadata"]["HTTPStatusCode"]
        read.pop("ResponseMetadata", None)
        answered["body"] = json.dumps(read, default=str)
    except ClientError as refused:
        answered["served"] = False
        answered["status"] = refused.response["ResponseMetadata"]["HTTPStatusCode"]
        answered["body"] = json.dumps(
            {
                "__type": refused.response["Error"]["Code"],
                "message": refused.response["Error"]["Message"],
            }
        )
    except Exception as failed:
        answered["served"] = False
        answered["error"] = type(failed).__name__
        answered["message"] = str(failed)
    return answered


def lambda_handler(event, context):
    region = os.environ.get("AWS_REGION", "us-east-1")
    host = "%s:%d" % (event.get("host", "localhost"), PORT)
    path = event.get("path", "/parameterstore")
    sent_body = json.dumps(event.get("body", {})).encode("utf-8")
    signed_body = json.dumps(event.get("signed_body", event.get("body", {}))).encode("utf-8")
    url = "http://%s%s" % (host, path)
    if event.get("sdk_client"):
        return _through_the_sdk(event, region, url)
    headers = {
        "Content-Type": CONTENT_TYPE,
        "Host": host,
        "X-Amz-Target": "AmazonSSM.%s" % (event.get("target", "GetParameter"),),
    }
    if event.get("sdk_sign"):
        # The signer the RUNTIME supplies, which is what a handler that imports the SDK's own
        # signer signs with: it is handed the request carrying the body being signed.
        from botocore.auth import SigV4Auth
        from botocore.awsrequest import AWSRequest

        signing = AWSRequest(method="POST", url=url, data=signed_body, headers=dict(headers))
        SigV4Auth(None, SERVICE, region).add_auth(signing)
        headers = dict(signing.headers)
    elif event.get("sign", True):
        headers = _signed(headers, "POST", path, signed_body, region)
    request = urllib.request.Request(
        url, data=sent_body, headers=headers, method="POST"
    )
    answered = {"profile": os.environ.get("AWS_CLOUDEXTENSIONS_PROFILE", "")}
    try:
        with urllib.request.urlopen(request, timeout=60) as answer:
            answered["served"] = True
            answered["status"] = answer.status
            answered["body"] = answer.read().decode("utf-8")
    except urllib.error.HTTPError as refused:
        answered["served"] = False
        answered["status"] = refused.code
        answered["body"] = refused.read().decode("utf-8")
    except Exception as failed:
        answered["served"] = False
        answered["error"] = type(failed).__name__
        answered["message"] = str(failed)
    return answered
"#;

/// Lambda over the SAME engine as the Cloud Extensions control plane, Systems Manager, the IAM
/// store the execution role lives in and the token service its session is minted by — what
/// `core/router` assembles. Every call the interface makes is dispatched back into this router,
/// so the profile it loads and the parameter it serves are the ones this suite wrote.
fn interface_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_cloudextensions_controlplane::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// One Systems Manager call over its `awsJson1_1` wire, made as the account's own credential.
async fn ssm(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let host = format!("ssm.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected Systems Manager {operation} to answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// One Cloud Extensions control-plane call over its `restJson1` wire, made as the account's own
/// credential; answers the status and the document it was answered with.
async fn cloud_extensions(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let host = format!("cloudextensions.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDTEST/20260101/{REGION}/cloudextensions/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(document) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(document).expect("the request body serializes"))
        }
        None => bytes::Bytes::new(),
    };
    let response = router
        .dispatch(builder.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Create the profile `name`, with `defaults` as its `extensionDefaults` where the row states
/// any, and bind the Parameter Store extension to it with the capability its reads need
/// approved — under `execution_role` as the entry's `executionRole` where the row states one.
/// Answers the profile's name, which is what a function's environment carries.
async fn given_profile(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    defaults: Option<Value>,
    execution_role: Option<&str>,
) -> String {
    let mut input = json!({ "name": name });
    if let Some(defaults) = defaults {
        input["extensionDefaults"] = defaults;
    }
    let (status, created) = cloud_extensions(router, "POST", "/profiles", Some(&input)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateProfile {name:?} to answer 201, got {status}: {created}"
    );
    let mut entry = json!({
        "extensionIdentifier": PARAMETER_STORE_EXTENSION,
        "approve": [PARAMETER_STORE_CAPABILITY],
    });
    if let Some(role) = execution_role {
        entry["executionRole"] = json!(role);
    }
    let (status, entry) = cloud_extensions(
        router,
        "POST",
        &format!("/profiles/{name}/entries"),
        Some(&entry),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateProfileEntry on {name:?} to answer 201, got {status}: \
         {entry}"
    );
    name.to_string()
}

/// Write the parameter `name` holding `value`, and answer the ARN Parameter Store reports for it.
async fn given_parameter(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    value: &str,
) -> String {
    ssm(
        router,
        case,
        "PutParameter",
        &json!({"Name": name, "Value": value, "Type": "String"}),
    )
    .await;
    let read = ssm(router, case, "GetParameter", &json!({"Name": name})).await;
    read["Parameter"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: GetParameter reported no ARN in {read}"))
        .to_string()
}

/// The ARN of the runtime layer version the public parameter advertises — the one a client
/// resolves the runtime by, exactly as the documented procedure does.
async fn runtime_layer_arn(router: &MultiServiceRouter, case: &str) -> String {
    let read = ssm(
        router,
        case,
        "GetParameter",
        &json!({"Name": RUNTIME_PARAMETER}),
    )
    .await;
    read["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {RUNTIME_PARAMETER} advertised no layer ARN in {read}")
        })
        .to_string()
}

/// Create the function `name` running as `role_arn`, mounting the runtime layer and naming
/// `profile` in its environment, and wait until it is `Active`.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    layer_arn: &str,
    profile: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Layers": [layer_arn],
            "Environment": { "Variables": { "AWS_CLOUDEXTENSIONS_PROFILE": profile } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// Invoke `name` with `event` and answer the payload its handler returned, asserting the run
/// itself completed.
async fn invoked(router: &MultiServiceRouter, case: &str, name: &str, event: &Value) -> Value {
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        event,
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let signal = answered.header("x-amz-function-error");
    let payload = answered.json();
    assert_eq!(
        signal, None,
        "case {case:?}: the handler must run to completion, got the function error {signal:?} \
         with {payload}"
    );
    payload
}

/// The document the interface answered, parsed, with the status it carried beside it.
fn answered_document(case: &str, answered: &Value) -> (u64, Value) {
    let status = answered["status"].as_u64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an HTTP answer from the interface, got {answered}")
    });
    let body = answered["body"].as_str().unwrap_or_default();
    let document: Value = serde_json::from_str(body).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON document, got {error}: {answered}")
    });
    (status, document)
}

/// Assert that one refusal carries `status`, the class `class` in `__type` and the sentence
/// `message`, and none of `withheld`.
fn asserted_refusal(
    case: &str,
    answered: &Value,
    status: u64,
    class: &str,
    message: &str,
    withheld: &[&str],
) {
    let (actual, document) = answered_document(case, answered);
    assert_eq!(
        actual, status,
        "case {case:?}: expected HTTP {status}, got {answered}"
    );
    assert_eq!(
        document["__type"],
        json!(class),
        "case {case:?}: expected the class {class:?}, got {document}"
    );
    assert_eq!(
        document["message"],
        json!(message),
        "case {case:?}: expected the sentence {message:?}, got {document}"
    );
    let text = document.to_string();
    for value in withheld {
        assert!(
            !text.contains(value),
            "case {case:?}: expected the refusal to carry none of {value:?}, got {document}"
        );
    }
}

/// RULE: under the authentication a profile that states none resolves to — the runtime's own
/// credentials — the interface serves a call a client signed with the environment's credential,
/// refuses an unsigned one and refuses one whose signature is not the one its body produces; and
/// every call it serves is held to the called operation's own modelled shape, so a batch over the
/// ten names `GetParameters` admits is refused by Parameter Store with no parameter served.
#[tokio::test]
async fn the_interface_serves_the_calls_the_profile_approves_to_the_clients_it_authenticates() {
    let _stream = one_invocation_stream_at_a_time().await;
    let setup = "the parameters, the profile and the function of the signed-interface table";
    let router = interface_router();

    // Ten parameters under one prefix — the most one batch may name — and the value of each,
    // which is what the served reads must carry.
    let mut written: Vec<(String, String)> = Vec::new();
    for index in 0..BATCH_LIMIT {
        let name = format!("{PARAMETER_PREFIX}/{index}");
        let value = format!("the value of parameter {index}");
        given_parameter(&router, setup, &name, &value).await;
        written.push((name, value));
    }
    let first_arn = ssm(
        &router,
        setup,
        "GetParameter",
        &json!({ "Name": written[0].0 }),
    )
    .await["Parameter"]["ARN"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let role_arn = given_role(
        &router,
        setup,
        "cx-interface-role",
        Some(json!([{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "ssm:GetParameters"],
            "Resource": "*",
        }])),
    )
    .await;
    let profile = given_profile(&router, setup, "cxsigned", None, None).await;
    let layer_arn = runtime_layer_arn(&router, setup).await;
    let function = "cx-interface-probe";
    given_function(
        &router,
        setup,
        function,
        &role_arn,
        &layer_arn,
        &profile,
    )
    .await;

    // The profile resolves to the authentication the control plane reports for a profile that
    // states none, which is what the rows below are admitted under.
    let (status, read) = cloud_extensions(&router, "GET", &format!("/profiles/{profile}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected GetProfile to answer 200, got {status}: {read}"
    );
    assert_eq!(
        read.pointer("/extensionDefaults/interfaceDefaults/http/authentication"),
        Some(&json!({ "runtimeCredentials": {} })),
        "case {setup:?}: expected the profile to resolve the runtime's own credentials, got \
         {read}"
    );

    // A SIGNED single-name read is served the parameter's own output document.
    let case = "a signed read of one parameter";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameter", "body": { "Name": written[0].0 } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Name"],
        json!(written[0].0),
        "case {case:?}: expected the name the request asked for, got {document}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(written[0].1),
        "case {case:?}: expected the stored value, got {document}"
    );
    assert_eq!(
        document["Parameter"]["Version"],
        json!(1),
        "case {case:?}: expected the first version of a just-written parameter, got {document}"
    );
    assert_eq!(
        document["Parameter"]["ARN"],
        json!(first_arn),
        "case {case:?}: expected the ARN Parameter Store reports for it, got {document}"
    );

    // A BATCH naming exactly as many parameters as the operation admits is served all of them,
    // with nothing in `InvalidParameters`.
    let case = "a signed batch of the ten names the operation admits";
    let names: Vec<String> = written.iter().map(|(name, _)| name.clone()).collect();
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameters", "body": { "Names": names } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    let served: Vec<(String, String)> = document["Parameters"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|parameter| {
            (
                parameter["Name"].as_str().unwrap_or_default().to_string(),
                parameter["Value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    for (name, value) in &written {
        assert!(
            served.contains(&(name.clone(), value.clone())),
            "case {case:?}: expected {name:?} to carry {value:?}, got {document}"
        );
    }
    assert_eq!(
        document["InvalidParameters"],
        json!([]),
        "case {case:?}: expected no invalid parameter, got {document}"
    );

    // A BATCH naming one name MORE is refused wholesale by Parameter Store, which quotes the
    // names the request submitted, in its order, and the bound its own model states.
    let case = "a signed batch of one name past the bound";
    let mut over = names.clone();
    over.push(ABSENT_PARAMETER.to_string());
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameters", "body": { "Names": over } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP 400, got {answered}"
    );
    assert_eq!(
        document["__type"],
        json!("ValidationException"),
        "case {case:?}: expected a validation refusal, got {document}"
    );
    assert_eq!(
        document["message"],
        json!(format!(
            "1 validation error detected: Value '[{}]' at 'names' failed to satisfy constraint: \
             Member must have length less than or equal to {BATCH_LIMIT}",
            over.join(", ")
        )),
        "case {case:?}: expected the bound's own refusal naming every requested name, got \
         {document}"
    );
    for (_, value) in &written {
        assert!(
            !document.to_string().contains(value),
            "case {case:?}: expected no parameter value in the refusal, got {document}"
        );
    }

    // A request SIGNED for one body and SENT with another is not the request that was signed.
    let case = "a request whose body was replaced after it was signed";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "signed_body": { "Name": ABSENT_PARAMETER },
            "body": { "Name": written[0].0 },
        }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        REFUSED_STATUS,
        INVALID_SIGNATURE_TYPE,
        INVALID_SIGNATURE_MESSAGE,
        &[written[0].1.as_str()],
    );

    // The same two cases for a handler that signs through the SDK's OWN signer rather than
    // computing the signature itself: the signature covers the body that signer was handed, so
    // the intact request is served and the one whose body was replaced afterwards is not.
    let case = "a read signed through the SDK's own signer";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sdk_sign": true,
            "body": { "Name": written[0].0 },
        }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(written[0].1),
        "case {case:?}: expected the stored value, got {document}"
    );

    let case = "a request the SDK's own signer signed, with its body replaced afterwards";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sdk_sign": true,
            "signed_body": { "Name": ABSENT_PARAMETER },
            "body": { "Name": written[0].0 },
        }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        REFUSED_STATUS,
        INVALID_SIGNATURE_TYPE,
        INVALID_SIGNATURE_MESSAGE,
        &[written[0].1.as_str()],
    );

    // An UNSIGNED request is refused, and told how to sign.
    let case = "an unsigned read under the runtime's own credentials";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sign": false,
            "body": { "Name": written[0].0 },
        }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        REFUSED_STATUS,
        MISSING_AUTHENTICATION_TYPE,
        MISSING_AUTHENTICATION_MESSAGE,
        &[written[0].1.as_str(), "Parameter"],
    );

    // And the same read, signed once more, is served again: a refused request changed nothing.
    let case = "the signed read once more";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameter", "body": { "Name": written[0].0 } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(written[0].1),
        "case {case:?}: expected the stored value, got {document}"
    );

    // The parameters are unchanged where their owner reads them: nothing the interface served or
    // refused wrote anything.
    for (name, value) in &written {
        let held = ssm(
            &router,
            "the parameters after the reads",
            "GetParameter",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            held["Parameter"]["Value"],
            json!(value),
            "case \"the parameters after the reads\": expected {name:?} to be unchanged, got \
             {held}"
        );
    }
}

/// RULE: a profile whose interface authentication is `none` serves an UNSIGNED call — "Whether
/// clients may interact with the extension interface without authenticating" — and the interface
/// still serves only what the profile's entries bind: a path no entry binds, and an operation no
/// approved capability names, match nothing.
#[tokio::test]
async fn a_profile_that_authenticates_no_client_serves_an_unsigned_call() {
    let _stream = one_invocation_stream_at_a_time().await;
    let setup = "the parameter, the unauthenticated profile and the function of its table";
    let router = interface_router();

    let name = format!("{PARAMETER_PREFIX}/unauthenticated");
    let value = "the value an unauthenticated client reads";
    let arn = given_parameter(&router, setup, &name, value).await;
    let role_arn = given_role(
        &router,
        setup,
        "cx-unauthenticated-role",
        Some(json!([{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "ssm:GetParameters"],
            "Resource": "*",
        }])),
    )
    .await;
    let profile = given_profile(
        &router,
        setup,
        "cxopen",
        Some(json!({
            "interfaceDefaults": { "http": { "authentication": { "none": true } } },
        })),
        None,
    )
    .await;
    let (status, read) =
        cloud_extensions(&router, "GET", &format!("/profiles/{profile}"), None).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected GetProfile to answer 200, got {status}: {read}"
    );
    assert_eq!(
        read.pointer("/extensionDefaults/interfaceDefaults/http/authentication"),
        Some(&json!({ "none": true })),
        "case {setup:?}: expected the profile to project the authentication it was created \
         with, got {read}"
    );
    let layer_arn = runtime_layer_arn(&router, setup).await;
    let function = "cx-unauthenticated-probe";
    given_function(&router, setup, function, &role_arn, &layer_arn, &profile).await;

    // An UNSIGNED read is served the parameter's own output document.
    let case = "an unsigned read where clients need not authenticate";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameter", "sign": false, "body": { "Name": name } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Name"],
        json!(name),
        "case {case:?}: expected the name the request asked for, got {document}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(value),
        "case {case:?}: expected the stored value, got {document}"
    );
    assert_eq!(
        document["Parameter"]["Version"],
        json!(1),
        "case {case:?}: expected the first version of a just-written parameter, got {document}"
    );
    assert_eq!(
        document["Parameter"]["ARN"],
        json!(arn),
        "case {case:?}: expected the ARN Parameter Store reports for it, got {document}"
    );

    // A signed one is served there too: the mode admits an unauthenticated client, and admits
    // the client that authenticates as well.
    let case = "a signed read where clients need not authenticate";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameter", "body": { "Name": name } }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(value),
        "case {case:?}: expected the stored value, got {document}"
    );

    // A path no entry of the profile binds serves nothing, however the client presented itself.
    let case = "a path no entry of the profile binds";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sign": false,
            "path": UNBOUND_PATH,
            "body": { "Name": name },
        }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        REFUSED_STATUS,
        UNKNOWN_OPERATION_TYPE,
        UNKNOWN_OPERATION_MESSAGE,
        &[value],
    );

    // And an operation the approved capability does not name is no call of the interface: the
    // extension was approved to READ parameters, so nothing serves a write.
    let case = "an operation the approved capability does not name";
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "PutParameter",
            "path": INTERFACE_PATH,
            "body": { "Name": name, "Value": "written through the interface", "Type": "String" },
        }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        REFUSED_STATUS,
        UNKNOWN_OPERATION_TYPE,
        UNKNOWN_OPERATION_MESSAGE,
        &[],
    );
    let held = ssm(
        &router,
        case,
        "GetParameter",
        &json!({ "Name": name }),
    )
    .await;
    assert_eq!(
        held["Parameter"]["Value"],
        json!(value),
        "case {case:?}: expected the parameter to be unchanged, got {held}"
    );
}

/// RULE: the runtime serves what the profile its environment NAMES binds, so an environment
/// naming a profile the control plane holds none of serves no call at all — the runtime cannot
/// resolve the profile it was configured with.
#[tokio::test]
async fn an_environment_naming_a_profile_that_does_not_exist_serves_no_call() {
    let _stream = one_invocation_stream_at_a_time().await;
    let case = "a function configured against a profile nothing created";
    let router = interface_router();

    let name = format!("{PARAMETER_PREFIX}/unconfigured");
    let value = "the value no unresolved runtime serves";
    given_parameter(&router, case, &name, value).await;
    let role_arn = given_role(
        &router,
        case,
        "cx-unresolved-role",
        Some(json!([{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "ssm:GetParameters"],
            "Resource": "*",
        }])),
    )
    .await;
    let layer_arn = runtime_layer_arn(&router, case).await;
    let function = "cx-unresolved-probe";
    given_function(&router, case, function, &role_arn, &layer_arn, "cxabsent").await;

    let answered = invoked(
        &router,
        case,
        function,
        &json!({ "target": "GetParameter", "body": { "Name": name } }),
    )
    .await;
    asserted_refusal(
        case,
        &answered,
        502,
        PROFILE_NOT_FOUND_TYPE,
        PROFILE_NOT_FOUND_MESSAGE,
        &[value],
    );
    let (status, listed) =
        cloud_extensions(&router, "GET", "/profiles?name=cxabsent", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListProfiles to answer 200, got {status}: {listed}"
    );
    assert_eq!(
        listed["items"],
        json!([]),
        "case {case:?}: expected the named profile not to exist, got {listed}"
    );
}

/// The inline policy one role below carries, written through IAM's own `PutRolePolicy` so the
/// document in force is the one that service resolves for the role.
async fn given_role_policy(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    statements: &Value,
) {
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let (status, written) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", "extension-reads"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutRolePolicy on {role_name:?} to answer 200, got {status}: \
         {written}"
    );
}

/// Create the role `name` TRUSTED BY `principal_arn` — the role whose sessions may assume it —
/// carrying `statements` as its one inline policy, and answer the ARN IAM persisted.
///
/// Not [`given_role`]: that one is trusted by the Lambda service, which is what makes a role one
/// `CreateFunction` accepts. An extension's execution role is assumed by the runtime's own
/// principal instead ("The role must be assumable by the Cloud Extensions Runtime's principal"),
/// which inside an execution environment is the session of the function's own role.
async fn given_role_trusted_by(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    principal_arn: &str,
    statements: &Value,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": principal_arn },
            "Action": ["sts:AssumeRole", "sts:TagSession"],
        }],
    })
    .to_string();
    let (status, created) = iam(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateRole {name:?} to answer 200, got {status}: {created}"
    );
    given_role_policy(router, case, name, statements).await;
    element(&created, "Arn")
}

/// The sentence a refusal the CALLED SERVICE worded carries. Such a document is handed back
/// exactly as that service wrote it, so the key its sentence stands under is that service's own
/// (`message`, and `Message` where its own model names it so) rather than the interface's.
fn service_refusal_message(case: &str, document: &Value) -> String {
    document
        .get("message")
        .or_else(|| document.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal sentence in {document}"))
        .to_string()
}

/// The name the entry of every profile above carries, which is the name in the extension's own id
/// ("Defaults to the name in the extension's id") — and so the name the runtime opens the session
/// of that entry's execution role under.
const ENTRY_NAME: &str = "parameterstore";

/// The role names of the table below: the function's own, which carries no Parameter Store grant
/// at all, and the profile entry's, which carries the only grant on the parameter it reads.
const FUNCTION_ROLE: &str = "cx-role-fn";
/// See [`FUNCTION_ROLE`].
const EXTENSION_ROLE: &str = "cx-role-ext";

/// The class and the sentence Parameter Store refuses a read no identity-based policy allows
/// with, as IAM words one.
const ACCESS_DENIED_TYPE: &str = "AccessDeniedException";

/// RULE: a call the extension interface serves is made UNDER THE IAM ROLE the profile entry names
/// as its `executionRole` — "The IAM role an extension assumes when calling AWS services" — so it
/// is served exactly what THAT role's policies allow and refused what they withhold, with the
/// refusal naming that role's own assumed-role session, whatever the calling function's own role
/// allows; an entry naming no role is served as the calling function's identity instead.
///
/// The rows differ along what the rule generalises over: which parameter is read (one the entry's
/// role allows, one it withholds), HOW the client reached the interface (a request the handler
/// signed itself, and an SDK client built with the interface's own endpoint), what the role's
/// policy says at the time of the read (withholding the parameter, then widened to it), and
/// whether the entry names an execution role at all.
#[tokio::test]
async fn the_interface_calls_under_the_execution_role_the_profile_entry_names() {
    let _stream = one_invocation_stream_at_a_time().await;
    let setup = "the parameters, the two roles, the profile and the function of the role table";
    let router = interface_router();

    let allowed = format!("{PARAMETER_PREFIX}/allowed");
    let allowed_value = "the value the entry's role may read";
    let withheld = format!("{PARAMETER_PREFIX}/withheld");
    let withheld_value = "the value only a widened policy reads";
    let allowed_arn = given_parameter(&router, setup, &allowed, allowed_value).await;
    let withheld_arn = given_parameter(&router, setup, &withheld, withheld_value).await;

    // The EXTENSION role's ARN is known before it exists: it is what the function's own role is
    // granted the assume on, and what the entry is created naming.
    let account = engine::emulator_account_id();
    let extension_arn = format!("arn:aws:iam::{account}:role/{EXTENSION_ROLE}");
    // The function's own role: it may assume the extension's role and nothing else. It carries no
    // Parameter Store grant at all, so every read the interface serves below is served on the
    // entry's role rather than on this one.
    let function_role = given_role(
        &router,
        setup,
        FUNCTION_ROLE,
        Some(json!([{
            "Effect": "Allow",
            "Action": ["sts:AssumeRole", "sts:TagSession"],
            "Resource": extension_arn,
        }])),
    )
    .await;
    // The entry's own execution role: assumable by the function's role, and allowed the reads of
    // exactly ONE of the two parameters.
    let read_one = json!([{
        "Effect": "Allow",
        "Action": ["ssm:GetParameter", "ssm:GetParameters"],
        "Resource": allowed_arn,
    }]);
    let extension_role = given_role_trusted_by(
        &router,
        setup,
        EXTENSION_ROLE,
        &function_role,
        &read_one,
    )
    .await;
    assert_eq!(
        extension_role, extension_arn,
        "case {setup:?}: expected IAM to hold the extension role at {extension_arn:?}, got \
         {extension_role:?}"
    );

    let profile = given_profile(&router, setup, "cxassumed", None, Some(&extension_arn)).await;
    let (status, entry) = cloud_extensions(
        &router,
        "GET",
        &format!("/profiles/{profile}/entries/{ENTRY_NAME}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected GetProfileEntry to answer 200, got {status}: {entry}"
    );
    assert_eq!(
        entry["executionRole"],
        json!(extension_arn),
        "case {setup:?}: expected the entry to project the role it was created with, got {entry}"
    );
    let layer_arn = runtime_layer_arn(&router, setup).await;
    let function = "cx-assumed-probe";
    given_function(&router, setup, function, &function_role, &layer_arn, &profile).await;

    // The refusal the entry's role earns on the parameter its policy withholds: IAM's own
    // sentence, naming the session of THAT role rather than the calling function's.
    let refusal_naming = |role: &str, parameter: &str| {
        format!(
            "User: arn:aws:sts::{account}:assumed-role/{role}/{ENTRY_NAME} is not authorized to \
             perform: ssm:GetParameter on resource: {parameter} because no identity-based policy \
             allows the ssm:GetParameter action"
        )
    };

    // The parameter the ENTRY's role allows is served — through a request the handler signed
    // itself, and through an SDK client built with the interface's own endpoint — even though the
    // function's own role carries no grant on it at all.
    for (case, sdk_client) in [
        ("a signed read of the parameter the entry's role allows", false),
        ("the same read through an SDK client of the interface", true),
    ] {
        let answered = invoked(
            &router,
            case,
            function,
            &json!({
                "target": "GetParameter",
                "sdk_client": sdk_client,
                "body": { "Name": allowed },
            }),
        )
        .await;
        let (status, document) = answered_document(case, &answered);
        assert_eq!(
            status, SERVED_STATUS,
            "case {case:?}: expected HTTP 200, got {answered}"
        );
        assert_eq!(
            document["Parameter"]["Value"],
            json!(allowed_value),
            "case {case:?}: expected the stored value, got {document}"
        );
        assert_eq!(
            document["Parameter"]["ARN"],
            json!(allowed_arn),
            "case {case:?}: expected the ARN Parameter Store reports for it, got {document}"
        );
    }

    // The parameter that role WITHHOLDS is refused, and the refusal names the entry's own role:
    // the read was authorized against the role the extension assumed, not against the identity
    // that asked for it.
    for (case, sdk_client) in [
        ("a signed read of the parameter the entry's role withholds", false),
        ("the same withheld read through an SDK client", true),
    ] {
        let answered = invoked(
            &router,
            case,
            function,
            &json!({
                "target": "GetParameter",
                "sdk_client": sdk_client,
                "body": { "Name": withheld },
            }),
        )
        .await;
        let (status, document) = answered_document(case, &answered);
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP 400, got {answered}"
        );
        assert_eq!(
            document["__type"],
            json!(ACCESS_DENIED_TYPE),
            "case {case:?}: expected the class {ACCESS_DENIED_TYPE:?}, got {document}"
        );
        assert_eq!(
            service_refusal_message(case, &document),
            refusal_naming(EXTENSION_ROLE, &withheld_arn),
            "case {case:?}: expected the refusal to name the entry's own role, got {document}"
        );
        let text = document.to_string();
        for value in [withheld_value, FUNCTION_ROLE] {
            assert!(
                !text.contains(value),
                "case {case:?}: expected the refusal to carry none of {value:?}, got {document}"
            );
        }
    }

    // WIDENED: the same read is served once the entry's role is allowed it, with nothing about
    // the function, the profile or the entry changed.
    let case = "the withheld read once the entry's role is allowed it";
    given_role_policy(
        &router,
        case,
        EXTENSION_ROLE,
        &json!([{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "ssm:GetParameters"],
            "Resource": [allowed_arn, withheld_arn],
        }]),
    )
    .await;
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sdk_client": true,
            "body": { "Name": withheld },
        }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected HTTP 200, got {answered}"
    );
    assert_eq!(
        document["Parameter"]["Value"],
        json!(withheld_value),
        "case {case:?}: expected the stored value, got {document}"
    );

    // And an entry naming NO execution role is served as the calling function's own identity —
    // which here carries no Parameter Store grant, so the refusal names the FUNCTION's role and
    // the session Lambda opens for it.
    let case = "a read where the entry names no execution role";
    let (status, cleared) = cloud_extensions(
        &router,
        "PATCH",
        &format!("/profiles/{profile}/entries/{ENTRY_NAME}"),
        Some(&json!({ "executionRole": "" })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateProfileEntry to answer 200, got {status}: {cleared}"
    );
    assert_eq!(
        cleared.get("executionRole"),
        None,
        "case {case:?}: expected the cleared entry to name no role, got {cleared}"
    );
    let answered = invoked(
        &router,
        case,
        function,
        &json!({
            "target": "GetParameter",
            "sdk_client": true,
            "body": { "Name": allowed },
        }),
    )
    .await;
    let (status, document) = answered_document(case, &answered);
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP 400, got {answered}"
    );
    assert_eq!(
        document["__type"],
        json!(ACCESS_DENIED_TYPE),
        "case {case:?}: expected the class {ACCESS_DENIED_TYPE:?}, got {document}"
    );
    let message = service_refusal_message(case, &document);
    assert!(
        message.contains(&format!("assumed-role/{FUNCTION_ROLE}/"))
            && !message.contains(EXTENSION_ROLE),
        "case {case:?}: expected the refusal to name the function's own role, got {document}"
    );

    // The parameters are unchanged where their owner reads them: nothing the interface served or
    // refused wrote anything.
    for (name, value) in [(&allowed, allowed_value), (&withheld, withheld_value)] {
        let held = ssm(
            &router,
            "the parameters after the reads",
            "GetParameter",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            held["Parameter"]["Value"],
            json!(value),
            "case \"the parameters after the reads\": expected {name:?} to be unchanged, got \
             {held}"
        );
    }
}
