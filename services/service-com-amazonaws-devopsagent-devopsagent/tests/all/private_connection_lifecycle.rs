// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Private Connection plane: `CreatePrivateConnection`,
//! `DescribePrivateConnection`, `ListPrivateConnections`, `DeletePrivateConnection` and the tag
//! plane's reading of one.
//!
//! The RULE under test: a Private Connection is created under the NAME its create named, in
//! the transient status its asynchronous creation starts in; it settles to `ACTIVE` once the
//! clock makes that transition due; it reads back by that name with exactly the members the
//! MODE it was created with states; and its delete leaves it `DELETE_IN_PROGRESS` until the
//! clock makes the removal due, after which every call on the name is refused as a connection
//! that is not there.
//!
//! The cases span what the rule generalises over — the two modes the model declares, and a
//! service-managed mode stating every optional member against one stating none — rather than
//! one recorded shape. The clock is this emulator's own, STOPPED and advanced, so both sides
//! of every span are observed without waiting for one.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    private_connection_arn, private_connection_not_found_message,
    reserved_tag_keys_are_refused_from, TagKeyOrigin, PRIVATE_CONNECTION_DEFAULT_DNS_RESOLUTION,
    PRIVATE_CONNECTION_SETTLING_SPAN, PRIVATE_CONNECTION_STATUS_ACTIVE,
    PRIVATE_CONNECTION_STATUS_CREATE_IN_PROGRESS, PRIVATE_CONNECTION_STATUS_DELETE_IN_PROGRESS,
    PRIVATE_CONNECTION_TYPE_SELF_MANAGED, PRIVATE_CONNECTION_TYPE_SERVICE_MANAGED,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`) and the region
/// these requests are served in. Signature verification is switched off for these tests, so
/// the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The region the credential scope above names, which is the region an ARN of a connection
/// these tests create carries.
const REGION: &str = "us-west-2";

/// The collection the model binds the private connections to (`POST`/`GET /v1/private-connections`).
const CONNECTIONS_URI: &str = "/v1/private-connections";

/// A `ResourceConfigurationArn` of the form the model's own pattern states
/// (`^(arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}|rcfg-[0-9a-z]{17})$`),
/// which is what a SELF-managed mode names.
const RESOURCE_CONFIGURATION: &str = "rcfg-0a1b2c3d4e5f60718";

/// The unreserved characters of RFC 3986: every other byte of a URI component travels
/// percent-encoded, which is what an ARN's `:` and `/` need to reach the server as one label.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// One case of the table: a connection to create, and what the service must report for it.
struct Case {
    /// What the case is called in every assertion it makes.
    label: &'static str,
    /// The connection's name, which is the identity every call on it is addressed by.
    name: &'static str,
    /// The `mode` the create carries.
    mode: fn() -> Value,
    /// The `type` the service reports for a connection created under that mode.
    reported_type: &'static str,
    /// The `hostAddress`, `vpcId` and `resourceConfigurationId` it reports, each absent for the
    /// kind of connection that carries none.
    host_address: Option<&'static str>,
    vpc_id: Option<&'static str>,
    resource_configuration_id: Option<&'static str>,
    /// The `dnsResolution` it reports.
    dns_resolution: Option<&'static str>,
}

/// The connections the table drives: a service-managed one stating every optional member of its
/// mode, a service-managed one stating none of them (so the documented default DNS resolution
/// is what it is reported in), and a self-managed one, which names a resource configuration and
/// no gateway members at all.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "service-managed, every optional member stated",
            name: "full-service-managed",
            mode: || {
                json!({"serviceManaged": {
                    "hostAddress": "10.98.1.200",
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0", "subnet-0123456789abcdef1"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "ipAddressType": "IPV4",
                    "ipv4AddressesPerEni": 4,
                    "portRanges": ["443", "8080-8090"],
                    "dnsResolution": "IN_VPC"
                }})
            },
            reported_type: PRIVATE_CONNECTION_TYPE_SERVICE_MANAGED,
            host_address: Some("10.98.1.200"),
            vpc_id: Some("vpc-0123456789abcdef0"),
            resource_configuration_id: None,
            dns_resolution: Some("IN_VPC"),
        },
        Case {
            label: "service-managed, only the required members stated",
            name: "bare-service-managed",
            mode: || {
                json!({"serviceManaged": {
                    "hostAddress": "db.internal.example",
                    "vpcId": "vpc-0abc1234",
                    "subnetIds": ["subnet-00001111222233334"]
                }})
            },
            reported_type: PRIVATE_CONNECTION_TYPE_SERVICE_MANAGED,
            host_address: Some("db.internal.example"),
            vpc_id: Some("vpc-0abc1234"),
            resource_configuration_id: None,
            // "Defaults to PUBLIC when not set" (`ServiceManagedInput$dnsResolution`).
            dns_resolution: Some(PRIVATE_CONNECTION_DEFAULT_DNS_RESOLUTION),
        },
        Case {
            label: "self-managed",
            name: "self-managed-conn",
            mode: || json!({"selfManaged": {"resourceConfigurationId": RESOURCE_CONFIGURATION}}),
            reported_type: PRIVATE_CONNECTION_TYPE_SELF_MANAGED,
            host_address: None,
            vpc_id: None,
            resource_configuration_id: Some(RESOURCE_CONFIGURATION),
            dns_resolution: None,
        },
    ]
}

/// One emulator: a single shared engine behind the production router, with that engine kept so
/// its clock can be stopped and advanced.
fn new_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// One connection's route, addressed by the name every call on it takes.
fn connection_uri(name: &str) -> String {
    format!("{CONNECTIONS_URI}/{name}")
}

/// The tag-plane route for one resource ARN.
fn tags_uri(resource_arn: &str) -> String {
    format!("/tags/{}", utf8_percent_encode(resource_arn, UNRESERVED))
}

/// What a read reports for one connection, asserted member by member against the case.
fn assert_reported(case: &Case, label: &str, reported: &Value, expected_status: &str) {
    for (member, expected) in [
        ("name", Some(case.name)),
        ("type", Some(case.reported_type)),
        ("status", Some(expected_status)),
        ("hostAddress", case.host_address),
        ("vpcId", case.vpc_id),
        ("resourceConfigurationId", case.resource_configuration_id),
        ("dnsResolution", case.dns_resolution),
    ] {
        let actual = reported.get(member).and_then(Value::as_str);
        assert_eq!(
            actual, expected,
            "case {label:?}: expected {member} {expected:?}, got {actual:?} in {reported}"
        );
    }
}

/// The whole lifecycle of a Private Connection, over the two modes the model declares: created
/// in its transient status, settled to `ACTIVE` by the clock, read back with the members its
/// mode stated, listed, tagged under its own ARN, and gone once its deletion settles.
#[tokio::test]
async fn a_private_connection_settles_reads_back_and_is_gone_once_its_deletion_settles() {
    for case in cases() {
        let (router, engine) = new_router();
        // The clock is stopped so no transition falls due until this test advances it, which
        // is what makes BOTH sides of every span observable without waiting for one.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        let label = case.label;

        let (status, created) = call(
            &router,
            "POST",
            CONNECTIONS_URI,
            Some(json!({
                "name": case.name,
                "mode": (case.mode)(),
                "tags": {"team": "platform"}
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from CreatePrivateConnection, got {status} ({created})"
        );
        assert_reported(
            &case,
            label,
            &created,
            PRIVATE_CONNECTION_STATUS_CREATE_IN_PROGRESS,
        );
        assert_eq!(
            created["tags"]["team"].as_str(),
            Some("platform"),
            "case {label:?}: expected the created connection to carry the declared tag, got \
             {created}"
        );

        // A caller reading the connection before the span has passed still sees the status the
        // create answered: the transition is owed, not done.
        let (status, described) = call(&router, "GET", &connection_uri(case.name), None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from DescribePrivateConnection, got {status} \
             ({described})"
        );
        assert_reported(
            &case,
            label,
            &described,
            PRIVATE_CONNECTION_STATUS_CREATE_IN_PROGRESS,
        );

        // Once the clock has crossed the span, the creation has settled.
        ::service_common::clock::advance(&*engine, PRIVATE_CONNECTION_SETTLING_SPAN)
            .expect("the in-memory engine holds a clock");
        let (status, described) = call(&router, "GET", &connection_uri(case.name), None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from DescribePrivateConnection, got {status} \
             ({described})"
        );
        assert_reported(&case, label, &described, PRIVATE_CONNECTION_STATUS_ACTIVE);

        let (status, listed) = call(&router, "GET", CONNECTIONS_URI, None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from ListPrivateConnections, got {status} ({listed})"
        );
        let summaries = listed["privateConnections"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: no privateConnections in {listed}"));
        assert_eq!(
            summaries.len(),
            1,
            "case {label:?}: expected exactly the one connection created, got {listed}"
        );
        assert_reported(
            &case,
            label,
            &summaries[0],
            PRIVATE_CONNECTION_STATUS_ACTIVE,
        );

        // The tag plane resolves the connection's own ARN, so the tags the create carried are
        // readable through it.
        let arn = private_connection_arn(REGION, case.name);
        let (status, tags) = call(&router, "GET", &tags_uri(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from ListTagsForResource on {arn}, got {status} \
             ({tags})"
        );
        assert_eq!(
            tags["tags"]["team"].as_str(),
            Some("platform"),
            "case {label:?}: expected the connection's own tags on {arn}, got {tags}"
        );

        // The delete is asynchronous: it answers the connection in the status it is being
        // taken away in, and the connection is still there until the clock makes the removal
        // due.
        let (status, deleted) = call(&router, "DELETE", &connection_uri(case.name), None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from DeletePrivateConnection, got {status} ({deleted})"
        );
        assert_eq!(
            deleted["status"].as_str(),
            Some(PRIVATE_CONNECTION_STATUS_DELETE_IN_PROGRESS),
            "case {label:?}: expected the delete to report the connection being taken away, got \
             {deleted}"
        );
        let (status, described) = call(&router, "GET", &connection_uri(case.name), None).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the connection to still be readable while its deletion is \
             owed, got {status} ({described})"
        );

        ::service_common::clock::advance(&*engine, PRIVATE_CONNECTION_SETTLING_SPAN)
            .expect("the in-memory engine holds a clock");
        let (status, refused) = call(&router, "GET", &connection_uri(case.name), None).await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected 404 once the deletion has settled, got {status} ({refused})"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {label:?}: expected ResourceNotFoundException, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            private_connection_not_found_message(case.name),
            "case {label:?}: expected the connection's own not-found sentence, got {refused}"
        );
        let (_, listed) = call(&router, "GET", CONNECTIONS_URI, None).await;
        assert_eq!(
            listed["privateConnections"].as_array().map(Vec::len),
            Some(0),
            "case {label:?}: expected the removed connection to be listed no more, got {listed}"
        );
    }
}

/// The name is the identity: a repeat of the SAME create answers the connection it already
/// made (`@idempotent`), while a create of the same name asking for something else conflicts.
#[tokio::test]
async fn a_name_already_taken_replays_the_same_create_and_conflicts_with_a_different_one() {
    let (router, engine) = new_router();
    ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
    let request = json!({
        "name": "shared-name",
        "mode": {"selfManaged": {"resourceConfigurationId": RESOURCE_CONFIGURATION}}
    });

    let (status, first) = call(&router, "POST", CONNECTIONS_URI, Some(request.clone())).await;
    assert_eq!(
        status, 200,
        "case first create: expected 200, got {status} ({first})"
    );

    let (status, replayed) = call(&router, "POST", CONNECTIONS_URI, Some(request)).await;
    assert_eq!(
        status, 200,
        "case repeat of the same create: expected 200, got {status} ({replayed})"
    );
    assert_eq!(
        replayed, first,
        "case repeat of the same create: expected the connection the first create made, got \
         {replayed}"
    );

    let (status, refused) = call(
        &router,
        "POST",
        CONNECTIONS_URI,
        Some(json!({
            "name": "shared-name",
            "mode": {"serviceManaged": {
                "hostAddress": "10.98.1.200",
                "vpcId": "vpc-0abc1234",
                "subnetIds": ["subnet-00001111222233334"]
            }}
        })),
    )
    .await;
    assert_eq!(
        status, 409,
        "case a different create of a name already taken: expected 409, got {status} ({refused})"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "case a different create of a name already taken: expected ConflictException, got \
         {refused}"
    );
}

/// Every call addressed to a name no connection holds is refused as a connection that is not
/// there, in that resource's own words — the read, the delete, and a tag read of its ARN.
#[tokio::test]
async fn a_name_no_connection_holds_is_refused_by_every_call_on_one() {
    let (router, _engine) = new_router();
    let absent = "no-such-connection";
    for (label, method) in [("the read", "GET"), ("the delete", "DELETE")] {
        let (status, refused) = call(&router, method, &connection_uri(absent), None).await;
        assert_eq!(
            status, 404,
            "case {label}: expected 404, got {status} ({refused})"
        );
        assert_eq!(
            error_message(&refused),
            private_connection_not_found_message(absent),
            "case {label}: expected the connection's own not-found sentence, got {refused}"
        );
    }
    let (status, refused) = call(
        &router,
        "GET",
        &tags_uri(&private_connection_arn(REGION, absent)),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "case the tag read: expected 404, got {status} ({refused})"
    );
}

/// A create may not write into the tag-key namespace AWS reserves for its own system tags, and
/// a refused create leaves no connection behind.
#[tokio::test]
async fn a_create_carrying_a_reserved_tag_key_is_refused_and_creates_nothing() {
    let (router, _engine) = new_router();
    let (status, refused) = call(
        &router,
        "POST",
        CONNECTIONS_URI,
        Some(json!({
            "name": "reserved-tag-key",
            "mode": {"selfManaged": {"resourceConfigurationId": RESOURCE_CONFIGURATION}},
            "tags": {"aws:cloudformation:stack-id": "any"}
        })),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a reserved tag key: expected 400, got {status} ({refused})"
    );
    let (_, listed) = call(&router, "GET", CONNECTIONS_URI, None).await;
    assert_eq!(
        listed["privateConnections"].as_array().map(Vec::len),
        Some(0),
        "case a reserved tag key: expected nothing created, got {listed}"
    );
}

/// RULE: the reserved tag-key namespace is a statement about a CLIENT's request, so a key in it
/// is refused of a client and travels on the path another emulated service writes a resource's
/// tags on while provisioning it — which is how the records such a service keeps about a
/// resource it created reach that resource's tag set.
///
/// The rows span what the rule generalises over: a key in the namespace however it is cased,
/// one merely resembling it, and a key outside it, each asked of both origins.
#[test]
fn the_reserved_namespace_is_refused_of_a_client_and_travels_on_the_service_path() {
    let cases: &[(&str, bool)] = &[
        ("aws:cloudformation:stack-id", true),
        ("AWS:CloudFormation:Stack-Name", true),
        ("aws:", true),
        ("awsome", false),
        ("team", false),
        ("", false),
    ];
    for (key, reserved) in cases {
        for (origin, refused) in [
            (TagKeyOrigin::Caller, *reserved),
            (TagKeyOrigin::Service, false),
        ] {
            let got = reserved_tag_keys_are_refused_from([*key], origin);
            assert_eq!(
                got, refused,
                "case {key:?} from {origin:?}: expected the write to be refused: {refused}, got \
                 {got}"
            );
        }
    }
}

/// The settling span is the one this plane holds a transition open for, and it is never zero:
/// a caller that reads the connection straight after the create observes the transient status.
#[tokio::test]
async fn the_settling_span_is_never_zero() {
    assert!(
        PRIVATE_CONNECTION_SETTLING_SPAN > Duration::ZERO,
        "case the settling span: expected a span a caller can observe both sides of, got \
         {PRIVATE_CONNECTION_SETTLING_SPAN:?}"
    );
}
