// SPDX-License-Identifier: CC0-1.0

//! What an I/O BENCHMARK inside an instance's guest reports for a volume attached to it, driven
//! over the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness — and observed where a client observes anything a guest wrote:
//! that instance's CONSOLE ("the instance console output displays the exact console output that
//! would normally be displayed on a physical monitor attached to a computer",
//! `GetConsoleOutput`).
//!
//! The rule under test: **the I/O rate a benchmark inside the guest reports for a device is the
//! IOPS the volume behind it PROVISIONS, bounded by the IOPS the instance type's own EBS
//! attachment can reach** — provisioning IOPS on a volume means a workload inside the instance
//! gets them, and a volume cannot deliver through an attachment more than that attachment
//! carries. The benchmark is the program the distribution's repositories provide, which the
//! guest's own package manager installs first.
//!
//! The rows differ along what the rule generalises over: the volume type, whether its IOPS were
//! provisioned by the request or derived from its size, whether the volume's own rate or the
//! instance's attachment ceiling is the smaller of the two, and whether the job writes its report
//! to a file or to its standard output — so no row is the specification. The ceiling itself is
//! read off `DescribeInstanceTypes` rather than written here, so the rule is checked against the
//! figure the service publishes for the type.

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, member};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The instance type the rows launch: a Nitro type whose published EBS attachment reaches fewer
/// IOPS than the widest volume a row provisions, which is what makes the ceiling observable.
const INSTANCE_TYPE: &str = "m5.large";

/// The name the guest's kernel gives the machine's ROOT device on a type of this family, which
/// is the one device every boot of it has.
const ROOT_NODE: &str = "nvme0n1";

/// The `Volume$State` a volume the clock has finished creating reports, and the
/// `VolumeAttachment$State` an attachment it has finished bringing up reports — the two moves
/// this suite waits out before the guest can reach the device.
const VOLUME_AVAILABLE: &str = "available";
const ATTACHMENT_ATTACHED: &str = "attached";

/// The marker the guest writes one measurement under, so what the benchmark reported is read off
/// the console without reading the lines the kernel and the init system wrote around it.
const MEASURED_MARKER: &str = "GUEST-MEASURED";

/// What the benchmark's own report writes a rate under, which is what the guest's program selects
/// out of it.
const RATE_PREFIX: &str = "IOPS=";

/// One row: the volume a case attaches and the rate its provisioning asks for.
struct Row {
    case: &'static str,
    /// `Volume$VolumeType`.
    volume_type: &'static str,
    /// Its size in GiB.
    size: i64,
    /// The `Iops` the request provisions, for a type that takes one.
    iops: Option<i64>,
    /// The device the attachment asks for, and the name the guest's kernel then gives it.
    device: &'static str,
    node: &'static str,
}

/// The program the launch carries as its user data: it installs the benchmark with the machine's
/// own package manager and then measures every device the row attached, writing one line per
/// device.
///
/// Written as a cloud-config `bootcmd`, so EVERY boot of the guest runs it: that is what makes
/// the devices of a machine that has just had volumes attached measurable.
fn measuring_program(nodes: &[&str]) -> String {
    let mut program = String::from(
        "#cloud-config\n\
         bootcmd:\n\
         \x20 - |\n\
         \x20   set -eu\n\
         \x20   dnf -y install fio > /dev/null\n",
    );
    for (index, node) in nodes.iter().enumerate() {
        // Where the report goes is the job's own choice: half the rows ask the benchmark to
        // write it to a FILE and the rest collect its standard output, and the rate the guest
        // reads out of it is the same either way.
        let written = if index % 2 == 0 {
            format!("--output=/tmp/{node}.report")
        } else {
            String::new()
        };
        let collected = if index % 2 == 0 {
            String::new()
        } else {
            format!("> /tmp/{node}.report")
        };
        // A device the machine has not got yet — the boot before the volumes were attached — is
        // a question rather than a failure of the program.
        program.push_str(&format!(
            "\x20   if test -e /dev/{node}; then fio --name=measure --filename=/dev/{node} \
             --rw=randread --bs=4k --iodepth=32 --ioengine=libaio --direct=1 --runtime=1 \
             --time_based --group_reporting {written} {collected}; RATE=$(grep -o \
             '{RATE_PREFIX}[0-9]*' /tmp/{node}.report | head -n 1); echo \"{MEASURED_MARKER} \
             {node} $RATE\" > /dev/console; fi\n"
        ));
    }
    program
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside its image id.
fn emulator() -> (MultiServiceRouter, String) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "guest-volume-benchmark".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, image_id)
}

