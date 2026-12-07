// SPDX-License-Identifier: CC0-1.0

//! What a guest's PACKAGE MANAGER does, and what it SAYS: the packages the machine's
//! distribution ships, the files installing one leaves on the machine's storage, and the
//! diagnostic an argument it cannot resolve to a package is reported with.
//!
//! RULE under test (the package): the documented procedure for mounting a network filesystem
//! installs the NFS client first — "sudo dnf -y install nfs-utils" (Amazon EFS User Guide,
//! "Installing the NFS client") — so a guest's package manager installs that package, under
//! either of the names the two distribution families carry it as, and leaves the mount HELPERS
//! it ships on the machine's storage, which is what the procedure's own `test -e
//! /sbin/mount.nfs4` asks about. An argument naming no package the guest has installs nothing
//! and the manager exits non-zero.
//!
//! RULE under test (the diagnostic): a program of the guest that could not do what it was asked
//! writes a diagnostic naming the failure on STANDARD ERROR — "the standard error … shall be
//! used only for diagnostic messages" (POSIX.1 Shell & Utilities, STDERR) — so a script that
//! sends standard output to `/dev/null` and aborts under `set -e` still surfaces why, and a
//! client reading the finished run's captured standard error can tell a missing package from any
//! other failure. A path a mode change names is likewise judged on whether the machine HOLDS it,
//! so an EMPTY directory the machine has — a mount point whose filesystem holds nothing yet — is
//! a path that exists.
//!
//! The rows span what the rules generalise over: which name the package is installed under,
//! which manager is invoked, whether the argument resolves to a package at all, and which of the
//! helper's two documented path spellings a procedure checks.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::element;
use super::instance_metric_publication::{ec2_ok, emulator, p};

/// The instance type every case launches.
const INSTANCE_TYPE: &str = "t3.micro";

/// The NFS client package, under both of the names the two distribution families carry it as —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// a case pass.
const NFS_CLIENT_NAMES: &[&str] = &["nfs-utils", "nfs-common"];

/// The mount helpers that package ships, at both of the path spellings a machine of the Amazon
/// Linux family holds them under.
const MOUNT_HELPERS: &[&str] = &[
    "/sbin/mount.nfs",
    "/sbin/mount.nfs4",
    "/sbin/umount.nfs",
    "/sbin/umount.nfs4",
    "/usr/sbin/mount.nfs",
    "/usr/sbin/mount.nfs4",
    "/usr/sbin/umount.nfs",
    "/usr/sbin/umount.nfs4",
];

/// The managers a guest of this emulator has installed, each of which installs the same
/// packages.
const MANAGERS: &[&str] = &["dnf", "yum", "apt-get"];

/// How long the polls below keep asking before giving up: far above the span the move they wait
/// for is owed in, so a loaded host is not what decides a case.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How often they look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Launch one instance and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", "ami-0123456789abcdef0"),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Look again until the guest of `instance_id` can run a program at all.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `script` in that instance's guest — the seam the agent inside a guest delivers a script
/// to — and answer the status it ended on with each of its streams.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> (i32, Vec<String>, Vec<String>) {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    (run.status, run.output, run.errors)
}

/// One instance whose guest is up, over its own emulator.
async fn a_machine(
    case: &str,
) -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = emulator();
    let instance = launch(&router, case).await;
    until_the_guest_is_up(&engine, case, &instance).await;
    (router, engine, instance)
}

/// RULE: a guest's package manager installs the NFS client package and leaves the mount helpers
/// it ships on the machine's storage, so the documented mount procedure's own check finds them —
/// under either name the package carries, and whichever manager installs it.
#[tokio::test]
async fn installing_the_nfs_client_leaves_its_mount_helpers_on_the_machine() {
    for name in NFS_CLIENT_NAMES {
        for manager in MANAGERS {
            let case = format!("{manager} install -y {name}");
            let (_router, engine, instance) = a_machine(&case).await;
            let (status, output, errors) = in_guest(
                &engine,
                &case,
                &instance,
                &format!("{manager} install -y -q {name}\n"),
            );
            assert_eq!(
                status, 0,
                "case {case:?}: installing the NFS client must succeed, got {status} with \
                 {errors:?} and {output:?}"
            );
            for helper in MOUNT_HELPERS {
                let probe = format!("test -e {helper}\n");
                let (held, _, _) = in_guest(&engine, &case, &instance, &probe);
                assert_eq!(
                    held, 0,
                    "case {case:?}: expected the machine to hold {helper} after the install, \
                     got status {held}"
                );
            }
            // ... and the procedure's own either-or check, which is how it is written.
            let (either, _, _) = in_guest(
                &engine,
                &case,
                &instance,
                "test -e /sbin/mount.nfs4 || test -e /usr/sbin/mount.nfs4\n",
            );
            assert_eq!(
                either, 0,
                "case {case:?}: the documented check for the mount helper must pass"
            );
        }
    }
}

