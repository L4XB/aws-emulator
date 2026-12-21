// SPDX-License-Identifier: CC0-1.0

//! The TEXT a state conflict carries, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rule under test, asserted over a SET of operations and a SET of management statuses
//! rather than one request: when the appliance a request names stands in a management status
//! the operation does not admit, the call is refused 409 `ConflictException` whose message
//! names THAT operation, the appliance's own 36-character identifier (never the whole ARN),
//! the status the appliance stands in and — for an operation that admits only particular
//! statuses — the status it has to stand in instead:
//!
//! ```text
//! Cannot <operation> appliance <identifier>: appliance is in state <status>[; must be <admitted>].
//! ```
//!
//! The same call against an appliance the operation DOES admit is served, so each refusal is
//! about the status and not about the call.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "eu-west-1";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// One operation whose refusal is under test: the call to make, the words its refusal names
/// the operation by, and the statuses that refusal states as the admitted ones (empty for an
/// operation whose refusal states none).
struct Refused {
    operation: Operation,
    action: &'static str,
    admitted: &'static [&'static str],
}

/// The calls a case makes, each named by the operation it invokes.
#[derive(Clone, Copy, Debug)]
enum Operation {
    UpdateAppliance,
    PutAgentUpgradeSettings,
    TagResource,
    GetActivationCredentials,
    ForceDeleteAppliance,
}

/// Every operation this service refuses against an appliance whose deletion has been asked
/// for, with the sentence each one's refusal is worded by. `AVAILABLE` is the status the
/// refusal of a call that CHANGES an appliance states as the admitted one; the read of an
/// appliance's activation credentials states none.
const REFUSED_WHILE_LEAVING: &[Refused] = &[
    Refused {
        operation: Operation::UpdateAppliance,
        action: "update",
        admitted: &[state::STATUS_AVAILABLE],
    },
    Refused {
        operation: Operation::PutAgentUpgradeSettings,
        action: "put agent upgrade settings for",
        admitted: &[state::STATUS_AVAILABLE],
    },
    Refused {
        operation: Operation::TagResource,
        action: "tag",
        admitted: &[state::STATUS_AVAILABLE],
    },
    Refused {
        operation: Operation::GetActivationCredentials,
        action: "get activation credentials for",
        admitted: &[],
    },
];

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every case decides its own time: with the clock stopped, no transition falls due
        // until a case advances it, so a status asserted here cannot depend on how fast the
        // host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    /// Move this emulator's clock on past a transition's span, which is how a case crosses
    /// one without waiting for it.
    fn settle(&self) {
        ::service_common::clock::advance(
            &*self.engine,
            state::TRANSITION_SPAN + Duration::from_secs(1),
        )
        .expect("the in-memory engine holds a clock");
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance that must be accepted, answering its `ApplianceArn`.
    async fn create_appliance(&self, name: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": "EC2",
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(name, 201);
        answer.text(name, "ApplianceArn")
    }

    /// Invoke `operation` against `appliance_arn`, each with a body its own model admits.
    async fn invoke(&self, operation: Operation, appliance_arn: &str) -> Answer {
        let appliance = format!("/appliances/appliance/{}", encoded(appliance_arn));
        match operation {
            Operation::UpdateAppliance => {
                self.call(
                    "PATCH",
                    &appliance,
                    Some(json!({ "ApplianceName": "renamed" })),
                )
                .await
            }
            Operation::PutAgentUpgradeSettings => {
                self.call(
                    "PUT",
                    &format!("{appliance}/agent-upgrade-settings"),
                    Some(json!({ "EnableAutoUpgrade": false })),
                )
                .await
            }
            Operation::TagResource => {
                self.call(
                    "POST",
                    &format!("/tags/{}/add", encoded(appliance_arn)),
                    Some(json!({ "Tags": { "Env": "prod" } })),
                )
                .await
            }
            Operation::GetActivationCredentials => {
                self.call(
                    "GET",
                    &format!(
                        "/appliances/activation-credentials/{}",
                        encoded(appliance_arn)
                    ),
                    None,
                )
                .await
            }
            Operation::ForceDeleteAppliance => {
                self.call("DELETE", &format!("{appliance}?force=true"), None)
                    .await
            }
        }
    }

    async fn delete_appliance(&self, case: &str, appliance_arn: &str) {
        let answer = self
            .call(
                "DELETE",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
    }

    /// The management status the appliance stands in, read back through `GetAppliance`.
    async fn held_status(&self, case: &str, appliance_arn: &str) -> String {
        let answer = self
            .call(
                "GET",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
        answer.text(case, "ApplianceManagementStatus")
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':']).next().unwrap_or(raw).to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }
}

