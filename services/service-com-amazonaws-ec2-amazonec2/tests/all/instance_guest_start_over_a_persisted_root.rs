// SPDX-License-Identifier: CC0-1.0

//! What a guest holds — and which BOOT is serving it — after the instance it runs on has been
//! started again, driven over the wire the service actually speaks (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness) and the one seam a program of a guest runs
//! through ([`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`]), which is
//! what the agent inside a guest delivers a script to.
//!
//! RULE: `StartInstances` "starts an Amazon EBS-backed instance that you've previously
//! stopped", where "your root partition Amazon EBS volume remains and continues to persist
//! your data" while "stopping an instance does not preserve data stored in RAM"
//! (`smithy_query(query="operation",operation="StartInstances")`). A started instance is
//! therefore a NEW kernel boot over the root filesystem the earlier boots left behind, so
//! from inside the guest:
//!
//! * what an earlier boot wrote to that filesystem is still there, byte for byte;
//! * the identity the kernel publishes for the RUNNING boot
//!   (`/proc/sys/kernel/random/boot_id`) is minted per boot, so it differs from the identity
//!   the boot that initialised the filesystem published, and no two boots of one guest ever
//!   share one;
//! * the instant the serving boot began — what the guest's own clock reads, less how long it
//!   has been up (`/proc/uptime`) — is at or after the instant the initialising boot stamped
//!   on that filesystem.
//!
//! That is the whole observable difference between an instance that was prepared, stopped and
//! later started (an Auto Scaling warm pool's pre-initialised instance, among others) and a
//! cold launch, which serves the only boot it has ever had: on a cold launch the serving boot
//! IS the boot that stamped the filesystem, so the two identities are the same one.
//!
//! The rows differ along what the rule generalises over: the CADENCE of the program that
//! stamps the filesystem (a `#!` script, which cloud-init runs once per instance, and a
//! `#cloud-boothook`, which it runs on every boot), HOW the guest is restarted (not at all, a
//! stop followed by a start, two such cycles, a queued reboot) and therefore how many boots
//! the machine has had. No row is the specification.

use std::time::{Duration, Instant};

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, described_instance_state, elements};

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// Where the instance's own program stamps what it found when it initialised the machine's
/// storage: the instant its clock read and the identity of the boot that ran it.
const MARKER_PATH: &str = "/var/tmp/sim2real-root-initialised";

/// The path a Linux guest publishes the identity of the RUNNING boot at, which is what tells
/// one boot of a machine from another.
const BOOT_ID_PATH: &str = "/proc/sys/kernel/random/boot_id";

/// The path the kernel publishes how long THIS boot has been up at.
const UPTIME_PATH: &str = "/proc/uptime";

/// How long the waits below may go on before the test gives up — far above the spans the
/// conditions need on any host, so a slow machine does not fail a claim about a guest. Nothing
/// here sleeps for a transition or asserts on elapsed time: every wait looks again until the
/// condition it names holds.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often those waits look again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One ec2Query call through the shared harness.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside the engine and the image id.
fn emulator() -> (
    MultiServiceRouter,
    std::sync::Arc<engine::InMemoryEngine>,
    String,
) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// The CADENCE of the program an instance's user data gives its guest, which is what decides
/// whether a restarted guest stamps the filesystem again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cadence {
    /// A `#!` user-data script, which cloud-init runs once per instance.
    OncePerInstance,
    /// A `#cloud-boothook`, the script form cloud-init runs on every boot.
    EveryBoot,
}

/// How a row restarts the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restart {
    /// `StopInstances` and then `StartInstances`: the instance is started from `stopped`.
    StopStart,
    /// `RebootInstances`, which restarts the operating system rather than the instance.
    Reboot,
}

/// One row: the cadence of the stamping program and the restarts the row asks for.
struct Row {
    case: &'static str,
    cadence: Cadence,
    restarts: &'static [Restart],
}

