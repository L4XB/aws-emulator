// SPDX-License-Identifier: CC0-1.0

//! The activation credentials of an appliance, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `GetActivationCredentials` REPORTS the activation credentials the stored appliance
//!   holds — the token the create minted and the instant it expires — so the create, this
//!   read and a second read of it agree member for member, in every environment the
//!   appliance runs in and every management status it serves them in;
//! * an appliance whose deletion has been asked for has nothing left to activate, so the
//!   read is REFUSED 409 `ConflictException` naming this operation, the appliance's own
//!   identifier and the status it stands in;
//! * each appliance has credentials of its OWN: no two appliances report one token;
//! * the operation is `@readonly`, so reading changes nothing a later caller sees — not the
//!   token, not its expiry and not the appliance's status;
//! * an `ApplianceArn` this emulator holds no appliance for, in the Region the request was
//!   signed for, is REFUSED 404 `ResourceNotFoundException` naming the appliance, never
//!   answered with a token nothing minted.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES;
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "ap-southeast-2";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// The members `GetActivationCredentialsOutput` carries
/// (`smithy_query(query="operation",operation="GetActivationCredentials")`): the two the
/// model makes `@required` and the two optional ones addressing the appliance image.
const CREDENTIAL_MEMBERS: [&str; 4] = [
    "ActivationToken",
    "ActivationTokenExpiresAt",
    "Image",
    "AwsOvaImageRootCertificateDownloadUrl",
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

    /// Create an appliance that must be accepted, answering the whole create response: the
    /// credentials it carries are what every later read is held against.
    async fn create_appliance(&self, name: &str, environment_type: &str) -> Answer {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": environment_type,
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
        answer
    }

    async fn activation_credentials(&self, appliance_arn: &str) -> Answer {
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

    async fn get_appliance(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/appliances/appliance/{}", encoded(appliance_arn)),
            None,
        )
        .await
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

/// Percent-encode the one reserved character an `ApplianceArn` carries so the whole ARN
/// fits the single URI label these operations bind it to: `:` is a path delimiter
/// (RFC 3986 section 2.2).
fn encoded(appliance_arn: &str) -> String {
    appliance_arn.replace('%', "%25").replace(':', "%3A")
}

/// The 36-character identifier an `ApplianceArn` ends with, as its modelled pattern
/// publishes it (`:appliance:[a-zA-Z0-9-]{36}$`).
fn appliance_id(appliance_arn: &str) -> String {
    appliance_arn
        .rsplit_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| appliance_arn.to_string())
}

#[tokio::test]
async fn the_credentials_a_create_minted_are_what_a_read_reports() {
    // Every environment an appliance runs in (`ApplianceEnvironmentType`), caught in every
    // management status it serves its credentials in: the credentials belong to the
    // appliance, so what is reported is the stored record whatever the appliance is doing.
    for environment_type in APPLIANCE_ENVIRONMENT_TYPE_VALUES {
        for (stage, expected_status) in [
            ("while pending", state::STATUS_PENDING),
            ("once available", state::STATUS_AVAILABLE),
        ] {
            let case = format!("a {environment_type} appliance {stage}");
            // A fresh emulator per case, so neither the quota nor another case's store can
            // decide this one.
            let emulator = Emulator::new();
            let created = emulator
                .create_appliance(&case, environment_type)
                .await;
            let arn = created.text(&case, "ApplianceArn");
            if expected_status != state::STATUS_PENDING {
                emulator.settle();
            }

            // The appliance really is in the status this case means to catch it in.
            let appliance = emulator.get_appliance(&arn).await;
            appliance.expect_status(&case, 200);
            assert_eq!(
                appliance.text(&case, "ApplianceManagementStatus"),
                expected_status,
                "case {case:?}: got {}",
                appliance.document
            );

            let answer = emulator.activation_credentials(&arn).await;
            answer.expect_status(&case, 200);

            // Member for member the create's own answer: the token, its expiry and the
            // image information all come out of the ONE stored record.
            for member in CREDENTIAL_MEMBERS {
                assert_eq!(
                    answer.document[member], created.document[member],
                    "case {case:?}: the {member} reported must be the one the create \
                     answered, got {} against {}",
                    answer.document, created.document
                );
            }

            // The token is a minted secret, not a value derived from the request: it names
            // neither the appliance nor its own appliance's identifier.
            let token = answer.text(&case, "ActivationToken");
            assert!(
                !token.is_empty(),
                "case {case:?}: an ActivationToken must be reported, got {}",
                answer.document
            );
            for echoed in [case.as_str(), arn.as_str(), appliance_id(&arn).as_str()] {
                assert!(
                    !token.contains(echoed),
                    "case {case:?}: the token must not be derived from {echoed:?}, got \
                     {token:?}"
                );
            }

            // The expiry is an instant after the appliance was created, and exactly the
            // span this emulator issues a token for.
            let created_at = created.document["CreatedAt"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: a CreatedAt, got {}", created.document));
            let expires_at = answer.document["ActivationTokenExpiresAt"]
                .as_f64()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: an ActivationTokenExpiresAt, got {}",
                        answer.document
                    )
                });
            assert_eq!(
                expires_at - created_at,
                state::ACTIVATION_TOKEN_VALIDITY.as_secs_f64(),
                "case {case:?}: the token must expire one validity span after the appliance \
                 was created, got {expires_at} against {created_at}"
            );

            // Reading reports the same credentials again and moves nothing: the operation
            // is `@readonly`, so a second caller sees exactly what the first one did.
            let again = emulator.activation_credentials(&arn).await;
            again.expect_status(&case, 200);
            for member in CREDENTIAL_MEMBERS {
                assert_eq!(
                    again.document[member], answer.document[member],
                    "case {case:?}: a second read must report the same {member}, got {} \
                     against {}",
                    again.document, answer.document
                );
            }
            let after = emulator.get_appliance(&arn).await;
            after.expect_status(&case, 200);
            assert_eq!(
                after.text(&case, "ApplianceManagementStatus"),
                expected_status,
                "case {case:?}: reading the credentials must move no status, got {}",
                after.document
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_on_its_way_out_serves_no_credentials() {
    // Both statuses a deletion puts an appliance through — the wait for it to confirm the
    // deletion, and the deletion itself — in every environment an appliance runs in: once a
    // deletion has been asked for there is nothing left for a credential to activate.
    for environment_type in APPLIANCE_ENVIRONMENT_TYPE_VALUES {
        for (stage, cross_the_span, expected_status) in [
            ("while deleting", false, state::STATUS_DELETING),
            ("once deleted", true, state::STATUS_DELETED),
        ] {
            let case = format!("a {environment_type} appliance {stage}");
            let emulator = Emulator::new();
            let arn = emulator
                .create_appliance(&case, environment_type)
                .await
                .text(&case, "ApplianceArn");
            emulator.settle();
            emulator.delete_appliance(&case, &arn).await;
            if cross_the_span {
                emulator.settle();
            }
            // The appliance really is in the status this case means to catch it in.
            let appliance = emulator.get_appliance(&arn).await;
            appliance.expect_status(&case, 200);
            assert_eq!(
                appliance.text(&case, "ApplianceManagementStatus"),
                expected_status,
                "case {case:?}: got {}",
                appliance.document
            );

            let answer = emulator.activation_credentials(&arn).await;
            answer.expect_status(&case, 409);
            assert_eq!(
                answer.error_code(),
                "ConflictException",
                "case {case:?}: got {}",
                answer.document
            );
            // The refusal names this operation, the appliance's own identifier and where it
            // stands, and carries no credential at all.
            let expected = format!(
                "Cannot get activation credentials for appliance {}: appliance is in state \
                 {expected_status}.",
                appliance_id(&arn)
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );
            for member in CREDENTIAL_MEMBERS {
                assert!(
                    answer.document[member].is_null(),
                    "case {case:?}: a refused read must report no {member}, got {}",
                    answer.document
                );
            }
        }
    }
}

#[tokio::test]
async fn every_appliance_reports_its_own_credentials() {
    let emulator = Emulator::new();
    // Several appliances, created in both environments: each one's token is its own, and a
    // read of one never answers with another's.
    let mut tokens: BTreeSet<String> = BTreeSet::new();
    let mut arns: Vec<(String, String)> = Vec::new();
    for (index, environment_type) in APPLIANCE_ENVIRONMENT_TYPE_VALUES
        .iter()
        .cycle()
        .take(4)
        .enumerate()
    {
        let case = format!("appliance-{index}");
        let created = emulator.create_appliance(&case, environment_type).await;
        let arn = created.text(&case, "ApplianceArn");
        let token = created.text(&case, "ActivationToken");
        assert!(
            tokens.insert(token.clone()),
            "case {case:?}: every appliance must hold its own token, got {token:?} twice"
        );
        arns.push((case, arn));
    }

    for (case, arn) in &arns {
        let answer = emulator.activation_credentials(arn).await;
        answer.expect_status(case, 200);
        let token = answer.text(case, "ActivationToken");
        assert!(
            tokens.contains(&token),
            "case {case:?}: the token reported must be one a create minted, got {token:?}"
        );
        // And it is THIS appliance's token: no other appliance reports it.
        for (other_case, other_arn) in &arns {
            if other_arn == arn {
                continue;
            }
            let other = emulator.activation_credentials(other_arn).await;
            other.expect_status(other_case, 200);
            assert_ne!(
                other.text(other_case, "ActivationToken"),
                token,
                "case {case:?}: {other_case} must not report this appliance's token"
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_this_emulator_does_not_hold_is_refused_by_naming_it() {
    let emulator = Emulator::new();
    // An appliance belongs to the Region its create was signed for, so an ARN minted
    // elsewhere names no appliance here; so does an ARN of the modelled form that nothing
    // minted, in any of the identifier forms the pattern admits.
    let elsewhere = emulator
        .create_appliance("minted-here", "EC2")
        .await
        .text("minted-here", "ApplianceArn")
        .replace(REGION, "us-east-2");
    let account = ::engine::emulator_account_id();
    let mut cases: Vec<(String, String)> = vec![("an ARN of another Region".to_string(), elsewhere)];
    // Identifiers of the modelled width (36 characters of `[a-zA-Z0-9-]`) that nothing mints.
    for id in [
        "00000000-0000-4000-8000-000000000000",
        "ffffffff-ffff-4fff-bfff-ffffffffffff",
        "AAAAAAAABBBBCCCCDDDDEEEEEEEEEEEE1234",
    ] {
        cases.push((
            format!("the unminted identifier {id}"),
            format!("arn:aws:backup-external:{REGION}:{account}:appliance:{id}"),
        ));
    }

    for (case, arn) in cases {
        let answer = emulator.activation_credentials(&arn).await;
        answer.expect_status(&case, 404);
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: got {}",
            answer.document
        );
        // The refusal names the appliance the caller asked for, which is the one thing it
        // has to correct.
        assert!(
            answer.message().contains(&appliance_id(&arn)),
            "case {case:?}: the refusal must name the appliance asked for, got {:?}",
            answer.message()
        );
        assert!(
            answer.document["ActivationToken"].is_null(),
            "case {case:?}: a refused call must report no token, got {}",
            answer.document
        );
    }
}
