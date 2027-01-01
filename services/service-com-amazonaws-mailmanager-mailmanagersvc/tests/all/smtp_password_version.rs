// SPDX-License-Identifier: CC0-1.0

//! The SMTP password version an ingress endpoint reports, end to end over the wire.
//!
//! RULE under test: the password configuration a read of an ingress endpoint projects reports
//! the version of the password GENERATION that endpoint currently authenticates senders with —
//! a value generated when that generation is recorded, which for an endpoint nothing has
//! rotated is the instant its password was recorded, rendered in the RFC 3339 form this
//! service's instants travel in. It is never fixed text: a client that detects a rotation by
//! comparing the version it last saw needs a value that belongs to the password, so two
//! endpoints whose passwords were recorded at different instants report different versions,
//! while two reads of one endpoint report the same one (a read changes nothing).
//!
//! The table spans what the rule generalises over: several password-authenticated endpoints,
//! each created with its own password, plus the `IngressPointConfiguration` variants that
//! carry no password at all — a Secrets Manager secret, mutual TLS and an endpoint that
//! authenticates nobody — which report no password configuration to carry a version in.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it
//! pins is the emulator's HTTP behaviour, not an internal helper.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the suite signs for.
const REGION: &str = "eu-west-1";

/// A Secrets Manager secret ARN inside `SecretArn`'s modelled pattern
/// (`smithy_query(query="shape",shape="SecretArn")`).
const SECRET_ARN: &str = "arn:aws:secretsmanager:eu-west-1:123456789012:secret:mail-smtp-aBcDeF";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            // A signed SDK request routes by its SigV4 credential scope, whose 4th field is
            // this service's signing name (`ses`) and whose 3rd is the region the response's
            // ARNs must use.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the rule set and traffic policy an ingress endpoint attaches to, and return their
    /// ids.
    async fn attachments(&self) -> (String, String) {
        let (status, out) = self
            .call(
                "CreateRuleSet",
                json!({ "RuleSetName": "password-version-rules", "Rules": [] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateRuleSet must answer 200, got {status} {out:?}"
        );
        let rule_set_id = out["RuleSetId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateRuleSet returned no RuleSetId: {out:?}"))
            .to_string();

        let (status, out) = self
            .call(
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": "password-version-policy",
                    "PolicyStatements": [],
                    "DefaultAction": "ALLOW",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateTrafficPolicy must answer 200, got {status} {out:?}"
        );
        let traffic_policy_id = out["TrafficPolicyId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateTrafficPolicy returned no TrafficPolicyId: {out:?}"))
            .to_string();

        (rule_set_id, traffic_policy_id)
    }

    /// Create an ingress endpoint and return its `IngressPointId`.
    async fn create(&self, case: &str, body: Value) -> String {
        let (status, out) = self.call("CreateIngressPoint", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateIngressPoint to answer 200, got {status} {out:?}"
        );
        out["IngressPointId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateIngressPoint returned no IngressPointId: {out:?}")
            })
            .to_string()
    }

    /// `GetIngressPoint` on `ingress_point_id`, which must answer 200.
    async fn get(&self, case: &str, ingress_point_id: &str) -> Value {
        let (status, out) = self
            .call(
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetIngressPoint to answer 200, got {status} {out:?}"
        );
        out
    }
}

/// The `SmtpPasswordVersion` a read reported, or `None` where the endpoint reported no password
/// configuration at all.
fn reported_version(out: &Value) -> Option<String> {
    out.get("IngressPointAuthConfiguration")?
        .get("IngressPointPasswordConfiguration")?
        .get("SmtpPasswordVersion")?
        .as_str()
        .map(str::to_string)
}

/// The instant a read reports as the endpoint's `CreatedTimestamp`, in epoch milliseconds.
///
/// `awsJson1_0` renders a modelled timestamp as epoch seconds, so the millisecond the store
/// recorded is the rounded thousandth of it.
fn created_at_millis(case: &str, out: &Value) -> i64 {
    let seconds = out["CreatedTimestamp"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: GetIngressPoint must report a CreatedTimestamp, got {out:?}")
    });
    (seconds * 1_000.0).round() as i64
}

/// Whether `value` is an instant in the RFC 3339 UTC form a modelled timestamp of this service
/// renders to: `YYYY-MM-DDTHH:MM:SS`, optionally a fractional second, and the `Z` zone.
fn is_rfc3339_utc(value: &str) -> bool {
    let Some(civil) = value.strip_suffix('Z') else {
        return false;
    };
    let (date_time, fraction) = match civil.split_once('.') {
        Some((date_time, fraction)) => (date_time, Some(fraction)),
        None => (civil, None),
    };
    let Some((date, time)) = date_time.split_once('T') else {
        return false;
    };
    let shaped = |text: &str, separator: char, widths: [usize; 3]| {
        let parts: Vec<&str> = text.split(separator).collect();
        parts.len() == widths.len()
            && parts.iter().zip(widths).all(|(part, width)| {
                part.len() == width && part.chars().all(|digit| digit.is_ascii_digit())
            })
    };
    shaped(date, '-', [4, 2, 2])
        && shaped(time, ':', [2, 2, 2])
        && fraction.is_none_or(|fraction| {
            !fraction.is_empty() && fraction.chars().all(|digit| digit.is_ascii_digit())
        })
}

