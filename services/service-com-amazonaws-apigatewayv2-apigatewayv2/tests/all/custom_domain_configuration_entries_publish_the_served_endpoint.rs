// SPDX-License-Identifier: CC0-1.0

//! EVERY entry of a custom domain name's `DomainNameConfigurations` publishes the endpoint that
//! serves the record, and a later write of that list does not move it.
//!
//! The rule these cases assert, one level above the recorded case (ONE record carrying one
//! configuration, read back once through `GetDomainName`):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is the endpoint a caller points its own DNS
//! > record at and then DIALS, and it belongs to the DOMAIN NAME rather than to one entry of its
//! > configuration list — so every reader of the record reports, on EVERY entry of that list, the
//! > one address this emulator serves the record at: a `host:port` this emulator answers at,
//! > registered as a plane it answers at. The value is settled when the record is minted, and no
//! > later write of the configurations moves it. A name nothing on the machine the client runs on
//! > resolves is no value of the member, and neither is a host AWS publishes its own endpoints at.
//!
//! The address itself, and the connection a client then makes to it, are pinned by
//! `custom_domain_published_host_is_served` and
//! `custom_domain_published_address_is_dialled_as_published`; what these rows add is the SHAPE of
//! the configuration list the value is reported on. They span what the rule generalises over: how
//! MANY entries the record carries (one, two, three), what those entries differ along (the address
//! family, the certificate each endpoint presents, its user-facing name), and which write last
//! settled the list (the create, a patch that REPLACES it with more entries, and a patch that
//! names no configurations at all).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{
    as_str, call, emulator_with_engine, publishes_an_endpoint_address, read_until,
    served_domain_name_authority,
};
use crate::domain_name_lifecycle::{certificate_arn, configurations};

/// The service registered as answering at the address a record publishes: this service's own
/// data-plane signing name, the label every `execute-api` host of either API Gateway surface is
/// written under (`state::EXECUTE_API_LABEL`).
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The status a record reaches once the endpoint migration a patch of the configurations starts
/// has come due — "if it is AVAILABLE, the domain can be updated"
/// (`DomainNameConfiguration$DomainNameStatus`), named by the crate's own constant so the suite
/// stays tied to the modelled catalog.
const AVAILABLE: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::DOMAIN_NAME_STATUS_AVAILABLE;

/// The address families a configuration entry may name, from the modelled `IpAddressType` catalog
/// (`smithy_query(query="shape", shape="IpAddressType")`: `ipv4`, `dualstack`) — what the
/// multi-entry rows of this suite have their entries differ along.
const ADDRESS_FAMILIES: [&str; 2] = ["ipv4", "dualstack"];

/// One row: a record, and the configuration entries it is created with.
struct Row {
    case: &'static str,
    /// The custom domain name created, which is the record's own key.
    domain: &'static str,
    /// How many `DomainNameConfigurations` entries the create carries.
    entries: usize,
}

/// The table: one record per SIZE of the configuration list a create writes.
const ROWS: &[Row] = &[
    Row {
        case: "one configuration, the shortest list a create may carry",
        domain: "single.entries.example.com",
        entries: 1,
    },
    Row {
        case: "two configurations, one per address family",
        domain: "pair.entries.example.net",
        entries: 2,
    },
    Row {
        case: "three configurations, each naming its own certificate",
        domain: "*.triple.entries.example.com",
        entries: 3,
    },
];

/// `count` configuration entries, each naming its own certificate and its own user-facing
/// certificate name, cycling through the modelled address families — so the entries of one record
/// differ from each other in every member a request may set.
fn requested_configurations(domain: &str, count: usize) -> Value {
    let label = domain.trim_start_matches("*.").replace('.', "-");
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "certificateArn": certificate_arn(&format!("{label}-{index}")),
                    "certificateName": format!("{label}-{index}"),
                    "endpointType": "REGIONAL",
                    "ipAddressType": ADDRESS_FAMILIES[index % ADDRESS_FAMILIES.len()],
                })
            })
            .collect(),
    )
}

/// The configuration entries of `record`, read through the crate's own test helper
/// (`domain_name_lifecycle::configurations`). A record reporting none at all fails here, so no
/// reading taken from it can hold vacuously.
fn entries_of(case: &str, record: &Value) -> Vec<Value> {
    let entries = configurations(record);
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected at least one configuration entry, got {record}"
    );
    entries
}

/// Every `apiGatewayDomainName` the configuration list of `record` reports, in order.
fn published_addresses(case: &str, record: &Value) -> Vec<String> {
    entries_of(case, record)
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect()
}

