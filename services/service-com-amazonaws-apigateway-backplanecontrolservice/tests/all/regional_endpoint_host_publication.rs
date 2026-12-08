// SPDX-License-Identifier: CC0-1.0

//! WHAT a REGIONAL custom domain name publishes for the endpoint that serves it, and what that
//! value stands for.
//!
//! RULE: `DomainName$regionalDomainName` is a DNS HOST NAME — "you set up this association by
//! adding a DNS record that points the custom domain name to this regional domain name", and
//! the record a caller then writes is a `CNAME` or a Route 53 ALIAS, whose target may carry
//! neither a port nor an address literal. So the published value is a NAME: the endpoint's own
//! id behind `d-`, the `execute-api` label and the Region the record was created in, written
//! over the zone this emulator may announce a name of its own in — never the zone AWS publishes
//! its own endpoints in, which resolves nowhere near this process. The ADDRESS that name stands
//! for is this emulator's own: the socket the create opened for the record, which is recorded
//! as the plane answering for the published name, so a Route 53 record pointed at it resolves
//! here — and is withdrawn when the record is deleted.
//!
//! The rows differ along what the rule generalises over: the Region the create is signed for
//! (which the name carries a label of), how many records one account holds (each publishes its
//! own name), and the two paths that assign the member — `CreateDomainName`, and the
//! `UpdateDomainName` that MIGRATES a record onto a regional endpoint. The boundary cases are
//! the endpoint types that publish no such name at all.
//!
//! What the address SERVES — the TLS handshake, the certificate, the mutual-TLS contract and the
//! stage a base path mapping names — is the sibling `regional_custom_domain_front_door` suite's
//! subject; this one is about the value a caller is handed and what it resolves to.

use bytes::Bytes;
use serde_json::{json, Value};

use service_com_amazonaws_apigateway_backplanecontrolservice::state::{
    domain_name_key, service_state,
};

use crate::regional_custom_domain_front_door::{dial, dialable_address};
use crate::rest_api_lifecycle::{string_member, Gateway};

/// The zone an emulator reached at an ADDRESS announces its own names in: a request of this
/// suite reaches the router in process, so there is no endpoint host of this emulator's own to
/// read a zone off (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const ANNOUNCED_ZONE: &str = service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The label API Gateway writes an endpoint host under, in front of the Region
/// (`Api$ApiEndpoint`, `{api-id}.execute-api.{region}.amazonaws.com`).
const ENDPOINT_LABEL: &str = "execute-api";

/// The signing name recorded for the plane that answers at a published endpoint name: the
/// service a request to a custom domain name is signed for (`execute-api`).
const INVOKE_SIGNING_NAME: &str = "execute-api";

