// SPDX-License-Identifier: CC0-1.0

//! A REPLICA service provisions an independent EBS disk for every task.
//! Read both sides of the binding and verify the old disks disappear on replacement.

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, ec2_element, ec2_form, iam, list, ok, poll_until,
    refused, seed_awsvpc_subnets, string, xml_elements, ACCOUNT,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::{collections::BTreeMap, sync::Arc};

const CASE: &str = "service-owned volume";
const CLUSTER: &str = "volume-cluster";
const SERVICE: &str = "report-workers";
const ROLE: &str = "volume-infrastructure";

async fn setup() -> (MultiServiceRouter, Value) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    create_cluster(&router, CLUSTER, CASE).await;
    iam(&router,"CreateRole",&[
        ("RoleName",ROLE.to_string()),
        ("AssumeRolePolicyDocument",json!({"Version":"2012-10-17","Statement":[{
            "Effect":"Allow","Principal":{"Service":"ecs.amazonaws.com"},"Action":"sts:AssumeRole"
        }]}).to_string()),
    ],CASE).await;
    let registered=ok(&router,"RegisterTaskDefinition",json!({
        "family":"reports", "requiresCompatibilities":["FARGATE"],"networkMode":"awsvpc",
        "cpu":"256","memory":"512","volumes":[{"name":"reports","configuredAtLaunch":true}],
        "containerDefinitions":[{
            "name":"report","essential":true,"image":"public.ecr.aws/docker/library/busybox:1.37",
            "command":["sleep","600"], "mountPoints":[{"sourceVolume":"reports","containerPath":"/mnt","readOnly":false}]
        }]
    }),CASE).await;
    let create = json!({
        "cluster":CLUSTER,"serviceName":SERVICE,"launchType":"FARGATE","desiredCount":2,
        "taskDefinition":registered["taskDefinition"]["taskDefinitionArn"],
        "networkConfiguration":awsvpc_network_configuration(),
        "deploymentConfiguration":{"minimumHealthyPercent":0,"maximumPercent":200},
        "volumeConfigurations":[{"name":"reports","managedEBSVolume":{
            "roleArn":format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}"),
            "volumeType":"gp3","sizeInGiB":16,"iops":3200,"throughput":160,
            "filesystemType":"ext4","encrypted":true
        }}]
    });
    (router, create)
}

async fn inspect(
    router: &MultiServiceRouter,
    previous: &BTreeMap<String, String>,
    size: &str,
) -> BTreeMap<String, String> {
    let ready = poll_until(
        CASE,
        "two new running tasks",
        || async {
            let listing = ok(
                router,
                "ListTasks",
                json!({"cluster":CLUSTER,"serviceName":SERVICE}),
                CASE,
            )
            .await;
            let ids = list(&listing, "taskArns", CASE);
            if ids.len() != 2
                || ids
                    .iter()
                    .any(|id| previous.contains_key(id.as_str().unwrap()))
            {
                return json!([]);
            }
            let result = ok(
                router,
                "DescribeTasks",
                json!({"cluster":CLUSTER,"tasks":ids}),
                CASE,
            )
            .await;
            result["tasks"].clone()
        },
        |ts| {
            ts.as_array().is_some_and(|tasks| {
                tasks.len() == 2 && tasks.iter().all(|t| t["lastStatus"] == "RUNNING")
            })
        },
    )
    .await;
    let mut pairs = BTreeMap::new();
    for task in ready.as_array().unwrap() {
        let arn = string(task, "taskArn", CASE);
        let attachments = list(task, "attachments", CASE);
        let disks: Vec<_> = attachments
            .iter()
            .filter(|v| v["type"] == "AmazonElasticBlockStorage")
            .collect();
        assert_eq!(disks.len(), 1, "{arn} must own one volume");
        assert_eq!(disks[0]["status"], "ATTACHED");
        let details: BTreeMap<_, _> = list(disks[0], "details", CASE)
            .iter()
            .map(|row| (string(row, "name", CASE), string(row, "value", CASE)))
            .collect();
        assert_eq!(details["volumeName"], "reports");
        assert_eq!(
            details["roleArn"],
            format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}")
        );
        assert_eq!(details["deleteOnTermination"], "true");
        let id = details["volumeId"].clone();
        assert!(!previous.values().any(|old| old == &id));
        let disk = ec2_form(
            router,
            "DescribeVolumes",
            &[("VolumeId.1", id.as_str())],
            CASE,
        )
        .await;
        assert_eq!(ec2_element(&disk, "volumeId", CASE), id);
        assert_eq!(ec2_element(&disk, "associatedResource", CASE), arn);
        for (k, v) in [
            ("size", size),
            ("volumeType", "gp3"),
            ("iops", "3200"),
            ("throughput", "160"),
            ("encrypted", "true"),
            ("instanceOwningService", "ecs.amazonaws.com"),
            ("deleteOnTermination", "true"),
        ] {
            assert_eq!(ec2_element(&disk, k, CASE), v, "{k}");
        }
        pairs.insert(arn, id);
    }
    assert_eq!(pairs.len(), 2);
    let mut wanted: Vec<_> = pairs.values().cloned().collect();
    wanted.sort();
    wanted.dedup();
    assert_eq!(wanted.len(), 2);
    poll_until(
        CASE,
        "old disks released",
        || async {
            let _ = ok(
                router,
                "DescribeServices",
                json!({"cluster":CLUSTER,"services":[SERVICE]}),
                CASE,
            )
            .await;
            let xml = ec2_form(router, "DescribeVolumes", &[], CASE).await;
            let mut ids = xml_elements(&xml, "volumeId");
            ids.sort();
            ids.dedup();
            json!(ids)
        },
        |ids| ids == &json!(wanted),
    )
    .await;
    pairs
}

