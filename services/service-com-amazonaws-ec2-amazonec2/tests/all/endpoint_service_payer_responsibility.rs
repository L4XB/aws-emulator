// SPDX-License-Identifier: CC0-1.0

//! The payer responsibility `DescribeVpcEndpointServices` reports for an endpoint service,
//! driven over the wire this service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML — README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: "the payer responsibility" (`ServiceDetail$PayerResponsibility`) says
//! which side of a connection was made to pay for the data it carries, which is a decision the
//! OWNER of an endpoint service made when it published the service. So a reported endpoint
//! service carries the member exactly when its service was published that way — one of the
//! account's own service configurations, and a service Amazon Web Services publishes as a
//! service configuration of its own, which the catalogue records per published service — and
//! the value is the `PayerResponsibility` enum's one member; a first-party service of the
//! Region, which no owner configured, reports none rather than a value nothing decided.
//!
//! The rows span what that rule generalises over: each of the three name families Amazon Web
//! Services publishes endpoint services under (`com.amazonaws`, `aws.api`, `api.aws`), a
//! global service, a service reachable through either kind of endpoint and a gateway-only one,
//! a service published for IPv4 alone, a service that publishes no public name at all, and
//! Regions with three and four zones — plus, as its own test, the account's own service
//! configuration read back through this operation, and the whole unfiltered catalogue of a
//! Region, where exactly the owner-published services carry the member.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, emulator, filters, indexed};
use super::wire::{self, param, Param};

/// The one member of the `PayerResponsibility` enum, as
/// `ec2::ops::types::PAYER_RESPONSIBILITY_VALUES` declares it: the service's owner pays.
const SERVICE_OWNER: &str = "ServiceOwner";

/// The endpoint services of the catalogue that Amazon Web Services publishes the way an OWNER
/// publishes one — as a service configuration of its own — written as the label the name
/// carries under its Region.
///
/// The Amazon EMR session service cell is the one the recordings cover: a recorded
/// `DescribeVpcEndpointServices` reports the payer responsibility for
/// `aws.api.<region>.emr-service-cell01` and for none of the first-party services it covers
/// (`access-analyzer`, `codecatalyst`, `s3`, `cassandra-streams`). Everything else the
/// catalogue publishes is part of the Region, so nothing configured a payer for it.
const OWNER_PUBLISHED_LABELS: &[&str] = &["emr-service-cell01"];

/// One row: an endpoint service of the catalogue, the Region to ask about it in, and the payer
/// responsibility every endpoint service published under that name must report.
struct Row {
    case: &'static str,
    region: &'static str,
    service_name: &'static str,
    payer_responsibility: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        // The Amazon EMR session service cell, published under the `aws.api` label as the cell
        // EMR runs sessions on: an owner published it, so it reports who pays.
        case: "an owner-published service of the aws.api family",
        region: "us-west-2",
        service_name: "aws.api.us-west-2.emr-service-cell01",
        payer_responsibility: Some(SERVICE_OWNER),
    },
    Row {
        // The same service asked about in a Region with three zones instead of four: who pays
        // is a fact of the SERVICE, not of the Region a consumer reaches it from.
        case: "the same owner-published service in another Region",
        region: "eu-west-1",
        service_name: "aws.api.eu-west-1.emr-service-cell01",
        payer_responsibility: Some(SERVICE_OWNER),
    },
    Row {
        // Amazon Keyspaces' streams service, the other family named in the `api.aws` domain:
        // a first-party service of the Region, so nothing configured a payer for it.
        case: "a first-party service of the api.aws family",
        region: "us-west-2",
        service_name: "api.aws.us-west-2.cassandra-streams",
        payer_responsibility: None,
    },
    Row {
        // Amazon CodeCatalyst, which answers from one global estate and is reported from every
        // Region's endpoint.
        case: "a first-party global service",
        region: "us-west-2",
        service_name: "aws.api.global.codecatalyst",
        payer_responsibility: None,
    },
    Row {
        case: "a plain first-party interface service",
        region: "us-east-1",
        service_name: "com.amazonaws.us-east-1.logs",
        payer_responsibility: None,
    },
    Row {
        // A FIPS endpoint service published for IPv4 alone — the address families a service
        // answers on say nothing about who pays for the data.
        case: "a first-party service published for IPv4 alone",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.xray-fips",
        payer_responsibility: None,
    },
    Row {
        // One label reachable through either kind of endpoint, so two endpoint services under
        // the one name: neither carries the member.
        case: "a label reachable through either kind of endpoint",
        region: "ap-southeast-2",
        service_name: "com.amazonaws.ap-southeast-2.s3",
        payer_responsibility: None,
    },
    Row {
        case: "a gateway-only service",
        region: "us-east-1",
        service_name: "com.amazonaws.us-east-1.dynamodb",
        payer_responsibility: None,
    },
    Row {
        // The AWS IoT Core data plane, which publishes no default public DNS name at all.
        case: "a first-party service that publishes no public name",
        region: "eu-west-1",
        service_name: "com.amazonaws.eu-west-1.iot.data",
        payer_responsibility: None,
    },
];

/// The `(serviceName, payerResponsibility)` pair of every endpoint service a
/// `DescribeVpcEndpointServices` body reports, in the order it reported them.
fn reported_payers(case: &str, body: &str) -> Vec<(String, Option<String>)> {
    let document = wire::document(case, body);
    wire::set_items(document.root_element(), "serviceDetailSet")
        .into_iter()
        .map(|item| {
            (
                wire::child_text(item, "serviceName").unwrap_or_default(),
                wire::child_text(item, "payerResponsibility"),
            )
        })
        .collect()
}

