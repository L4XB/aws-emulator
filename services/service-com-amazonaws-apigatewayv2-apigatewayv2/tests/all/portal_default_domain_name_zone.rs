// SPDX-License-Identifier: CC0-1.0

//! WHICH host `endpointConfiguration.portalDefaultDomainName` publishes — an address this
//! emulator ANSWERS the portal's site on, and never a name this service invented in a zone of
//! its own — and what the value does NOT depend on.
//!
//! The rule, one level above the recorded `CreatePortal` cases that filed the issue:
//!
//! > `EndpointConfigurationResponse$PortalDefaultDomainName` is "the portal default domain
//! > name. This domain name is generated and managed by API Gateway", `@required` and typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`). The service both
//! > MINTS the value and MANAGES what answers there, and it is the ONE address a consumer of
//! > the portal is handed — so a member that publishes the address a resource's own plane is
//! > reached at carries an address THIS emulator answers that plane on: the `host:port` of the
//! > listener the core opened for the portal, which is the value the core states a resource
//! > endpoint field without a scheme carries (`ResourceListener::authority`). One portal is one
//! > listener, so one portal publishes one address and two portals publish two, and the value
//! > is settled ONCE by the create: no later reader's endpoint, Region or patch moves it.
//!
//! What this suite spans, and what the siblings span: the address the member PUBLISHES is
//! asserted here — that it is the portal's own listener, that this emulator answers the
//! portal's site there, and that it is independent of the endpoint a call reached this emulator
//! at. The form of the member is `portal_default_domain_name_shape`'s, that every reader
//! reports the record's value is `portal_default_domain_name_is_generated`'s, the stages of a
//! portal's life are `portal_domain_name_across_the_lifecycle`'s, and dialling the address over
//! a real socket is `portal_default_domain_is_dialable`'s.
//!
//! The rows span what the rule generalises over: the endpoint the CREATE reaches this emulator
//! at (a loopback literal with a port, the loopback NAME on another port, a bracketed IPv6
//! literal, one of AWS's own hosts), the endpoint a LATER reader reaches it at (another one of
//! those in every row), the Region the calls are signed for (one carrying a digit among its
//! labels), the `EndpointConfigurationRequest` alternative the create names (API Gateway's own
//! default domain, and a domain the account brought with its certificate) and HOW MANY portals
//! the account holds, so each portal's own address is asserted against its sibling's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator};
use crate::portal_data_plane::{fetch, refused, FORBIDDEN, FORBIDDEN_MESSAGE};
use crate::portal_lifecycle::{
    assert_announced_default_domain, brought_domain_in, default_domain_name, portal_content,
};

/// One row: where the create is addressed, where a later reader is addressed, the Region the
/// calls are signed for, the domain configuration the create names, and how many portals the
/// row creates.
struct Row {
    case: &'static str,
    create_host: &'static str,
    reader_host: &'static str,
    region: &'static str,
    endpoint_configuration: fn(&str) -> Value,
    portals: usize,
}

/// API Gateway's own generated domain: the alternative that brings nothing of the account's.
fn default_domain(_region: &str) -> Value {
    json!({ "none": {} })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a portal created through the emulator's loopback \
                   endpoint, read back on another port of it",
            create_host: "127.0.0.1:41887",
            reader_host: "127.0.0.1:9297",
            region: "us-west-2",
            endpoint_configuration: default_domain,
            portals: 1,
        },
        Row {
            case: "two portals created on the loopback NAME, read through one of AWS's own \
                   hosts, with a domain the account brought",
            create_host: "localhost:9297",
            reader_host: "apigateway.eu-west-1.amazonaws.com",
            region: "eu-west-1",
            endpoint_configuration: brought_domain_in,
            portals: 2,
        },
        Row {
            case: "created through one of AWS's own hosts, read at a bracketed IPv6 literal, \
                   in a Region carrying a digit",
            create_host: "apigateway.ap-southeast-4.amazonaws.com",
            reader_host: "[::1]:41887",
            region: "ap-southeast-4",
            endpoint_configuration: default_domain,
            portals: 1,
        },
        Row {
            case: "three portals created at a bracketed IPv6 literal, read at the loopback \
                   NAME on another port, with a domain the account brought",
            create_host: "[::1]:9297",
            reader_host: "localhost:41887",
            region: "sa-east-1",
            endpoint_configuration: brought_domain_in,
            portals: 3,
        },
    ]
}

/// Create one portal of `row` through its CREATE endpoint and answer `(its id, the body)`.
async fn portal_of_row(
    emulator: &MultiServiceRouter,
    row: &Row,
    index: usize,
) -> (String, Value) {
    let case = row.case;
    let (status, created) = call_at_host(
        emulator,
        row.create_host,
        row.region,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": (row.endpoint_configuration)(row.region),
            "portalContent": portal_content(&format!("Published Address Portal {index}"))
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
    );
    (as_str(&created, "portalId"), created)
}

