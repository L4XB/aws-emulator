// SPDX-License-Identifier: CC0-1.0

//! A shutdown the GUEST starts, driven over the wire the service actually speaks (`ec2Query`,
//! through the crate's shared [`super::ec2_query`] harness).
//!
//! RULE: when a program inside the machine takes the operating system down, the instance
//! follows its own `InstanceInitiatedShutdownBehavior` — "indicates whether an instance stops
//! or terminates when you initiate shutdown from the instance"
//! (`InstanceAttribute$InstanceInitiatedShutdownBehavior`, whose catalog is `stop | terminate`)
//! — so `terminate` settles the instance in `terminated` and `stop`, the default, settles it in
//! `stopped`; a program that restarts the machine instead leaves the instance where it is, and a
//! program that asks for nothing moves it nowhere. `DescribeInstances` reports that state, with
//! the `StateReason` of a shutdown that came from inside the machine
//! (`Client.InstanceInitiatedShutdown`) rather than the one an API call records.
//!
//! The rows differ along what the rule generalises over: WHICH of the machine's own surfaces
//! asked (each init-system program a distribution ships, the init control program's power verb,
//! a run level, and the kernel's magic SysRq trigger), the behaviour in force (absent, `stop`,
//! `terminate`), and the two negative controls — a restart, and a program that asks for nothing
//! at all — so no one row is the specification.

use std::time::Duration;

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, described_instance_state, element, member};

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// How long a wait below may go on for before the test gives up: far above every span this
/// store owes an instance or a guest on any host, so a slow host does not fail a claim about
/// where the instance settled.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The text every booted guest's console carries, whatever its program did: the init system's
/// own lines. Its presence is the CONDITION "this guest has booted and its program has run".
const INIT_SYSTEM_LINES: &str = "cloud-init[";

/// The `StateReason$Code` EC2 records for a shutdown that came from inside the machine:
/// "`Client.InstanceInitiatedShutdown`: The instance was shut down from the operating system of
/// the instance" (`smithy_query(query="doc",shape="StateReason",member="Message")`).
const INSTANCE_INITIATED: &str = "Client.InstanceInitiatedShutdown";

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

/// One emulator over its own engine, with one AMI of the calling account seeded, answered beside
/// the engine (a suite row reaches the store through it) and that image id.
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

