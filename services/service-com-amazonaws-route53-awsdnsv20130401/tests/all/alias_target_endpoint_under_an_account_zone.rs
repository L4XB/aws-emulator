// SPDX-License-Identifier: CC0-1.0

//! An alias target that is a SERVICE'S OWN ENDPOINT, declared under a hosted zone
//! of this account.
//!
//! The rule under test: **an alias record set's target must lie within the hosted
//! zone its `AliasTarget.HostedZoneId` names, for every zone whose contents are
//! decidable — so a target this emulator answers a service's own resource at,
//! declared under a hosted zone of the ACCOUNT (which holds the names inside it
//! and nothing else), does not lie within that zone and the change batch is
//! refused with HTTP 400 `InvalidChangeBatch`, leaving the zone untouched.**
//!
//! `AliasTarget$HostedZoneId` names the zone of the TARGET itself — "CloudFront
//! distribution: Specify `Z2FDTNDATAQYW2`", "Global Accelerator accelerator:
//! Specify `Z2BJ6XQ5FK7U4H`", "Another Route 53 resource record set in your
//! hosted zone: Specify the hosted zone ID of your hosted zone. (An alias
//! resource record set can't reference a resource record set in a different
//! hosted zone.)" — and for a zone of the account `AliasTarget$DNSName` is then
//! "the value of the `Name` element for a resource record set in the current
//! hosted zone". A resource of THIS emulator publishes no name in its service's
//! zone: its data plane is reached at the `host:port` the service that opened the
//! listener reported, so the service answering at an address is read back from the
//! engine-wide register that service recorded itself in — and such an endpoint is
//! no record set of the caller's own zone whatever that zone is called.
//!
//! The rows differ along what the rule generalises over: which service published
//! the endpoint (CloudFront's, Global Accelerator's, Amazon S3's, a load
//! balancer's), the form of the address (IPv4 with a port, a bracketed IPv6 one,
//! one with no port at all, one written with the root dot), which zone of the
//! account it was declared under (the zone the record set is written in and a
//! SECOND zone of the same account), and — as the accepted rows — the readings the
//! rule must go on giving: the same endpoint under the zone AWS publishes for its
//! own service, a target that really is a record set of the account's zone, and an
//! endpoint under a zone id read off a resource, which names no zone whose
//! contents are known here.
//!
//! The harness is the sibling suites': the change builders and the zone create
//! come from [`crate::hosted_zone_records`] and [`crate::record_set_validation`],
//! and the register of published data-plane addresses is seeded exactly as the
//! service that opened each listener records it, so every call goes through the
//! same router a socket-served request goes through.

use std::sync::Arc;

use service_common::published_data_planes::PublishedPlanes;
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::create_zone_ok;
use crate::record_set_validation::{change, list, message, submit, Rrset};

/// The zone every row below writes its record set in, and a SECOND zone of the
/// same account — another hosted zone whose contents this store equally holds.
const ZONE: &str = "example.com";
const OTHER_ZONE: &str = "example.net";

/// The ids AWS publishes for the target zones that hold one service's resources:
/// one for every CloudFront distribution, one for every Global Accelerator
/// accelerator, and one per Region for the Amazon S3 website endpoints
/// (`smithy_query(query="doc",shape="AliasTarget",member="HostedZoneId")` and the
/// *Amazon S3 Website Endpoints* table it links).
const CLOUDFRONT_ZONE: &str = "Z2FDTNDATAQYW2";
const GLOBAL_ACCELERATOR_ZONE: &str = "Z2BJ6XQ5FK7U4H";
const S3_WEBSITE_ZONE_US_WEST_2: &str = "Z3BJ6K6RIION7M";

/// A hosted zone id read off a RESOURCE rather than published for a service: the
/// `CanonicalHostedZoneId` an Application Load Balancer in `us-east-1` reports,
/// which names no zone whose contents are decidable from the request.
const RESOURCE_ZONE: &str = "Z35SXDOTRQ7X7K";

/// The signing names the services below record a published address under, which is
/// the `sigv4Name` of each service's own model.
const CLOUDFRONT: &str = "cloudfront";
const GLOBAL_ACCELERATOR: &str = "globalaccelerator";
const S3: &str = "s3";
const LOAD_BALANCING: &str = "elasticloadbalancing";

/// A record set of the account's own zone an alias may legitimately route to, and
/// the address it answers with.
const IN_ZONE_RECORD: &str = "origin.example.com";
const IN_ZONE_ADDRESS: &str = "192.0.2.17";

