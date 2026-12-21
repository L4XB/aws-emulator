// SPDX-License-Identifier: CC0-1.0

//! What the init system's control program WRITES, and what an ENABLED unit then reads as, in an
//! instance's own guest.
//!
//! RULE under test (the quiet option): `systemctl --quiet` (and its short spelling `-q`)
//! suppresses the control program's own output, so what it answers about a unit is carried by
//! its EXIT STATUS alone — which is what a script that asks about a unit and writes its own
//! answer relies on (`systemctl is-active --quiet <unit> && echo active`): the caller parsing
//! the standard output of such a script reads only the line the script wrote.
//!
//! RULE under test (a started unit): a unit of the machine is ACTIVE once something started
//! it — the init system's control program with `start`, the `--now` that asks an `enable` to
//! start it in the same breath, or the agent's own installer — and `enable` alone "does not
//! implicitly start the unit" (systemd's own documentation of the verb), so a unit the machine
//! installed and only enabled is not running. A unit nothing installed is one the init system
//! has no file for.
//!
//! The rows span what the rules generalise over: which spelling of the option the invocation
//! carries, which verb it is asked of, which unit it is asked about, and which documented form
//! installed and started that unit.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::element;
use super::instance_metric_publication::{ec2_ok, emulator, p};

/// The instance type every case launches.
const INSTANCE_TYPE: &str = "t3.micro";

/// The agent whose unit the readiness gate in front of an EC2 deployment asks about.
const CODEDEPLOY_AGENT: &str = "codedeploy-agent";

/// Another agent of the same catalog, so neither rule is about one unit.
const SSM_AGENT: &str = "amazon-ssm-agent";

/// The status the init system's control program exits with for a unit that is not running
/// (`systemctl is-active`, which "exit[s] with a non-zero status" for one).
const UNIT_INACTIVE: i32 = 3;

/// How long the polls below keep asking before giving up: far above the span the move they wait
/// for is owed in, so a loaded host is not what decides a case.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How often they look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Launch one instance carrying `user_data` and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str, user_data: &str) -> String {
    let encoded = ::aws_smithy_types::base64::encode(user_data);
    let body = ec2_ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", "ami-0123456789abcdef0"),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("UserData", &encoded),
        ],
    )
    .await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Look again until the guest of `instance_id` has run its own boot program.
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

/// Run `script` in that instance's guest and answer the status it ended on with its standard
/// output.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> (i32, Vec<String>) {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    (run.status, run.output)
}

/// One instance whose boot program is `user_data` and whose guest has run it.
async fn a_machine(
    case: &str,
    user_data: &str,
) -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = emulator();
    let instance = launch(&router, case, user_data).await;
    until_the_guest_is_up(&engine, case, &instance).await;
    (router, engine, instance)
}

/// RULE: see the module docs — a quiet invocation writes nothing and answers with its status.
#[tokio::test]
async fn a_quiet_invocation_of_the_control_program_writes_nothing() {
    let user_data = format!(
        "#!/bin/bash\ndnf install -y {CODEDEPLOY_AGENT}\nsystemctl enable --now \
         {CODEDEPLOY_AGENT}\n"
    );
    let case = "the quiet option";
    let (_router, engine, instance) = a_machine(case, &user_data).await;

    // Rows differ along the spelling of the option, the verb it is asked of, the unit it is
    // asked about, and where the option sits on the command line. The expectation is the
    // status alone: a quiet invocation writes NOTHING.
    let rows: &[(&str, String, i32)] = &[
        (
            "is-active of a running unit, long spelling",
            format!("systemctl is-active --quiet {CODEDEPLOY_AGENT}"),
            0,
        ),
        (
            "is-active of a running unit, short spelling",
            format!("systemctl is-active -q {CODEDEPLOY_AGENT}"),
            0,
        ),
        (
            "is-active of a running unit, the option before the verb",
            format!("systemctl --quiet is-active {CODEDEPLOY_AGENT}"),
            0,
        ),
        (
            "is-active of a unit the machine never installed",
            format!("systemctl is-active --quiet {SSM_AGENT}"),
            UNIT_INACTIVE,
        ),
        (
            "is-enabled of an enabled unit",
            format!("systemctl is-enabled --quiet {CODEDEPLOY_AGENT}"),
            0,
        ),
    ];
    for (row, command, expected) in rows {
        let (status, output) = in_guest(&engine, row, &instance, &format!("{command}\n"));
        assert_eq!(
            status, *expected,
            "case {row:?}: expected the status the init system answers, got {status} with \
             {output:?}"
        );
        assert!(
            output.is_empty(),
            "case {row:?}: expected a quiet invocation to write nothing, got {output:?}"
        );
    }

    // Which is the whole point of the option: the script's own answer is the only line a
    // caller reading its standard output finds.
    let (status, output) = in_guest(
        &engine,
        case,
        &instance,
        &format!("systemctl is-active --quiet {CODEDEPLOY_AGENT} && echo active\n"),
    );
    assert_eq!(
        (status, output.as_slice()),
        (0, ["active".to_string()].as_slice()),
        "case {case:?}: expected the script's own line alone, got {status} with {output:?}"
    );
    // The same invocation WITHOUT the option writes the unit's state, which is what the option
    // suppresses.
    let (_, loud) = in_guest(
        &engine,
        case,
        &instance,
        &format!("systemctl is-active {CODEDEPLOY_AGENT}\n"),
    );
    assert_eq!(
        loud,
        ["active".to_string()],
        "case {case:?}: expected the state on standard output without the option, got {loud:?}"
    );
}