/// Percent-encode the reserved characters an appliance ARN carries so the whole ARN fits the
/// single URI label these operations bind it to: `:` and `/` are path delimiters
/// (RFC 3986 section 2.2).
fn encoded(appliance_arn: &str) -> String {
    appliance_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// The 36-character identifier an `ApplianceArn` ends with, as its modelled pattern
/// publishes it (`:appliance:[a-zA-Z0-9-]{36}$`).
fn appliance_id(appliance_arn: &str) -> String {
    appliance_arn
        .rsplit_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| appliance_arn.to_string())
}

/// The sentence a state conflict is worded by, for one operation, one appliance and one
/// status.
fn expected_message(
    action: &str,
    appliance_arn: &str,
    status: &str,
    admitted: &[&str],
) -> String {
    let requirement = if admitted.is_empty() {
        String::new()
    } else {
        format!("; must be {}", admitted.join(" or "))
    };
    format!(
        "Cannot {action} appliance {}: appliance is in state {status}{requirement}.",
        appliance_id(appliance_arn)
    )
}

#[tokio::test]
async fn a_call_an_appliance_on_its_way_out_cannot_serve_names_the_operation_and_the_status() {
    // Both statuses a deletion puts an appliance through: the wait for it to confirm the
    // deletion, and the deletion itself.
    for refused in REFUSED_WHILE_LEAVING {
        for (stage, cross_the_span, expected_status) in [
            ("while deleting", false, state::STATUS_DELETING),
            ("once deleted", true, state::STATUS_DELETED),
        ] {
            let case = format!("{:?} {stage}", refused.operation);
            // A fresh emulator per case, so no other case's store can decide this one.
            let emulator = Emulator::new();
            let arn = emulator.create_appliance(&case).await;
            emulator.settle();

            // The appliance the operation DOES admit is served, so the refusal below is
            // about the status and not about the call.
            let served = emulator.invoke(refused.operation, &arn).await;
            assert_ne!(
                served.status, 409,
                "case {case:?}: an available appliance must serve this call, got {} ({})",
                served.status, served.document
            );

            emulator.delete_appliance(&case, &arn).await;
            if cross_the_span {
                emulator.settle();
            }
            assert_eq!(
                emulator.held_status(&case, &arn).await,
                expected_status,
                "case {case:?}: the case must drive the appliance into {expected_status}"
            );

            let answer = emulator.invoke(refused.operation, &arn).await;
            answer.expect_status(&case, 409);
            assert_eq!(
                answer.error_code(),
                "ConflictException",
                "case {case:?}: got {}",
                answer.document
            );
            let expected =
                expected_message(refused.action, &arn, expected_status, refused.admitted);
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
            // The appliance is named by its own identifier, never by the whole ARN.
            assert!(
                !answer.message().contains(&arn),
                "case {case:?}: the refusal names the identifier, not the whole ARN, got {:?}",
                answer.message()
            );
        }
    }
}

#[tokio::test]
async fn a_force_delete_states_the_statuses_it_is_admitted_from() {
    // Every status an appliance reaches here that `DeleteApplianceInput$Force` does not
    // admit: the appliance being brought up, and the appliance that is up.
    for (stage, cross_the_span, expected_status) in [
        ("while pending", false, state::STATUS_PENDING),
        ("once available", true, state::STATUS_AVAILABLE),
    ] {
        let case = format!("a force delete {stage}");
        let emulator = Emulator::new();
        let arn = emulator.create_appliance(&case).await;
        if cross_the_span {
            emulator.settle();
        }
        assert_eq!(
            emulator.held_status(&case, &arn).await,
            expected_status,
            "case {case:?}: the case must drive the appliance into {expected_status}"
        );

        let answer = emulator
            .invoke(Operation::ForceDeleteAppliance, &arn)
            .await;
        answer.expect_status(&case, 409);
        assert_eq!(
            answer.error_code(),
            "ConflictException",
            "case {case:?}: got {}",
            answer.document
        );
        // The statuses the refusal states are the ones the model publishes for `Force`.
        let expected = expected_message(
            "force delete",
            &arn,
            expected_status,
            state::FORCE_DELETABLE_STATUSES,
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().contains(&arn),
            "case {case:?}: the refusal names the identifier, not the whole ARN, got {:?}",
            answer.message()
        );

        // A refused force changes nothing: the appliance still stands where it did, and the
        // delete it DOES admit is still served.
        assert_eq!(
            emulator.held_status(&case, &arn).await,
            expected_status,
            "case {case:?}: a refused force must leave the appliance alone"
        );
        emulator.delete_appliance(&case, &arn).await;
    }
}
