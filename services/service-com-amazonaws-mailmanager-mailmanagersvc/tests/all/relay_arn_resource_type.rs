// SPDX-License-Identifier: CC0-1.0

//! The ARN a relay of this service is addressed by, end to end over the wire.
//!
//! RULE under test: a relay's ARN names the resource type the SMTP relay resource is published
//! under — `mailmanager-smtp-relay` — so every ARN this service reports for a relay is the one
//! a client matches, tags or writes an IAM resource condition against, and the only ARN under
//! which this service answers for that relay. The partition, the service namespace, the
//! account and the relay id around that segment are the environment's and the resource's; the
//! resource type is fixed text decided by the resource KIND, which is why an ARN carrying
//! another type names no relay at all.
//!
//! The table spans what the rule generalises over: several relays, created in several regions
//! and with each variant of the required authentication union, each read back through
//! `GetRelay` and addressed through the tag read and the tag write that take an ARN.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it
//! pins is the emulator's HTTP behaviour, not an internal helper.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::scaffolded;
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The resource type segment a Mail Manager SMTP relay is published under, i.e. the fixed text
/// the rule is about.
const RELAY_RESOURCE_TYPE: &str = "mailmanager-smtp-relay";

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

    /// Call one operation signed for `region` and return `(http status, parsed body)`.
    async fn call(&self, region: &str, operation: &str, body: Value) -> (u16, Value) {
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
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{region}/ses/aws4_request, \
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
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// One row of the table: a relay to create, the region its create is signed for, and the
/// authentication its destination takes.
struct Row {
    case: &'static str,
    region: &'static str,
    relay_name: &'static str,
    authentication: Value,
}

/// The rows the table spans: both variants of `RelayAuthentication` (the required union a
/// relay is created with) across several regions, so the fixed resource type is pinned
/// independently of every part of the ARN the environment decides.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a relay whose destination takes no authentication",
            region: "eu-west-1",
            relay_name: "relay-eu-west",
            authentication: json!({ "NoAuthentication": {} }),
        },
        Row {
            case: "a relay whose destination authenticates from a secret",
            region: "us-east-1",
            relay_name: "relay-us-east",
            authentication: json!({
                "SecretArn": "arn:aws:secretsmanager:us-east-1:123456789012:secret:relay-smtp",
            }),
        },
        Row {
            case: "a relay in a third region",
            region: "ap-southeast-2",
            relay_name: "relay-ap-southeast",
            authentication: json!({ "NoAuthentication": {} }),
        },
    ]
}

/// `GetRelay` reports the relay's ARN with the SMTP-relay resource type, and that ARN — not one
/// carrying any other resource type — is what this service answers for the relay under.
#[tokio::test]
async fn a_relay_is_addressed_by_an_arn_naming_the_smtp_relay_resource_type() {
    let harness = Harness::new();

    for row in rows() {
        let case = row.case;
        let (status, out) = harness
            .call(
                row.region,
                "CreateRelay",
                json!({
                    "RelayName": row.relay_name,
                    "ServerName": "smtp.example.com",
                    "ServerPort": 587,
                    "Authentication": row.authentication,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateRelay to answer 200, got {status} {out:?}"
        );
        let relay_id = out["RelayId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateRelay returned no RelayId: {out:?}"))
            .to_string();

        let (status, out) = harness
            .call(row.region, "GetRelay", json!({ "RelayId": relay_id }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRelay to answer 200, got {status} {out:?}"
        );
        let expected_arn = format!(
            "arn:aws:ses:{}:{ACCOUNT}:{RELAY_RESOURCE_TYPE}/{relay_id}",
            row.region
        );
        let reported = out["RelayArn"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: GetRelay reported no RelayArn: {out:?}")
        });
        assert_eq!(
            reported, expected_arn,
            "case {case:?}: expected RelayArn {expected_arn:?}, got {reported:?}"
        );

        // The ARN a read reports is the ARN the service answers for the relay under: the tag
        // read resolves it, and a tag write applies to the relay it names.
        let (status, tags) = harness
            .call(
                row.region,
                "ListTagsForResource",
                json!({ "ResourceArn": reported }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reported RelayArn must address the relay, got {status} {tags:?}"
        );

        let (status, written) = harness
            .call(
                row.region,
                "TagResource",
                json!({
                    "ResourceArn": reported,
                    "Tags": [{ "Key": "team", "Value": "mail" }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a tag write must reach the relay its ARN names, got {status} \
             {written:?}"
        );
        let (status, tags) = harness
            .call(
                row.region,
                "ListTagsForResource",
                json!({ "ResourceArn": reported }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the tagged relay must still be addressed by its ARN, got {status} \
             {tags:?}"
        );
        assert_eq!(
            tags["Tags"],
            json!([{ "Key": "team", "Value": "mail" }]),
            "case {case:?}: the tag written under the relay's ARN must be the tag read back, \
             got {tags:?}"
        );

        // An ARN that names another resource type names no relay: the resource type is what
        // tells the kinds of this service apart, so a client matching one type never reaches a
        // resource of another.
        for other_type in ["mailmanager-relay", "mailmanager-archive", "mailmanager-rule-set"] {
            let other_arn = format!(
                "arn:aws:ses:{}:{ACCOUNT}:{other_type}/{relay_id}",
                row.region
            );
            let (status, refused) = harness
                .call(
                    row.region,
                    "ListTagsForResource",
                    json!({ "ResourceArn": other_arn }),
                )
                .await;
            assert_eq!(
                status,
                scaffolded::RESOURCE_NOT_FOUND_STATUS,
                "case {case:?}: {other_arn:?} names no relay, so the tag read must refuse it as \
                 a resource that is not found, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: {other_arn:?} must be refused as a resource that is not found, \
                 got {refused:?}"
            );
        }
    }
}
