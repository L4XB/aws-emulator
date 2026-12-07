// SPDX-License-Identifier: CC0-1.0

//! What a client learns from a mount of this service's data plane: the DIAGNOSTIC a mount that
//! was not made writes, and the MOUNT TABLE the machine publishes for one that was.
//!
//! RULE under test (diagnostics): a program of a machine that could not do what it was asked
//! writes a diagnostic naming the failure on STANDARD ERROR and exits non-zero — "the standard
//! error … shall be used only for diagnostic messages" (POSIX.1 Shell & Utilities, STDERR) — so
//! a script that redirects standard output still surfaces why it stopped, and a client reading a
//! finished run's captured standard error learns which step failed. A mount that WAS made writes
//! nothing, on either stream.
//!
//! RULE under test (the table): "/proc/mounts … is a list of all filesystems currently mounted"
//! (`proc(5)`), with the detailed table beside it at `/proc/self/mountinfo`, so a program that
//! asks which filesystem a path is on reads the mount the command before it made — the source as
//! the command wrote it, the mount point, the filesystem's type and the options it was mounted
//! with — and reads nothing there once the filesystem has been taken away again.
//!
//! The rows span what the diagnostic rule generalises over: WHY the mount failed (a name nothing
//! publishes, an address nothing answers at, a path the file system does not export, a directory
//! the machine does not have, a target nothing is mounted at), which program was invoked (the
//! mount command, its unmount side, and the helper the kernel calls for the type), and the one
//! case that is no failure at all.
//!
//! Nothing here sleeps for a lifecycle span or asserts on elapsed time: the exports are read AT
//! an instant this suite names.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_ec2_amazonec2::state::guest_mounts::mount_programs;
use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;
use service_common::posix_shell_session::{
    layered, EnvironmentPrograms, OutputLimits, SessionConfig, ShellSession,
};
use service_common::posix_shell_volume::{
    ShellVolume, VolumeLimits, DETAILED_MOUNT_TABLE_PATH, MOUNT_TABLE_PATH,
};

use crate::harness::{Emulator, SubnetFacts};

/// The status a script ends on when every command of it did what it was asked.
const SUCCESS: i32 = 0;

/// The status `mount` and `umount` fail with: "32 mount failure" (`mount(8)` and `umount(8)`,
/// EXIT STATUS).
const MOUNT_FAILURE: i32 = 32;

/// The directory this suite mounts the file system at.
const MOUNT_POINT: &str = "/mnt/efs-diagnostics";

/// The options the documented Amazon EFS mount command carries.
const MOUNT_OPTIONS: &str =
    "nfsvers=4.1,rsize=1048576,wsize=1048576,hard,timeo=600,retrans=2,noresvport";

/// How much of one machine's own tree a case is given. Far above what a script writes.
const MACHINE_LIMITS: VolumeLimits = VolumeLimits {
    files: 64,
    bytes: 64 * 1024,
    path_bytes: 4096,
    directories: 64,
    device_lines: 0,
    device_line_bytes: 0,
};

/// What performing one script in a machine came to: the status, and each stream apart.
#[derive(Debug)]
struct GuestRun {
    status: i32,
    output: Vec<String>,
    errors: Vec<String>,
}

impl GuestRun {
    /// Whether some line of standard error is exactly `line`.
    fn reported(&self, line: &str) -> bool {
        self.errors.iter().any(|written| written == line)
    }

    /// Whether some line of standard output holds `fragment`.
    fn wrote_containing(&self, fragment: &str) -> bool {
        self.output.iter().any(|written| written.contains(fragment))
    }
}

/// Perform `script` in a machine standing in `zone` of `vpc_id`, with this service's exports
/// read AT `at`: a shell session over a tree of that machine's own, with the machine's own mount
/// reporters beside the NFS client this service hands the component that reaches into a machine.
fn run_in_guest(
    emulator: &Emulator,
    at: SystemTime,
    vpc_id: &str,
    zone: &str,
    script: &str,
) -> GuestRun {
    let programs: Box<dyn EnvironmentPrograms> = layered(
        mount_programs(),
        emulator.nfs_client_in_zone(at, Some(vpc_id), zone),
    );
    let mut session = ShellSession::in_volume(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 64,
                line_bytes: 4096,
            }),
            ..SessionConfig::default()
        },
        ShellVolume::new(MACHINE_LIMITS),
    )
    .with_environment_programs(programs);
    let mut status = session.run(script);
    if let Some(exited) = session.exit_status() {
        status = exited;
    }
    GuestRun {
        status,
        output: session.output().to_vec(),
        errors: session.errors().to_vec(),
    }
}