/// Launch one instance whose user data is `program` and whose shutdown behaviour is `behavior`
/// (absent for a launch that names none), and answer its id.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    image_id: &str,
    behavior: Option<&str>,
    program: &str,
) -> String {
    let mut params = vec![
        p("ImageId", image_id),
        p("InstanceType", "t3.micro"),
        p("MinCount", "1"),
        p("MaxCount", "1"),
        p(
            "UserData",
            base64::engine::general_purpose::STANDARD.encode(program),
        ),
    ];
    if let Some(behavior) = behavior {
        params.push(p("InstanceInitiatedShutdownBehavior", behavior));
    }
    let (status, body) = api(router, "RunInstances", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// That instance's console text — empty for a guest that has written nothing.
async fn console(case: &str, router: &MultiServiceRouter, instance_id: &str) -> String {
    let (status, body) = api(
        router,
        "GetConsoleOutput",
        &[p("InstanceId", instance_id), p("Latest", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetConsoleOutput must succeed, got {status}: {body}"
    );
    let Some(encoded) = member(&body, "output") else {
        return String::new();
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: output must be base64 ({error})"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: the console text must be UTF-8: {error}"))
}

/// Wait until the guest of `instance_id` has BOOTED: looked for by asking again until its
/// console carries the init system's own lines, or [`GENEROUS_DEADLINE`] passes.
async fn wait_booted(case: &str, router: &MultiServiceRouter, instance_id: &str) {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        if console(case, router, instance_id)
            .await
            .contains(INIT_SYSTEM_LINES)
        {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never booted"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until `DescribeInstances` reports `instance_id` in `wanted`, answering the state it
/// settled in — or give up after [`GENEROUS_DEADLINE`], naming the state it was last seen in.
async fn wait_state(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
    wanted: &str,
) -> String {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let seen = described_instance_state(router, REGION, instance_id).await;
        if seen == wanted {
            return seen;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {instance_id} to reach {wanted:?}, last saw {seen:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `stateReason` code `DescribeInstances` reports for `instance_id`, or the empty string
/// when it reports none.
async fn state_reason_code(case: &str, router: &MultiServiceRouter, instance_id: &str) -> String {
    let (status, body) = api(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must succeed, got {status}: {body}"
    );
    let document = roxmltree::Document::parse(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: the body must be XML ({error}): {body}"));
    document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "stateReason")
        .and_then(|reason| {
            reason
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "code")
        })
        .and_then(|code| code.text())
        .unwrap_or_default()
        .to_string()
}

/// The user-data program one row gives its guest: the row's own halt, under the shell every
/// cloud-init script declares.
fn program(halt: &str) -> String {
    format!("#!/bin/sh\n{halt}\n")
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The `InstanceInitiatedShutdownBehavior` the launch names, or `None` for a launch that
    /// names none and so takes the documented default.
    behavior: Option<&'static str>,
    /// The command the guest's own program runs.
    halt: &'static str,
    /// The state the instance must settle in.
    settles_in: &'static str,
    /// Whether the move the row expects is a SHUTDOWN the guest started, which is what carries
    /// the instance-initiated `StateReason`.
    guest_initiated: bool,
}

/// RULE: a guest that takes its own machine down moves the instance to wherever its
/// `InstanceInitiatedShutdownBehavior` says, whichever of the machine's own surfaces asked.
#[tokio::test]
async fn a_guest_initiated_shutdown_follows_the_instances_shutdown_behavior() {
    let rows: [Row; 10] = [
        Row {
            case: "poweroff, with the default behaviour",
            behavior: None,
            halt: "poweroff",
            settles_in: "stopped",
            guest_initiated: true,
        },
        Row {
            case: "shutdown -h now, stopping",
            behavior: Some("stop"),
            halt: "shutdown -h now",
            settles_in: "stopped",
            guest_initiated: true,
        },
        Row {
            case: "poweroff, terminating",
            behavior: Some("terminate"),
            halt: "poweroff",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            case: "halt, terminating",
            behavior: Some("terminate"),
            halt: "halt",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            case: "shutdown -h now, terminating",
            behavior: Some("terminate"),
            halt: "shutdown -h now",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            case: "the init control program's power verb, terminating",
            behavior: Some("terminate"),
            halt: "systemctl poweroff",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            case: "the run level that halts the machine, terminating",
            behavior: Some("terminate"),
            halt: "init 0",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            case: "the kernel's magic SysRq power-off key, terminating",
            behavior: Some("terminate"),
            halt: "echo o > /proc/sysrq-trigger",
            settles_in: "terminated",
            guest_initiated: true,
        },
        Row {
            // A RESTART is not a shutdown: the operating system comes up again and the
            // instance stays where it is, whatever the shutdown behaviour says.
            case: "a guest that restarts instead of going down",
            behavior: Some("terminate"),
            halt: "reboot",
            settles_in: "running",
            guest_initiated: false,
        },
        Row {
            // The control: a program that asks the machine for nothing moves the instance
            // nowhere, so the rows above cannot be passing because every guest terminates.
            case: "a guest whose program asks for nothing",
            behavior: Some("terminate"),
            halt: "echo awake > /dev/console",
            settles_in: "running",
            guest_initiated: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, _engine, image_id) = emulator();
        let instance_id =
            launch(case, &router, &image_id, row.behavior, &program(row.halt)).await;
        // The guest has to be UP before its own program can ask for anything, so the wait is
        // for that condition and then for the state the row expects.
        wait_booted(case, &router, &instance_id).await;
        let settled = wait_state(case, &router, &instance_id, row.settles_in).await;
        assert_eq!(
            settled, row.settles_in,
            "case {case:?}: expected the instance to settle in {:?}, got {settled:?}",
            row.settles_in
        );
        let reason = state_reason_code(case, &router, &instance_id).await;
        if row.guest_initiated {
            assert_eq!(
                reason, INSTANCE_INITIATED,
                "case {case:?}: expected the state reason {INSTANCE_INITIATED:?} of a shutdown \
                 the guest started, got {reason:?}"
            );
        } else {
            assert_ne!(
                reason, INSTANCE_INITIATED,
                "case {case:?}: the instance went nowhere, so no guest-initiated shutdown may \
                 be reported for it, got {reason:?}"
            );
        }
    }
}

/// RULE, on the other surface a program reaches the guest through: a command DELIVERED to a
/// running guest takes the machine down exactly as the boot's own program does — the rule is
/// about the machine going down, not about which of its programs asked.
#[tokio::test]
async fn a_command_delivered_to_a_running_guest_takes_the_instance_down_too() {
    // (case, the behaviour the launch names, the command delivered, the state it settles in)
    let rows: [(&str, &str, &str, &str); 3] = [
        ("terminating, powered off", "terminate", "poweroff", "terminated"),
        (
            "terminating, through the kernel's trigger",
            "terminate",
            "echo o > /proc/sysrq-trigger",
            "terminated",
        ),
        ("stopping, halted", "stop", "sync; halt", "stopped"),
    ];
    for (case, behavior, delivered, settles_in) in rows {
        let (router, engine, image_id) = emulator();
        // A guest with nothing to run: the halt below is DELIVERED to it rather than carried
        // by its user data, which is the other way a program of the machine runs.
        let instance_id = launch(
            case,
            &router,
            &image_id,
            Some(behavior),
            &program("echo awake > /dev/console"),
        )
        .await;
        wait_booted(case, &router, &instance_id).await;
        let running = wait_state(case, &router, &instance_id, "running").await;
        assert_eq!(
            running, "running",
            "case {case:?}: the guest must be up before a command is delivered to it, got \
             {running:?}"
        );
        let run = {
            let store = engine.state::<Ec2State>();
            let mut guard = store.lock();
            guard.run_in_instance_guest(&instance_id, &[delivered.to_string()])
        };
        let run = run.unwrap_or_else(|| {
            panic!("case {case:?}: the running guest of {instance_id} must perform a command")
        });
        assert_eq!(
            run.status, 0,
            "case {case:?}: expected the delivered halt to succeed, got {run:?}"
        );
        let settled = wait_state(case, &router, &instance_id, settles_in).await;
        assert_eq!(
            settled, settles_in,
            "case {case:?}: expected the instance to settle in {settles_in:?}, got {settled:?}"
        );
        let reason = state_reason_code(case, &router, &instance_id).await;
        assert_eq!(
            reason, INSTANCE_INITIATED,
            "case {case:?}: expected the state reason {INSTANCE_INITIATED:?}, got {reason:?}"
        );
    }
}
