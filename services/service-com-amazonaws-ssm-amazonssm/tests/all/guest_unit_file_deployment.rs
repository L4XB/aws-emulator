// SPDX-License-Identifier: CC0-1.0

//! DEPLOYING a workload into a managed node's guest with Run Command: the script writes the
//! workload's own unit files, makes the init system read them, starts the units, and probes
//! what they left listening over the machine's own loopback interface.
//!
//! RULE under test: an invocation is the document's script performed in the node's guest, and
//! the init system of that guest knows the units its UNIT FILES declare — so a script that
//! writes a unit file, reloads the init system and starts the unit leaves that unit's own
//! command running, `systemctl is-active` reports it active, and the machine answers on the
//! port the command serves on, which the script reads back with the guest's own HTTP client.
//! What the script reports is therefore observable to the client that sent it, in the
//! invocation's `StandardOutputContent`.
//!
//! This is the half of a deployment a client cannot do any other way: a workload that is not
//! one of the distribution's packaged servers is deployed exactly like this, so a node whose
//! init system knew only the packaged units would report every such deployment as a unit it
//! has no file for and nothing the workload serves could be reached — which is what a load
//! balancer in front of such an instance reads next
//! (`service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10`'s
//! `tests/all/instance_target_health_check_port.rs` asserts what a target-health verdict is
//! decided by).
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the instance launched over EC2's
//! `ec2Query` wire and its role and instance profile created over IAM's `awsQuery` wire.
//! Nothing is seeded: the node is the managed node the launched instance became.
//!
//! The rows span what the rule generalises over: HOW the script reaches the guest (the
//! document's `commands` directly, and the two-command form that decodes the script onto the
//! machine and runs it with the guest's shell), which ports its units serve on, and where each
//! unit's command serves from (its own option, and the unit's `WorkingDirectory=`).

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The path each unit's own server serves the health document at, and the document itself.
const HEALTH_PATH: &str = "/health";
const HEALTH_DOCUMENT: &str = "ok";

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Send `commands` to `instance`'s guest and answer the invocation the node finished with.
async fn ran(emulator: &Emulator, case: &str, instance: &str, commands: &[&str]) -> Value {
    let command_id = send(emulator, case, instance, commands).await;
    finish_due(emulator, &command_id);
    finished(emulator, case, &command_id, instance).await
}

