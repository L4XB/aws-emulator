// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the transit-gateway-registration slice
//! (`RegisterTransitGateway`, `GetTransitGatewayRegistrations`,
//! `DeregisterTransitGateway`), driven over HTTP.
//!
//! The rule under test: a transit gateway registration is a STORED tie between one transit
//! gateway of Amazon VPC and one global network, identified by the global network plus the
//! gateway's ARN and carrying no id of its own. The register stores it `PENDING` and the
//! clock settles it `AVAILABLE`; the reader answers the stored ties of its global network
//! and nothing else; the deregister REMOVES the stored tie, reports the removed one
//! `DELETING`, and leaves a later read with nothing to report, so a repeat of it is a
//! not-found. A gateway is registered with at most ONE global network, and a string that
//! names no transit gateway at all is refused on the member that carried it.
//!
//! A gateway is registered only with a global network of its OWN account, so the ARN's
//! account segment is fixed by the global network and the tables below span what is left
//! free: the ARN's partition, Region and id width. The account rule itself is tabled by
//! `crate::transit_gateway_registration_account_ownership`.
//!
//! Every call goes through the real `MultiServiceRouter`, so the restJson1 routes, the
//! label/query bindings and the error envelopes are exercised as a client hits them.
//! Nothing reaches into `crate::state`: a registration is only ever read back through
//! `GetTransitGatewayRegistrations`.
//!
//! The harness is the one `global_network_lifecycle` defines — one shared engine, this
//! service, the production dispatch.
//!
//! The suites at the end of this file drive Amazon EC2 beside this service over ONE engine,
//! because what a registration brings into a global network is that service's resources: the
//! gateway itself, everything hanging off it, and the customer gateways of the account and
//! Region the registration covers.

use serde_json::{json, Value};

use crate::global_network_lifecycle::{error_code, Emulator, PAST_SETTLE};
use crate::resource_tagging::escape;
use crate::transit_gateway_peering::{own_account, transit_gateway_arn};

/// The resource type a refusal names for a registration, which has no id of its own.
const REGISTRATION_KIND: &str = "transit-gateway-registration";

/// The request member a refusal names when the transit gateway ARN is at fault: Network
/// Manager names the offending member in its own lowerCamelCase spelling.
pub(crate) const ARN_MEMBER: &str = "transitGatewayArn";

/// `RegisterTransitGateway` on `network` for `arn`.
pub(crate) async fn register(emulator: &Emulator, network: &str, arn: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/global-networks/{network}/transit-gateway-registrations"),
            json!({ "TransitGatewayArn": arn }),
        )
        .await
}

/// `DeregisterTransitGateway` for `arn` on `network`. The ARN travels in a NON-greedy
/// `@httpLabel`, so a client sends its `:` and `/` percent-encoded.
pub(crate) async fn deregister(emulator: &Emulator, network: &str, arn: &str) -> (u16, Value) {
    emulator
        .delete(&format!(
            "/global-networks/{network}/transit-gateway-registrations/{}",
            escape(arn)
        ))
        .await
}

/// `GetTransitGatewayRegistrations` on `network` with `query` appended to the URI.
pub(crate) async fn get_registrations(
    emulator: &Emulator,
    network: &str,
    query: &str,
) -> (u16, Value) {
    let uri = if query.is_empty() {
        format!("/global-networks/{network}/transit-gateway-registrations")
    } else {
        format!("/global-networks/{network}/transit-gateway-registrations?{query}")
    };
    emulator.get(&uri).await
}

/// The `TransitGatewayArn`s a reader page lists, in the order returned.
pub(crate) fn arns_of(body: &Value) -> Vec<String> {
    body["TransitGatewayRegistrations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a TransitGatewayRegistrations array in {body}"))
        .iter()
        .map(|registration| {
            registration["TransitGatewayArn"]
                .as_str()
                .unwrap_or_else(|| panic!("expected TransitGatewayArn in {registration}"))
                .to_string()
        })
        .collect()
}

/// The state code one registration reports, or `<none>` when it carries none.
fn state_code(registration: &Value) -> &str {
    registration["State"]["Code"].as_str().unwrap_or("<none>")
}

/// The one registration the reader answers for `arn`, or `None` when it answers none.
async fn read_one(emulator: &Emulator, network: &str, arn: &str) -> Option<Value> {
    let (status, body) = get_registrations(
        emulator,
        network,
        &format!("transitGatewayArns={}", escape(arn)),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetTransitGatewayRegistrations({arn}): expected 200, got {status} with {body}"
    );
    let page = body["TransitGatewayRegistrations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a TransitGatewayRegistrations array in {body}"))
        .clone();
    assert!(
        page.len() <= 1,
        "case read {arn}: one ARN selects at most one registration, got {body}"
    );
    page.into_iter().next()
}

/// One row of the round-trip table: the transit gateway being registered.
struct Row {
    name: &'static str,
    arn: String,
}

/// The table: rows differing along everything the rule leaves free — the ARN's partition,
/// Region and the width of the gateway id, whose published bounds are 8 and 17 hex digits
/// (`^arn:[^:]{1,63}:ec2:[^:]{0,63}:[^:]{0,63}:vpc\/vpc-[0-9a-f]{8,17}$` for `VpcArn`,
/// `smithy_query shape=VpcArn`, is the skeleton every EC2 ARN of this model spells). The
/// account is the one that owns the global network on every row, because that is the only
/// account a gateway may be registered from.
fn rows() -> Vec<Row> {
    let account = own_account();
    vec![
        Row {
            name: "the shortest published id",
            arn: transit_gateway_arn("aws", "us-west-2", &account, 1, 8),
        },
        Row {
            name: "the longest published id",
            arn: transit_gateway_arn("aws", "eu-central-1", &account, 2, 17),
        },
        Row {
            name: "another partition and Region",
            arn: transit_gateway_arn("aws-cn", "cn-north-1", &account, 3, 12),
        },
        Row {
            name: "a third Region",
            arn: transit_gateway_arn("aws", "ap-southeast-2", &account, 4, 10),
        },
        Row {
            name: "a third partition",
            arn: transit_gateway_arn("aws-us-gov", "us-gov-west-1", &account, 5, 16),
        },
    ]
}