/// RULE: the default domain a portal publishes is the address this emulator answers that
/// portal's site at — one address per portal — and a reader addressed at another endpoint of
/// this emulator reports that one value rather than one built from the endpoint it reached.
#[tokio::test]
async fn the_published_default_domain_is_the_address_this_emulator_serves_the_portal_at() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let mut published: Vec<(String, String)> = Vec::new();

        for index in 0..row.portals {
            let (portal_id, created) = portal_of_row(&emulator, &row, index).await;
            let address = default_domain_name(&format!("{case}: CreatePortal"), &created);
            assert_announced_default_domain(
                &format!("{case}: CreatePortal"),
                &address,
                &portal_id,
            );
            for host in [row.create_host, row.reader_host] {
                assert_ne!(
                    address, host,
                    "case {case:?}: the endpoint a call reaches this emulator at is the front \
                     door and not the portal's own address, got {address:?}"
                );
            }
            published.push((portal_id, address));
        }

        // One listener per portal, so one published address per portal.
        for (portal_id, address) in &published {
            assert_eq!(
                published.iter().filter(|(_, held)| held == address).count(),
                1,
                "case {case:?}: expected one portal per published address, got {address:?} for \
                 {portal_id} among {published:?}"
            );
        }

        for (portal_id, address) in &published {
            // The reader a client that did not make the create uses, addressed at ANOTHER
            // endpoint of this emulator: the value is the record's.
            let (status, read) = call_at_host(
                &emulator,
                row.reader_host,
                row.region,
                "GET",
                &format!("/v2/portals/{portal_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetPortal, got {status} {read}"
            );
            let reported = default_domain_name(&format!("{case}: GetPortal"), &read);
            assert_announced_default_domain(&format!("{case}: GetPortal"), &reported, portal_id);
            assert_eq!(
                &reported, address,
                "case {case:?}: GetPortal must report the address the create settled, got \
                 {reported:?} beside {address:?} in {read}"
            );

            // And the patch answer, which is what a client that updates and re-reads in one
            // round trip stores: the member is the SERVICE's, so a patch that rewrites the
            // endpoint configuration around it carries it over.
            let (status, patched) = call_at_host(
                &emulator,
                row.reader_host,
                row.region,
                "PATCH",
                &format!("/v2/portals/{portal_id}"),
                Some(json!({ "endpointConfiguration": { "none": {} } })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdatePortal, got {status} {patched}"
            );
            assert_eq!(
                &default_domain_name(&format!("{case}: UpdatePortal"), &patched),
                address,
                "case {case:?}: UpdatePortal must carry the published address over, got \
                 {patched}"
            );
        }

        // The collection, read at the create's endpoint again: one row per portal, each
        // carrying that portal's own address.
        let (status, listed) = call_at_host(
            &emulator,
            row.create_host,
            row.region,
            "GET",
            "/v2/portals",
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListPortals, got {status} {listed}"
        );
        let items = listed
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            items.len(),
            row.portals,
            "case {case:?}: expected one summary per portal, got {listed}"
        );
        for (portal_id, address) in &published {
            let summary = items
                .iter()
                .find(|item| &as_str(item, "portalId") == portal_id)
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: ListPortals must report {portal_id}, got {listed}")
                });
            let summarised = default_domain_name(&format!("{case}: ListPortals"), &summary);
            assert_announced_default_domain(
                &format!("{case}: ListPortals"),
                &summarised,
                portal_id,
            );
            assert_eq!(
                &summarised, address,
                "case {case:?}: the summary of {portal_id} must carry that portal's own \
                 published address, got {summarised:?} beside {address:?} in {listed}"
            );
        }
    }
}

/// RULE's other half: the published address is one this emulator ANSWERS — a request addressed
/// to it is served by that portal's own data plane, which answers the refusal a portal with
/// nothing published earns rather than the front door's answer for a request no service
/// claimed.
#[tokio::test]
async fn a_request_addressed_at_the_published_default_domain_reaches_the_portal() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let (portal_id, created) = portal_of_row(&emulator, &row, 0).await;
        let address = default_domain_name(&format!("{case}: CreatePortal"), &created);
        assert_announced_default_domain(&format!("{case}: CreatePortal"), &address, &portal_id);
        refused(
            &format!("{case}: {address} before any publish"),
            &fetch(&emulator, &address, "/").await,
            FORBIDDEN,
            FORBIDDEN_MESSAGE,
        );
    }
}