/// The unit file text that deploys one workload: a server of the guest's own, serving
/// `document_root` on `port` — with the directory named by the unit itself for
/// `in_working_directory`, which is the other documented way of saying it.
fn unit_file(name: &str, port: i32, document_root: &str, in_working_directory: bool) -> String {
    let (working, directory) = if in_working_directory {
        (format!("WorkingDirectory={document_root}\n"), String::new())
    } else {
        (String::new(), format!(" --directory {document_root}"))
    };
    format!(
        "[Unit]\n\
         Description=the {name} health endpoint\n\
         After=network.target\n\
         [Service]\n\
         {working}\
         ExecStart=/usr/bin/python3 -m http.server {port}{directory}\n\
         Restart=always\n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

/// One unit of a row's deployment: the name it is deployed under, the port it serves on, the
/// directory it serves and which way the unit names that directory.
struct Unit {
    name: &'static str,
    port: i32,
    document_root: &'static str,
    in_working_directory: bool,
}

/// The whole script that deploys `units` and reports what the machine then is: the shape a
/// client's deployment script has — write the documents, write the unit files, reload the init
/// system, start the units, wait for the endpoint to answer, then report.
fn deploy_script(units: &[Unit]) -> String {
    let mut lines: Vec<String> = vec!["set -e".to_string()];
    for unit in units {
        lines.push(format!("mkdir -p {}", unit.document_root));
        lines.push(format!(
            "echo {HEALTH_DOCUMENT} > {}{HEALTH_PATH}",
            unit.document_root
        ));
        lines.push(format!(
            "cat > /etc/systemd/system/{}.service <<'UNIT'",
            unit.name
        ));
        lines.extend(
            unit_file(
                unit.name,
                unit.port,
                unit.document_root,
                unit.in_working_directory,
            )
            .lines()
            .map(str::to_string),
        );
        lines.push("UNIT".to_string());
    }
    lines.push("systemctl daemon-reload".to_string());
    for unit in units {
        lines.push(format!("systemctl enable --now {}", unit.name));
    }
    // The readiness wait a deployment script makes before it reports: it looks again until the
    // endpoint answers, so a machine whose unit really came up reports on its first look.
    for unit in units {
        lines.push("for attempt in 1 2 3".to_string());
        lines.push("do".to_string());
        lines.push(format!(
            "if [ \"$(curl -s -o /dev/null -w '%{{http_code}}' \
             http://127.0.0.1:{}{HEALTH_PATH})\" = \"200\" ]",
            unit.port
        ));
        lines.push("then".to_string());
        lines.push("break".to_string());
        lines.push("fi".to_string());
        lines.push("sleep 5".to_string());
        lines.push("done".to_string());
    }
    for unit in units {
        lines.push(format!(
            "echo UNIT-{}=$(systemctl is-active {})",
            unit.name.to_ascii_uppercase(),
            unit.name
        ));
        lines.push(format!(
            "echo LOCAL-{}=$(curl -s -o /dev/null -w '%{{http_code}}' \
             http://127.0.0.1:{}{HEALTH_PATH})",
            unit.name.to_ascii_uppercase(),
            unit.port
        ));
        lines.push(format!(
            "echo BODY-{}=$(curl -s http://127.0.0.1:{}{HEALTH_PATH})",
            unit.name.to_ascii_uppercase(),
            unit.port
        ));
    }
    lines.join("\n")
}

/// RULE: a script that writes a workload's unit files, reloads the init system and starts the
/// units leaves those units running and the machine answering on the ports their commands
/// serve on — whichever way the script was delivered.
#[tokio::test]
async fn a_script_that_deploys_its_own_units_leaves_them_serving() {
    let emulator = Emulator::new();
    let units = [
        Unit {
            name: "sita",
            port: 80,
            document_root: "/srv/sita",
            in_working_directory: false,
        },
        Unit {
            name: "sitb",
            port: 8080,
            document_root: "/srv/sitb",
            in_working_directory: true,
        },
    ];
    let script = deploy_script(&units);
    // (case, the commands the document carries) — the two forms a client delivers one script
    // in: the lines themselves, and the two-command form that puts the script on the machine
    // and runs it with the guest's own shell.
    let encoded = ::aws_smithy_types::base64::encode(&script);
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "the script delivered as the document's own commands",
            script.lines().map(str::to_string).collect(),
        ),
        (
            "the script decoded onto the machine and run with its shell",
            vec![
                format!("echo {encoded} | base64 -d > /tmp/deploy.sh"),
                "bash /tmp/deploy.sh".to_string(),
            ],
        ),
    ];
    for (index, (case, commands)) in rows.iter().enumerate() {
        let instance = node(&emulator, case, &format!("deploy-role-{index}")).await;
        let lines: Vec<&str> = commands.iter().map(String::as_str).collect();
        let answered = ran(&emulator, case, &instance, &lines).await;
        assert_eq!(
            answered["Status"].as_str(),
            Some("Success"),
            "case {case:?}: the deployment script must run to success, got {answered}"
        );
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the status the guest's shell ended on, got {answered}"
        );
        let written = answered["StandardOutputContent"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for unit in &units {
            let label = unit.name.to_ascii_uppercase();
            for expected in [
                format!("UNIT-{label}=active"),
                format!("LOCAL-{label}=200"),
                format!("BODY-{label}={HEALTH_DOCUMENT}"),
            ] {
                assert!(
                    written.contains(&expected),
                    "case {case:?}: expected {expected:?} in what the script wrote, got \
                     {written:?} (errors: {})",
                    answered["StandardErrorContent"].as_str().unwrap_or_default()
                );
            }
        }
    }
}

