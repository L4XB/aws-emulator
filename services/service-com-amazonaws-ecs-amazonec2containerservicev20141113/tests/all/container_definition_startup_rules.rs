// SPDX-License-Identifier: CC0-1.0

//! The container-definition rules a REGISTRATION is held to before a revision exists, driven
//! end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rules under test, each over the whole class rather than one request:
//!
//! > 1. A container's start may wait for another container of the same revision to pass its
//! >    health check — `ContainerDependency$condition` `HEALTHY` "validates that the dependent
//! >    container passes its Docker health check before permitting other containers to start.
//! >    This requires that the dependent container has health checks configured" — so a
//! >    registration whose `HEALTHY` dependency names a container that declares no
//! >    `healthCheck` is refused with `ClientException` and the one sentence Amazon ECS states
//! >    for the class, and no revision of the family is created. Every other condition
//! >    (`START`, `COMPLETE`, `SUCCESS`) needs nothing of the container it names.
//! > 2. `linuxParameters` carries three members whose values Amazon ECS publishes a closed
//! >    catalog for, and a value outside its catalog is refused with `ClientException` and no
//! >    revision is created:
//! >    `capabilities.add`/`.drop` take only the capability names their docs publish — the
//! >    `capabilities(7)` names WITHOUT the kernel's `CAP_` prefix, plus `ALL` — reported with
//! >    the member at fault and the names it did not recognise; `tmpfs.mountOptions` takes
//! >    only the `mount(8)` options its own doc publishes, reported with the one option at
//! >    fault; and `devices[].permissions` takes only the three cgroup permissions
//! >    `DeviceCgroupPermission` models, reported with the rejected permission and the device
//! >    it was declared on. A value a catalog holds is accepted whichever member carries it.
//! > 2a. The container list itself is bounded at the "Containers per task definition" quota,
//! >    and `RegisterTaskDefinition` publishes ONE fixed sentence for a list past it, naming
//! >    neither the member nor the bound.
//! > 3. A Fargate task runs on capacity Amazon ECS owns, so a registration that REQUIRES
//! >    Fargate may only declare what that capacity can present to a container: the
//! >    `linuxParameters` members that configure the HOST — `devices`, `sharedMemorySize`,
//! >    `maxSwap` and `swappiness` — are refused with `ClientException` naming the member, and
//! >    adding any kernel capability other than the one `KernelCapabilities$add` documents for
//! >    Fargate ("Tasks launched on Fargate only support adding the `SYS_PTRACE` kernel
//! >    capability") is refused naming the capability, while what Fargate does support is
//! >    registered and the revision reports that compatibility.
//!
//! The tables span the dependency CONDITION and which container is probed, the two capability
//! members, the prefix and the case of the name, how many names one member gets wrong, and the
//! case and the publication of a mount option — rather than the single request each defect was
//! found on. Both registrations that carry container definitions are driven, since the daemon
//! surface declares its own container and `linuxParameters` shapes. Nothing here reaches into
//! the state struct: a refusal is weighed against the listing of the family it would have
//! created, and an accepted registration is read back through `DescribeTaskDefinition`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service, string};

/// The refusal class both rules are reported under: `RegisterTaskDefinition` models
/// `ClientException` for a request whose values Amazon ECS cannot build a revision from.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The sentence a `HEALTHY` dependency on an unprobed container earns (`state`'s
/// `HEALTHY_DEPENDENCY_NEEDS_HEALTH_CHECK_MESSAGE`).
const HEALTHY_NEEDS_HEALTH_CHECK: &str =
    "A dependency container with HEALTHY condition must have health check configured";

/// A health check a container definition may declare — the shape's required `command` and
/// nothing else, so what the row is about is whether the check is there at all.
fn health_check() -> Value {
    json!({ "command": ["CMD-SHELL", "exit 0"] })
}

/// One container definition: a name, an image and a memory reservation, plus whatever
/// `extra` members the row adds.
fn container(name: &str, extra: Value) -> Value {
    let mut definition = json!({
        "name": name,
        "image": "public.ecr.aws/docker/library/busybox:1.36",
        "memory": 128,
    });
    crate::ecs_wire::with_members(&mut definition, extra);
    definition
}