/// Which hosted zone of the account a row declares its target under.
#[derive(Debug, Clone, Copy)]
enum Declared {
    /// The zone the record set itself is written in.
    OwnZone,
    /// A second hosted zone of the same account.
    OtherZone,
    /// An id AWS publishes for the target zone of one service's resources.
    Published(&'static str),
    /// A zone id read off a resource, which fixes no zone at all.
    OffAResource,
}

/// One alias target, the zone it is declared under, and whether the batch must be
/// refused.
struct Row {
    case: &'static str,
    /// Which zone the `AliasTarget.HostedZoneId` names.
    declared: Declared,
    /// The `AliasTarget.DNSName` the change names.
    target: &'static str,
    /// The service this emulator published that address for, or `None` for a
    /// target nothing published.
    published_by: Option<&'static str>,
    /// Whether the batch must be refused.
    refused: bool,
}

/// The target in the form a refusal and a listing report it in: lower-cased and
/// terminated by the root dot.
fn reported(target: &str) -> String {
    format!("{}.", target.trim_end_matches('.').to_ascii_lowercase())
}

/// The whole message a refused batch carries for one row.
fn out_of_zone(target: &str, zone_id: &str) -> String {
    format!(
        "[Tried to create an alias that targets {}, type A in zone {zone_id}, but the alias \
         target name does not lie within the target zone]",
        reported(target)
    )
}

/// A router with just this service mounted, on an engine whose register of
/// published data-plane addresses already holds every row's publication — exactly
/// as the service that opened each listener recorded it.
fn router_publishing(rows: &[Row]) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let planes = PublishedPlanes::of(&*engine).expect("the engine vends the register");
    for row in rows {
        if let Some(service) = row.published_by {
            planes.publish(row.target.trim_end_matches('.'), service);
        }
    }
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine),
    );
    router
}