/// The rows the rule is asserted over. See the suite docs for what they span.
const ROWS: &[Row] = &[
    Row {
        case: "a once-per-instance script and no restart at all",
        cadence: Cadence::OncePerInstance,
        restarts: &[],
    },
    Row {
        case: "a once-per-instance script and one stop/start cycle",
        cadence: Cadence::OncePerInstance,
        restarts: &[Restart::StopStart],
    },
    Row {
        case: "a once-per-instance script and two stop/start cycles",
        cadence: Cadence::OncePerInstance,
        restarts: &[Restart::StopStart, Restart::StopStart],
    },
    Row {
        case: "an every-boot boothook and one stop/start cycle",
        cadence: Cadence::EveryBoot,
        restarts: &[Restart::StopStart],
    },
    Row {
        case: "an every-boot boothook, a reboot and then a stop/start cycle",
        cadence: Cadence::EveryBoot,
        restarts: &[Restart::Reboot, Restart::StopStart],
    },
    Row {
        case: "an every-boot boothook and no restart at all",
        cadence: Cadence::EveryBoot,
        restarts: &[],
    },
];

/// The user data one row carries: the program that appends one stamp — the epoch its clock
/// read and the identity of the boot running it — to [`MARKER_PATH`], in the form whose
/// cadence the row names.
fn user_data(cadence: Cadence) -> String {
    let stamp = format!("echo \"$(date +%s) $(cat {BOOT_ID_PATH})\" >> {MARKER_PATH}\n");
    match cadence {
        Cadence::OncePerInstance => format!("#!/bin/sh\n{stamp}"),
        Cadence::EveryBoot => format!("#cloud-boothook\n#!/bin/sh\n{stamp}"),
    }
}