/// A password-authenticated endpoint reports the version of the password generation it holds:
/// the instant that password was recorded, which is its own creation instant until something
/// rotates it — so the value belongs to the endpoint rather than being fixed text every
/// endpoint shares.
#[tokio::test]
async fn a_password_authenticated_endpoint_reports_the_version_of_the_password_it_holds() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments().await;

    // Rows: several endpoints, each created with its own password (inside `SmtpPassword`'s
    // modelled 8..64 length), so the version is pinned for more than the one endpoint the
    // recorded case covers.
    let passwords = [
        ("the first endpoint", "Str0ng!Passw0rd-42"),
        ("a second endpoint with another password", "An0ther-Passw0rd"),
        ("a third endpoint with a long password", &"L0ng!Passw0rd".repeat(4)),
    ];

    let mut observed: Vec<(i64, String)> = Vec::new();
    for (case, password) in passwords {
        let ingress_point_id = harness
            .create(
                case,
                json!({
                    "IngressPointName": format!("auth-{}", observed.len()),
                    "Type": "AUTH",
                    "RuleSetId": rule_set_id,
                    "TrafficPolicyId": traffic_policy_id,
                    "IngressPointConfiguration": { "SmtpPassword": password },
                }),
            )
            .await;

        let out = harness.get(case, &ingress_point_id).await;
        let version = reported_version(&out).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a password-authenticated endpoint must report an \
                 SmtpPasswordVersion, got {out:?}"
            )
        });

        // The version is an instant in the form this service renders a timestamp in, and it is
        // the instant the endpoint's password was recorded — the create's own instant, which
        // the read reports as `CreatedTimestamp`.
        assert!(
            is_rfc3339_utc(&version),
            "case {case:?}: expected SmtpPasswordVersion to be an RFC 3339 UTC instant, got \
             {version:?}"
        );
        let created = created_at_millis(case, &out);
        let expected = ::aws_smithy_types::DateTime::from_millis(created)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: {created} is not a renderable instant: {error}")
            });
        assert_eq!(
            version, expected,
            "case {case:?}: expected the version of the password recorded at {created} to be \
             {expected:?}, got {version:?}"
        );

        // A read changes nothing: the same endpoint reports the same version again.
        let again = harness.get(case, &ingress_point_id).await;
        assert_eq!(
            reported_version(&again),
            Some(version.clone()),
            "case {case:?}: two reads of one endpoint must report one version, got {again:?}"
        );

        // The password itself is `@sensitive` and nothing reports it, so it must appear
        // nowhere in the answer — the version is a marker of the password, not the password.
        assert!(
            !out.to_string().contains(password),
            "case {case:?}: the submitted SMTP password must not be reported, got {out:?}"
        );

        observed.push((created, version));
    }

    // Two endpoints whose passwords were recorded at different instants carry different
    // versions: the value belongs to the password generation, not to the service.
    for (left_created, left_version) in &observed {
        for (right_created, right_version) in &observed {
            if left_created != right_created {
                assert_ne!(
                    left_version, right_version,
                    "passwords recorded at {left_created} and {right_created} must carry \
                     different versions, got {left_version:?} twice"
                );
            }
        }
    }
}

/// An endpoint whose senders are not authenticated by a password of this service carries no
/// password configuration at all, so there is no version to report for one.
#[tokio::test]
async fn an_endpoint_holding_no_password_reports_no_password_configuration() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments().await;

    // Rows: the `IngressPointConfiguration` variants that hold no password of this service —
    // credentials kept in a Secrets Manager secret and mutual TLS — and an endpoint created
    // with no configuration at all, which authenticates nobody.
    let rows = [
        (
            "an endpoint authenticating from a secret",
            "AUTH",
            json!({ "SecretArn": SECRET_ARN }),
        ),
        (
            "a mutual-TLS endpoint",
            "MTLS",
            json!({
                "TlsAuthConfiguration": {
                    "TrustStore": {
                        "CAContent":
                            "-----BEGIN CERTIFICATE-----\nTEST-CA\n-----END CERTIFICATE-----\n",
                    },
                },
            }),
        ),
        ("an open endpoint", "OPEN", Value::Null),
    ];

    for (index, (case, point_type, configuration)) in rows.into_iter().enumerate() {
        let mut body = json!({
            "IngressPointName": format!("nopassword-{index}"),
            "Type": point_type,
            "RuleSetId": rule_set_id,
            "TrafficPolicyId": traffic_policy_id,
        });
        if !configuration.is_null() {
            body["IngressPointConfiguration"] = configuration;
        }
        let ingress_point_id = harness.create(case, body).await;

        let out = harness.get(case, &ingress_point_id).await;
        assert_eq!(
            reported_version(&out),
            None,
            "case {case:?}: an endpoint holding no SMTP password of this service must report no \
             SmtpPasswordVersion, got {out:?}"
        );
    }
}
