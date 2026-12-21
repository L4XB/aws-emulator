// SPDX-License-Identifier: CC0-1.0

//! WHICH prefix lists Amazon Web Services publishes in a Region, driven over `ec2Query`
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE under test: the AWS-managed prefix list catalogue a Region reports is the set of lists
//! AWS publishes — every service AWS manages a list for, each with the IPv6 list it publishes
//! beside its IPv4 one — and nothing else; and every list the catalogue reports resolves at the
//! id the catalogue gives it, so a client that looks a list up by name and then reads it by id
//! is answered rather than refused. The membership and the ids are published, Region- and
//! account-independent facts of the service, which is what lets a security group rule or a
//! route be written against a list by name or by `pl-…` directly.
//!
//! SOURCE of the names below: the Amazon VPC User Guide's "AWS-managed prefix lists" page,
//! which names Amazon CloudFront's origin-facing list and AWS Ground Station's downlink list
//! under the `global` scope and every other service's list under the Region's own name, and
//! lists the `ipv6.` sibling each service that publishes one has. They are written out here
//! rather than read off the crate's catalogue, which is the code under test. The rows span what
//! the rule generalises over: both scopes, both address families, the services whose lists the
//! legacy gateway report carries and those it does not, and two Regions — including services
//! the report behind this suite never cited.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, emulator};
use super::wire::{param, Param};

/// The Regions the catalogue is read in: two, because the membership is the same set of
/// services in each while the Region-scoped names differ.
const REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// One list AWS publishes: its service label and whether AWS publishes it once for every Region
/// (under the `global` scope) rather than per Region.
struct Published {
    /// The `<label>` of `com.amazonaws.<scope>.<label>`.
    label: &'static str,
    /// Whether the list is published under the global scope.
    global: bool,
}

/// A list AWS publishes per Region.
const fn in_region(label: &'static str) -> Published {
    Published { label, global: false }
}

/// A list AWS publishes once for every Region.
const fn global(label: &'static str) -> Published {
    Published { label, global: true }
}

/// Every prefix list AWS publishes: the eight services of the guide, each with its `ipv6.`
/// sibling.
const CATALOGUE: [Published; 16] = [
    global("cloudfront.origin-facing"),
    global("ipv6.cloudfront.origin-facing"),
    global("groundstation"),
    global("ipv6.groundstation"),
    in_region("dynamodb"),
    in_region("ipv6.dynamodb"),
    in_region("s3"),
    in_region("ipv6.s3"),
    in_region("s3express"),
    in_region("ipv6.s3express"),
    in_region("route53-healthchecks"),
    in_region("ipv6.route53-healthchecks"),
    in_region("vpc-lattice"),
    in_region("ipv6.vpc-lattice"),
    in_region("ec2-instance-connect"),
    in_region("ipv6.ec2-instance-connect"),
];

impl Published {
    /// The name this list carries as seen from `region`.
    fn name(&self, region: &str) -> String {
        let scope = if self.global { "global" } else { region };
        format!("com.amazonaws.{scope}.{label}", label = self.label)
    }
}

/// One call that has to answer HTTP 200, and the XML body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// RULE: a Region's catalogue is exactly the set of lists AWS publishes.
#[tokio::test]
async fn the_catalogue_is_the_set_of_lists_aws_publishes() {
    let (router, _engine) = emulator();

    for region in REGIONS {
        let case = format!("the catalogue of {region}");
        let body = ok(&case, &router, region, "DescribeManagedPrefixLists", &[]).await;
        let reported: BTreeSet<String> = elements(&body, "prefixListName").into_iter().collect();
        let expected: BTreeSet<String> = CATALOGUE
            .iter()
            .map(|published| published.name(region))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the lists AWS publishes, missing {missing:?} and \
             carrying {extra:?} besides",
            missing = expected.difference(&reported).collect::<Vec<_>>(),
            extra = reported.difference(&expected).collect::<Vec<_>>(),
        );
        assert_eq!(
            reported.len(),
            CATALOGUE.len(),
            "case {case:?}: every published list is reported once, got {reported:?}"
        );
    }
}

/// RULE, the other half: every list the catalogue reports resolves at the id the catalogue gives
/// it — the report narrowed by that id, and the entry report — so a lookup by name hands a
/// client an id the Region answers for rather than one nothing resolves.
#[tokio::test]
async fn every_published_list_resolves_at_the_id_the_catalogue_reports() {
    let (router, _engine) = emulator();

    for region in REGIONS {
        for published in &CATALOGUE {
            let name = published.name(region);
            let case = format!("{name} in {region}");
            let body = ok(
                &case,
                &router,
                region,
                "DescribeManagedPrefixLists",
                &super::ec2_query::filters(&[("prefix-list-name", &[name.as_str()])]),
            )
            .await;
            let ids = elements(&body, "prefixListId");
            assert_eq!(
                ids.len(),
                1,
                "case {case:?}: the name must select exactly one published list, got {body}"
            );
            let prefix_list_id = ids[0].clone();

            // Narrowed by that id: the same one list, under the same name.
            let by_id = ok(
                &case,
                &router,
                region,
                "DescribeManagedPrefixLists",
                &[param("PrefixListId.1", &prefix_list_id)],
            )
            .await;
            assert_eq!(
                elements(&by_id, "prefixListName"),
                vec![name.clone()],
                "case {case:?}: the id {prefix_list_id} must report that one list, got {by_id}"
            );

            // And its entries are readable at that id: the list a client references stands for
            // an address space, so a published id that resolves to nothing would leave the
            // reference pointing at no ranges at all.
            let entries = ok(
                &case,
                &router,
                region,
                "GetManagedPrefixListEntries",
                &[param("PrefixListId", &prefix_list_id)],
            )
            .await;
            let cidrs = elements(&entries, "cidr");
            assert!(
                !cidrs.is_empty(),
                "case {case:?}: the published list {prefix_list_id} must report its ranges, \
                 got {entries}"
            );
        }
    }
}
