// SPDX-License-Identifier: CC0-1.0

//! The custom domain NAME a caller created is itself one of the addresses this emulator answers
//! that record at.
//!
//! The rule these cases assert, one level above the recorded case (one record whose name a client
//! then tried to address):
//!
//! > A custom domain name is the host AWS's own contract has a client reach the record BY: the
//! > caller points a record of its own at the endpoint this record publishes and then addresses
//! > the NAME. So every record this service writes records its own name — beside the name minted
//! > for its endpoint and the `host:port` of the socket opened for it — as an address this
//! > emulator ANSWERS at, and a request that states that name is served by the `{ApiId, Stage}`
//! > the matching api mapping names. A stored name nothing can dial is no such address: a
//! > WILDCARD record stands for one label under its suffix and is itself no host. The record is
//! > released when the domain name is deleted, and one record's release leaves every other
//! > record's name answering.
//!
//! WHY the record matters: a client running INSIDE this emulator — the code of a function it
//! runs, another service's own hop — has no resolver to ask, and reads WHICH service answers at a
//! host out of the register this writes (`service_common::published_data_planes`). Without the
//! record's own name there, such a client can reach the record at its socket's address alone and
//! never by the name the account created, which is the one address AWS's contract hands it.
//!
//! The rows span what the rule generalises over: the form of the name (a plain multi-label name,
//! one under another suffix, a single label, a name created in capitals, a wildcard record) and
//! the Region the record was created in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{
    as_str, call_at_host, emulator_with_engine, publishes_an_endpoint_address,
    served_domain_name_authority,
};
use crate::domain_name_lifecycle::certificate_arn;
use crate::websocket_handshake_data_plane::{send, Answer};

/// The service recorded as answering at an address of this plane: this service's own data-plane
/// signing name, the label every `execute-api` host of either API Gateway surface is written
/// under (`state::EXECUTE_API_LABEL`).
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The status `DeleteDomainName` answers: this service's own
/// (`state::ACCEPTED_TEARDOWN_STATUS`), the endpoints it published still being torn down when the
/// call returns.
const TEARDOWN_ACCEPTED: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::ACCEPTED_TEARDOWN_STATUS;

/// The status `CreateApiMapping` answers: the status API Gateway sends for a write that answers
/// with the whole resource it wrote, which this service states once
/// (`state::WRITTEN_RESOURCE_OK_STATUS`).
const MAPPING_WRITTEN: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::WRITTEN_RESOURCE_OK_STATUS;

/// The status an `HTTP_PROXY` route answers with here: the upstream is a URI the CALLER can
/// reach, so the caller is sent there and this emulator makes no request of its own to it.
const SENT_TO_THE_UPSTREAM: u16 = 307;

/// The host a client configured with one local endpoint URL addresses this emulator at.
const REACHED: &str = "127.0.0.1:9297";

/// One row: the record created, and the Region it is created in.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The custom domain name created.
    domain: &'static str,
    /// Whether the stored name is a host something DIALS — false for a wildcard record, which
    /// stands for one label under its suffix and is itself no host at all.
    dialable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a plain multi-label name",
        region: "us-west-2",
        domain: "shop.answers.example.com",
        dialable: true,
    },
    Row {
        case: "a name under another suffix",
        region: "us-east-1",
        domain: "api.answers.example.net",
        dialable: true,
    },
    Row {
        case: "a single label",
        region: "ap-south-1",
        domain: "internal-answers",
        dialable: true,
    },
    Row {
        case: "a name created in capitals",
        region: "eu-central-1",
        domain: "API.Answers.Example.Org",
        dialable: true,
    },
    Row {
        case: "a wildcard record",
        region: "us-west-2",
        domain: "*.stores.answers.example.com",
        dialable: false,
    },
];

/// Create the row's record, addressed the way a client configured with one local endpoint URL
/// addresses this emulator.
async fn created(emulator: &MultiServiceRouter, row: &Row) -> Value {
    let (status, created) = call_at_host(
        emulator,
        REACHED,
        row.region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn("answers-as-its-own-host"),
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from CreateDomainName, got {status} {created}",
        row.case
    );
    created
}

/// The one `apiGatewayDomainName` the record reports, which is the address its endpoint is
/// reached at.
fn published_address(case: &str, body: &Value) -> String {
    let configurations = body
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected domainNameConfigurations in {body}"));
    let entry = configurations
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected at least one configuration, got {body}"));
    as_str(entry, "apiGatewayDomainName")
}

/// What the register of announced addresses answers for `address`.
fn answering(engine: &std::sync::Arc<engine::InMemoryEngine>, address: &str) -> Option<String> {
    ::service_common::published_data_planes::PublishedPlanes::of(&**engine)
        .expect("the engine vends the register of announced addresses")
        .answering_service(address)
}

