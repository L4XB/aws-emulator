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

// Preserve null-device semantics independently of the image layer. A successful
// redirection alone must not hide a failure in the compound command itself.
#[tokio::test]
async fn null_device_and_compound_diagnostics_keep_the_exit_status() {
    let router = service();
    let cluster = "redirect-mode";
    let case = "compound diagnostics";
    cluster_with_capacity(&router, cluster, case).await;
    for (family, root, command, expected) in [
        (
            "output",
            true,
            "echo ignored > /dev/null || exit 1; test -z \"$(cat /dev/null)\" || exit 2; exit 31",
            31,
        ),
        (
            "discard",
            false,
            "echo ignored > /dev/null; test -z \"$(cat /dev/null)\" || exit 3; exit 32",
            32,
        ),
        (
            "denied",
            true,
            "if ( : > /state ) 2>/dev/null; then exit 1; fi; exit 33",
            33,
        ),
        (
            "allowed",
            false,
            "if ( : > /state ) 2>/dev/null; then exit 34; fi; exit 1",
            34,
        ),
        (
            "nested",
            true,
            "if ( echo ok > /work/ok ) 2>/dev/null; then test -f /work/ok && exit 35; fi; exit 1",
            35,
        ),
        (
            "restored",
            true,
            "( echo first >&2; ( echo skip >&2 ) 2>/dev/null; echo last >&2 ) 2>/work/log; echo outside >&2; test \"$(cat /work/log)\" = 'first\nlast' && exit 36; exit 1",
            36,
        ),
    ] {
        ok(&router, "RegisterTaskDefinition", json!({
            "family":family, "volumes":[{"name":"work"}],
            "containerDefinitions":[{
                "name":"batch", "image":"public.ecr.aws/docker/library/busybox:1.37",
                "essential":true,"memory":128, "readonlyRootFilesystem":root,
                "mountPoints":[{"sourceVolume":"work","containerPath":"/work","readOnly":false}],
                "command":["sh","-c",command]
            }]
        }),case).await;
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
            |body| {
                body["tasks"][0]["lastStatus"] == "STOPPED"
                    || body["tasks"][0]["containers"][0]["reason"].is_string()
            },
        )
        .await;
        assert_eq!(
            done["tasks"][0]["containers"][0]["exitCode"], expected,
            "{family}"
        );
    }
}