/// RULE: the command a unit declares is performed by whatever program the node's session has
/// for it — including the programs the AGENT brings into the guest rather than the machine's
/// own — so a unit whose command is an interpreter running a program of the machine's storage
/// really runs it, and what it did is there for the next command to read.
#[tokio::test]
async fn a_units_command_is_run_by_the_programs_the_session_has() {
    let emulator = Emulator::new();
    let case = "a unit whose command is the guest's interpreter";
    let instance = node(&emulator, case, "interpreter-unit-role").await;
    let script = vec![
        "set -e",
        "mkdir -p /srv/computed",
        "cat > /opt/deployed.py <<'PY'",
        "handle = open('/srv/computed/health', 'w')",
        "handle.write('ok')",
        "handle.close()",
        "print('wrote the document')",
        "PY",
        "cat > /etc/systemd/system/site.service <<'UNIT'",
        "[Unit]",
        "Description=the deployment step",
        "[Service]",
        "Type=oneshot",
        "ExecStart=/usr/bin/python3 /opt/deployed.py",
        "[Install]",
        "WantedBy=multi-user.target",
        "UNIT",
        "systemctl daemon-reload",
        "systemctl start site",
        "echo STARTED=$?",
        "echo DOCUMENT=$(cat /srv/computed/health)",
    ];
    let answered = ran(&emulator, case, &instance, &script).await;
    assert_eq!(
        answered["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the script must run to success, got {answered}"
    );
    let written = answered["StandardOutputContent"].as_str().unwrap_or_default();
    assert!(
        written.contains("STARTED=0"),
        "case {case:?}: the unit's own command must be a program the session has, got \
         {answered}"
    );
    assert!(
        written.contains("DOCUMENT=ok"),
        "case {case:?}: what the unit's command wrote must be on the machine's storage, got \
         {answered}"
    );
}

/// RULE: what one invocation deployed is the machine's from then on, so a later invocation
/// finds the units running and the endpoints answering — and a unit a later invocation stops
/// stops answering, for every reader of that machine.
#[tokio::test]
async fn what_one_invocation_deployed_the_next_one_finds() {
    let emulator = Emulator::new();
    let case = "the deployment outlives its invocation";
    let instance = node(&emulator, case, "deployment-role").await;
    let units = [Unit {
        name: "sitc",
        port: 9000,
        document_root: "/srv/sitc",
        in_working_directory: false,
    }];
    let deployed = ran(
        &emulator,
        case,
        &instance,
        &deploy_script(&units)
            .lines()
            .collect::<Vec<&str>>(),
    )
    .await;
    assert_eq!(
        deployed["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the deployment must run to success, got {deployed}"
    );

    let later = ran(
        &emulator,
        case,
        &instance,
        &[
            "echo UNIT=$(systemctl is-active sitc)",
            "echo CODE=$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:9000/health)",
        ],
    )
    .await;
    let written = later["StandardOutputContent"].as_str().unwrap_or_default();
    assert!(
        written.contains("UNIT=active") && written.contains("CODE=200"),
        "case {case:?}: the unit an earlier invocation started must still be serving, got \
         {later}"
    );

    let stopped = ran(
        &emulator,
        case,
        &instance,
        &[
            "systemctl stop sitc",
            "echo UNIT=$(systemctl is-active sitc)",
            "echo CODE=$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:9000/health)",
        ],
    )
    .await;
    let written = stopped["StandardOutputContent"].as_str().unwrap_or_default();
    assert!(
        written.contains("UNIT=inactive") && written.contains("CODE=000"),
        "case {case:?}: a unit a later invocation stopped must stop answering, got {stopped}"
    );
}
