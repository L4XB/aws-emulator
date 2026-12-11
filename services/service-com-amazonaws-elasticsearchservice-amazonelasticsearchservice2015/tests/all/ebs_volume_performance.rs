// SPDX-License-Identifier: CC0-1.0

//! A domain's EBS volume performance figures — `EBSOptions$Iops` and
//! `EBSOptions$Throughput` — end to end, driven as real restJson1 requests through the
//! router.
//!
//! The rule under test: the EBS configuration a domain is stored with is the one the
//! service PROVISIONS, so a volume whose type provisions a figure the request did not
//! name comes up at that type's baseline and every later read reports it, while a type
//! that provisions neither figure is stored exactly as the request spelled it.
//! `EBSOptions$Iops` is "the IOPS for Provisioned IOPS And GP3 EBS volume (SSD)" and
//! `EBSOptions$Throughput` "the Throughput for GP3 EBS volume (SSD)"
//! (`smithy_query(query="shape",shape="EBSOptions")`), so `gp3` is the one type that
//! provisions both.
//!
//! The cases span every volume type the model admits — `VolumeType`'s `standard`, `gp2`,
//! `io1` and `gp3`
//! (`smithy_query(query="shape",shape="VolumeType")`) — crossed with each combination of
//! figures a request may carry, and the same rule is checked on the update path, where a
//! volume changes type.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region every call in this suite is signed for.
const REGION: &str = "eu-west-1";

/// The IOPS a `gp3` volume is provisioned with when the request names none, and the
/// throughput in MiB/s likewise: that volume type's published baseline.
const GP3_BASELINE_IOPS: i64 = 3_000;
const GP3_BASELINE_THROUGHPUT: i64 = 125;

async fn create(router: &MultiServiceRouter, body: &Value) -> Answer {
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(body)).await
}

async fn describe(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}"),
        None,
    )
    .await
}

async fn describe_config(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}/config"),
        None,
    )
    .await
}

async fn update_config(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        &format!("/2015-01-01/es/domain/{name}/config"),
        Some(body),
    )
    .await
}

/// A create body for `name`, with the cluster config every domain has.
fn baseline(name: &str) -> Value {
    json!({
        "DomainName": name,
        "ElasticsearchVersion": "7.10",
        "ElasticsearchClusterConfig": {
            "InstanceType": "t2.small.elasticsearch",
            "InstanceCount": 1
        }
    })
}

/// One volume a request may ask for, and the figures the domain must then report:
/// `None` where the volume type provisions none.
struct Case {
    name: &'static str,
    requested: Value,
    iops: Option<i64>,
    throughput: Option<i64>,
}