/// One `action` call that must be served, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert!(
        status == 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The IOPS `DescribeInstanceTypes` publishes as the most [`INSTANCE_TYPE`]'s EBS attachment can
/// reach, read off the service rather than written here.
async fn attachment_ceiling(router: &MultiServiceRouter, case: &str) -> i64 {
    let body = ok(
        router,
        case,
        "DescribeInstanceTypes",
        &[p("InstanceType.1", INSTANCE_TYPE)],
    )
    .await;
    element(&body, "maximumIops")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the type must publish its attachment's IOPS: {body}")
        })
}

/// The `Iops` `DescribeVolumes` reports for `volume_id`, which is what the volume PROVISIONS.
async fn provisioned_iops(router: &MultiServiceRouter, case: &str, volume_id: &str) -> i64 {
    let body = ok(
        router,
        case,
        "DescribeVolumes",
        &[p("VolumeId.1", volume_id)],
    )
    .await;
    element(&body, "iops")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the volume must report its IOPS: {body}"))
}

/// Create the volume `row` describes and attach it to `instance_id`, answering its id.
///
/// Both of the clock-owed moves — the volume's `creating` -> `available` and the attachment's
/// `attaching` -> `attached` — are waited for by LOOKING AGAIN until the control plane reports
/// them, since a device the guest can see is one whose attachment has arrived; nothing here
/// depends on how fast the host runs.
async fn attached_volume(router: &MultiServiceRouter, row: &Row, instance_id: &str) -> String {
    let case = row.case;
    let mut params = vec![
        p("AvailabilityZone", zone_name(0)),
        p("Size", row.size.to_string()),
        p("VolumeType", row.volume_type),
    ];
    if let Some(iops) = row.iops {
        params.push(p("Iops", iops.to_string()));
    }
    let body = ok(router, case, "CreateVolume", &params).await;
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume must report a volume: {body}"));
    await_volume_element(router, case, &volume_id, "status", VOLUME_AVAILABLE).await;
    ok(
        router,
        case,
        "AttachVolume",
        &[
            p("VolumeId", &volume_id),
            p("InstanceId", instance_id),
            p("Device", row.device),
        ],
    )
    .await;
    await_volume_element(router, case, &volume_id, "status", ATTACHMENT_ATTACHED).await;
    volume_id
}