#[tokio::test]
async fn an_endpoint_of_a_service_is_no_target_of_a_hosted_zone_of_this_account() {
    let rows: &[Row] = &[
        Row {
            case: "a distribution's own endpoint under the caller's own zone",
            declared: Declared::OwnZone,
            target: "127.0.0.1:42001",
            published_by: Some(CLOUDFRONT),
            refused: true,
        },
        Row {
            case: "a distribution's own endpoint under a second zone of the account",
            declared: Declared::OtherZone,
            target: "127.0.0.1:42002",
            published_by: Some(CLOUDFRONT),
            refused: true,
        },
        Row {
            case: "an accelerator's endpoint, with no port at all, under the caller's own zone",
            declared: Declared::OwnZone,
            target: "127.0.0.2",
            published_by: Some(GLOBAL_ACCELERATOR),
            refused: true,
        },
        Row {
            case: "a bucket website's endpoint under a second zone of the account",
            declared: Declared::OtherZone,
            target: "127.0.0.1:42004",
            published_by: Some(S3),
            refused: true,
        },
        Row {
            case: "a load balancer's bracketed IPv6 endpoint under the caller's own zone",
            declared: Declared::OwnZone,
            target: "[::1]:42005",
            published_by: Some(LOAD_BALANCING),
            refused: true,
        },
        Row {
            case: "a distribution's endpoint written with the root dot, under the own zone",
            declared: Declared::OwnZone,
            target: "127.0.0.1:42006.",
            published_by: Some(CLOUDFRONT),
            refused: true,
        },
        Row {
            case: "a distribution's own endpoint under the zone AWS publishes for CloudFront",
            declared: Declared::Published(CLOUDFRONT_ZONE),
            target: "127.0.0.1:42007",
            published_by: Some(CLOUDFRONT),
            refused: false,
        },
        Row {
            case: "an accelerator's endpoint under the zone AWS publishes for the accelerators",
            declared: Declared::Published(GLOBAL_ACCELERATOR_ZONE),
            target: "127.0.0.1:42008",
            published_by: Some(GLOBAL_ACCELERATOR),
            refused: false,
        },
        Row {
            case: "a bucket website's endpoint under an Amazon S3 website zone",
            declared: Declared::Published(S3_WEBSITE_ZONE_US_WEST_2),
            target: "127.0.0.1:42009",
            published_by: Some(S3),
            refused: false,
        },
        Row {
            // An id read off the resource fixes neither a domain nor a service,
            // so there is nothing to hold the target against.
            case: "a load balancer's endpoint under the zone id read off that load balancer",
            declared: Declared::OffAResource,
            target: "127.0.0.1:42010",
            published_by: Some(LOAD_BALANCING),
            refused: false,
        },
        Row {
            // Nothing answers there, so the target names no service's resource at
            // all and the account's own zone has nothing to refuse.
            case: "an address this emulator published nothing at, under the own zone",
            declared: Declared::OwnZone,
            target: "127.0.0.1:42011",
            published_by: None,
            refused: false,
        },
        Row {
            // What an alias into the account's own zone is FOR: a record set of
            // that zone, which really does lie within it.
            case: "a record set of the caller's own zone",
            declared: Declared::OwnZone,
            target: IN_ZONE_RECORD,
            published_by: None,
            refused: false,
        },
    ];

    let router = router_publishing(rows);
    let zone_id = create_zone_ok(&router, ZONE, "alias-endpoint-account-zone").await;
    let other_zone_id = create_zone_ok(&router, OTHER_ZONE, "alias-endpoint-account-zone-2").await;

    // The record set an alias into the account's own zone may route to.
    let origin = Rrset::new(IN_ZONE_RECORD, "A")
        .ttl(60)
        .values(&[IN_ZONE_ADDRESS]);
    let seeded = submit(&router, &zone_id, &change("CREATE", &origin)).await;
    assert_eq!(
        seeded.status, 200,
        "seeding {IN_ZONE_RECORD}: expected 200, got {} with body {}",
        seeded.status, seeded.body
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let declared = match row.declared {
            Declared::OwnZone => zone_id.clone(),
            Declared::OtherZone => other_zone_id.clone(),
            Declared::Published(id) => id.to_string(),
            Declared::OffAResource => RESOURCE_ZONE.to_string(),
        };
        let record = Rrset::new(&format!("alias{index}.{ZONE}"), "A").alias(&declared, row.target);
        let reply = submit(&router, &zone_id, &change("CREATE", &record)).await;
        let listed = list(&router, &zone_id).await;
        let names = listed.all("ResourceRecordSet/Name");
        let stands_at = record.canonical();
        if row.refused {
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected 400, got {} with body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code(),
                "InvalidChangeBatch",
                "case {case:?}: expected InvalidChangeBatch, got {}",
                reply.body
            );
            let actual = message(&reply);
            let expected = out_of_zone(row.target, &declared);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
            );
            assert!(
                !names.contains(&stands_at.as_str()),
                "case {case:?}: a refused batch must land nothing, but {stands_at} is listed in \
                 {names:?}"
            );
            continue;
        }
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the alias to be accepted, got {} with body {}",
            reply.status, reply.body
        );
        assert!(
            names.contains(&stands_at.as_str()),
            "case {case:?}: expected {stands_at} in the listing, got {names:?}"
        );
        let targets = listed.all("AliasTarget/DNSName");
        let expected = reported(row.target);
        assert!(
            targets.contains(&expected.as_str()),
            "case {case:?}: expected the alias target {expected:?} in the listing, got {targets:?}"
        );
    }
}

#[tokio::test]
async fn the_rule_is_about_what_a_change_writes_whatever_its_action_is() {
    // The same endpoint and zone, written by an UPSERT rather than a CREATE: what
    // decides the refusal is the alias the change WRITES, not the action it is
    // written with.
    let rows: &[Row] = &[Row {
        case: "an UPSERT of a distribution's endpoint under the caller's own zone",
        declared: Declared::OwnZone,
        target: "127.0.0.1:42021",
        published_by: Some(CLOUDFRONT),
        refused: true,
    }];
    let router = router_publishing(rows);
    let zone_id = create_zone_ok(&router, ZONE, "alias-endpoint-account-zone-upsert").await;
    let row = &rows[0];
    let record = Rrset::new(&format!("upsert.{ZONE}"), "A").alias(&zone_id, row.target);
    let reply = submit(&router, &zone_id, &change("UPSERT", &record)).await;
    assert_eq!(
        reply.status, 400,
        "case {:?}: expected 400, got {} with body {}",
        row.case, reply.status, reply.body
    );
    let actual = message(&reply);
    let expected = out_of_zone(row.target, &zone_id);
    assert_eq!(
        actual, expected,
        "case {:?}: expected the refusal {expected:?}, got {actual:?}",
        row.case
    );
    let listed = list(&router, &zone_id).await;
    let names = listed.all("ResourceRecordSet/Name");
    let stands_at = record.canonical();
    assert!(
        !names.contains(&stands_at.as_str()),
        "case {:?}: a refused batch must land nothing, but {stands_at} is listed in {names:?}",
        row.case
    );
}