/// Assert every entry of `record` publishes `served_at` — the one address this emulator serves the
/// record at — and that `entries` of them were reported.
fn assert_every_entry_publishes(case: &str, record: &Value, entries: usize, served_at: &str) {
    let published = published_addresses(case, record);
    assert_eq!(
        published.len(),
        entries,
        "case {case:?}: expected {entries} configuration entries, got {published:?}"
    );
    for (index, address) in published.iter().enumerate() {
        assert!(
            publishes_an_endpoint_address(address),
            "case {case:?}: expected configuration {index} to publish the endpoint's own \
             address, got {address:?}"
        );
        assert_eq!(
            address, served_at,
            "case {case:?}: expected configuration {index} to publish the address this emulator \
             serves the record at ({served_at:?}), got {address:?}"
        );
    }
}

/// Create the row's record and answer the create's own reading of it.
async fn created(emulator: &MultiServiceRouter, row: &Row) -> Value {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": requested_configurations(row.domain, row.entries),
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

/// RULE: every entry of a record's configuration list publishes the one address this emulator
/// serves that record at, through the create's own answer and through `GetDomainName`.
#[tokio::test]
async fn every_configuration_entry_publishes_the_served_endpoint() {
    let (emulator, engine) = emulator_with_engine();

    for row in ROWS {
        let case = row.case;
        let created = created(&emulator, row).await;
        let served_at = served_domain_name_authority(&engine, row.domain);
        assert_every_entry_publishes(case, &created, row.entries, &served_at);

        // The address is REGISTERED as one this emulator answers at, which is what routes a
        // client handed the published value to the record that published it.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses")
            .answering_service(&served_at);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {served_at:?} to be registered as an address this emulator \
             answers at, got {answering:?}"
        );

        // And the READ reports it on every entry too: a client of the member goes through
        // `GetDomainName`.
        let (status, read) = call(
            &emulator,
            "GET",
            &format!("/v2/domainnames/{}", row.domain),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDomainName, got {status} {read}"
        );
        assert_every_entry_publishes(case, &read, row.entries, &served_at);
    }
}

/// RULE (the other half): the value is settled when the record is minted, so a patch of the
/// configuration list — one that replaces it with MORE entries, and one that names no
/// configurations at all — leaves every entry publishing the address the create settled on.
#[tokio::test]
async fn a_patch_of_the_configurations_leaves_the_published_endpoint_where_the_create_put_it() {
    let (emulator, engine) = emulator_with_engine();
    let domain = "patched.entries.example.com";
    let row = Row {
        case: "the record a patch is applied to",
        domain,
        entries: 1,
    };
    let created = created(&emulator, &row).await;
    let served_at = served_domain_name_authority(&engine, domain);
    assert_every_entry_publishes(row.case, &created, 1, &served_at);
    let settled = published_addresses(row.case, &created)[0].clone();

    // (the case, the patch sent, how many entries the record carries afterwards)
    let patches: &[(&str, Value, usize)] = &[
        (
            "a patch replacing the list with two entries",
            json!({ "domainNameConfigurations": requested_configurations(domain, 2) }),
            2,
        ),
        (
            "a patch naming no configurations at all",
            json!({ "routingMode": "API_MAPPING_ONLY" }),
            2,
        ),
        (
            "a patch replacing the list with three entries",
            json!({ "domainNameConfigurations": requested_configurations(domain, 3) }),
            3,
        ),
    ];
    for (case, patch, entries) in patches {
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &format!("/v2/domainnames/{domain}"),
            Some(patch.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateDomainName, got {status} {patched}"
        );
        assert_every_entry_publishes(case, &patched, *entries, &settled);

        // And once the endpoint migration the patch started has come due — the condition, not a
        // span of time — the record still publishes the very same address.
        let settled_record = read_until(
            &emulator,
            case,
            &format!("/v2/domainnames/{domain}"),
            |body| {
                published_statuses(case, body)
                    .iter()
                    .all(|status| status == AVAILABLE)
            },
        )
        .await;
        assert_every_entry_publishes(case, &settled_record, *entries, &settled);
    }

    // The register still names this emulator as answering at it: a patch moves no endpoint.
    let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
        .expect("the engine vends the register of announced addresses")
        .answering_service(&settled);
    assert_eq!(
        answering.as_deref(),
        Some(SERVED_BY),
        "case {:?}: expected {settled:?} to still be registered as an address this emulator \
         answers at, got {answering:?}",
        row.case
    );
    assert_eq!(
        served_at, settled,
        "case {:?}: expected the record to still be served at the address it published, got \
         {served_at:?}",
        row.case
    );
}

/// Every `domainNameStatus` the configuration list of `record` reports.
fn published_statuses(case: &str, record: &Value) -> Vec<String> {
    entries_of(case, record)
        .iter()
        .map(|entry| as_str(entry, "domainNameStatus"))
        .collect()
}