/// Register `containers` under `family`, answering the status and body.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    containers: Value,
) -> (String, String) {
    refusal(
        router,
        "RegisterTaskDefinition",
        json!({ "family": family, "containerDefinitions": containers }),
        family,
    )
    .await
}

/// Whether the account holds any revision of `family` — what proves a refused registration
/// created none.
async fn holds_revision(router: &MultiServiceRouter, family: &str, case: &str) -> bool {
    let listed = ok(
        router,
        "ListTaskDefinitions",
        json!({ "familyPrefix": family }),
        case,
    )
    .await;
    !list(&listed, "taskDefinitionArns", case).is_empty()
}

#[tokio::test]
async fn a_healthy_dependency_needs_the_container_it_names_to_be_probed() {
    let router = service();

    // (case, the condition the dependency carries, whether the named container is probed,
    //  whether the registration is refused)
    let rows: &[(&str, &str, bool, bool)] = &[
        ("HEALTHY on an unprobed container", "HEALTHY", false, true),
        ("HEALTHY on a probed container", "HEALTHY", true, false),
        ("START on an unprobed container", "START", false, false),
        ("COMPLETE on an unprobed container", "COMPLETE", false, false),
        ("SUCCESS on an unprobed container", "SUCCESS", false, false),
        ("START on a probed container", "START", true, false),
    ];
    for (index, (case, condition, probed, refused)) in rows.iter().enumerate() {
        let family = format!("dependency{index}");
        let sidecar = container(
            "sidecar",
            if *probed {
                json!({ "healthCheck": health_check() })
            } else {
                json!({})
            },
        );
        let app = container(
            "app",
            json!({
                "dependsOn": [{ "containerName": "sidecar", "condition": condition }],
            }),
        );
        let request = json!({
            "family": &family,
            "containerDefinitions": [sidecar, app],
        });
        if *refused {
            let (code, message) =
                refusal(&router, "RegisterTaskDefinition", request, case).await;
            assert_eq!(
                code, CLIENT_EXCEPTION,
                "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with {message:?}"
            );
            assert_eq!(
                message, HEALTHY_NEEDS_HEALTH_CHECK,
                "case {case:?}: expected the fixed sentence {HEALTHY_NEEDS_HEALTH_CHECK:?}, \
                 got {message:?}"
            );
            assert!(
                !holds_revision(&router, &family, case).await,
                "case {case:?}: a refused registration creates no revision of {family}"
            );
            continue;
        }
        let body = ok(&router, "RegisterTaskDefinition", request, case).await;
        let revision = string(&body["taskDefinition"], "taskDefinitionArn", case);
        // Read the revision back through the API: the dependency is stored as the request
        // spelled it.
        let described = ok(
            &router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": &revision }),
            case,
        )
        .await;
        let containers = list(&described["taskDefinition"], "containerDefinitions", case);
        let stored = containers
            .iter()
            .find(|definition| definition["name"] == json!("app"))
            .unwrap_or_else(|| panic!("case {case:?}: expected the app container, got {described}"));
        assert_eq!(
            stored["dependsOn"],
            json!([{ "containerName": "sidecar", "condition": condition }]),
            "case {case:?}: expected the dependency back as it was registered, got {described}"
        );
    }
}

#[tokio::test]
async fn a_dependency_on_a_container_the_revision_does_not_describe_is_not_this_refusal() {
    let router = service();
    let family = "dependencyelsewhere";
    // The rule is about a container of the list that is NOT probed; a dependency naming no
    // container of the revision is another condition, and this sentence is not it.
    let app = container(
        "app",
        json!({ "dependsOn": [{ "containerName": "absent", "condition": "HEALTHY" }] }),
    );
    let (status, body) = crate::ecs_wire::answered(
        &router,
        "RegisterTaskDefinition",
        json!({ "family": family, "containerDefinitions": [app] }),
    )
    .await;
    assert!(
        status != 400 || body["message"] != json!(HEALTHY_NEEDS_HEALTH_CHECK),
        "case {family:?}: the health-check sentence belongs to a container of the list, got \
         {body}"
    );
}