/// RULE: a package manager asked for a package the guest has none of installs nothing, exits
/// non-zero and writes its DIAGNOSTIC on standard error — so a script that sends standard output
/// to `/dev/null` and aborts under `set -e` still reports why it stopped.
#[tokio::test]
async fn an_unresolvable_package_is_reported_on_standard_error() {
    let case = "an argument naming no package";
    let (_router, engine, instance) = a_machine(case).await;

    // (case, the words after the manager, the status, the line standard error must carry)
    let rows: Vec<(&str, &str, i32, String)> = vec![
        (
            "a name this guest has no package for",
            "install -y -q no-such-package",
            1,
            "Error: Unable to find a match: no-such-package".to_string(),
        ),
        (
            "another such name, so the diagnostic names the argument",
            "install -y nfs-utils-not-really",
            1,
            "Error: Unable to find a match: nfs-utils-not-really".to_string(),
        ),
        (
            "an install naming no package at all",
            "install -y",
            1,
            "Error: Need to pass a list of pkgs to install".to_string(),
        ),
    ];

    for (row, words, expected, diagnostic) in rows {
        let script = format!("dnf {words} >/dev/null\n");
        let (status, output, errors) = in_guest(&engine, row, &instance, &script);
        assert_eq!(
            status, expected,
            "case {row:?}: expected {script:?} to exit {expected}, got {status} with {errors:?}"
        );
        assert!(
            errors.iter().any(|line| line == &diagnostic),
            "case {row:?}: expected standard error to carry {diagnostic:?}, got {errors:?} with \
             output {output:?}"
        );
        // The script sent standard output to the void, which is what makes the diagnostic the
        // whole of what a client has to go on.
        assert!(
            !output.iter().any(|line| line.contains("No package")),
            "case {row:?}: the redirected stream carries nothing, got {output:?}"
        );
    }
}

/// RULE: a path a mode change names is judged on whether the machine HOLDS it, so a directory
/// the machine has is a path that exists whether or not anything lies under it — while a path it
/// holds nothing at is the command's own failure, on standard error.
#[tokio::test]
async fn a_mode_change_judges_a_path_on_whether_the_machine_holds_it() {
    let case = "the mode-change table";
    let (_router, engine, instance) = a_machine(case).await;

    // (case, the script that stages the path and then changes its mode, the path, the status)
    let rows: Vec<(&str, String, &str, i32)> = vec![
        (
            "a directory the machine has and nothing lies under",
            "mkdir -p /mnt/empty-directory\nchmod 0777 /mnt/empty-directory\n".to_string(),
            "/mnt/empty-directory",
            0,
        ),
        (
            "a directory with a file under it",
            "mkdir -p /mnt/filled\nprintf held > /mnt/filled/note\nchmod 0777 /mnt/filled\n"
                .to_string(),
            "/mnt/filled",
            0,
        ),
        (
            "a file of the machine",
            "printf held > /var/tmp/noted\nchmod 0600 /var/tmp/noted\n".to_string(),
            "/var/tmp/noted",
            0,
        ),
        (
            "a path the machine holds nothing at",
            "chmod 0777 /mnt/never-made\n".to_string(),
            "/mnt/never-made",
            1,
        ),
    ];

    for (row, script, path, expected) in rows {
        let (status, _, errors) = in_guest(&engine, row, &instance, &script);
        assert_eq!(
            status, expected,
            "case {row:?}: expected the mode change on {path} to exit {expected}, got {status} \
             with {errors:?}"
        );
        if expected == 0 {
            assert!(
                errors.is_empty(),
                "case {row:?}: a change that happened says nothing, got {errors:?}"
            );
        } else {
            let diagnostic = format!("chmod: cannot access '{path}': No such file or directory");
            assert!(
                errors.iter().any(|line| line == &diagnostic),
                "case {row:?}: expected standard error to carry {diagnostic:?}, got {errors:?}"
            );
        }
    }
}
