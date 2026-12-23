// SPDX-License-Identifier: CC0-1.0

//! A named group with sufficient EC2 coverage constrains automatic cluster placement.
use crate::db_instances::{call, expect_ok, texts, REGION};
use crate::db_subnet_group_ec2_zones::Account;

#[tokio::test]
async fn automatic_cluster_placement_uses_the_named_groups_distinct_zones() {
    let account = Account::new();
    let mut zones = account.zones().await;
    zones.sort();
    assert!(zones.len() >= 4, "{REGION} needs four zones for this test");
    let vpc = account.create_vpc("10.52.0.0/16").await;
    // The first zone of the Region is deliberately absent. Two subnets in
    // the same zone cannot occupy two places in the cluster's zone list.
    let mut subnets = Vec::new();
    for (i, index) in [3, 1, 1, 2].into_iter().enumerate() {
        let cidr = format!("10.52.{i}.0/24");
        subnets.push(account.create_subnet(&vpc, &cidr, &zones[index]).await);
    }
    let group = "covered-zones";
    expect_ok(group, account.create_group(group, &subnets).await);
    for explicit in [false, true] {
        let id = if explicit {
            "placed-explicit"
        } else {
            "placed-automatic"
        };
        let mut params = vec![
            ("DBClusterIdentifier", id),
            ("Engine", "aurora-postgresql"),
            ("DBSubnetGroupName", group),
        ];
        if explicit {
            params.push(("AvailabilityZones.AvailabilityZone.1", zones[2].as_str()));
            params.push(("AvailabilityZones.AvailabilityZone.2", zones[3].as_str()));
        }
        let created = expect_ok(id, call(&account.router, "CreateDBCluster", &params).await);
        let stored = expect_ok(
            id,
            call(
                &account.router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", id)],
            )
            .await,
        );
        let expected = if explicit { &zones[2..4] } else { &zones[1..4] };
        for xml in [created, stored] {
            let mut observed = texts(&xml, "AvailabilityZone");
            observed.sort();
            assert_eq!(observed, expected, "{id}");
        }
    }
}