#[tokio::test]
async fn a_linux_capability_outside_the_published_catalog_is_refused() {
    let router = service();

    // (case, the capabilities member, the names it carries, the sentence the refusal
    //  carries). The catalog is `KernelCapabilities$add`/`$drop`'s own ("Valid values: ALL |
    //  AUDIT_CONTROL | ... | WAKE_ALARM"), so a row naming an entry of it must be accepted —
    //  including `NET_BIND_SERVICE` and `MKNOD`, which the defect this suite pins did not
    //  cite.
    let rows: &[(&str, &str, &[&str], Option<&str>)] = &[
        (
            "a CAP_-prefixed name in add",
            "add",
            &["CAP_SYS_ADMIN"],
            Some("Unrecognized Linux capabilities in add: [CAP_SYS_ADMIN]"),
        ),
        (
            "a CAP_-prefixed name in drop",
            "drop",
            &["CAP_MKNOD"],
            Some("Unrecognized Linux capabilities in drop: [CAP_MKNOD]"),
        ),
        (
            "a lower-case catalog name",
            "add",
            &["sys_ptrace"],
            Some("Unrecognized Linux capabilities in add: [sys_ptrace]"),
        ),
        (
            "two unrecognised names in one member",
            "add",
            &["CAP_CHOWN", "NOT_A_CAPABILITY"],
            Some("Unrecognized Linux capabilities in add: [CAP_CHOWN, NOT_A_CAPABILITY]"),
        ),
        (
            "a catalog name beside an unrecognised one",
            "drop",
            &["MKNOD", "CAP_KILL"],
            Some("Unrecognized Linux capabilities in drop: [CAP_KILL]"),
        ),
        ("a catalog name in add", "add", &["SYS_PTRACE"], None),
        (
            "two catalog names in add",
            "add",
            &["NET_BIND_SERVICE", "CHOWN"],
            None,
        ),
        ("the whole default set in drop", "drop", &["ALL"], None),
        ("a catalog name in drop", "drop", &["MKNOD"], None),
    ];
    for (index, (case, member, names, refused)) in rows.iter().enumerate() {
        let family = format!("capabilities{index}");
        let definition = container(
            "app",
            json!({
                "linuxParameters": { "capabilities": { (*member): names } },
            }),
        );
        let request = json!({
            "family": &family,
            "containerDefinitions": [definition],
        });
        match refused {
            Some(expected) => {
                let (code, message) =
                    refusal(&router, "RegisterTaskDefinition", request, case).await;
                assert_eq!(
                    code, CLIENT_EXCEPTION,
                    "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, *expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert!(
                    !holds_revision(&router, &family, case).await,
                    "case {case:?}: a refused registration creates no revision of {family}"
                );
            }
            None => {
                let body = ok(&router, "RegisterTaskDefinition", request, case).await;
                let revision = string(&body["taskDefinition"], "taskDefinitionArn", case);
                let described = ok(
                    &router,
                    "DescribeTaskDefinition",
                    json!({ "taskDefinition": &revision }),
                    case,
                )
                .await;
                let containers =
                    list(&described["taskDefinition"], "containerDefinitions", case);
                let stored = containers
                    .first()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a container, got {described}"));
                assert_eq!(
                    stored["linuxParameters"]["capabilities"][member],
                    json!(names),
                    "case {case:?}: expected the capabilities back as registered, got \
                     {described}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_tmpfs_mount_option_outside_the_published_catalog_is_refused() {
    let router = service();

    // (case, the options one tmpfs mount declares, the sentence the refusal carries). The
    // catalog is `Tmpfs$mountOptions`' own ("Valid values: defaults | ro | rw | ... | mpol"),
    // so a row naming an entry of it must be accepted — including `nr_inodes`, which the
    // defect this suite pins did not cite.
    let rows: &[(&str, &[&str], Option<&str>)] = &[
        (
            "an upper-case option",
            &["NOEXEC"],
            Some("The NOEXEC tmpfs mount option specified is invalid."),
        ),
        (
            "an option nothing publishes",
            &["nowhere"],
            Some("The nowhere tmpfs mount option specified is invalid."),
        ),
        (
            "a catalog option beside one outside it",
            &["rw", "NOSUID"],
            Some("The NOSUID tmpfs mount option specified is invalid."),
        ),
        ("catalog options", &["noexec", "nosuid", "rw"], None),
        ("another catalog option", &["nr_inodes"], None),
    ];
    for (index, (case, options, refused)) in rows.iter().enumerate() {
        let family = format!("tmpfs{index}");
        let definition = container(
            "app",
            json!({
                "linuxParameters": {
                    "tmpfs": [{
                        "containerPath": "/run",
                        "size": 64,
                        "mountOptions": options,
                    }],
                },
            }),
        );
        let request = json!({
            "family": &family,
            "containerDefinitions": [definition],
        });
        match refused {
            Some(expected) => {
                let (code, message) =
                    refusal(&router, "RegisterTaskDefinition", request, case).await;
                assert_eq!(
                    code, CLIENT_EXCEPTION,
                    "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, *expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert!(
                    !holds_revision(&router, &family, case).await,
                    "case {case:?}: a refused registration creates no revision of {family}"
                );
            }
            None => {
                let body = ok(&router, "RegisterTaskDefinition", request, case).await;
                let revision = string(&body["taskDefinition"], "taskDefinitionArn", case);
                let described = ok(
                    &router,
                    "DescribeTaskDefinition",
                    json!({ "taskDefinition": &revision }),
                    case,
                )
                .await;
                let containers =
                    list(&described["taskDefinition"], "containerDefinitions", case);
                let stored = containers.first().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a container, got {described}")
                });
                assert_eq!(
                    stored["linuxParameters"]["tmpfs"][0]["mountOptions"],
                    json!(options),
                    "case {case:?}: expected the mount options back as registered, got \
                     {described}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_fargate_registration_is_refused_for_what_fargate_capacity_lacks() {
    let router = service();

    // (case, the linuxParameters one container declares, the sentence the refusal carries).
    // Each member's own doc says what Fargate does not support, and Amazon ECS names the
    // member — or, for the capabilities, the capability.
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "a device of the instance",
            json!({ "devices": [{ "hostPath": "/dev/nvidia0" }] }),
            Some("Fargate compatible task definitions do not support devices"),
        ),
        (
            "the size of the shared-memory volume",
            json!({ "sharedMemorySize": 64 }),
            Some("Fargate compatible task definitions do not support sharedMemorySize"),
        ),
        (
            "swap the instance would provide",
            json!({ "maxSwap": 0 }),
            Some("Fargate compatible task definitions do not support maxSwap"),
        ),
        (
            "how the instance swaps",
            json!({ "swappiness": 60 }),
            Some("Fargate compatible task definitions do not support swappiness"),
        ),
        // "Tasks launched on Fargate only support adding the SYS_PTRACE kernel capability":
        // every other capability of the catalog is refused by name.
        (
            "another capability added",
            json!({ "capabilities": { "add": ["NET_ADMIN"] } }),
            Some("NET_ADMIN is not allowed on Fargate."),
        ),
        (
            "the whole default set added",
            json!({ "capabilities": { "add": ["ALL"] } }),
            Some("ALL is not allowed on Fargate."),
        ),
        // The members and values Fargate DOES support are registered.
        (
            "a member that configures the container",
            json!({ "initProcessEnabled": true }),
            None,
        ),
        (
            "the one capability Fargate supports adding",
            json!({ "capabilities": { "add": ["SYS_PTRACE"] } }),
            None,
        ),
        (
            "capabilities dropped rather than added",
            json!({ "capabilities": { "drop": ["NET_ADMIN", "MKNOD"] } }),
            None,
        ),
    ];
    for (index, (case, parameters, refused)) in rows.iter().enumerate() {
        let family = format!("fargatelinux{index}");
        let definition = container("app", json!({ "linuxParameters": parameters }));
        let request = json!({
            "family": &family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [definition],
        });
        match refused {
            Some(expected) => {
                let (code, message) =
                    refusal(&router, "RegisterTaskDefinition", request, case).await;
                assert_eq!(
                    code, CLIENT_EXCEPTION,
                    "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, *expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert!(
                    !holds_revision(&router, &family, case).await,
                    "case {case:?}: a refused registration creates no revision of {family}"
                );
            }
            None => {
                let body = ok(&router, "RegisterTaskDefinition", request, case).await;
                let compatibilities = list(&body["taskDefinition"], "compatibilities", case);
                assert!(
                    compatibilities.contains(&json!("FARGATE")),
                    "case {case:?}: a revision Fargate supports reports that \
                     compatibility, got {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_daemon_registration_is_held_to_the_same_container_rules() {
    let router = service();

    // The daemon surface declares its own container and `linuxParameters` shapes, so the two
    // rules are driven through its own operation as well: same conditions, same sentences.
    let probed = container("sidecar", json!({ "healthCheck": health_check() }));
    let unprobed = container("sidecar", json!({}));
    let waiting = container(
        "app",
        json!({ "dependsOn": [{ "containerName": "sidecar", "condition": "HEALTHY" }] }),
    );

    // (case, the containers the registration carries, the sentence it earns)
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "a HEALTHY dependency on an unprobed container",
            json!([unprobed, waiting.clone()]),
            Some(HEALTHY_NEEDS_HEALTH_CHECK),
        ),
        (
            "a HEALTHY dependency on a probed container",
            json!([probed, waiting]),
            None,
        ),
        (
            "a CAP_-prefixed capability",
            json!([container(
                "app",
                json!({ "linuxParameters": { "capabilities": { "add": ["CAP_SYS_ADMIN"] } } }),
            )]),
            Some("Unrecognized Linux capabilities in add: [CAP_SYS_ADMIN]"),
        ),
        (
            "an upper-case tmpfs mount option",
            json!([container(
                "app",
                json!({
                    "linuxParameters": {
                        "tmpfs": [{
                            "containerPath": "/run",
                            "size": 64,
                            "mountOptions": ["NOEXEC"],
                        }],
                    },
                }),
            )]),
            Some("The NOEXEC tmpfs mount option specified is invalid."),
        ),
        (
            "capabilities and mount options the catalogs hold",
            json!([container(
                "app",
                json!({
                    "linuxParameters": {
                        "capabilities": { "add": ["SYS_PTRACE"], "drop": ["MKNOD"] },
                        "tmpfs": [{
                            "containerPath": "/run",
                            "size": 64,
                            "mountOptions": ["noexec", "nosuid"],
                        }],
                    },
                }),
            )]),
            None,
        ),
    ];
    for (index, (case, containers, refused)) in rows.iter().enumerate() {
        let family = format!("daemonstartup{index}");
        let request = json!({
            "family": &family,
            "containerDefinitions": containers,
        });
        match refused {
            Some(expected) => {
                let (code, message) =
                    refusal(&router, "RegisterDaemonTaskDefinition", request, case).await;
                assert_eq!(
                    code, CLIENT_EXCEPTION,
                    "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, *expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                let listed = ok(
                    &router,
                    "ListDaemonTaskDefinitions",
                    json!({ "familyPrefix": &family }),
                    case,
                )
                .await;
                assert!(
                    list(&listed, "daemonTaskDefinitions", case).is_empty(),
                    "case {case:?}: a refused registration creates no revision of {family}, \
                     got {listed}"
                );
            }
            None => {
                let body = ok(&router, "RegisterDaemonTaskDefinition", request, case).await;
                assert!(
                    string(&body, "daemonTaskDefinitionArn", case).ends_with(&format!(
                        "daemon-task-definition/{family}:1"
                    )),
                    "case {case:?}: expected the first revision of {family} back, got {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_capability_refusal_names_the_member_it_was_carried_in() {
    let router = service();
    // One request getting BOTH members wrong is reported against the member the shape
    // declares first, so the sentence a caller reads is deterministic.
    let definition = container(
        "app",
        json!({
            "linuxParameters": {
                "capabilities": { "add": ["CAP_CHOWN"], "drop": ["CAP_KILL"] },
            },
        }),
    );
    let (code, message) = register(&router, "capabilitiesboth", json!([definition])).await;
    assert_eq!(
        code, CLIENT_EXCEPTION,
        "case \"both members wrong\": expected a {CLIENT_EXCEPTION}, got {code:?} with \
         {message:?}"
    );
    assert_eq!(
        message, "Unrecognized Linux capabilities in add: [CAP_CHOWN]",
        "case \"both members wrong\": expected the add member to be reported, got {message:?}"
    );
}

/// The cgroup permissions a `linuxParameters.devices` entry may name:
/// `smithy_query(query="shape",shape="DeviceCgroupPermission")` — read, write, mknod.
const DEVICE_PERMISSIONS: [&str; 3] = ["read", "write", "mknod"];

/// One `linuxParameters.devices` entry: the host path, the path inside the container, and
/// the cgroup permissions it is exposed with.
fn device(host_path: &str, container_path: Option<&str>, permissions: &[&str]) -> Value {
    let mut entry = json!({ "hostPath": host_path, "permissions": permissions });
    if let Some(container_path) = container_path {
        entry["containerPath"] = json!(container_path);
    }
    entry
}

/// A container definition exposing `devices`.
fn exposing(devices: Value) -> Value {
    container("app", json!({ "linuxParameters": { "devices": devices } }))
}

#[tokio::test]
async fn a_device_permission_outside_the_models_set_names_the_device_and_the_value() {
    let router = service();

    // RULE: a permission that is not one of the three the model publishes is refused as a
    // CLIENT error naming the rejected permission and the device it was declared on — never
    // the catalog, and never the member path the request carried it at. The rows differ
    // along the rejected value (a cgroup permission Linux has that ECS does not take, a
    // pair, a member in the wrong case, a near-miss, an empty string), the device the
    // entry names, which device of a list carries it, and which permission of the entry
    // does.
    let rows: [(&str, Value, &str); 7] = [
        (
            "a permission outside the set on one device",
            json!([device("/dev/null", Some("/dev/null"), &["execute"])]),
            "Invalid permission: execute for device /dev/null",
        ),
        (
            "another device path, another rejected value",
            json!([device("/dev/sda", Some("/dev/xvda"), &["rw"])]),
            "Invalid permission: rw for device /dev/xvda",
        ),
        (
            "a member of the set in the wrong case",
            json!([device("/dev/null", Some("/dev/null"), &["READ"])]),
            "Invalid permission: READ for device /dev/null",
        ),
        (
            "a near-miss of a member",
            json!([device("/dev/null", Some("/dev/null"), &["mknodd"])]),
            "Invalid permission: mknodd for device /dev/null",
        ),
        (
            "an empty permission",
            json!([device("/dev/null", Some("/dev/null"), &[""])]),
            "Invalid permission:  for device /dev/null",
        ),
        (
            // The SECOND permission of the entry, after one the set holds: the entry is
            // read in the order it lists them.
            "a permission after one the set holds",
            json!([device("/dev/fuse", Some("/dev/fuse"), &["read", "execute"])]),
            "Invalid permission: execute for device /dev/fuse",
        ),
        (
            // The SECOND device of the list, after one whose permissions the set holds.
            "the second device of a list",
            json!([
                device("/dev/null", Some("/dev/null"), &["read"]),
                device("/dev/sda", Some("/dev/sda"), &["chown"]),
            ]),
            "Invalid permission: chown for device /dev/sda",
        ),
    ];

    for (index, (case, devices, expected)) in rows.into_iter().enumerate() {
        let family = format!("devicerules{index}");
        let (code, message) = register(&router, &family, json!([exposing(devices)])).await;
        assert_eq!(
            code, CLIENT_EXCEPTION,
            "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The sentence states the device and the value, so it carries neither the catalog
        // nor the member path the value sat at.
        assert!(
            !message.contains("linuxParameters") && !message.contains("mknod,"),
            "case {case:?}: the sentence must name neither the member path nor the \
             catalog, got {message:?}"
        );
        assert!(
            !holds_revision(&router, &family, case).await,
            "case {case:?}: a refused registration must create no revision"
        );
    }

    // A device with no `containerPath` is named by the host path it is exposed at, which is
    // the path the device then carries inside the container.
    let case = "a device declaring only a host path";
    let (code, message) = register(
        &router,
        "devicerulesnopath",
        json!([exposing(json!([device("/dev/null", None, &["execute"])]))]),
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (CLIENT_EXCEPTION, "Invalid permission: execute for device /dev/null"),
        "case {case:?}: expected the host path to name the device, got {code:?} with \
         {message:?}"
    );

    // The DAEMON registration carries the same `Device` list under its own
    // `linuxParameters` shape, so it states the same rule.
    let case = "the daemon registration";
    let (code, message) = refusal(
        &router,
        "RegisterDaemonTaskDefinition",
        json!({
            "family": "devicerulesdaemon",
            "containerDefinitions": [exposing(json!([
                device("/dev/null", Some("/dev/null"), &["execute"]),
            ]))],
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (CLIENT_EXCEPTION, "Invalid permission: execute for device /dev/null"),
        "case {case:?}: expected the same sentence from the daemon registration, got \
         {code:?} with {message:?}"
    );

    // The CONTROL: every permission the catalog holds is accepted, and the devices the
    // registration stored read back through the describe.
    let case = "every permission the catalog holds";
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "devicerulesok",
            "containerDefinitions": [exposing(json!([
                device("/dev/null", Some("/dev/null"), &DEVICE_PERMISSIONS),
                device("/dev/sda", Some("/dev/sda"), &["read"]),
            ]))],
        }),
        case,
    )
    .await;
    let arn = string(&registered["taskDefinition"], "taskDefinitionArn", case);
    let described = ok(
        &router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": arn }),
        case,
    )
    .await;
    let containers = list(&described["taskDefinition"], "containerDefinitions", case);
    let stored = list(
        &containers[0]["linuxParameters"],
        "devices",
        case,
    );
    assert_eq!(
        stored.len(),
        2,
        "case {case:?}: expected both devices stored, got {described}"
    );
    let permissions: Vec<String> = list(&stored[0], "permissions", case)
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a permission string"))
                .to_string()
        })
        .collect();
    assert_eq!(
        permissions,
        DEVICE_PERMISSIONS
            .iter()
            .map(|value| (*value).to_string())
            .collect::<Vec<String>>(),
        "case {case:?}: expected the stored permissions back, got {described}"
    );
}

/// The Amazon ECS service quota "Containers per task definition", which the registration is
/// bounded at (the handler's `state::MAX_CONTAINER_DEFINITIONS`).
const MAX_CONTAINERS: usize =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_CONTAINER_DEFINITIONS;

#[tokio::test]
async fn a_registration_past_the_container_quota_states_the_operations_own_sentence() {
    let router = service();

    // RULE: `RegisterTaskDefinition` publishes ONE fixed sentence for a container list past
    // the quota — it names neither the member the list arrived in nor the limit it crossed.
    // The rows differ along how far past the bound the list is.
    for over in [1, 2, MAX_CONTAINERS] {
        let case = format!("{} containers", MAX_CONTAINERS + over);
        let family = format!("toomany{over}");
        let containers: Vec<Value> = (0..MAX_CONTAINERS + over)
            .map(|slot| container(&format!("app{slot}"), json!({})))
            .collect();
        let (code, message) = register(&router, &family, json!(containers)).await;
        assert_eq!(
            code, CLIENT_EXCEPTION,
            "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, "Too many containers.",
            "case {case:?}: expected the operation's own sentence, got {message:?}"
        );
        // The sentence is fixed text: neither the wire member nor the bound reaches it.
        assert!(
            !message.contains("container definitions")
                && !message.contains(&MAX_CONTAINERS.to_string()),
            "case {case:?}: the sentence must name neither the member nor the limit, got \
             {message:?}"
        );
        assert!(
            !holds_revision(&router, &family, &case).await,
            "case {case:?}: a refused registration must create no revision"
        );
    }

    // The CONTROL: a list AT the quota is registered, and the revision reads back carrying
    // every container of it.
    let case = format!("{MAX_CONTAINERS} containers");
    let containers: Vec<Value> = (0..MAX_CONTAINERS)
        .map(|slot| container(&format!("app{slot}"), json!({})))
        .collect();
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({ "family": "atquota", "containerDefinitions": containers }),
        &case,
    )
    .await;
    let arn = string(&registered["taskDefinition"], "taskDefinitionArn", &case);
    let described = ok(
        &router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": arn }),
        &case,
    )
    .await;
    assert_eq!(
        list(&described["taskDefinition"], "containerDefinitions", &case).len(),
        MAX_CONTAINERS,
        "case {case:?}: expected every container of the revision back, got {described}"
    );
}