/// The DNS name Amazon EFS publishes for a FILE SYSTEM, from the documented form
/// `<file-system-id>.efs.<region>.amazonaws.com` (Amazon EFS User Guide, "Mounting file systems
/// using DNS names").
fn published_name(file_system_id: &str, region: &str) -> String {
    format!("{file_system_id}.efs.{region}.amazonaws.com")
}

/// One mount target of `file_system_id` in `subnet`, with the address the documented read
/// reports for it.
async fn serving_mount_target(
    emulator: &Emulator,
    file_system_id: &str,
    subnet: &SubnetFacts,
) -> String {
    let created = emulator
        .create_mount_target(json!({
            "FileSystemId": file_system_id,
            "SubnetId": subnet.subnet_id,
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateMountTarget in {} must be served, got {} {:?}",
        subnet.subnet_id, created.status, created.body
    );
    created.string("IpAddress")
}

/// RULE: a mount that was not made writes the diagnostic naming the failure on standard error
/// and exits non-zero; a mount that was made writes nothing on either stream.
#[tokio::test]
async fn a_mount_that_was_not_made_says_why_on_standard_error() {
    let emulator = Emulator::new();
    let region = emulator.region().to_string();
    let region = region.as_str();
    let subnet = emulator.account_subnet(0).await;
    let file_system = emulator.available_file_system("mount-diagnostics").await;
    let address = serving_mount_target(&emulator, &file_system, &subnet).await;
    let published = published_name(&file_system, region);
    // A file system of the same account with NO mount target: its published name names a server
    // nothing of this VPC answers as.
    let unserved = emulator
        .available_file_system("mount-diagnostics-unserved")
        .await;
    let serving_at = SystemTime::now() + state::CREATING_FOR + Duration::from_millis(1);

    // (case, the command, the status it ends on, the line standard error must carry)
    let rows: Vec<(&str, String, i32, String)> = vec![
        (
            "a name no mount target of this VPC publishes",
            format!("mount -t nfs4 -o {MOUNT_OPTIONS} {}:/ {MOUNT_POINT}", published_name(&unserved, region)),
            MOUNT_FAILURE,
            format!(
                "mount.nfs4: Failed to resolve server {}: Name or service not known",
                published_name(&unserved, region)
            ),
        ),
        (
            "a host name nothing of this service answers as",
            format!("mount -t nfs4 -o {MOUNT_OPTIONS} ec2.internal:/ {MOUNT_POINT}"),
            MOUNT_FAILURE,
            "mount.nfs4: Failed to resolve server ec2.internal: Name or service not known"
                .to_string(),
        ),
        (
            "an address nothing answers NFS at",
            format!("mount -t nfs4 -o {MOUNT_OPTIONS} 10.253.253.253:/ {MOUNT_POINT}"),
            MOUNT_FAILURE,
            "mount.nfs4: Connection timed out".to_string(),
        ),
        (
            "the same address with no filesystem type named, which the other helper serves",
            format!("mount -o {MOUNT_OPTIONS} 10.253.253.253:/ {MOUNT_POINT}"),
            MOUNT_FAILURE,
            "mount.nfs: Connection timed out".to_string(),
        ),
        (
            "a path the file system does not export",
            format!("mount -t nfs4 -o {MOUNT_OPTIONS} {address}:/no-such-export {MOUNT_POINT}"),
            MOUNT_FAILURE,
            format!(
                "mount.nfs4: mounting {address}:/no-such-export failed, reason given by server: \
                 No such file or directory"
            ),
        ),
        (
            "a mount point the machine does not have",
            format!("mount -t nfs4 -o {MOUNT_OPTIONS} {address}:/ /mnt/never-made"),
            MOUNT_FAILURE,
            "mount: /mnt/never-made: mount point does not exist.".to_string(),
        ),
        (
            "an unmount of a path nothing is mounted at",
            format!("umount {MOUNT_POINT}"),
            MOUNT_FAILURE,
            "umount: /mnt/efs-diagnostics: not mounted.".to_string(),
        ),
    ];

    for (case, command, expected, diagnostic) in rows {
        let run = run_in_guest(
            &emulator,
            serving_at,
            &subnet.vpc_id,
            &subnet.zone_name,
            &format!("mkdir -p {MOUNT_POINT}\n{command}\n"),
        );
        assert_eq!(
            run.status, expected,
            "case {case:?}: expected {command:?} to end {expected}, got {run:?}"
        );
        assert!(
            run.reported(&diagnostic),
            "case {case:?}: expected standard error to carry {diagnostic:?}, got {run:?}"
        );
    }

    // ... and the mount that WAS made says nothing at all.
    let made = run_in_guest(
        &emulator,
        serving_at,
        &subnet.vpc_id,
        &subnet.zone_name,
        &format!(
            "mkdir -p {MOUNT_POINT}\nmount -t nfs4 -o {MOUNT_OPTIONS} {published}:/ \
             {MOUNT_POINT}\numount {MOUNT_POINT}\n"
        ),
    );
    assert_eq!(
        made.status, SUCCESS,
        "mounting {published:?} from the zone of its mount target must succeed, got {made:?}"
    );
    assert!(
        made.errors.is_empty() && made.output.is_empty(),
        "a mount that was made and taken away writes nothing, got {made:?}"
    );
}

/// RULE: the machine publishes its mount table where the kernel publishes one, so a program
/// reads the filesystem a path is on out of the mount the command before it made — and reads
/// nothing there once that filesystem has been taken away.
#[tokio::test]
async fn the_mount_table_names_the_filesystem_the_command_mounted() {
    let emulator = Emulator::new();
    let region = emulator.region().to_string();
    let region = region.as_str();
    let subnet = emulator.account_subnet(0).await;
    let file_system = emulator.available_file_system("mount-table").await;
    serving_mount_target(&emulator, &file_system, &subnet).await;
    let published = published_name(&file_system, region);
    let serving_at = SystemTime::now() + state::CREATING_FOR + Duration::from_millis(1);

    let run = run_in_guest(
        &emulator,
        serving_at,
        &subnet.vpc_id,
        &subnet.zone_name,
        &format!(
            "set -e\n\
             mkdir -p {MOUNT_POINT}\n\
             mount -t nfs4 -o {MOUNT_OPTIONS} {published}:/ {MOUNT_POINT}\n\
             echo TABLE:$(cat {MOUNT_TABLE_PATH})\n\
             echo DETAILED:$(cat {DETAILED_MOUNT_TABLE_PATH})\n\
             umount {MOUNT_POINT}\n\
             echo AFTER:$(cat {MOUNT_TABLE_PATH})\n\
             echo DETAILED-AFTER:$(cat {DETAILED_MOUNT_TABLE_PATH})\n"
        ),
    );
    assert_eq!(
        run.status, SUCCESS,
        "the script that mounts and reads the table must succeed, got {run:?}"
    );

    // (case, the fragment a row of the table carries while the filesystem is mounted)
    let rows: Vec<(&str, String)> = vec![
        ("what was mounted", format!("{published}:/")),
        ("where it is mounted", MOUNT_POINT.to_string()),
        (
            "the type the filesystem is mounted as",
            state::NFS4_FILE_SYSTEM_TYPE.to_string(),
        ),
        (
            "the options the command named",
            MOUNT_OPTIONS.to_string(),
        ),
    ];
    for (case, fragment) in rows {
        let table = run
            .output
            .iter()
            .find(|line| line.starts_with("TABLE:"))
            .cloned()
            .unwrap_or_default();
        let detailed = run
            .output
            .iter()
            .find(|line| line.starts_with("DETAILED:"))
            .cloned()
            .unwrap_or_default();
        assert!(
            table.contains(&fragment) && detailed.contains(&fragment),
            "case {case:?}: expected both mount tables to carry {fragment:?}, got {run:?}"
        );
    }
    assert!(
        run.wrote_containing(" - nfs4 "),
        "the detailed table names the filesystem's type after the separator its rows carry, \
         got {run:?}"
    );
    assert!(
        run.output.iter().any(|line| line == "AFTER:"),
        "a table of a machine with nothing mounted holds no row, got {run:?}"
    );
    assert!(
        run.output.iter().any(|line| line == "DETAILED-AFTER:"),
        "nor does the detailed table, got {run:?}"
    );
}