/// Every volume type the model admits, crossed with the figures a request may carry.
fn cases() -> Vec<Case> {
    vec![
        // The magnetic and general-purpose SSD types provision neither figure.
        Case {
            name: "standard",
            requested: json!({"EBSEnabled": true, "VolumeType": "standard", "VolumeSize": 10}),
            iops: None,
            throughput: None,
        },
        Case {
            name: "gp2",
            requested: json!({"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 20}),
            iops: None,
            throughput: None,
        },
        // The provisioned-IOPS type takes its IOPS from the request alone, and
        // provisions no throughput.
        Case {
            name: "io1-with-iops",
            requested: json!({
                "EBSEnabled": true,
                "VolumeType": "io1",
                "VolumeSize": 35,
                "Iops": 1_200
            }),
            iops: Some(1_200),
            throughput: None,
        },
        // gp3: each figure the request omits comes up at the type's baseline.
        Case {
            name: "gp3-no-figures",
            requested: json!({"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 30}),
            iops: Some(GP3_BASELINE_IOPS),
            throughput: Some(GP3_BASELINE_THROUGHPUT),
        },
        Case {
            name: "gp3-iops-only",
            requested: json!({
                "EBSEnabled": true,
                "VolumeType": "gp3",
                "VolumeSize": 40,
                "Iops": 5_000
            }),
            iops: Some(5_000),
            throughput: Some(GP3_BASELINE_THROUGHPUT),
        },
        Case {
            name: "gp3-throughput-only",
            requested: json!({
                "EBSEnabled": true,
                "VolumeType": "gp3",
                "VolumeSize": 50,
                "Throughput": 250
            }),
            iops: Some(GP3_BASELINE_IOPS),
            throughput: Some(250),
        },
        Case {
            name: "gp3-both-figures",
            requested: json!({
                "EBSEnabled": true,
                "VolumeType": "gp3",
                "VolumeSize": 60,
                "Iops": 6_000,
                "Throughput": 500
            }),
            iops: Some(6_000),
            throughput: Some(500),
        },
    ]
}

/// Assert that the `EBSOptions` block at `pointer` in `answer` carries exactly the
/// figures `case` expects.
fn assert_figures(answer: &Answer, case: &Case, pointer: &str, read: &str) {
    let name = case.name;
    for (member, expected) in [("Iops", case.iops), ("Throughput", case.throughput)] {
        let member_pointer = format!("{pointer}/{member}");
        match expected {
            Some(expected) => assert_eq!(
                answer.at(name, &member_pointer),
                &json!(expected),
                "case {name:?}: {read} must report {member} {expected}, got {actual:?}",
                actual = answer.body.pointer(&member_pointer)
            ),
            None => assert!(
                answer.missing(&member_pointer),
                "case {name:?}: {read} must report no {member} for this volume type, got {actual:?}",
                actual = answer.body.pointer(&member_pointer)
            ),
        }
    }
    // The members the request did carry are reported as they came.
    for member in ["EBSEnabled", "VolumeType", "VolumeSize"] {
        let member_pointer = format!("{pointer}/{member}");
        assert_eq!(
            answer.at(name, &member_pointer),
            &case.requested[member],
            "case {name:?}: {read} must report the requested {member}, got {actual:?}",
            actual = answer.body.pointer(&member_pointer)
        );
    }
}

/// A create stores the volume as the service provisions it, and both reads report that
/// configuration.
#[tokio::test]
async fn create_provisions_the_volume_figures_and_both_reads_report_them() {
    for case in cases() {
        let router = router();
        // Within `DomainName`'s 3..28 length, which the case names keep room for.
        let name = format!("ebs-{}", case.name);
        let mut body = baseline(&name);
        body["EBSOptions"] = case.requested.clone();

        let created = create(&router, &body).await;
        assert_eq!(
            created.status,
            200,
            "case {:?}: create must succeed, got {} {}",
            case.name,
            created.status,
            created.body
        );
        assert_figures(
            &created,
            &case,
            "/DomainStatus/EBSOptions",
            "the create response",
        );

        let status = describe(&router, &name).await;
        assert_figures(
            &status,
            &case,
            "/DomainStatus/EBSOptions",
            "DescribeElasticsearchDomain",
        );

        let config = describe_config(&router, &name).await;
        assert_figures(
            &config,
            &case,
            "/DomainConfig/EBSOptions/Options",
            "DescribeElasticsearchDomainConfig",
        );
        // Stored, not computed per response: a second read answers the same.
        let again = describe_config(&router, &name).await;
        assert_figures(
            &again,
            &case,
            "/DomainConfig/EBSOptions/Options",
            "a second DescribeElasticsearchDomainConfig",
        );
        assert_eq!(
            config.at(case.name, "/DomainConfig/EBSOptions/Status/UpdateVersion"),
            &json!(1),
            "case {:?}: the option set at create must carry the first config version, got {:?}",
            case.name,
            config
                .body
                .pointer("/DomainConfig/EBSOptions/Status/UpdateVersion")
        );
    }
}

/// An update is provisioned the same way: the volume block it supplies replaces the
/// stored one and is completed with the figures its type provisions.
#[tokio::test]
async fn update_provisions_the_volume_figures_of_the_type_it_switches_to() {
    for case in cases() {
        let router = router();
        let name = format!("upd-{}", case.name);
        let created = create(&router, &baseline(&name)).await;
        assert_eq!(
            created.status,
            200,
            "case {:?}: create must succeed, got {} {}",
            case.name,
            created.status,
            created.body
        );
        assert!(
            created.missing("/DomainStatus/EBSOptions"),
            "case {:?}: a create supplying no EBSOptions must report none, got {:?}",
            case.name,
            created.body.pointer("/DomainStatus/EBSOptions")
        );

        let updated =
            update_config(&router, &name, &json!({"EBSOptions": case.requested.clone()})).await;
        assert_eq!(
            updated.status,
            200,
            "case {:?}: update must succeed, got {} {}",
            case.name,
            updated.status,
            updated.body
        );
        assert_figures(
            &updated,
            &case,
            "/DomainConfig/EBSOptions/Options",
            "the update response",
        );

        let config = describe_config(&router, &name).await;
        assert_figures(
            &config,
            &case,
            "/DomainConfig/EBSOptions/Options",
            "DescribeElasticsearchDomainConfig",
        );
        let status = describe(&router, &name).await;
        assert_figures(
            &status,
            &case,
            "/DomainStatus/EBSOptions",
            "DescribeElasticsearchDomain",
        );
    }
}

/// Switching a volume off the type that provisions the figures leaves it with the
/// configuration the request named: the replacing block carries no figure its type does
/// not provision.
#[tokio::test]
async fn switching_a_volume_off_gp3_drops_the_figures_that_type_provisioned() {
    let router = router();
    let name = "ebs-type-switch";
    let mut body = baseline(name);
    body["EBSOptions"] = json!({"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 30});
    let created = create(&router, &body).await;
    assert_eq!(
        created.status,
        200,
        "case \"type switch\": create must succeed, got {} {}",
        created.status,
        created.body
    );
    assert_eq!(
        created.at("type switch", "/DomainStatus/EBSOptions/Throughput"),
        &json!(GP3_BASELINE_THROUGHPUT),
        "case \"type switch\": the gp3 volume must come up at the baseline throughput, got {:?}",
        created.body.pointer("/DomainStatus/EBSOptions/Throughput")
    );

    let updated = update_config(
        &router,
        name,
        &json!({"EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 30}}),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case \"type switch\": update must succeed, got {} {}",
        updated.status,
        updated.body
    );
    for member in ["Iops", "Throughput"] {
        let pointer = format!("/DomainConfig/EBSOptions/Options/{member}");
        assert!(
            updated.missing(&pointer),
            "case \"type switch\": a gp2 volume must report no {member}, got {:?}",
            updated.body.pointer(&pointer)
        );
        let config = describe_config(&router, name).await;
        assert!(
            config.missing(&pointer),
            "case \"type switch\": the stored gp2 volume must report no {member}, got {:?}",
            config.body.pointer(&pointer)
        );
    }
}