#[tokio::test]
async fn transit_gateway_registrations_round_trip_through_stored_state() {
    let emulator = Emulator::new();
    let network = emulator.create_global_network("transit gateways").await;
    let rows = rows();

    for row in &rows {
        let case = row.name;
        let (status, created) = register(&emulator, &network, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from RegisterTransitGateway, got {status} with {created}"
        );
        let registration = &created["TransitGatewayRegistration"];
        assert_eq!(
            registration["TransitGatewayArn"],
            json!(row.arn),
            "case {case}: the registration must name the gateway asked for, got {created}"
        );
        assert_eq!(
            registration["GlobalNetworkId"],
            json!(network),
            "case {case}: the registration must name its global network, got {created}"
        );
        // A resource this service reports in a non-terminal state owes the clock one
        // transition, so a caller acting straight after the register still sees PENDING.
        assert_eq!(
            state_code(registration),
            "PENDING",
            "case {case}: a fresh registration must be PENDING, got {created}"
        );

        // The stored tie — not the answer above — is what the reader answers from.
        let stored = read_one(&emulator, &network, &row.arn)
            .await
            .unwrap_or_else(|| panic!("case {case}: the reader must list the registration"));
        assert_eq!(
            stored["GlobalNetworkId"],
            json!(network),
            "case {case}: the reader must answer the stored global network, got {stored}"
        );
    }

    // Every row is listed together once the unfiltered read is taken, in one stable order,
    // and the state the clock owed has fallen due for all of them by now.
    tokio::time::sleep(PAST_SETTLE).await;
    let (status, page) = get_registrations(&emulator, &network, "").await;
    assert_eq!(
        status, 200,
        "case unfiltered read: expected 200, got {status} with {page}"
    );
    let mut expected: Vec<String> = rows.iter().map(|row| row.arn.clone()).collect();
    expected.sort();
    assert_eq!(
        arns_of(&page),
        expected,
        "case unfiltered read: expected every stored registration, got {page}"
    );
    for registration in page["TransitGatewayRegistrations"]
        .as_array()
        .unwrap_or(&Vec::new())
    {
        assert_eq!(
            state_code(registration),
            "AVAILABLE",
            "case settled read: the transition the clock owed must have fallen due, got {registration}"
        );
    }

    // Reading twice changes nothing a later caller sees.
    let (status, again) = get_registrations(&emulator, &network, "").await;
    assert_eq!(
        status, 200,
        "case repeated read: expected 200, got {status} with {again}"
    );
    assert_eq!(
        arns_of(&again),
        expected,
        "case repeated read: a read must not change what a later caller sees, got {again}"
    );

    // A page size walks the same listing one registration at a time, and the tokens reach
    // every one of them exactly once.
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for step in 0..=rows.len() {
        let query = match &token {
            Some(next) => format!("maxResults=1&nextToken={}", escape(next)),
            None => "maxResults=1".to_string(),
        };
        let (status, body) = get_registrations(&emulator, &network, &query).await;
        assert_eq!(
            status, 200,
            "case paged read {step}: expected 200, got {status} with {body}"
        );
        let listed = arns_of(&body);
        assert!(
            listed.len() <= 1,
            "case paged read {step}: a page of one must hold at most one item, got {body}"
        );
        walked.extend(listed);
        token = body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, expected,
        "case paged read: following every token must reach each registration once, got {walked:?}"
    );

    // DEREGISTER: the removed registration is reported DELETING, a later read no longer
    // lists it, and a repeat of the same call is the not-found this operation models.
    for row in &rows {
        let case = row.name;
        let (status, removed) = deregister(&emulator, &network, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from DeregisterTransitGateway, got {status} with {removed}"
        );
        let registration = &removed["TransitGatewayRegistration"];
        assert_eq!(
            registration["TransitGatewayArn"],
            json!(row.arn),
            "case {case}: the removal must report the gateway asked for, got {removed}"
        );
        assert_eq!(
            registration["GlobalNetworkId"],
            json!(network),
            "case {case}: the removal must report the stored global network, got {removed}"
        );
        assert_eq!(
            state_code(registration),
            "DELETING",
            "case {case}: the removed registration must be reported DELETING, got {removed}"
        );

        assert!(
            read_one(&emulator, &network, &row.arn).await.is_none(),
            "case {case}: a deregistered gateway must not be listed any more"
        );

        let (status, body) = deregister(&emulator, &network, &row.arn).await;
        assert_eq!(
            status, 404,
            "case {case} repeated: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case} repeated: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            body["ResourceType"],
            json!(REGISTRATION_KIND),
            "case {case} repeated: the refusal must name the registration kind, got {body}"
        );
    }

    let (status, empty) = get_registrations(&emulator, &network, "").await;
    assert_eq!(
        status, 200,
        "case read after every deregister: expected 200, got {status} with {empty}"
    );
    assert_eq!(
        empty["TransitGatewayRegistrations"],
        json!([]),
        "case read after every deregister: expected an empty page, got {empty}"
    );
}

#[tokio::test]
async fn a_transit_gateway_is_registered_with_at_most_one_global_network() {
    let emulator = Emulator::new();
    let first = emulator.create_global_network("first network").await;
    let second = emulator.create_global_network("second network").await;

    for row in &rows() {
        let case = row.name;
        let (status, created) = register(&emulator, &first, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from the first register, got {status} with {created}"
        );

        // The identity of the registration is the global network plus the gateway, so the
        // SAME request again reports the stored registration and restarts nothing: once the
        // settle span has passed, a repeat still answers AVAILABLE.
        tokio::time::sleep(PAST_SETTLE).await;
        let (status, repeated) = register(&emulator, &first, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case} repeated: expected 200, got {status} with {repeated}"
        );
        assert_eq!(
            state_code(&repeated["TransitGatewayRegistration"]),
            "AVAILABLE",
            "case {case} repeated: a retry must not restart the settle span, got {repeated}"
        );

        // The same gateway offered to a SECOND global network is refused and stores nothing:
        // the other global network still holds no registration for it. The remedy is to
        // deregister the gateway where it is tied, which this request cannot become by being
        // retried, so the answer is the modelled input-validation refusal rather than the
        // concurrent-state conflict — and its wording is fixed text whose one variable part
        // is the gateway the REQUEST named, so nothing of the registration it collided with
        // (the other global network, say) is disclosed.
        let expected = format!(
            "Transit gateway {} has already been registered or is in the process of being \
             registered/deregistered.",
            row.arn
        );
        let (status, refused) = register(&emulator, &second, &row.arn).await;
        assert_eq!(
            status, 400,
            "case {case} second network: expected 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case} second network: expected ValidationException, got {refused}"
        );
        assert_eq!(
            refused["Message"].as_str(),
            Some(expected.as_str()),
            "case {case} second network: expected the message {expected:?}, got {refused}"
        );
        assert_eq!(
            refused["Reason"],
            json!("Other"),
            "case {case} second network: the member satisfies every modelled constraint, so the \
             reason is Other, got {refused}"
        );
        assert!(
            refused["Fields"].is_null(),
            "case {case} second network: the request's members are all well formed, so no field \
             is at fault, got {refused}"
        );
        assert!(
            read_one(&emulator, &second, &row.arn).await.is_none(),
            "case {case} second network: a refused register must store nothing"
        );

        // A registration made in one global network is not addressable through another, so
        // the deregister there is a not-found and leaves the stored one alone.
        let (status, body) = deregister(&emulator, &second, &row.arn).await;
        assert_eq!(
            status, 404,
            "case {case} deregister elsewhere: expected 404, got {status} with {body}"
        );
        assert!(
            read_one(&emulator, &first, &row.arn).await.is_some(),
            "case {case} deregister elsewhere: the stored registration must survive"
        );

        // Deregistering frees the gateway, so the second global network can register it.
        let (status, removed) = deregister(&emulator, &first, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case} deregister: expected 200, got {status} with {removed}"
        );
        let (status, moved) = register(&emulator, &second, &row.arn).await;
        assert_eq!(
            status, 200,
            "case {case} register after deregister: expected 200, got {status} with {moved}"
        );
        assert_eq!(
            moved["TransitGatewayRegistration"]["GlobalNetworkId"],
            json!(second),
            "case {case} register after deregister: the registration must name the new global network, got {moved}"
        );
        assert!(
            read_one(&emulator, &first, &row.arn).await.is_none(),
            "case {case} register after deregister: the first global network must list nothing"
        );
    }
}

/// One row of the malformed-ARN table: a string that names no transit gateway.
struct Malformed {
    name: &'static str,
    value: String,
}

#[tokio::test]
async fn a_string_that_names_no_transit_gateway_is_refused_on_the_member_that_carried_it() {
    let emulator = Emulator::new();
    let network = emulator.create_global_network("malformed gateways").await;

    // The rows span the ways the EC2 ARN skeleton can fail: not an ARN at all, another
    // service's namespace, another resource type, and each segment the skeleton requires
    // left empty.
    let cases = [
        Malformed {
            name: "a bare gateway id",
            value: "tgw-0123456789abcdef1".to_string(),
        },
        Malformed {
            name: "another service's namespace",
            value: "arn:aws:directconnect:us-west-2:123456789012:transit-gateway/tgw-0123abcd"
                .to_string(),
        },
        Malformed {
            name: "another resource type",
            value: "arn:aws:ec2:us-west-2:123456789012:vpc/vpc-0123abcd".to_string(),
        },
        Malformed {
            name: "no partition",
            value: "arn::ec2:us-west-2:123456789012:transit-gateway/tgw-0123abcd".to_string(),
        },
        Malformed {
            name: "no Region",
            value: "arn:aws:ec2::123456789012:transit-gateway/tgw-0123abcd".to_string(),
        },
        Malformed {
            name: "no resource id",
            value: "arn:aws:ec2:us-west-2:123456789012:transit-gateway/".to_string(),
        },
    ];

    for case in &cases {
        let name = case.name;
        let (status, refused) = register(&emulator, &network, &case.value).await;
        assert_eq!(
            status, 400,
            "case {name} register: expected 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {name} register: expected ValidationException, got {refused}"
        );
        assert_eq!(
            refused["Fields"][0]["Name"],
            json!(ARN_MEMBER),
            "case {name} register: the refusal must name the member at fault, got {refused}"
        );

        let (status, refused) = deregister(&emulator, &network, &case.value).await;
        assert_eq!(
            status, 400,
            "case {name} deregister: expected 400, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {name} deregister: expected ValidationException, got {refused}"
        );
        assert_eq!(
            refused["Fields"][0]["Name"],
            json!(ARN_MEMBER),
            "case {name} deregister: the refusal must name the member at fault, got {refused}"
        );
    }

    let (status, empty) = get_registrations(&emulator, &network, "").await;
    assert_eq!(
        status, 200,
        "case read after the refusals: expected 200, got {status} with {empty}"
    );
    assert_eq!(
        empty["TransitGatewayRegistrations"],
        json!([]),
        "case read after the refusals: a refused register must store nothing, got {empty}"
    );
}