/// One `CreateDomainName` signed for `region`, which is what the Region the record carries is
/// read from — the credential scope, as every control-plane call of this service states it.
async fn create_in_region(
    gateway: &Gateway,
    region: &str,
    domain_name: &str,
    body: Value,
) -> Value {
    let mut request = body;
    request["domainName"] = json!(domain_name);
    let built = http::Request::builder()
        .method("POST")
        .uri("/domainnames")
        .header("host", format!("apigateway.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/apigateway/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(Bytes::from(request.to_string()))
        .expect("the create request is well formed");
    let response = gateway.send(built).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 201,
        "case {domain_name} in {region}: expected 201 from CreateDomainName, got {status} with \
         {body}"
    );
    body
}

/// The four labels a published endpoint host carries, or `None` for a value that is not one.
fn labels(published: &str) -> Option<[String; 4]> {
    let parts: Vec<&str> = published.split('.').collect();
    let [first, endpoint, region, zone] = parts.as_slice() else {
        return None;
    };
    Some([
        (*first).to_string(),
        (*endpoint).to_string(),
        (*region).to_string(),
        (*zone).to_string(),
    ])
}

/// Assert that `published` is the DNS host name of the endpoint that serves a record created in
/// `region`: the form the rule states, with nothing of AWS's own zone in it.
fn assert_endpoint_host(case: &str, published: &str, region: &str) {
    assert!(
        !published.contains(':'),
        "case {case}: a published domain name carries no port, got {published:?}"
    );
    assert!(
        published.parse::<std::net::IpAddr>().is_err(),
        "case {case}: a published domain name is no address literal, got {published:?}"
    );
    assert!(
        !published.contains("amazonaws.com"),
        "case {case}: expected a zone this emulator answers for rather than AWS's own, got \
         {published:?}"
    );
    let Some([first, endpoint, carried_region, zone]) = labels(published) else {
        panic!("case {case}: expected four labels in {published:?}");
    };
    assert!(
        first.starts_with("d-") && first.len() > 2,
        "case {case}: expected the endpoint's own id behind `d-`, got {published:?}"
    );
    assert_eq!(
        endpoint, ENDPOINT_LABEL,
        "case {case}: expected the {ENDPOINT_LABEL} label, got {published:?}"
    );
    assert_eq!(
        carried_region, region,
        "case {case}: expected the Region the record was created in, got {published:?}"
    );
    assert_eq!(
        zone, ANNOUNCED_ZONE,
        "case {case}: expected the zone this emulator announces in, got {published:?}"
    );
}

/// The signing name recorded as answering at `authority`, read out of the register another
/// service resolves a published endpoint by
/// (`service_common::published_data_planes`) — and `None` for a value nothing of this emulator
/// answers at.
fn answering_service(gateway: &Gateway, authority: &str) -> Option<String> {
    service_common::published_data_planes::PublishedPlanes::of(gateway.engine())
        .expect("the engine vends the register")
        .answering_service(authority)
}

/// One row: the Region the create is signed for and the name the record carries.
struct Row {
    case: &'static str,
    region: &'static str,
    domain_name: &'static str,
}

/// RULE: every regional record publishes the DNS host name of its own endpoint, in the Region
/// it was created in and in the zone this emulator announces in; every reader reports that one
/// name; and the name stands for the address this emulator serves the record at.
#[tokio::test]
async fn a_regional_record_publishes_the_host_name_of_its_own_endpoint() {
    let gateway = Gateway::new();
    let rows: &[Row] = &[
        Row {
            case: "a record created in the Region the account's other calls name",
            region: "us-east-1",
            domain_name: "one.endpointhost.example.com",
        },
        Row {
            case: "a second record of the same account and Region",
            region: "us-east-1",
            domain_name: "two.endpointhost.example.com",
        },
        Row {
            case: "a record created in another Region",
            region: "eu-west-3",
            domain_name: "three.endpointhost.example.com",
        },
        Row {
            case: "a record whose Region's name carries a digit",
            region: "ap-southeast-4",
            domain_name: "four.endpointhost.example.com",
        },
    ];

    let mut published_names: Vec<String> = Vec::new();
    for row in rows {
        let case = row.case;
        let created = create_in_region(
            &gateway,
            row.region,
            row.domain_name,
            json!({
                "endpointConfiguration": { "types": ["REGIONAL"] },
                "regionalCertificateArn": format!(
                    "arn:aws:acm:{}:000000000000:certificate/\
                     11111111-2222-3333-4444-555555555555",
                    row.region
                ),
            }),
        )
        .await;
        let published = string_member(&created, "regionalDomainName", case);
        assert_endpoint_host(case, &published, row.region);

        // Every reader reports the one name the create assigned: it is stored, not minted per
        // read.
        let read = gateway
            .call("GET", &format!("/domainnames/{}", row.domain_name), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200 from GetDomainName, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["regionalDomainName"].as_str(),
            Some(published.as_str()),
            "case {case}: expected GetDomainName to report {published:?}, got {:?}",
            read.body["regionalDomainName"]
        );

        // The name stands for the address this emulator SERVES the record at, and that address
        // accepts a connection.
        let served = dialable_address(&gateway, row.domain_name);
        assert!(
            served.parse::<std::net::SocketAddr>().is_ok(),
            "case {case}: expected the record to be served at an address a client can dial, \
             got {served:?}"
        );
        drop(dial(case, &served).await);

        // And the name is recorded as one this emulator answers at, which is how a Route 53
        // record pointed at it resolves to that address.
        assert_eq!(
            answering_service(&gateway, &published).as_deref(),
            Some(INVOKE_SIGNING_NAME),
            "case {case}: expected the published name to be announced as this emulator's, got \
             nothing for {published:?}"
        );
        published_names.push(published);
    }

    // One name per record: two records of one account are reached at two names.
    let mut unique = published_names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        published_names.len(),
        "expected one published name per record, got {published_names:?}"
    );
}

/// RULE (the other path that assigns the member, and the boundary): an update that MIGRATES a
/// record onto a regional endpoint publishes a name of the same form, an edge-optimized record
/// publishes none at all, and a DELETE withdraws the name this emulator answered for.
#[tokio::test]
async fn a_migration_publishes_the_same_form_and_a_delete_withdraws_it() {
    let gateway = Gateway::new();
    let domain_name = "migrating.endpointhost.example.com";
    let created = create_in_region(
        &gateway,
        "us-east-1",
        domain_name,
        json!({
            "endpointConfiguration": { "types": ["EDGE"] },
            // An edge-optimized endpoint presents what `certificateArn` names, so a create
            // naming none for that endpoint type is refused before anything is stored.
            "certificateArn":
                "arn:aws:acm:us-east-1:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555",
        }),
    )
    .await;
    assert!(
        created["regionalDomainName"].is_null(),
        "expected an edge-optimized record to publish no regional host name, got {:?}",
        created["regionalDomainName"]
    );

    let patched = gateway
        .call(
            "PATCH",
            &format!("/domainnames/{domain_name}"),
            Some(json!({
                "patchOperations": [{
                    "op": "replace",
                    "path": "/endpointConfiguration/types/EDGE",
                    "value": "REGIONAL",
                }],
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "expected 200 from UpdateDomainName, got {} with {:?}",
        patched.status, patched.body
    );
    let published = string_member(&patched.body, "regionalDomainName", "the migration");
    assert_endpoint_host("the migration", &published, "us-east-1");
    assert_eq!(
        answering_service(&gateway, &published).as_deref(),
        Some(INVOKE_SIGNING_NAME),
        "expected the migrated record's published name to be announced as this emulator's, got \
         nothing for {published:?}"
    );

    // The delete takes the socket and the name with it: nothing of this emulator answers for a
    // name whose record is gone.
    let deleted = gateway
        .call("DELETE", &format!("/domainnames/{domain_name}"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "expected 202 from DeleteDomainName, got {} with {:?}",
        deleted.status, deleted.body
    );
    let state = service_state(gateway.engine()).expect("the engine carries this service's store");
    assert!(
        !state
            .lock()
            .custom_domain_endpoints
            .contains_key(&domain_name_key(domain_name, None)),
        "expected the deleted record to hold no socket"
    );
    assert_eq!(
        answering_service(&gateway, &published),
        None,
        "expected the deleted record's name to be withdrawn, got a plane still answering for \
         {published:?}"
    );
}