/// Launch one instance carrying `cadence`'s program as its user data ("user data must be
/// base64-encoded", which is the form the API carries it in), and answer its id.
async fn launch(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
    cadence: Cadence,
) -> String {
    let (status, body) = api(
        router,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p(
                "UserData",
                base64::engine::general_purpose::STANDARD.encode(user_data(cadence)),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    elements(&body, "instanceId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// How many boots the guest of `instance_id` has had, as the store that owns the instance
/// holds them, with every clock-owed move retired first — which is what a read over the wire
/// does too.
fn boot_count(engine: &engine::InMemoryEngine, instance_id: &str) -> usize {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    store.materialize_due_transitions();
    store
        .instances
        .get(instance_id)
        .map_or(0, |instance| instance.boots.len())
}

/// Look again until the guest of `instance_id` has had more than `before` boots — the
/// CONDITION, never a fixed wait — and answer how many it has had.
async fn until_a_boot_past(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    before: usize,
) -> usize {
    let deadline = Instant::now() + GENEROUS_DEADLINE;
    loop {
        let held = boot_count(engine, instance_id);
        if held > before {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the guest of {instance_id} to come up past boot {before}, \
             it has had {held}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until Amazon EC2 reports `instance_id` in `state`.
async fn until_reported(router: &MultiServiceRouter, case: &str, instance_id: &str, state: &str) {
    let deadline = Instant::now() + GENEROUS_DEADLINE;
    loop {
        let reported = described_instance_state(router, REGION, instance_id).await;
        if reported == state {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected Amazon EC2 to report {instance_id} {state:?}, last read \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Restart the guest of `instance_id` the way `how` says, and answer when it is serving a new
/// boot.
async fn restart(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    how: Restart,
) {
    let before = boot_count(engine, instance_id);
    match how {
        Restart::StopStart => {
            let (status, body) = api(router, "StopInstances", &[p("InstanceId.1", instance_id)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StopInstances must succeed, got {status}: {body}"
            );
            // A start is asked for of a STOPPED instance, so the stop has to have settled
            // first; the wait is for that state to be reported, not for a span to pass.
            until_reported(router, case, instance_id, "stopped").await;
            let (status, body) =
                api(router, "StartInstances", &[p("InstanceId.1", instance_id)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StartInstances must succeed, got {status}: {body}"
            );
        }
        Restart::Reboot => {
            let (status, body) =
                api(router, "RebootInstances", &[p("InstanceId.1", instance_id)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: RebootInstances must succeed, got {status}: {body}"
            );
        }
    }
    until_a_boot_past(engine, case, instance_id, before).await;
    assert_eq!(
        described_instance_state(router, REGION, instance_id).await,
        "running",
        "case {case:?}: a restarted instance is running again"
    );
}

/// Run `script` in the guest of `instance_id` and answer the lines it wrote, requiring that it
/// ran at all, that it succeeded and that it wrote nothing to its standard error.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    assert_eq!(
        run.status,
        0,
        "case {case:?}: expected the program to succeed, got status {} with errors {:?}",
        run.status,
        run.errors
    );
    assert!(
        run.errors.is_empty(),
        "case {case:?}: expected nothing on standard error, got {:?}",
        run.errors
    );
    run.output
}

/// One stamp the initialising program left on the machine's storage.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    /// The whole line, so a later read can be compared to an earlier one byte for byte.
    line: String,
    /// The epoch the machine's clock read when the stamp was written.
    epoch: i64,
    /// The identity of the boot that wrote it.
    boot_id: String,
}

/// The stamps [`MARKER_PATH`] holds in the guest of `instance_id`, oldest first — read with
/// the guest's own program, which is how a client reads a machine's storage.
fn stamps(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) -> Vec<Stamp> {
    in_guest(engine, case, instance_id, &format!("cat {MARKER_PATH}"))
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(
                fields.len(),
                2,
                "case {case:?}: expected one epoch and one boot identity per stamp, got {line:?}"
            );
            let epoch = fields[0].parse().unwrap_or_else(|_| {
                panic!("case {case:?}: expected the epoch the clock read, got {line:?}")
            });
            Stamp {
                line: line.trim().to_string(),
                epoch,
                boot_id: fields[1].to_string(),
            }
        })
        .collect()
}

/// What the guest reports about the boot SERVING it now.
#[derive(Debug)]
struct Serving {
    /// The identity the kernel published for this boot.
    boot_id: String,
    /// The instant this boot began, as the guest itself works it out: its clock's reading
    /// less how long it has been up.
    boot_epoch: i64,
    /// What its clock reads now.
    now: i64,
}

/// Ask the guest of `instance_id` which boot is serving it and when that boot began.
fn serving(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) -> Serving {
    let script = format!(
        "NOW=$(date +%s)\nUP=$(cut -d. -f1 {UPTIME_PATH})\necho bootid=$(cat {BOOT_ID_PATH})\n\
         echo bootepoch=$((NOW - UP))\necho now=$NOW"
    );
    let written = in_guest(engine, case, instance_id, &script);
    let field = |prefix: &str| -> String {
        written
            .iter()
            .find_map(|line| line.trim().strip_prefix(prefix))
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {prefix:?} line, got {written:?}")
            })
    };
    let number = |prefix: &str| -> i64 {
        let value = field(prefix);
        value.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected {prefix:?} to be epoch seconds, got {value:?}")
        })
    };
    Serving {
        boot_id: field("bootid="),
        boot_epoch: number("bootepoch="),
        now: number("now="),
    }
}

/// Whether `value` has the form of a UUID — five hyphen-separated groups of 8-4-4-4-12
/// hexadecimal digits — which is what a guest's boot identity is.
fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8usize, 4, 4, 4, 12])
            .all(|(group, width)| {
                group.len() == width && group.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
}

/// THE RULE: an instance that is started again serves a new boot over the root filesystem its
/// earlier boots wrote, and one that was never restarted serves the boot that wrote it.
#[tokio::test]
async fn a_started_instance_serves_a_new_boot_over_the_filesystem_an_earlier_one_wrote() {
    let (router, engine, image_id) = emulator();
    for row in ROWS {
        let case = row.case;
        let instance_id = launch(&router, case, &image_id, row.cadence).await;
        let boots = until_a_boot_past(&engine, case, &instance_id, 0).await;
        assert_eq!(
            boots, 1,
            "case {case:?}: a launched instance has booted once, got {boots}"
        );

        // What the boot that INITIALISED the machine's storage stamped on it, read while that
        // boot is still the one serving.
        let initialising = stamps(&engine, case, &instance_id);
        assert_eq!(
            initialising.len(),
            1,
            "case {case:?}: the initialising boot leaves one stamp, got {initialising:?}"
        );
        let initialised = initialising[0].clone();

        for how in row.restarts {
            restart(&router, &engine, case, &instance_id, *how).await;
        }

        // The root filesystem PERSISTED: the stamp the initialising boot wrote is still there,
        // byte for byte, whatever has happened to the instance since.
        let held = stamps(&engine, case, &instance_id);
        assert_eq!(
            held.first(),
            Some(&initialised),
            "case {case:?}: the initialising boot's stamp must still be on the machine's \
             storage, got {held:?}"
        );
        // A program cloud-init runs once per instance stamped the first boot alone; one it
        // runs on every boot stamped each boot the machine has had.
        let expected_stamps = match row.cadence {
            Cadence::OncePerInstance => 1,
            Cadence::EveryBoot => 1 + row.restarts.len(),
        };
        assert_eq!(
            held.len(),
            expected_stamps,
            "case {case:?}: expected {expected_stamps} stamp(s) after {} restart(s), got \
             {held:?}",
            row.restarts.len()
        );
        // The stamps are in the order the boots wrote them, so no later boot stamped an
        // instant before an earlier one's.
        for (index, stamp) in held.iter().enumerate() {
            assert!(
                index == 0 || held[index - 1].epoch <= stamp.epoch,
                "case {case:?}: stamp {index} was written no earlier than the one before it, \
                 got {held:?}"
            );
            assert!(
                is_uuid(&stamp.boot_id),
                "case {case:?}: stamp {index} carries the UUID identity of the boot that wrote \
                 it, got {:?}",
                stamp.boot_id
            );
            assert!(
                !held[..index]
                    .iter()
                    .any(|earlier| earlier.boot_id == stamp.boot_id),
                "case {case:?}: no two boots of one guest share an identity, got {held:?}"
            );
        }

        // ... and WHICH boot is serving now.
        let now_serving = serving(&engine, case, &instance_id);
        assert!(
            is_uuid(&now_serving.boot_id),
            "case {case:?}: the kernel publishes this boot's identity as a UUID, got \
             {now_serving:?}"
        );
        assert_eq!(
            now_serving.boot_id != initialised.boot_id,
            !row.restarts.is_empty(),
            "case {case:?}: expected serving a LATER boot == {}, got initialised in {:?} and \
             serving {now_serving:?}",
            !row.restarts.is_empty(),
            initialised.boot_id
        );
        assert!(
            initialised.epoch > 0 && initialised.epoch <= now_serving.now,
            "case {case:?}: the machine was initialised no later than the instant its clock \
             now reads, got {} against {now_serving:?}",
            initialised.epoch
        );
        if row.restarts.is_empty() {
            // Nothing restarted it, so the boot now serving is the one that initialised the
            // filesystem — a cold launch, which is what a prepared-and-started instance is
            // told apart from.
            assert_eq!(
                held.last().map(|stamp| stamp.boot_id.clone()),
                Some(now_serving.boot_id.clone()),
                "case {case:?}: an instance nothing restarted serves the boot that stamped its \
                 storage, got {held:?} and {now_serving:?}"
            );
        } else {
            // It was started again, so the filesystem was initialised BEFORE the boot now
            // serving began.
            assert!(
                initialised.epoch <= now_serving.boot_epoch,
                "case {case:?}: the filesystem was initialised no later than the start of the \
                 boot now serving, got {} against {now_serving:?}",
                initialised.epoch
            );
        }
        // An every-boot program ran in the boot that is serving, so the newest stamp is that
        // boot's own.
        if row.cadence == Cadence::EveryBoot {
            assert_eq!(
                held.last().map(|stamp| stamp.boot_id.clone()),
                Some(now_serving.boot_id.clone()),
                "case {case:?}: the boot now serving stamped the storage as it came up, got \
                 {held:?} and {now_serving:?}"
            );
        }
    }
}
