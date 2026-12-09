// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE fact a client reads `DescribeOrderableDBInstanceOptions` for
//! before it places a DB instance: which Availability Zones the combination it is about to
//! order may be placed in.
//!
//! The rule: every reported `OrderableDBInstanceOption` carries the modelled
//! `AvailabilityZones` member exactly once, naming the Availability Zones of the Region the
//! request is signed for — the zone list is a property of the REGION, not of the form the
//! class name takes, so the serverless capacity class is reported with the same list as a
//! family-and-size class. A member left absent deserialises as an empty list, which tells a
//! client the combination may be placed in no zone at all and leaves it unable to pick the two
//! subnets a DB subnet group needs.
//!
//! The expected zone names are read from the service that OWNS Availability Zones — Amazon
//! EC2's `DescribeAvailabilityZones`, filtered to the available zones of the Region that are
//! zones rather than Local or Wavelength Zones, which is how a client cross-checks what it may
//! order against what the account has — so no expected value here is computed the way the code
//! under test computes it.
//!
//! The rows span what the rule generalises over: the serverless CAPACITY class beside
//! family-and-size classes of several families and sizes; engines whose instances are cluster
//! members (both Aurora editions and the engines of the two sibling control planes this one
//! front door serves) beside engines whose DB instance owns its storage; and Regions whose
//! published zone lists are of different lengths.
//!
//! Both services are mounted on ONE engine through the harness the sibling zone suite already
//! stands up ([`crate::db_subnet_group_ec2_zones::Account`]), and every RDS call goes over the
//! wire through the same router the production emulator mounts.

use std::collections::BTreeSet;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::db_instances::{call_in, expect_ok, optional_text, subtrees, texts, REGION};
use crate::db_subnet_group_ec2_zones::Account;
use crate::orderable_db_instance_options::{options, SERVERLESS_CLASS};

/// The report under test.
const ACTION: &str = "DescribeOrderableDBInstanceOptions";

/// One (engine, class) combination a client discovers the placement of: the engine as its
/// `Engine` member spells it, and the class it asks the report to narrow to.
struct Row {
    case: &'static str,
    engine: &'static str,
    class: &'static str,
}

/// The combinations the rule is asserted over: the serverless capacity class on every engine
/// of this door that offers it (both Aurora editions and the cluster engines of the two
/// sibling control planes it serves), and family-and-size classes of four families and four
/// sizes, on cluster engines and on engines whose DB instance owns its storage alike.
const ROWS: &[Row] = &[
    Row {
        case: "the serverless capacity class of Aurora MySQL",
        engine: "aurora-mysql",
        class: SERVERLESS_CLASS,
    },
    Row {
        case: "the serverless capacity class of Aurora PostgreSQL",
        engine: "aurora-postgresql",
        class: SERVERLESS_CLASS,
    },
    Row {
        case: "the serverless capacity class of the graph engine",
        engine: "neptune",
        class: SERVERLESS_CLASS,
    },
    Row {
        case: "the serverless capacity class of the document engine",
        engine: "docdb",
        class: SERVERLESS_CLASS,
    },
    Row {
        case: "a Graviton memory-optimised class of Aurora MySQL",
        engine: "aurora-mysql",
        class: "db.r6g.large",
    },
    Row {
        case: "a burstable class of RDS for MySQL",
        engine: "mysql",
        class: "db.t3.micro",
    },
    Row {
        case: "a large Intel class of RDS for PostgreSQL",
        engine: "postgres",
        class: "db.m5.24xlarge",
    },
    Row {
        case: "a memory-optimised class of a core-licensed engine",
        engine: "oracle-se2",
        class: "db.r5.xlarge",
    },
];

/// The Regions the rule is asserted in: ones whose published zone lists differ in length, so
/// the assertion cannot pass by naming a fixed number of zones.
const REGIONS: [&str; 3] = [REGION, "us-east-1", "eu-west-1"];

/// An EC2 client for `region` over the router's own in-process callback — the seam a client
/// cross-checking orderable zones against its account's zones goes through.
fn ec2_in(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ec2::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// The Availability Zones of `region` the account has, as EC2 reports them: the AVAILABLE
/// zones whose `zone-type` is `availability-zone`, which is the set a client intersects the
/// orderable zones with.
async fn account_zones(router: &MultiServiceRouter, region: &str) -> BTreeSet<String> {
    let reported = ec2_in(router, region)
        .describe_availability_zones()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("state")
                .values("available")
                .build(),
        )
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("zone-type")
                .values("availability-zone")
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the zones of {region}: {error:?}"));
    let zones: BTreeSet<String> = reported
        .availability_zones()
        .iter()
        .filter_map(|zone| zone.zone_name().map(str::to_string))
        .collect();
    assert!(
        zones.len() >= 2,
        "case {region:?}: a Region has at least two Availability Zones to place an instance \
         in, got {zones:?}"
    );
    zones
}

#[tokio::test]
async fn every_orderable_option_names_the_zones_of_its_region() {
    let account = Account::new();

    for region in REGIONS {
        let expected = account_zones(&account.router, region).await;
        for row in ROWS {
            let case = format!("{} in {region}", row.case);
            let body = expect_ok(
                &case,
                call_in(
                    &account.router,
                    region,
                    ACTION,
                    &[
                        ("Engine", row.engine),
                        ("DBInstanceClass", row.class),
                        // "Default: 100 Constraints: Minimum 20, maximum 1000" — the widest
                        // page, so one call carries every option of the combination.
                        ("MaxRecords", "1000"),
                    ],
                )
                .await,
            );
            assert!(
                optional_text(&body, "Marker").is_none(),
                "case {case:?}: the widest page must carry every option of one class, got a \
                 continuation marker"
            );
            let offered = options(&body);
            assert!(
                !offered.is_empty(),
                "case {case:?}: this engine offers this class, so it must be reported"
            );
            for option in &offered {
                let case = format!("{case} {} {}", option.engine_version, option.storage_type);
                let reported = subtrees(&option.xml, "AvailabilityZones");
                assert_eq!(
                    reported.len(),
                    1,
                    "case {case:?}: an option names the zones it may be placed in, once, got {}",
                    option.xml
                );
                let named: Vec<String> = texts(&reported[0], "Name");
                assert_eq!(
                    named.iter().cloned().collect::<BTreeSet<String>>(),
                    expected,
                    "case {case:?}: an option names the Availability Zones of the Region the \
                     request was signed for, got {named:?}"
                );
                // What a client does with the list: intersect it with the account's zones and
                // keep the two a DB subnet group must cover.
                let placeable: BTreeSet<&String> =
                    named.iter().filter(|zone| expected.contains(*zone)).collect();
                assert!(
                    placeable.len() >= 2,
                    "case {case:?}: at least two of the zones an option is orderable in must be \
                     zones the account has, got {placeable:?}"
                );
            }
        }
    }
}