#[tokio::test]
async fn a_global_network_that_is_not_stored_is_refused_on_every_registration_operation() {
    let emulator = Emulator::new();
    let absent = "global-network-0000000000000dead";
    let arn = transit_gateway_arn("aws", "us-west-2", &own_account(), 9, 17);

    // The REPORTING and the DEREGISTERING calls are addressed at state the store already
    // holds, so a global network it does not hold is the missing-resource answer.
    let calls: [(&str, (u16, Value)); 2] = [
        (
            "GetTransitGatewayRegistrations",
            get_registrations(&emulator, absent, "").await,
        ),
        (
            "DeregisterTransitGateway",
            deregister(&emulator, absent, &arn).await,
        ),
    ];

    for (case, (status, body)) in &calls {
        assert_eq!(
            *status, 404,
            "case {case}: expected 404 for an unknown global network, got {status} with {body}"
        );
        assert_eq!(
            error_code(body),
            "ResourceNotFoundException",
            "case {case}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            body["ResourceType"],
            json!("global-network"),
            "case {case}: the refusal must name the global network, got {body}"
        );
    }

    // REGISTERING stores a new record under the global network the path addresses, so that
    // parent reference is validated before anything is stored: the refusal is the field
    // failure the creates under a global network answer, naming the member at fault.
    let (status, body) = register(&emulator, absent, &arn).await;
    assert_eq!(
        status, 400,
        "case RegisterTransitGateway: expected 400 for an unknown global network, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case RegisterTransitGateway: expected ValidationException, got {body}"
    );
    assert_eq!(
        body["Reason"].as_str(),
        Some("FieldValidationFailed"),
        "case RegisterTransitGateway: expected Reason FieldValidationFailed, got {body}"
    );
    assert_eq!(
        body["Fields"],
        json!([{ "Name": "globalNetworkId", "Message": "Global network not found." }]),
        "case RegisterTransitGateway: expected one Fields entry naming globalNetworkId, got {body}"
    );

    // The combined case: a request whose gateway ARN names no transit gateway at all is a
    // FIELD failure, decided before any stored state is consulted — the same order the
    // customer-gateway slice of this service resolves its own free-form ARN in — so it
    // answers 400 even under a global network the store does not hold.
    let malformed = "tgw-0123456789abcdef1";
    let combined: [(&str, (u16, Value)); 2] = [
        (
            "RegisterTransitGateway",
            register(&emulator, absent, malformed).await,
        ),
        (
            "DeregisterTransitGateway",
            deregister(&emulator, absent, malformed).await,
        ),
    ];
    for (case, (status, body)) in &combined {
        assert_eq!(
            *status, 400,
            "case {case} with a malformed ARN: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(body),
            "ValidationException",
            "case {case} with a malformed ARN: expected ValidationException, got {body}"
        );
        assert_eq!(
            body["Fields"][0]["Name"],
            json!(ARN_MEMBER),
            "case {case} with a malformed ARN: the refusal must name the member at fault, got {body}"
        );
    }
}

/// The Region the gateway below is created in, which is the Region its ARN names and the one
/// the inventory reports for it.
const GATEWAY_REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The resource type the inventory lists a registered transit gateway under, from the
/// enumeration in `GetNetworkResourcesRequest$ResourceType`'s own documentation.
const TRANSIT_GATEWAY_TYPE: &str = "transit-gateway";

/// Amazon EC2 and this service over ONE shared engine, as `router/src/lib.rs` mounts them —
/// so the inventory's in-process hop into EC2 reaches this very EC2 store.
///
/// The gateway a registration names is EC2's resource, so the service that OWNS it is
/// mounted beside this one here, exactly as the EC2 crate's own suites mount the services
/// that own what its handlers reach for.
fn emulator_with_ec2() -> ::smithy_server_runtime::MultiServiceRouter {
    let engine: ::std::sync::Arc<engine::InMemoryEngine> =
        ::std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        ::std::sync::Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_networkmanager_networkmanager::EmulatedService::new(
            ::std::sync::Arc::clone(&engine),
        ),
    );
    router
}

/// One raw request through `router`, answered with the status and the body as text.
///
/// `service` is the signing name the `Authorization` header is scoped to, which is what
/// routes the request to the service that serves it.
async fn call(
    router: &::smithy_server_runtime::MultiServiceRouter,
    method: &str,
    service: &str,
    uri: &str,
    content_type: &str,
    body: Vec<u8>,
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{service}.{GATEWAY_REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{GATEWAY_REGION}/{service}/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.into_body().as_ref()).to_string(),
    )
}

/// The text of the first `<name>` element of an ec2Query answer, which is how this suite
/// reads an id or an ARN out of one.
fn element(body: &str, name: &str) -> String {
    body.split(&format!("<{name}>"))
        .nth(1)
        .and_then(|tail| tail.split(&format!("</{name}>")).next())
        .unwrap_or_else(|| panic!("expected a <{name}> element in {body}"))
        .to_string()
}

/// One Network Manager call through `router`, answered with the parsed JSON body.
async fn networkmanager(
    router: &::smithy_server_runtime::MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Vec::new, |value| {
        serde_json::to_vec(&value).expect("the request body must serialize")
    });
    let (status, text) = call(
        router,
        method,
        "networkmanager",
        uri,
        "application/json",
        payload,
    )
    .await;
    let parsed = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    };
    (status, parsed)
}

