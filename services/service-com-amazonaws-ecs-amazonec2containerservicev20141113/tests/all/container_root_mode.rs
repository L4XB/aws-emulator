// SPDX-License-Identifier: CC0-1.0

//! A read-only root and a scratch mount have independent access modes.

use crate::ecs_wire::{cluster_with_capacity, ok, poll_until, service};
use serde_json::json;

#[tokio::test]
async fn root_and_volume_access_are_independent() {
    let router = service();
    let cluster = "root-mode";
    let case = "root and scratch";
    cluster_with_capacity(&router, cluster, case).await;
    for (family, root, mount, expected) in [
        ("frozen", Some(true), false, 12),
        ("normal", Some(false), false, 11),
        ("defaulted", None, true, 21),
        ("both", Some(true), true, 22),
    ] {
        let mut container = json!({
            "name":"batch", "image":"public.ecr.aws/docker/library/busybox:1.37",
            "essential":true, "memory":128,
            "mountPoints":[{"sourceVolume":"scratch","containerPath":"/workspace","readOnly":mount}],
            "command":["sh","-c","if echo worker > /workspace/out; then if touch /outside; then exit 11; else exit 12; fi; else if touch /outside; then exit 21; else exit 22; fi; fi"]
        });
        if let Some(value) = root {
            container["readonlyRootFilesystem"] = json!(value);
        }
        ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family":family, "volumes":[{"name":"scratch"}], "containerDefinitions":[container]
            }),
            case,
        )
        .await;
        let reply = ok(
            &router,
            "RunTask",
            json!({"cluster":cluster,"taskDefinition":family}),
            case,
        )
        .await;
        let arn = reply["tasks"][0]["taskArn"]
            .as_str()
            .expect("task identity");
        let done = poll_until(
            case,
            family,
            || async {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({"cluster":cluster,"tasks":[arn]}),
                    case,
                )
                .await
            },
            |body| body["tasks"][0]["lastStatus"] == "STOPPED",
        )
        .await;
        assert_eq!(
            done["tasks"][0]["containers"][0]["exitCode"], expected,
            "{family}"
        );
    }
}