/// One `DescribeVpcEndpointServices` call signed for `region` that has to succeed, and the body
/// it answered.
async fn described(case: &str, router: &MultiServiceRouter, region: &str, params: &[Param]) -> String {
    let (status, body) = call(router, region, "DescribeVpcEndpointServices", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// Rule: a reported endpoint service carries the payer responsibility its OWNER decided, and a
/// first-party service of the Region carries none.
#[tokio::test]
async fn the_payer_responsibility_reported_is_the_one_the_service_s_owner_decided() {
    let (router, _engine) = emulator();

    for row in ROWS {
        let case = format!("{} ({})", row.case, row.service_name);
        let body = described(
            &case,
            &router,
            row.region,
            &indexed("ServiceName", &[row.service_name]),
        )
        .await;
        let reported = reported_payers(&case, &body);
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the named endpoint service to be reported, got {body}"
        );
        for (name, payer) in &reported {
            assert_eq!(
                name, row.service_name,
                "case {case:?}: expected the named service, got {name:?}"
            );
            assert_eq!(
                payer.as_deref(),
                row.payer_responsibility,
                "case {case:?}: expected payerResponsibility {:?}, got {payer:?}",
                row.payer_responsibility
            );
            // Whatever is reported is a member the model declares, never a value of this
            // emulator's own.
            if let Some(payer) = payer {
                assert!(
                    ec2::ops::types::PAYER_RESPONSIBILITY_VALUES.contains(&payer.as_str()),
                    "case {case:?}: expected a modeled PayerResponsibility member, got {payer:?}"
                );
            }
        }
    }
}

/// Rule, read over a whole Region's catalogue: exactly the services the catalogue records as
/// owner-published carry the member, so the member is neither stamped on every row nor missing
/// from the rows that owe it.
#[tokio::test]
async fn only_the_owner_published_services_of_a_region_report_a_payer_responsibility() {
    let (router, _engine) = emulator();
    let region = "us-west-2";
    let case = format!("the whole catalogue of {region}");

    let body = described(&case, &router, region, &[]).await;
    let reported = reported_payers(&case, &body);
    assert!(
        reported.len() > OWNER_PUBLISHED_LABELS.len(),
        "case {case:?}: expected the Region's whole catalogue, got {} entries",
        reported.len()
    );
    // The catalogue of one Region fits one page, so nothing is left behind a cursor.
    assert!(
        wire::child_text(wire::document(&case, &body).root_element(), "nextToken")
            .is_none_or(|token| token.is_empty()),
        "case {case:?}: expected the Region's catalogue in one page, got a nextToken"
    );

    let with_payer: Vec<&(String, Option<String>)> = reported
        .iter()
        .filter(|(_, payer)| payer.is_some())
        .collect();
    let expected: Vec<String> = OWNER_PUBLISHED_LABELS
        .iter()
        .map(|label| format!("aws.api.{region}.{label}"))
        .collect();
    let names: Vec<String> = with_payer.iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(
        names, expected,
        "case {case:?}: expected only the owner-published services to report a payer \
         responsibility, got {with_payer:?}"
    );
    for (name, payer) in with_payer {
        assert_eq!(
            payer.as_deref(),
            Some(SERVICE_OWNER),
            "case {case:?}: expected {name} to report the service owner as the payer, got \
             {payer:?}"
        );
    }
}

/// The ARN of a Network Load Balancer of `region` named `name`.
///
/// A load balancer is a resource of another service, so what this crate stores is the ARN the
/// request named: only its form matters here.
fn load_balancer_arn(region: &str, name: &str) -> String {
    format!(
        "arn:aws:elasticloadbalancing:{region}:{account}:loadbalancer/net/{name}/0123456789abcdef",
        account = engine::emulator_account_id(),
    )
}

/// Rule, on the other source of an endpoint service: the account's OWN service configuration
/// reports the payer responsibility its create recorded, read back through this operation.
#[tokio::test]
async fn an_account_s_own_service_configuration_reports_the_payer_responsibility_it_was_created_with()
{
    let (router, _engine) = emulator();
    let region = "us-west-2";
    let case = "an endpoint service this account offers";

    let (status, created) = call(
        &router,
        region,
        "CreateVpcEndpointServiceConfiguration",
        &[param(
            "NetworkLoadBalancerArn.1",
            &load_balancer_arn(region, "payments"),
        )],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the create, got {status} with body {created}"
    );
    let document = wire::document(case, &created);
    let configuration = document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "serviceConfiguration")
        .unwrap_or_else(|| panic!("case {case:?}: no serviceConfiguration in {created}"));
    let service_name = wire::child_text(configuration, "serviceName")
        .unwrap_or_else(|| panic!("case {case:?}: no serviceName in {created}"));
    let configured = wire::child_text(configuration, "payerResponsibility");
    assert_eq!(
        configured.as_deref(),
        Some(SERVICE_OWNER),
        "case {case:?}: expected the create to record who pays, got {configured:?}"
    );

    // Read back as a service a consumer can create an endpoint to, selected by the owner the
    // account's own services carry.
    let body = described(
        case,
        &router,
        region,
        &filters(&[("owner", &[engine::emulator_account_id()])]),
    )
    .await;
    let reported = reported_payers(case, &body);
    assert_eq!(
        reported,
        vec![(service_name.clone(), configured)],
        "case {case:?}: expected {service_name} to report the payer its create recorded, got \
         {reported:?}"
    );
}