/// The `NetworkResources` the inventory of `global_network_id` reports for the gateways
/// reached through `gateway_arn`.
async fn gateway_resources(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    gateway_arn: &str,
) -> Vec<Value> {
    let (status, body) = networkmanager(
        router,
        "GET",
        &format!(
            "/global-networks/{global_network_id}/network-resources\
             ?resourceType={TRANSIT_GATEWAY_TYPE}&registeredGatewayArn={}",
            escape(gateway_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetNetworkResources expected 200, got {status} with {body}"
    );
    body["NetworkResources"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no NetworkResources array in {body}"))
        .clone()
}

/// Look again until the inventory holds `wanted` resources for `gateway_arn`, answering
/// them: the registration taking effect, and later going away, are both transitions the
/// clock owes, so this waits for the CONDITION and never for a span.
async fn resources_settle(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    gateway_arn: &str,
    wanted: usize,
) -> Vec<Value> {
    let started = ::std::time::Instant::now();
    loop {
        let held = gateway_resources(router, case, global_network_id, gateway_arn).await;
        if held.len() == wanted {
            return held;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the inventory never held {wanted} resource(s) for {gateway_arn}, last read {held:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_registered_transit_gateway_is_the_network_resource_amazon_ec2_holds() {
    let router = emulator_with_ec2();

    // Each row: the tags the gateway is created with, which the inventory reports as the
    // resource's own tags — a gateway carrying some, and one carrying none.
    for (case, tags) in [
        (
            "a gateway carrying tags",
            vec![("Name", "oregon"), ("Tier", "edge")],
        ),
        ("a gateway carrying none", Vec::new()),
    ] {
        let mut created_with = format!("Action=CreateTransitGateway&Version={EC2_API_VERSION}");
        if !tags.is_empty() {
            created_with
                .push_str(&format!("&TagSpecification.1.ResourceType={TRANSIT_GATEWAY_TYPE}"));
            for (index, (key, value)) in tags.iter().enumerate() {
                let position = index + 1;
                created_with.push_str(&format!(
                    "&TagSpecification.1.Tag.{position}.Key={key}\
                     &TagSpecification.1.Tag.{position}.Value={value}"
                ));
            }
        }
        let (status, gateway) = call(
            &router,
            "POST",
            "ec2",
            "/",
            "application/x-www-form-urlencoded",
            created_with.into_bytes(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateTransitGateway expected 200, got {status} with {gateway}"
        );
        let gateway_id = element(&gateway, "transitGatewayId");
        let gateway_arn = element(&gateway, "transitGatewayArn");
        let owner = element(&gateway, "ownerId");

        let (status, created) = networkmanager(
            &router,
            "POST",
            "/global-networks",
            Some(json!({ "Description": case })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateGlobalNetwork expected 200, got {status} with {created}"
        );
        let global_network_id = created["GlobalNetwork"]["GlobalNetworkId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no GlobalNetworkId in {created}"))
            .to_string();

        // Before the registration the gateway is none of this global network's business.
        let before = gateway_resources(&router, case, &global_network_id, &gateway_arn).await;
        assert!(
            before.is_empty(),
            "case {case:?}: an unregistered gateway is no resource of the global network, got {before:?}"
        );

        let (status, registered) = networkmanager(
            &router,
            "POST",
            &format!("/global-networks/{global_network_id}/transit-gateway-registrations"),
            Some(json!({ "TransitGatewayArn": gateway_arn })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: RegisterTransitGateway expected 200, got {status} with {registered}"
        );

        // Once the registration has taken effect the gateway is in the inventory, with every
        // member taken from the record EC2 holds for it.
        let reported =
            resources_settle(&router, case, &global_network_id, &gateway_arn, 1).await;
        let resource = reported[0].clone();
        let expected_tags: Vec<Value> = tags
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect();
        for (member, expected) in [
            ("ResourceType", json!(TRANSIT_GATEWAY_TYPE)),
            ("ResourceId", json!(gateway_id)),
            ("ResourceArn", json!(gateway_arn)),
            ("RegisteredGatewayArn", json!(gateway_arn)),
            ("AccountId", json!(owner)),
            ("AwsRegion", json!(GATEWAY_REGION)),
            ("Tags", Value::Array(expected_tags)),
        ] {
            assert_eq!(
                resource[member], expected,
                "case {case:?}: expected {member} {expected}, got {resource}"
            );
        }
        assert!(
            resource["DefinitionTimestamp"]
                .as_f64()
                .is_some_and(|at| at > 0.0 && at.fract() == 0.0),
            "case {case:?}: expected the whole-second instant the definition was read, got {resource}"
        );

        // The definition is EC2's own description of that gateway, keyed by THAT service's
        // member names in the lower-camel spelling its own wire carries them under, so a
        // client parses the blob with the describing service's field names. It carries
        // exactly the members that description holds and none this service added: no
        // creation time, because the one instant the inventory reports for a resource is
        // `DefinitionTimestamp`.
        let definition: Value = serde_json::from_str(
            resource["Definition"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no Definition in {resource}")),
        )
        .unwrap_or_else(|_| panic!("case {case:?}: the Definition must be JSON, got {resource}"));
        for (member, expected) in [
            ("transitGatewayId", json!(gateway_id)),
            ("transitGatewayArn", json!(gateway_arn)),
            ("state", json!("available")),
            ("ownerId", json!(owner)),
            (
                "tags",
                Value::Array(
                    tags.iter()
                        .map(|(key, value)| json!({ "key": key, "value": value }))
                        .collect(),
                ),
            ),
        ] {
            assert_eq!(
                definition[member], expected,
                "case {case:?}: expected the description's {member} {expected}, got {definition}"
            );
        }
        // Every member of the gateway's options, as Amazon EC2's model names them
        // (`smithy_query model_path=<the ec2 model> shape="TransitGatewayOptions"`): the
        // CIDR blocks are the empty list a gateway created without any holds, and the
        // encryption support is the state EC2 reports for one nothing has turned it on for.
        for (member, expected) in [
            ("amazonSideAsn", json!(64512)),
            ("transitGatewayCidrBlocks", json!([])),
            ("autoAcceptSharedAttachments", json!("disable")),
            ("defaultRouteTableAssociation", json!("enable")),
            ("defaultRouteTablePropagation", json!("enable")),
            ("vpnEcmpSupport", json!("enable")),
            ("dnsSupport", json!("enable")),
            ("securityGroupReferencingSupport", json!("disable")),
            ("multicastSupport", json!("disable")),
            ("encryptionSupport", json!({ "encryptionState": "disabled" })),
        ] {
            assert_eq!(
                definition["options"][member], expected,
                "case {case:?}: expected options.{member} {expected}, got {definition}"
            );
        }
        for route_table in [
            "associationDefaultRouteTableId",
            "propagationDefaultRouteTableId",
        ] {
            assert!(
                definition["options"][route_table].is_string(),
                "case {case:?}: expected options.{route_table} to name EC2's default route table, got {definition}"
            );
        }
        // Not one key of the blob is this service's own PascalCase spelling, and the
        // description carries no creation time.
        for absent in ["TransitGatewayId", "Options", "Tags", "creationTime"] {
            assert!(
                definition[absent].is_null(),
                "case {case:?}: {absent} is no member of the description, got {definition}"
            );
        }

        // The per-type count is taken over the same inventory, so it counts that gateway.
        let (status, counts) = networkmanager(
            &router,
            "GET",
            &format!("/global-networks/{global_network_id}/network-resource-count"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkResourceCounts expected 200, got {status} with {counts}"
        );
        assert!(
            counts["NetworkResourceCounts"]
                .as_array()
                .is_some_and(|entries| entries
                    .contains(&json!({ "ResourceType": TRANSIT_GATEWAY_TYPE, "Count": 1 }))),
            "case {case:?}: expected the registered gateway counted once, got {counts}"
        );

        // The resources reached through a registration live exactly as long as it does.
        let (status, removed) = networkmanager(
            &router,
            "DELETE",
            &format!(
                "/global-networks/{global_network_id}/transit-gateway-registrations/{}",
                escape(&gateway_arn)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeregisterTransitGateway expected 200, got {status} with {removed}"
        );
        let after = resources_settle(&router, case, &global_network_id, &gateway_arn, 0).await;
        assert!(
            after.is_empty(),
            "case {case:?}: a deregistered gateway leaves the inventory, got {after:?}"
        );
    }
}

/// The Availability Zone the subnets of the route-analysis fixture sit in: one zone of
/// [`GATEWAY_REGION`], an attachment admitting one subnet per zone.
const ZONE: &str = "us-west-2a";

/// The resource type the inventory lists an ATTACHMENT of a registered transit gateway under,
/// from the enumeration in `GetNetworkResourcesRequest$ResourceType`'s own documentation.
const ATTACHMENT_TYPE: &str = "transit-gateway-attachment";

/// See [`ATTACHMENT_TYPE`]: the type it lists one of that gateway's ROUTE TABLES under.
const ROUTE_TABLE_TYPE: &str = "transit-gateway-route-table";

/// One ec2Query call through `router`, answered with the body as text.
async fn ec2(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push_str(&format!("&{name}={}", escape(value)));
    }
    let (status, answered) = call(
        router,
        "POST",
        "ec2",
        "/",
        "application/x-www-form-urlencoded",
        body.into_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} expected 200, got {status} with {answered}"
    );
    answered
}

/// The published ARN of a resource that hangs off the transit gateway `gateway_arn` names:
/// `arn:<partition>:ec2:<region>:<account>:<type>/<id>` — the skeleton every Amazon VPC ARN
/// reads (`smithy_query shape="VpcArn"` publishes it as a pattern), which for a resource of
/// one gateway is that gateway's own ARN with its resource segment replaced.
fn hanging_off(gateway_arn: &str, resource_type: &str, resource_id: &str) -> String {
    let (prefix, _) = gateway_arn
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("{gateway_arn} is no ARN"));
    format!("{prefix}:{resource_type}/{resource_id}")
}

/// The network resources of `global_network_id` reached through `gateway_arn` of
/// `resource_type`, across EVERY page — which is how a client that waits for a registered
/// gateway's attachments to appear reads the inventory.
async fn inventory_of_type(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    gateway_arn: &str,
    resource_type: &str,
) -> Vec<Value> {
    let mut listed = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut uri = format!(
            "/global-networks/{global_network_id}/network-resources\
             ?resourceType={resource_type}&registeredGatewayArn={}",
            escape(gateway_arn)
        );
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={}", escape(token)));
        }
        let (status, body) = networkmanager(router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkResources expected 200, got {status} with {body}"
        );
        listed.extend(
            body["NetworkResources"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no NetworkResources array in {body}"))
                .iter()
                .cloned(),
        );
        match body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return listed,
        }
    }
}

/// The `ResourceArn`s one inventory page lists, in the order reported.
fn resource_arns(resources: &[Value]) -> Vec<String> {
    resources
        .iter()
        .map(|resource| {
            resource["ResourceArn"]
                .as_str()
                .unwrap_or_else(|| panic!("expected a ResourceArn in {resource}"))
                .to_string()
        })
        .collect()
}

/// Look again until the inventory of `global_network_id` lists `wanted` among the ARNs it
/// reaches through `gateway_arn` of `resource_type`, answering what it then lists.
///
/// A registration taking effect, an attachment coming up and its route table association
/// settling are all transitions the clock owes, so this waits for the CONDITION and never for a
/// span.
async fn listed_arns_settle(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    gateway_arn: &str,
    resource_type: &str,
    wanted: &[String],
) -> Vec<Value> {
    let started = ::std::time::Instant::now();
    loop {
        let held = inventory_of_type(router, case, global_network_id, gateway_arn, resource_type)
            .await;
        let listed = resource_arns(&held);
        if wanted.iter().all(|arn| listed.contains(arn)) {
            return held;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the inventory never listed {wanted:?} under {resource_type}, last read {listed:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

/// Look again until the transit gateway route table `route_table_id` carries a route for every
/// prefix of `wanted`, as the service that OWNS the table answers it.
///
/// The propagation of an attachment's prefixes into its gateway's default route table is a
/// transition that service owes, so a client that is about to analyse a route waits for the
/// table to carry it; nothing here sleeps for a span.
async fn propagated_routes_settle(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    route_table_id: &str,
    wanted: &[&str],
) {
    let started = ::std::time::Instant::now();
    loop {
        let body = ec2(
            router,
            case,
            "SearchTransitGatewayRoutes",
            &[
                ("TransitGatewayRouteTableId", route_table_id),
                ("Filter.1.Name", "type"),
                ("Filter.1.Value.1", "propagated"),
            ],
        )
        .await;
        if wanted
            .iter()
            .all(|prefix| body.contains(&format!("<destinationCidrBlock>{prefix}<")))
        {
            return;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the route table never carried {wanted:?}, last read {body}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

/// Look again until the route analysis `analysis_id` of `global_network_id` reports the status
/// the clock owes it — `SUCCEEDED` — answering the analysis as it then reads.
///
/// The same wait as `crate::route_analysis::settles`, over the router this suite drives rather
/// than over that suite's harness: both read `GetRouteAnalysis` until it reports the status a
/// finished analysis carries, so neither can wait for a status the other does not.
async fn analysis_completes(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    analysis_id: &str,
) -> Value {
    let started = ::std::time::Instant::now();
    loop {
        let (status, body) = networkmanager(
            router,
            "GET",
            &format!("/global-networks/{global_network_id}/route-analyses/{analysis_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetRouteAnalysis expected 200, got {status} with {body}"
        );
        if body["RouteAnalysis"]["Status"] == json!("SUCCEEDED") {
            return body["RouteAnalysis"].clone();
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the analysis never completed, last read {body}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

/// One VPC attached to the fixture's gateway: the attachment, the VPC it attaches, the prefix
/// that VPC announces and an address inside it.
#[derive(Debug, Clone)]
struct Attached {
    attachment_id: String,
    attachment_arn: String,
    vpc_id: String,
    cidr_block: &'static str,
    address: &'static str,
}

/// What a row of the table below expects of the path it analyses.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The path reached the destination, forwarded over the route for this prefix.
    Connected { over: &'static str },
    /// The path stopped, with this `RouteAnalysisCompletion$ReasonCode`.
    NotConnected { reason: &'static str },
}

/// One row of the route-analysis table: which attachment the path runs from and to, the
/// address it runs towards, whether the return path is asked for, and the completion expected.
#[derive(Debug, Clone, Copy)]
struct AnalysisRow {
    case: &'static str,
    from: usize,
    to: usize,
    /// The `IpAddress` the destination endpoint names, or `None` for an endpoint named by
    /// attachment alone.
    towards: Option<&'static str>,
    include_return_path: bool,
    expected: Expected,
}

/// Assert that `path` traversed the three resources a routing path through one transit gateway
/// traverses: the attachment it entered through, the route table that forwarded it, and the
/// attachment it left through, that last one carrying the prefix of the route it matched.
fn assert_connected_path(
    case: &str,
    path: &Value,
    gateway_arn: &str,
    route_table_arn: &str,
    from: &Attached,
    to: &Attached,
    over: &str,
) {
    assert_eq!(
        path["CompletionStatus"],
        json!({ "ResultCode": "CONNECTED" }),
        "case {case:?}: a path that reached the destination is CONNECTED and carries no reason, got {path}"
    );
    let components = path["Path"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no Path array in {path}"));
    let expected: [(&str, &str, Value); 3] = [
        (ATTACHMENT_TYPE, &from.attachment_arn, Value::Null),
        (ROUTE_TABLE_TYPE, route_table_arn, Value::Null),
        (ATTACHMENT_TYPE, &to.attachment_arn, json!(over)),
    ];
    assert_eq!(
        components.len(),
        expected.len(),
        "case {case:?}: expected {} hops, got {path}",
        expected.len()
    );
    for (sequence, (resource_type, resource_arn, destination)) in expected.into_iter().enumerate() {
        let component = &components[sequence];
        for (member, want) in [
            ("Sequence", json!(sequence)),
            ("DestinationCidrBlock", destination),
        ] {
            assert_eq!(
                component[member], want,
                "case {case:?}: hop {sequence} expected {member} {want}, got {component}"
            );
        }
        for (member, want) in [
            ("ResourceType", json!(resource_type)),
            ("ResourceArn", json!(resource_arn)),
            ("RegisteredGatewayArn", json!(gateway_arn)),
            ("IsMiddlebox", json!(false)),
        ] {
            assert_eq!(
                component["Resource"][member], want,
                "case {case:?}: hop {sequence} expected Resource.{member} {want}, got {component}"
            );
        }
    }
}

/// A route analysis over a registered transit gateway follows the routes that gateway's own
/// route tables carry.
///
/// The rule under test: everything the service that owns a registered transit gateway holds for
/// it — the gateway, its attachments, its route tables — is part of the global network's
/// network-resource inventory for as long as the registration is live, and a route analysis
/// between two of those attachments is CONNECTED exactly when the route table the source
/// attachment is associated with forwards the destination over the destination's own
/// attachment, reporting the three resources it traversed.
///
/// The table spans that class: rows differing in which attachment is the source and which the
/// destination, in whether the destination is named by address or by attachment alone, in
/// whether the return path is asked for, and in whether the table holds a route for the address
/// at all.
#[tokio::test]
async fn a_route_analysis_follows_the_routes_of_a_registered_gateway() {
    let case = "a route analysis over a registered transit gateway";
    let router = emulator_with_ec2();

    // The gateway and the two VPCs it attaches, created through the operations of the service
    // that owns them.
    let created = ec2(&router, case, "CreateTransitGateway", &[]).await;
    let gateway_id = element(&created, "transitGatewayId");
    let gateway_arn = element(&created, "transitGatewayArn");
    let route_table_id = element(&created, "associationDefaultRouteTableId");
    let route_table_arn = hanging_off(&gateway_arn, ROUTE_TABLE_TYPE, &route_table_id);

    let mut attached: Vec<Attached> = Vec::new();
    for (index, (cidr_block, subnet_cidr, address)) in [
        ("10.21.0.0/16", "10.21.1.0/24", "10.21.1.10"),
        ("10.22.0.0/16", "10.22.1.0/24", "10.22.1.10"),
    ]
    .into_iter()
    .enumerate()
    {
        let vpc = ec2(&router, case, "CreateVpc", &[("CidrBlock", cidr_block)]).await;
        let vpc_id = element(&vpc, "vpcId");
        let subnet = ec2(
            &router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", subnet_cidr),
                ("AvailabilityZone", ZONE),
            ],
        )
        .await;
        let subnet_id = element(&subnet, "subnetId");
        let attachment = ec2(
            &router,
            case,
            "CreateTransitGatewayVpcAttachment",
            &[
                ("TransitGatewayId", &gateway_id),
                ("VpcId", &vpc_id),
                ("SubnetIds.1", &subnet_id),
            ],
        )
        .await;
        let attachment_id = element(&attachment, "transitGatewayAttachmentId");
        assert!(
            !attachment_id.is_empty(),
            "case {case:?}: attachment {index} was minted no id: {attachment}"
        );
        attached.push(Attached {
            attachment_arn: hanging_off(&gateway_arn, ATTACHMENT_TYPE, &attachment_id),
            attachment_id,
            vpc_id,
            cidr_block,
            address,
        });
    }

    // The global network, and the registration that makes the gateway part of it.
    let (status, created) = networkmanager(
        &router,
        "POST",
        "/global-networks",
        Some(json!({ "Description": case })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateGlobalNetwork expected 200, got {status} with {created}"
    );
    let global_network_id = created["GlobalNetwork"]["GlobalNetworkId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no GlobalNetworkId in {created}"))
        .to_string();
    let (status, registered) = networkmanager(
        &router,
        "POST",
        &format!("/global-networks/{global_network_id}/transit-gateway-registrations"),
        Some(json!({ "TransitGatewayArn": gateway_arn })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RegisterTransitGateway expected 200, got {status} with {registered}"
    );

    // The inventory of the global network reports the gateway's own attachments, each under
    // the Amazon VPC type it is, with the ARN that service's id gives it and the registration
    // it is reached through.
    let wanted: Vec<String> = attached
        .iter()
        .map(|vpc| vpc.attachment_arn.clone())
        .collect();
    let listed = listed_arns_settle(
        &router,
        case,
        &global_network_id,
        &gateway_arn,
        ATTACHMENT_TYPE,
        &wanted,
    )
    .await;
    assert_eq!(
        resource_arns(&listed),
        wanted,
        "case {case:?}: the inventory lists exactly the gateway's attachments, got {listed:?}"
    );
    for (vpc, resource) in attached.iter().zip(&listed) {
        for (member, want) in [
            ("ResourceType", json!(ATTACHMENT_TYPE)),
            ("ResourceId", json!(vpc.attachment_id)),
            ("ResourceArn", json!(vpc.attachment_arn)),
            ("RegisteredGatewayArn", json!(gateway_arn)),
            ("AwsRegion", json!(GATEWAY_REGION)),
        ] {
            assert_eq!(
                resource[member], want,
                "case {case:?}: expected the attachment's {member} {want}, got {resource}"
            );
        }
        // The definition is the owning service's own description of the attachment, keyed by
        // THAT service's member names: the resource it attaches, that resource's type, and the
        // route table association the gateway's defaults gave it.
        let definition: Value = serde_json::from_str(
            resource["Definition"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no Definition in {resource}")),
        )
        .unwrap_or_else(|_| panic!("case {case:?}: the Definition must be JSON, got {resource}"));
        for (member, want) in [
            ("transitGatewayAttachmentId", json!(vpc.attachment_id)),
            ("transitGatewayId", json!(gateway_id)),
            ("resourceType", json!("vpc")),
            ("resourceId", json!(vpc.vpc_id)),
        ] {
            assert_eq!(
                definition[member], want,
                "case {case:?}: expected the description's {member} {want}, got {definition}"
            );
        }
        assert_eq!(
            definition["association"]["transitGatewayRouteTableId"],
            json!(route_table_id),
            "case {case:?}: the attachment belongs to the gateway's default route table, got {definition}"
        );
    }

    // ... and that route table itself, which is what the path below is forwarded over.
    let tables = listed_arns_settle(
        &router,
        case,
        &global_network_id,
        &gateway_arn,
        ROUTE_TABLE_TYPE,
        ::std::slice::from_ref(&route_table_arn),
    )
    .await;
    assert_eq!(
        resource_arns(&tables),
        vec![route_table_arn.clone()],
        "case {case:?}: the inventory lists the gateway's route table, got {tables:?}"
    );

    // The analysis is run against the routing the gateway's table actually carries, so the
    // propagation of each VPC's prefix into it is waited for through that service's own reader.
    let prefixes: Vec<&str> = attached.iter().map(|vpc| vpc.cidr_block).collect();
    propagated_routes_settle(&router, case, &route_table_id, &prefixes).await;

    let rows = [
        AnalysisRow {
            case: "forward, towards an address of the destination's VPC",
            from: 0,
            to: 1,
            towards: Some(attached[1].address),
            include_return_path: false,
            expected: Expected::Connected {
                over: attached[1].cidr_block,
            },
        },
        AnalysisRow {
            case: "the other direction, over the other VPC's prefix",
            from: 1,
            to: 0,
            towards: Some(attached[0].address),
            include_return_path: false,
            expected: Expected::Connected {
                over: attached[0].cidr_block,
            },
        },
        AnalysisRow {
            case: "the destination named by attachment alone, with no address",
            from: 0,
            to: 1,
            towards: None,
            include_return_path: false,
            expected: Expected::Connected {
                over: attached[1].cidr_block,
            },
        },
        AnalysisRow {
            case: "the return path asked for as well",
            from: 0,
            to: 1,
            towards: Some(attached[1].address),
            include_return_path: true,
            expected: Expected::Connected {
                over: attached[1].cidr_block,
            },
        },
        AnalysisRow {
            case: "an address no route of the gateway's table holds",
            from: 0,
            to: 1,
            towards: Some("192.0.2.10"),
            include_return_path: true,
            expected: Expected::NotConnected {
                reason: "ROUTE_NOT_FOUND",
            },
        },
    ];

    for row in rows {
        let from = &attached[row.from];
        let to = &attached[row.to];
        let mut destination = json!({ "TransitGatewayAttachmentArn": to.attachment_arn });
        if let Some(address) = row.towards {
            destination["IpAddress"] = json!(address);
        }
        let (status, started) = networkmanager(
            &router,
            "POST",
            &format!("/global-networks/{global_network_id}/route-analyses"),
            Some(json!({
                "Source": {
                    "TransitGatewayAttachmentArn": from.attachment_arn,
                    "IpAddress": from.address,
                },
                "Destination": destination,
                "IncludeReturnPath": row.include_return_path,
                "UseMiddleboxes": false,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: StartRouteAnalysis expected 200, got {status} with {started}",
            row.case
        );
        let analysis = &started["RouteAnalysis"];
        // Each endpoint is reported with the transit gateway the inventory RESOLVED its
        // attachment to, which the request never carried.
        for (member, endpoint) in [("Source", from), ("Destination", to)] {
            assert_eq!(
                analysis[member]["TransitGatewayAttachmentArn"],
                json!(endpoint.attachment_arn),
                "case {:?}: expected {member} to echo the attachment ARN, got {started}",
                row.case
            );
            assert_eq!(
                analysis[member]["TransitGatewayArn"],
                json!(gateway_arn),
                "case {:?}: expected {member} enriched with the gateway it belongs to, got {started}",
                row.case
            );
        }
        for (member, want) in [
            ("GlobalNetworkId", json!(global_network_id)),
            ("Status", json!("RUNNING")),
            ("IncludeReturnPath", json!(row.include_return_path)),
            ("UseMiddleboxes", json!(false)),
        ] {
            assert_eq!(
                analysis[member], want,
                "case {:?}: expected {member} {want}, got {started}",
                row.case
            );
        }
        let analysis_id = analysis["RouteAnalysisId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no RouteAnalysisId in {started}", row.case))
            .to_string();

        let completed =
            analysis_completes(&router, row.case, &global_network_id, &analysis_id).await;
        match row.expected {
            Expected::Connected { over } => {
                assert_connected_path(
                    row.case,
                    &completed["ForwardPath"],
                    &gateway_arn,
                    &route_table_arn,
                    from,
                    to,
                    over,
                );
                if row.include_return_path {
                    // The return path is analysed only because the forward path succeeded, and
                    // it is the same walk the other way round.
                    assert_connected_path(
                        row.case,
                        &completed["ReturnPath"],
                        &gateway_arn,
                        &route_table_arn,
                        to,
                        from,
                        from.cidr_block,
                    );
                } else {
                    assert_eq!(
                        completed["ReturnPath"],
                        Value::Null,
                        "case {:?}: no return path was asked for, got {completed}",
                        row.case
                    );
                }
            }
            Expected::NotConnected { reason } => {
                assert_eq!(
                    completed["ForwardPath"]["CompletionStatus"]["ResultCode"],
                    json!("NOT_CONNECTED"),
                    "case {:?}: expected NOT_CONNECTED, got {completed}",
                    row.case
                );
                assert_eq!(
                    completed["ForwardPath"]["CompletionStatus"]["ReasonCode"],
                    json!(reason),
                    "case {:?}: expected the reason the path stopped for, got {completed}",
                    row.case
                );
                assert_eq!(
                    completed["ForwardPath"]["Path"],
                    json!([]),
                    "case {:?}: a path that stopped traversed nothing, got {completed}",
                    row.case
                );
                assert_eq!(
                    completed["ReturnPath"],
                    Value::Null,
                    "case {:?}: the return path is not analysed when the forward path fails, got {completed}",
                    row.case
                );
            }
        }
    }
}

/// The resource type the inventory lists a CUSTOMER GATEWAY under, from the enumeration in
/// `GetNetworkResourcesRequest$ResourceType`'s own documentation.
const CUSTOMER_GATEWAY_TYPE: &str = "customer-gateway";

/// The one `CustomerGateway$Type` Amazon EC2 publishes ("The type of VPN connection that this
/// customer gateway supports (ipsec.1)").
const GATEWAY_TYPE: &str = "ipsec.1";

/// One row of the discovery table: a customer-gateway record of the account the registration
/// covers, described by what `CreateCustomerGateway` is given for it.
struct Device {
    case: &'static str,
    /// "The IP address for the customer gateway device's outside interface", of either family.
    address: &'static str,
    /// The ASN member this device's ASN fits in, and the value — `BgpAsn` or `BgpAsnExtended`.
    asn: (&'static str, &'static str),
    /// "A name for the customer gateway device", or `None` for a create that names none.
    name: Option<&'static str>,
    /// The tags the create carries, which the inventory entry reports none of.
    tags: &'static [(&'static str, &'static str)],
    /// Whether this gateway is created only AFTER the registration has taken effect, so the
    /// inventory is a live read of the owning store rather than a snapshot the register took.
    after_registration: bool,
}

/// The ec2Query fields that create the device `row` describes.
fn create_fields(row: &Device) -> Vec<(&'static str, &'static str)> {
    let mut fields = vec![
        ("Type", GATEWAY_TYPE),
        ("IpAddress", row.address),
        (row.asn.0, row.asn.1),
    ];
    if let Some(name) = row.name {
        fields.push(("DeviceName", name));
    }
    if !row.tags.is_empty() {
        fields.push((
            "TagSpecification.1.ResourceType",
            CUSTOMER_GATEWAY_TYPE,
        ));
        for (position, (key, value)) in row.tags.iter().enumerate() {
            // One row carries tags, which is enough to show the entry reports none; the
            // positions are therefore spelled out rather than built for an unbounded list.
            let field: [(&'static str, &'static str); 2] = match position {
                0 => [("TagSpecification.1.Tag.1.Key", key), ("TagSpecification.1.Tag.1.Value", value)],
                _ => [("TagSpecification.1.Tag.2.Key", key), ("TagSpecification.1.Tag.2.Value", value)],
            };
            fields.extend(field);
        }
    }
    fields
}

/// The devices the discovery test below holds in Amazon EC2. The rows differ along what a
/// customer gateway's own record holds — the address family of its outside interface, which
/// member its ASN fits in, whether it names a device or carries tags — and along WHEN it is
/// created, before or after the registration: none of that is what the inventory entry is
/// built from, so an entry derived from anything but the gateway's identity would differ here.
/// Two requests naming the same type, address, ASN and device name are one gateway ("An
/// identical request returns information about the existing customer gateway",
/// `CreateCustomerGateway`), so every row names a different device.
fn devices() -> Vec<Device> {
    vec![
        Device {
            case: "an IPv4 device with a name and tags",
            address: "203.0.113.12",
            asn: ("BgpAsn", "65000"),
            name: Some("branch-office-router"),
            tags: &[("Name", "branch-office"), ("Owner", "TeamA")],
            after_registration: false,
        },
        Device {
            case: "a nameless device at the lowest published ASN",
            address: "198.51.100.7",
            asn: ("BgpAsn", "1"),
            name: None,
            tags: &[],
            after_registration: false,
        },
        Device {
            case: "an IPv6 device whose ASN only the extended member carries",
            address: "2001:db8::1",
            asn: ("BgpAsnExtended", "4294967295"),
            name: Some("ipv6-edge"),
            tags: &[],
            after_registration: true,
        },
    ]
}

/// The `customer-gateway` resources the inventory of `global_network_id` lists, across every
/// page — the read a client polls while it waits for its gateway to appear.
async fn customer_gateways_listed(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
) -> Vec<Value> {
    let mut listed = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut uri = format!(
            "/global-networks/{global_network_id}/network-resources\
             ?resourceType={CUSTOMER_GATEWAY_TYPE}"
        );
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={}", escape(token)));
        }
        let (status, body) = networkmanager(router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkResources expected 200, got {status} with {body}"
        );
        listed.extend(
            body["NetworkResources"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no NetworkResources array in {body}"))
                .iter()
                .cloned(),
        );
        match body["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return listed,
        }
    }
}

/// The `ResourceId`s one inventory page lists, in the order reported.
fn resource_ids(resources: &[Value]) -> Vec<String> {
    resources
        .iter()
        .map(|resource| {
            resource["ResourceId"]
                .as_str()
                .unwrap_or_else(|| panic!("expected a ResourceId in {resource}"))
                .to_string()
        })
        .collect()
}

/// Look again until the `customer-gateway` half of the inventory of `global_network_id` lists
/// exactly the ids `wanted`, answering the resources it then lists.
///
/// A registration taking effect, and later going away, are transitions the clock owes, so this
/// waits for the CONDITION and never for a span.
async fn customer_gateways_settle(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    wanted: &[String],
) -> Vec<Value> {
    let started = ::std::time::Instant::now();
    loop {
        let held = customer_gateways_listed(router, case, global_network_id).await;
        if resource_ids(&held) == wanted {
            return held;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the inventory never listed exactly {wanted:?} under \
             {CUSTOMER_GATEWAY_TYPE}, last read {held:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
}

/// The ids `wanted` in the order the inventory lists them: one listing in
/// `<ResourceType>/<ResourceId>` key order, so the entries of one type are ordered by id.
fn in_key_order(wanted: &[String]) -> Vec<String> {
    let mut ordered = wanted.to_vec();
    ordered.sort();
    ordered
}

/// The `Count` the per-type counts report for `resource_type`, or 0 when the inventory holds
/// no resource of it.
async fn counted(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    global_network_id: &str,
    resource_type: &str,
) -> i64 {
    let (status, body) = networkmanager(
        router,
        "GET",
        &format!(
            "/global-networks/{global_network_id}/network-resource-count\
             ?resourceType={resource_type}"
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetNetworkResourceCounts expected 200, got {status} with {body}"
    );
    body["NetworkResourceCounts"][0]["Count"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: no Count for {resource_type} in {body}"))
}

/// A global network discovers the customer gateways of a registered transit gateway's account.
///
/// The rule under test: for as long as a transit-gateway registration of a global network is
/// live, the Amazon VPC resources the registration covers are that global network's network
/// resources — including every customer gateway the owning service holds in the account and
/// Region the registration names, a kind whose own record names no transit gateway — each
/// stated by its identity alone (`ResourceType`, `ResourceId`, `ResourceArn`), and a gateway
/// the owning service no longer holds, or a registration that has gone, is reported no more.
#[tokio::test]
async fn a_registered_gateways_customer_gateways_are_discovered_by_the_inventory() {
    let case = "customer gateways of a registered gateway's account";
    let router = emulator_with_ec2();

    // The transit gateway whose registration brings the account into the global network, and
    // the global network itself.
    let created = ec2(&router, case, "CreateTransitGateway", &[]).await;
    let gateway_arn = element(&created, "transitGatewayArn");
    let (status, network) = networkmanager(
        &router,
        "POST",
        "/global-networks",
        Some(json!({ "Description": case })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateGlobalNetwork expected 200, got {status} with {network}"
    );
    let global_network_id = network["GlobalNetwork"]["GlobalNetworkId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no GlobalNetworkId in {network}"))
        .to_string();

    let rows = devices();
    let mut held: Vec<(&Device, String)> = Vec::new();
    for row in rows.iter().filter(|row| !row.after_registration) {
        let answered = ec2(&router, row.case, "CreateCustomerGateway", &create_fields(row)).await;
        held.push((row, element(&answered, "customerGatewayId")));
    }

    // Before the registration the account's gateways are none of this global network's
    // business: discovery is tied to a registration, not to the store holding a gateway.
    let before = customer_gateways_listed(&router, case, &global_network_id).await;
    assert!(
        before.is_empty(),
        "case {case:?}: without a registration the global network discovers no customer \
         gateway, got {before:?}"
    );

    let (status, registered) = networkmanager(
        &router,
        "POST",
        &format!("/global-networks/{global_network_id}/transit-gateway-registrations"),
        Some(json!({ "TransitGatewayArn": gateway_arn })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RegisterTransitGateway expected 200, got {status} with {registered}"
    );

    // Once the registration has taken effect every gateway of the account is in the inventory.
    let wanted = in_key_order(
        &held
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<Vec<String>>(),
    );
    customer_gateways_settle(&router, case, &global_network_id, &wanted).await;

    // A gateway created while the registration is live joins the inventory too, because the
    // read resolves the owning store every time rather than copying it once.
    for row in rows.iter().filter(|row| row.after_registration) {
        let answered = ec2(&router, row.case, "CreateCustomerGateway", &create_fields(row)).await;
        held.push((row, element(&answered, "customerGatewayId")));
    }
    let wanted = in_key_order(
        &held
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<Vec<String>>(),
    );
    let listed = customer_gateways_settle(&router, case, &global_network_id, &wanted).await;

    for (row, customer_gateway_id) in &held {
        let entry = listed
            .iter()
            .find(|resource| resource["ResourceId"] == json!(customer_gateway_id))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {customer_gateway_id} is missing from {listed:?}",
                    row.case
                )
            });
        for (member, expected) in [
            ("ResourceType", json!(CUSTOMER_GATEWAY_TYPE)),
            ("ResourceId", json!(customer_gateway_id)),
            (
                "ResourceArn",
                json!(hanging_off(
                    &gateway_arn,
                    CUSTOMER_GATEWAY_TYPE,
                    customer_gateway_id
                )),
            ),
            // The registration the gateway is discovered through, and the account and Region
            // that registration's ARN names — the three reference members a read's
            // `registeredGatewayArn` / `accountId` / `awsRegion` filters select on.
            ("RegisteredGatewayArn", json!(gateway_arn)),
            ("AwsRegion", json!(GATEWAY_REGION)),
            ("AccountId", json!(engine::emulator_account_id())),
        ] {
            assert_eq!(
                entry[member], expected,
                "case {:?}: expected {member} {expected}, got {entry}",
                row.case
            );
        }
        // What the device's own record holds — its address, its ASN, its name, its tags — is no
        // part of the inventory's statement of a customer gateway, which carries the same
        // description-free members a recorded listing of one carries.
        for absent in [
            "Definition",
            "DefinitionTimestamp",
            "Tags",
            "CoreNetworkId",
            "Metadata",
        ] {
            assert!(
                entry[absent].is_null(),
                "case {:?}: {absent} is held nowhere for a customer gateway, so it must be \
                 absent, got {entry}",
                row.case
            );
        }
    }

    // The per-type count is taken over the very same inventory, so it counts each gateway once.
    assert_eq!(
        counted(&router, case, &global_network_id, CUSTOMER_GATEWAY_TYPE).await,
        held.len() as i64,
        "case {case:?}: expected the discovered gateways counted once each"
    );

    // A gateway that is BOTH discovered through the registration and ASSOCIATED with a device of
    // this global network is ONE resource of it: the association adds a tie, not a second entry.
    let associated = held
        .last()
        .map(|(_, id)| id.clone())
        .expect("the table holds a gateway");
    let associated_arn = hanging_off(&gateway_arn, CUSTOMER_GATEWAY_TYPE, &associated);
    let (status, site) = networkmanager(
        &router,
        "POST",
        &format!("/global-networks/{global_network_id}/sites"),
        Some(json!({ "Description": case })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSite expected 200, got {status} with {site}"
    );
    let (status, device) = networkmanager(
        &router,
        "POST",
        &format!("/global-networks/{global_network_id}/devices"),
        Some(json!({ "SiteId": site["Site"]["SiteId"] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateDevice expected 200, got {status} with {device}"
    );
    let (status, tied) = networkmanager(
        &router,
        "POST",
        &format!("/global-networks/{global_network_id}/customer-gateway-associations"),
        Some(json!({
            "CustomerGatewayArn": associated_arn,
            "DeviceId": device["Device"]["DeviceId"],
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssociateCustomerGateway expected 200, got {status} with {tied}"
    );
    // The tie settles on the clock, and only once it is in force does this service hold a
    // customer gateway of its own, so the listing is checked after the condition holds.
    let started = ::std::time::Instant::now();
    loop {
        let (status, associations) = networkmanager(
            &router,
            "GET",
            &format!("/global-networks/{global_network_id}/customer-gateway-associations"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCustomerGatewayAssociations expected 200, got {status} with {associations}"
        );
        if associations["CustomerGatewayAssociations"][0]["State"] == json!("AVAILABLE") {
            break;
        }
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(60),
            "case {case:?}: the association never took effect, last read {associations}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(20)).await;
    }
    let listed = customer_gateways_listed(&router, case, &global_network_id).await;
    assert_eq!(
        resource_ids(&listed),
        wanted,
        "case {case:?}: an associated gateway is the same one resource, got {listed:?}"
    );
    assert_eq!(
        counted(&router, case, &global_network_id, CUSTOMER_GATEWAY_TYPE).await,
        held.len() as i64,
        "case {case:?}: associating a discovered gateway counts no second resource"
    );

    // A gateway the owning service no longer holds stops being discovered at once.
    let (gone, remaining) = held.split_first().expect("the table holds a gateway");
    ec2(
        &router,
        gone.0.case,
        "DeleteCustomerGateway",
        &[("CustomerGatewayId", gone.1.as_str())],
    )
    .await;
    let wanted = in_key_order(
        &remaining
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<Vec<String>>(),
    );
    customer_gateways_settle(&router, case, &global_network_id, &wanted).await;

    // ... and the discovery lives exactly as long as the registration does: once it is gone the
    // only customer gateway left is the one this service holds its own tie for.
    let (status, removed) = networkmanager(
        &router,
        "DELETE",
        &format!(
            "/global-networks/{global_network_id}/transit-gateway-registrations/{}",
            escape(&gateway_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeregisterTransitGateway expected 200, got {status} with {removed}"
    );
    customer_gateways_settle(
        &router,
        case,
        &global_network_id,
        ::std::slice::from_ref(&associated),
    )
    .await;
}