/// RULE: the name a record was created under is recorded as an address this emulator answers at —
/// in whatever case a client writes it — while a stored name nothing can dial is not, and the
/// address the record publishes is recorded beside it.
#[tokio::test]
async fn a_records_own_name_is_recorded_as_an_address_this_emulator_answers_at() {
    let (emulator, engine) = emulator_with_engine();

    for row in ROWS {
        let case = row.case;
        let created = created(&emulator, row).await;
        let published = published_address(case, &created);
        assert!(
            publishes_an_endpoint_address(&published),
            "case {case:?}: expected the address this emulator serves the record at, got \
             {published:?}"
        );
        assert_eq!(
            published,
            served_domain_name_authority(&engine, row.domain),
            "case {case:?}: expected the record to publish the address its own socket answers at"
        );

        // The address the member publishes is recorded as one this emulator answers at, whatever
        // the record is named.
        let answered = answering(&engine, &published);
        assert_eq!(
            answered.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {published:?} to be recorded as an address this emulator \
             answers at, got {answered:?}"
        );

        // And so is the record's OWN NAME, read in every case a client may write it in — a DNS
        // name is the same name however it is cased (RFC 4343) — unless the stored name is one
        // nothing dials.
        let expected = row.dialable.then_some(SERVED_BY);
        for spelling in [
            row.domain.to_string(),
            row.domain.to_ascii_lowercase(),
            row.domain.to_ascii_uppercase(),
        ] {
            let answered = answering(&engine, &spelling);
            assert_eq!(
                answered.as_deref(),
                expected,
                "case {case:?}: expected {spelling:?} to answer {expected:?}, got {answered:?}"
            );
        }
    }
}

/// RULE (the release half): the record a name answers at is held for as long as the domain name
/// exists — deleting one withdraws ITS name and leaves every other record's name answering.
#[tokio::test]
async fn a_deleted_domain_name_stops_answering_and_leaves_the_others_alone() {
    let (emulator, engine) = emulator_with_engine();
    let domains = ["first.release.example.com", "second.release.example.com"];
    for domain in domains {
        let row = Row {
            case: "two records of one account",
            region: "us-west-2",
            domain,
            dialable: true,
        };
        created(&emulator, &row).await;
    }

    for (case, index) in [
        ("the first of two records deleted", 0usize),
        ("the last record deleted", 1usize),
    ] {
        let (status, body) = call_at_host(
            &emulator,
            REACHED,
            "us-west-2",
            "DELETE",
            &format!("/v2/domainnames/{}", domains[index]),
            None,
        )
        .await;
        assert_eq!(
            status, TEARDOWN_ACCEPTED,
            "case {case:?}: expected {TEARDOWN_ACCEPTED} from DeleteDomainName, got {status} \
             {body}"
        );
        for (position, domain) in domains.iter().enumerate() {
            let answered = answering(&engine, domain);
            let expected = (position > index).then_some(SERVED_BY);
            assert_eq!(
                answered.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} for {domain:?}, got {answered:?}"
            );
        }
    }
}

/// RULE (the other half): the recorded name stands for something — a request that states it is
/// served by the `{ApiId, Stage}` the matching api mapping names, so a client routed to this
/// service by that record reaches the mapped stage.
///
/// The rows span the spellings a client writes one host in: the name as it was created, the same
/// name fully qualified with the root's dot, and the same name in another case.
#[tokio::test]
async fn the_recorded_name_is_served_by_the_mapping_of_the_record_it_names() {
    let (emulator, _engine) = emulator_with_engine();
    let domain = "mapped.answers.example.com";
    let region = "us-west-2";
    let upstream = "https://answers-upstream.example.test/";

    let row = Row {
        case: "the mapped record",
        region,
        domain,
        dialable: true,
    };
    created(&emulator, &row).await;

    // One HTTP api created the way a `Target` and a `RouteKey` create one — "the integration will
    // be HTTP_PROXY" over `upstream`, with the route and the stage that serves the api's root —
    // mapped onto the domain name with no key, which answers every path no other mapping claims.
    let (status, api) = call_at_host(
        &emulator,
        REACHED,
        region,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "answers-as-its-own-host",
            "protocolType": "HTTP",
            "routeKey": "ANY /",
            "target": upstream,
        })),
    )
    .await;
    assert_eq!(status, 201, "setup CreateApi: expected 201, got {status} {api}");
    let api_id = as_str(&api, "apiId");
    let (status, mapping) = call_at_host(
        &emulator,
        REACHED,
        region,
        "POST",
        &format!("/v2/domainnames/{domain}/apimappings"),
        Some(json!({ "apiId": api_id, "stage": "$default" })),
    )
    .await;
    assert_eq!(
        status, MAPPING_WRITTEN,
        "setup CreateApiMapping: expected {MAPPING_WRITTEN}, got {status} {mapping}"
    );

    let rows: &[(&str, String)] = &[
        ("the name as it was created", domain.to_string()),
        ("the same name fully qualified", format!("{domain}.")),
        ("the same name in another case", domain.to_ascii_uppercase()),
    ];
    for (case, host) in rows {
        let answer: Answer = send(&emulator, host, "GET", "/", &[]).await;
        assert_eq!(
            answer.status, SENT_TO_THE_UPSTREAM,
            "case {case:?}: expected {SENT_TO_THE_UPSTREAM} from the mapped stage, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.location.as_deref(),
            Some(upstream),
            "case {case:?}: expected the mapped api's own upstream {upstream:?}, got {:?}",
            answer.location
        );
    }
}