/// RULE: the agent installers AWS publishes are objects of its OWN public buckets rather than
/// of this account's store, so a fetch of one is answered by the artifact that address serves
/// whichever documented transfer program asked for it — and running that artifact installs the
/// agent and starts its unit.
#[tokio::test]
async fn the_published_installer_is_fetched_by_the_programs_its_procedure_names() {
    // Rows differ along the documented program and address spelling the procedure fetches the
    // installer with: the object command of the AWS CLI over the bucket's `s3://` address, the
    // downloader over its HTTPS address, and the transfer program saving it under a path of
    // its own.
    let rows: &[(&str, String)] = &[
        (
            "the AWS CLI's object copy over the bucket's s3 address",
            "#!/bin/bash\naws s3 cp s3://aws-codedeploy-us-west-2/latest/install /tmp/install \
             --region us-west-2\nchmod +x /tmp/install\n/tmp/install auto\n"
                .to_string(),
        ),
        (
            "the downloader over the bucket's HTTPS address",
            "#!/bin/bash\nwget \
             https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install\n\
             chmod +x ./install\n./install auto\n"
                .to_string(),
        ),
        (
            "the transfer program, saved under a path of its own",
            "#!/bin/bash\ncurl -o /tmp/install \
             https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install\n\
             chmod +x /tmp/install\n/tmp/install auto\n"
                .to_string(),
        ),
    ];
    for (case, user_data) in rows {
        let (_router, engine, instance) = a_machine(case, user_data).await;
        let (status, output) = in_guest(
            &engine,
            case,
            &instance,
            &format!("systemctl is-active {CODEDEPLOY_AGENT}\n"),
        );
        assert_eq!(
            (status, output.as_slice()),
            (0, ["active".to_string()].as_slice()),
            "case {case:?}: expected the installer to have installed and started the agent, got \
             {status} with {output:?}"
        );
    }
}

/// RULE: see the module docs — a unit a boot program installed and STARTED is active,
/// whichever documented form installed and started it, and one nothing started is not.
#[tokio::test]
async fn a_unit_the_guest_installed_and_started_reads_active() {
    // Rows differ along the documented form the boot program installs the unit with and the
    // form it starts it with, and along the unit it is asked about.
    let rows: &[(&str, String, &str, i32, &[&str])] = &[
        (
            "the package manager and an enable --now",
            format!(
                "#!/bin/bash\ndnf install -y {CODEDEPLOY_AGENT}\nsystemctl enable --now \
                 {CODEDEPLOY_AGENT}\n"
            ),
            CODEDEPLOY_AGENT,
            0,
            &["active"],
        ),
        (
            "the package manager and a start of its own",
            format!(
                "#!/bin/bash\nyum install -y {CODEDEPLOY_AGENT}\nsystemctl start \
                 {CODEDEPLOY_AGENT}\n"
            ),
            CODEDEPLOY_AGENT,
            0,
            &["active"],
        ),
        (
            "another agent of the catalog, started the same way",
            format!("#!/bin/bash\ndnf install -y {SSM_AGENT}\nsystemctl start {SSM_AGENT}\n"),
            SSM_AGENT,
            0,
            &["active"],
        ),
        (
            // systemd's `enable` "does not implicitly start the unit", which is what
            // `--now` is for: the unit is enabled for the next boot and not running now.
            "a unit the machine installed and only ENABLED",
            format!(
                "#!/bin/bash\ndnf install -y {CODEDEPLOY_AGENT}\nsystemctl enable \
                 {CODEDEPLOY_AGENT}\n"
            ),
            CODEDEPLOY_AGENT,
            UNIT_INACTIVE,
            &["inactive"],
        ),
        (
            "a unit the machine installed, started and then STOPPED",
            format!(
                "#!/bin/bash\ndnf install -y {CODEDEPLOY_AGENT}\nsystemctl start \
                 {CODEDEPLOY_AGENT}\nsystemctl stop {CODEDEPLOY_AGENT}\n"
            ),
            CODEDEPLOY_AGENT,
            UNIT_INACTIVE,
            &["inactive"],
        ),
        (
            "a unit the machine installed and nothing started",
            format!("#!/bin/bash\ndnf install -y {CODEDEPLOY_AGENT}\n"),
            CODEDEPLOY_AGENT,
            UNIT_INACTIVE,
            &["inactive"],
        ),
        (
            "a unit the machine never installed",
            "#!/bin/bash\necho nothing installed > /tmp/boot\n".to_string(),
            CODEDEPLOY_AGENT,
            UNIT_INACTIVE,
            &["inactive"],
        ),
    ];

    for (case, user_data, unit, expected_status, expected_output) in rows {
        let (_router, engine, instance) = a_machine(case, user_data).await;
        let (status, output) = in_guest(
            &engine,
            case,
            &instance,
            &format!("systemctl is-active {unit}\n"),
        );
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected the status the init system answers for {unit}, got {status} \
             with {output:?}"
        );
        assert_eq!(
            output, *expected_output,
            "case {case:?}: expected {expected_output:?} for {unit}, got {output:?}"
        );
    }
}