/// Wait until the describe of `volume_id` carries `value` under the element `name`.
///
/// The move is work the CLOCK owes the volume, so the describe is read AGAIN in a loop until it
/// reports it or a generous deadline passes.
async fn await_volume_element(
    router: &MultiServiceRouter,
    case: &str,
    volume_id: &str,
    name: &str,
    value: &str,
) {
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 120;
    loop {
        let body = ok(
            router,
            case,
            "DescribeVolumes",
            &[p("VolumeId.1", volume_id)],
        )
        .await;
        if elements(&body, name).iter().any(|held| held == value) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: {volume_id} must report {name} {value}, got {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// One instance's console as text — empty for an instance whose guest has written none yet.
async fn console(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ok(
        router,
        case,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// Wait until the guest has written a measurement for every one of `nodes`, and answer what it
/// reported for each of them.
///
/// A boot is work the CLOCK owes the instance, so the console is looked at AGAIN in a loop until
/// the guest's own lines are on it or a generous deadline passes — nothing here depends on how
/// fast the host runs.
async fn measurements(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    nodes: &[&str],
) -> Vec<(String, i64)> {
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 120;
    loop {
        let text = console(router, case, instance_id).await;
        let reported: Vec<(String, i64)> = text
            .lines()
            .filter_map(|line| line.trim().strip_prefix(&format!("{MEASURED_MARKER} ")))
            .filter_map(|reported| {
                let (node, rate) = reported.split_once(' ')?;
                let rate = rate.trim().strip_prefix(RATE_PREFIX)?;
                Some((node.to_string(), rate.trim().parse::<i64>().ok()?))
            })
            .collect();
        if nodes
            .iter()
            .all(|node| reported.iter().any(|(named, _)| named == node))
        {
            return reported;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} must measure {nodes:?}, got {text:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// THE RULE, over the table.
#[tokio::test]
async fn a_benchmark_in_the_guest_reports_what_the_volume_provisions() {
    let rows = [
        Row {
            case: "a gp3 volume at the default its type provisions",
            volume_type: "gp3",
            size: 4,
            iops: None,
            device: "/dev/sdf",
            node: "nvme1n1",
        },
        Row {
            case: "a gp3 volume whose request provisioned more",
            volume_type: "gp3",
            size: 64,
            iops: Some(8_000),
            device: "/dev/sdg",
            node: "nvme2n1",
        },
        Row {
            // The volume provisions more than the attachment carries, so what reaches the guest
            // is the attachment's own ceiling. Its size is what those IOPS need: an io2 volume
            // carries at most 1,000 IOPS per GiB.
            case: "an io2 volume provisioning more than the attachment carries",
            volume_type: "io2",
            size: 100,
            iops: Some(100_000),
            device: "/dev/sdh",
            node: "nvme3n1",
        },
        Row {
            case: "an io1 volume provisioning less than it",
            volume_type: "io1",
            size: 32,
            iops: Some(1_500),
            device: "/dev/sdi",
            node: "nvme4n1",
        },
        Row {
            // A type whose IOPS are a BASELINE derived from the volume's size rather than a
            // number the request provisioned.
            case: "a gp2 volume whose rate follows from its size",
            volume_type: "gp2",
            size: 200,
            iops: None,
            device: "/dev/sdj",
            node: "nvme5n1",
        },
    ];
    let case = "a guest measuring every volume attached to it";
    let (router, image_id) = emulator();
    let nodes: Vec<&str> = rows.iter().map(|row| row.node).collect();
    // The machine's ROOT device is measured too, which is what the FIRST boot — the one before
    // anything else is attached — reports.
    let mut measured: Vec<&str> = vec![ROOT_NODE];
    measured.extend_from_slice(&nodes);
    let body = ok(
        &router,
        case,
        "RunInstances",
        &[
            p("ImageId", &image_id),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(measuring_program(&measured)),
            ),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"));
    // The first boot happens before anything is attached, so the machine has to be up before a
    // volume can be attached to it at all.
    let _ = measurements(&router, case, &instance_id, &[ROOT_NODE]).await;

    let ceiling = attachment_ceiling(&router, case).await;
    let mut expected: Vec<(String, i64)> = Vec::new();
    for row in &rows {
        let volume_id = attached_volume(&router, row, &instance_id).await;
        let provisioned = provisioned_iops(&router, row.case, &volume_id).await;
        expected.push((row.node.to_string(), provisioned.min(ceiling)));
    }

    // The guest measures its devices again when its operating system comes up again, which is
    // where the volumes attached since the first boot are measurable.
    ok(
        &router,
        case,
        "RebootInstances",
        &[p("InstanceId.1", &instance_id)],
    )
    .await;
    let reported = measurements(&router, case, &instance_id, &measured).await;
    for (row, (node, rate)) in rows.iter().zip(expected.iter()) {
        let measured = reported
            .iter()
            .filter(|(named, _)| named == node)
            .map(|(_, measured)| *measured)
            .next_back();
        assert!(
            measured == Some(*rate),
            "case {:?}: the benchmark must report {rate} IOPS for {node}, got {measured:?}",
            row.case
        );
    }
}

/// RULE: the benchmark is a program of the guest only once the machine's own package manager has
/// INSTALLED the package that ships it — a guest that never installed it answers the way a shell
/// answers for a utility the machine has not got.
#[tokio::test]
async fn the_benchmark_is_a_program_of_the_guest_only_once_it_is_installed() {
    let case = "a guest that never installed the benchmark";
    let (router, image_id) = emulator();
    let program = format!(
        "#cloud-config\n\
         bootcmd:\n\
         \x20 - |\n\
         \x20   set -u\n\
         \x20   fio --name=measure --filename=/dev/nvme0n1 --rw=read > /dev/console 2>&1 || \
         echo {MEASURED_MARKER}-ABSENT > /dev/console\n"
    );
    let body = ok(
        &router,
        case,
        "RunInstances",
        &[
            p("ImageId", &image_id),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(&program),
            ),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"));
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 120;
    loop {
        let text = console(&router, case, &instance_id).await;
        if text.contains(&format!("{MEASURED_MARKER}-ABSENT")) {
            assert!(
                !text.contains(RATE_PREFIX),
                "case {case:?}: a guest with no benchmark installed must report no rate, got \
                 {text:?}"
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest must report that it has no such program, got {text:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}