#[tokio::test]
async fn service_replaces_each_disk_and_releases_it_on_scale_in() {
    let (router, create) = setup().await;
    ok(&router, "CreateService", create.clone(), CASE).await;
    let old = inspect(&router, &BTreeMap::new(), "16").await;
    let mut changed = create["volumeConfigurations"].clone();
    changed[0]["managedEBSVolume"]["sizeInGiB"] = json!(24);
    ok(
        &router,
        "UpdateService",
        json!({"cluster":CLUSTER,"service":SERVICE,
        "volumeConfigurations":changed}),
        CASE,
    )
    .await;
    let _ = inspect(&router, &old, "24").await;
    ok(
        &router,
        "UpdateService",
        json!({"cluster":CLUSTER,"service":SERVICE,"desiredCount":0}),
        CASE,
    )
    .await;
    poll_until(
        CASE,
        "service scaled to zero releases its disks",
        || async {
            let _ = ok(
                &router,
                "DescribeServices",
                json!({"cluster":CLUSTER,"services":[SERVICE]}),
                CASE,
            )
            .await;
            json!(xml_elements(
                &ec2_form(&router, "DescribeVolumes", &[], CASE).await,
                "volumeId"
            ))
        },
        |ids| ids == &json!([]),
    )
    .await;
}

#[tokio::test]
async fn service_checks_the_effective_volume_contract_before_writing() {
    let (router, create) = setup().await;
    let mut invalid = create.clone();
    invalid["volumeConfigurations"][0]["name"] = json!("unrelated");
    refused(
        &router,
        "CreateService",
        invalid,
        "InvalidParameterException",
        CASE,
    )
    .await;
    let mut absent = create.clone();
    absent
        .as_object_mut()
        .unwrap()
        .remove("volumeConfigurations");
    refused(
        &router,
        "CreateService",
        absent,
        "InvalidParameterException",
        CASE,
    )
    .await;
    ok(&router, "CreateService", create.clone(), CASE).await;
    let mut missing_size = create["volumeConfigurations"].clone();
    missing_size[0]["managedEBSVolume"]
        .as_object_mut()
        .unwrap()
        .remove("sizeInGiB");
    for configs in [json!([]), missing_size] {
        refused(
            &router,
            "UpdateService",
            json!({"cluster":CLUSTER,"service":SERVICE,
            "volumeConfigurations":configs}),
            "InvalidParameterException",
            CASE,
        )
        .await;
    }
    let read = ok(
        &router,
        "DescribeServices",
        json!({"cluster":CLUSTER,"services":[SERVICE]}),
        CASE,
    )
    .await;
    let deployments = list(&read["services"][0], "deployments", CASE);
    assert_eq!(deployments.len(), 1);
    assert_eq!(deployments[0]["status"], "PRIMARY");
    assert_eq!(
        deployments[0]["volumeConfigurations"],
        create["volumeConfigurations"]
    );
}
