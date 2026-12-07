// SPDX-License-Identifier: CC0-1.0

//! A started `DeleteStateMachine` REACHES the gone state on the assembled emulator — the
//! configuration a client drives, with request signatures verified and every service
//! mounted on one engine.
//!
//! RULE: `DeleteStateMachine` "is an asynchronous operation. It sets the state machine's
//! status to DELETING and begins the deletion process", and what it waits for is the
//! condition the same documentation states — "a state machine is deleted only when all its
//! executions are completed". A machine with nothing left to wait for is therefore REMOVED,
//! and from then on every read of that ARN answers the modelled `StateMachineDoesNotExist`
//! rather than a description of a record that is gone.
//!
//! The rows differ along what the rule generalises over: the definition the machine carries
//! (a single `Pass`, and a `Parallel` state carrying a retrier), whether the create tagged
//! it, and the workflow type (`STANDARD`, whose deletion waits for its runs, and `EXPRESS`,
//! for which "the deletion happens eventually (usually in less than a minute)").
//!
//! Nothing here is asserted against the clock: each read loops until the ANSWER CHANGES, or
//! a deadline far longer than any span the emulator holds a deletion open for passes.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_emulator_router::{build_router, InMemoryEngine};
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-east-1";

/// The role every state machine below declares. The control plane does not resolve it, so
/// nothing here depends on the account holding it.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StatesExecutionRole";

/// The refusal a read of a state machine the store no longer holds answers.
const DOES_NOT_EXIST: &str = "StateMachineDoesNotExist";

/// How long a loop waits for the deletion to go through before giving up: generous next to
/// every span this emulator holds a deletion open for, because what it waits for is the
/// answer changing.
const DELETION_DEADLINE: Duration = Duration::from_secs(90);

/// How long one read pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(250);

/// The credential every call below signs with: the pair this process publishes once request
/// authentication is on.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(
        &self,
        mut request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        let identity = Credentials::new(&self.key_id, &self.secret, None, None, "test").into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(REGION)
            .name(signing_name)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("the signing parameters are complete")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }
}

/// One signed Step Functions call (`awsJson1_0`, `AWSStepFunctions.<Operation>`) on the
/// regional endpoint. Answers the status and the parsed body.
async fn call(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let host = format!("states.{REGION}.amazonaws.com");
    let built = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
        .body(body.to_string().into_bytes())
        .expect("the test request is well formed");
    let signed = signer.sign(built, "states");
    let (parts, payload) = signed.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(payload));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Step Functions call that must answer 200.
async fn ok(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = call(router, signer, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Step Functions {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// The error code a non-200 answer carried, or the empty string for a success.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// One row: how the machine was created, which is what the rule generalises over.
struct Row {
    case: &'static str,
    definition: &'static str,
    machine_type: &'static str,
    tagged: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a STANDARD machine carrying a single Pass state, untagged",
            definition: r#"{"StartAt":"Hello","States":{"Hello":{"Type":"Pass","Result":{"msg":"hi"},"End":true}}}"#,
            machine_type: "STANDARD",
            tagged: false,
        },
        Row {
            case: "a tagged STANDARD machine whose Parallel state carries a retrier",
            definition: r#"{"StartAt":"Guarded","States":{"Guarded":{"Type":"Parallel","Branches":[{"StartAt":"Noop","States":{"Noop":{"Type":"Pass","End":true}}}],"Retry":[{"ErrorEquals":["Probe.Flaky"],"MaxAttempts":2,"JitterStrategy":"FULL"}],"End":true}}}"#,
            machine_type: "STANDARD",
            tagged: true,
        },
        Row {
            case: "a tagged EXPRESS machine, the type the service publishes a span for",
            definition: r#"{"StartAt":"Hello","States":{"Hello":{"Type":"Pass","Result":{"msg":"hi"},"End":true}}}"#,
            machine_type: "EXPRESS",
            tagged: true,
        },
    ]
}

/// RULE: a deleted, execution-free state machine is REMOVED, and every later read of its ARN
/// answers `StateMachineDoesNotExist`.
#[test]
fn a_deleted_state_machine_stops_being_described_on_an_authenticating_router() {
    std::thread::Builder::new()
        .name("sfn-deleted-state-machine-is-gone".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

async fn drive() {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Request authentication ON, as the emulator serves traffic: every call below carries
    // the signature this process's keys produce.
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            definition,
            machine_type,
            tagged,
        } = row;
        let mut request = json!({
            "name": format!("retired-{index}"),
            "definition": definition,
            "roleArn": ROLE_ARN,
            "type": machine_type,
        });
        if tagged {
            request["tags"] = json!([{"key": "owner", "value": "probe"}]);
        }
        let created = ok(&router, &signer, case, "CreateStateMachine", &request).await;
        let machine = created["stateMachineArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a stateMachineArn in {created}"))
            .to_string();

        // The machine is there to begin with, and the delete is accepted.
        ok(
            &router,
            &signer,
            case,
            "DescribeStateMachine",
            &json!({"stateMachineArn": &machine}),
        )
        .await;
        ok(
            &router,
            &signer,
            case,
            "DeleteStateMachine",
            &json!({"stateMachineArn": &machine}),
        )
        .await;

        // Read until the answer CHANGES, as a client waiting for the deletion does.
        let deadline = Instant::now() + DELETION_DEADLINE;
        let mut reads = 0usize;
        let answered = loop {
            let (status, body) = call(
                &router,
                &signer,
                "DescribeStateMachine",
                &json!({"stateMachineArn": &machine}),
            )
            .await;
            if status != 200 {
                break error_code(&body);
            }
            reads += 1;
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the deletion to go through, DescribeStateMachine still \
                 answered 200 with {body} after {reads} reads"
            );
            ::tokio::time::sleep(POLL_PAUSE).await;
        };
        assert_eq!(
            answered, DOES_NOT_EXIST,
            "case {case:?}: once the record is gone the read must say so, got {answered:?}"
        );
    }
}
