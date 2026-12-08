// SPDX-License-Identifier: CC0-1.0

//! The UNITS one instance's guest holds because its OWN program wrote their unit files —
//! deployed the way anything that is not a distribution package is deployed on a machine of
//! this family — driven through this crate's own API and its guest seam.
//!
//! RULE under test: an init system's units are the unit files the machine holds, so a unit
//! file a program of the guest WROTE into one of the load directories is a unit of that
//! machine: the init system starts it, what it RUNS is the command line its own `[Service]`
//! section declares (in the directory it names), a unit whose command starts a server leaves
//! that server listening on the port the command names and serving out of the guest's own
//! storage, `systemctl is-active` reports it active while it runs, `systemctl is-enabled`
//! reports it enabled once something enabled it, and a `stop` ends it — while a unit no file
//! of the machine declares stays a unit the init system has no file for. A reload of the init
//! system's own configuration (`systemctl daemon-reload`), which is how a program makes a unit
//! file it has just written known, is a command the machine performs rather than one its shell
//! cannot find.
//!
//! The rows span what the rule generalises over: WHICH load directory holds the unit file,
//! HOW the unit is started (the control program's `start`, its `enable --now`, the System V
//! wrapper), which port the declared command serves on, WHERE it serves from (the command's
//! own option, and the unit's `WorkingDirectory=`), what kind of service the file declares (a
//! service whose process stays, a `oneshot` whose command has finished, and that same one
//! asked to count as active afterwards), and the files that declare a unit that starts
//! nothing (no command at all, and a command this guest has no program for).
//!
//! Every reading goes through the machine: the instance is launched over this service's own
//! `ec2Query` wire, the programs are performed in its guest the way the agent in it performs a
//! delivered script ([`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`]),
//! and what a request to one of its ports answers is read through the one seam another service
//! reaches an instance's workload by
//! ([`ec2::state::ComAmazonawsEc2Amazonec2State::serve_instance_guest_http`]). Nothing is
//! seeded into the guest's runtime, and nothing waits a fixed time: the boot a launch owes is
//! POLLED for until it has happened.

use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements};

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The document each row's server serves, and the path the requests below ask for — the
/// health endpoint a client puts behind a load balancer.
const HEALTH_PATH: &str = "/health";
const HEALTH_DOCUMENT: &str = "ok";

/// How long a case waits for the boot a launch owes, and how often it looks. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang, and
/// nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// The status the init system's control program answers for a question about a unit that is
/// not running, and the one it answers for a unit it has no file for.
const UNIT_INACTIVE: i32 = 3;
const NO_SUCH_UNIT: i32 = 5;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it — answered beside its image id and that engine.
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

/// Launch one instance with no program of its own and look again until its guest has booted,
/// which is the state a delivered script runs in — answering its id.
async fn booted_instance(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    image_id: &str,
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must succeed, got {status}: {body}"
    );
    let instance_id = elements(&body, "instanceId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"));
    let deadline = Instant::now() + DEADLINE;
    loop {
        // The look is `DescribeInstances`, so the boot the launch owes is materialised exactly
        // as it is for any other caller.
        let (status, body) = call(
            router,
            REGION,
            "DescribeInstances",
            &[p("InstanceId.1", instance_id.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInstances must succeed, got {status}: {body}"
        );
        let booted = {
            let store = engine.state::<Ec2State>();
            let guard = store.lock();
            guard
                .instances
                .get(&instance_id)
                .is_some_and(|instance| !instance.boots.is_empty())
        };
        if booted {
            return instance_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the guest of {instance_id} to boot"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// What one run in the guest came to: the status its shell ended on and the two streams it
/// wrote, each as one piece of text.
#[derive(Debug)]
struct Ran {
    status: i32,
    output: String,
    errors: String,
}

/// Perform `commands` in the guest of `instance_id` as ONE script, the way the agent in it
/// performs a delivered one.
fn ran(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> Ran {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let run = guard
        .run_in_instance_guest(instance_id, commands)
        .unwrap_or_else(|| panic!("case {case:?}: the booted guest performs a delivered script"));
    Ran {
        status: run.status,
        output: run.output.join("\n"),
        errors: run.errors.join("\n"),
    }
}

/// What the guest of `instance_id` answers for a `GET path` on `port` — `None` when nothing of
/// that guest is listening there, which is a connection that cannot be made.
fn served(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
    port: i32,
    path: &str,
) -> Option<(u16, String)> {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    guard
        .serve_instance_guest_http(instance_id, port, "GET", path)
        .map(|answered| {
            (
                answered.status,
                String::from_utf8_lossy(&answered.body).trim_end().to_string(),
            )
        })
}

/// Whether what the guest of `instance_id` is LISTENING on is known at all — the reading a
/// load balancer in front of this instance takes beside its ports, so a machine that asked
/// for a program this emulator performs nothing of is not read as one listening on nothing.
fn listening_is_known(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
) -> bool {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    guard.instance_guest_listening_is_known(instance_id)
}

/// The lines that write the unit file `path` declaring `body`, as a program of a machine
/// writes one: a here-document, whose text the agent's script carries verbatim.
fn writes_unit(path: &str, body: &str) -> Vec<String> {
    let mut lines = vec![format!("cat > {path} <<'UNIT'")];
    lines.extend(body.lines().map(str::to_string));
    lines.push("UNIT".to_string());
    lines
}

/// The lines that make `directory` hold the health document the rows' servers serve.
fn writes_document(directory: &str) -> Vec<String> {
    vec![
        format!("mkdir -p {directory}"),
        format!("echo {HEALTH_DOCUMENT} > {directory}{HEALTH_PATH}"),
    ]
}

/// One row: the unit file a program of the guest writes, how something starts it, and what the
/// machine then is.
struct Row {
    case: &'static str,
    /// The unit's name, which is what the control program is invoked with.
    unit: &'static str,
    /// The load directory the program writes its file into.
    directory: &'static str,
    /// The `[Service]` section's own text, which declares what the unit runs.
    service: String,
    /// The directory the declared command serves out of, which the program fills first.
    document_root: &'static str,
    /// The command line that starts the unit.
    start: String,
    /// The port the machine must be listening on once it has, or `None` for a unit that
    /// starts no server.
    port: Option<i32>,
    /// What `systemctl is-active` must answer for the unit afterwards.
    active: bool,
    /// The package the unit's own command INSTALLED, for a unit whose command is not a
    /// server: the row then starts that package's own unit, which only a machine that really
    /// has the package can do — so what the declared command DID to the machine is read back
    /// through the machine rather than assumed.
    package: Option<&'static str>,
    /// Whether what this machine is listening on is KNOWN once the row has run: a unit whose
    /// command this emulator has no program for is one the init system of a real machine
    /// would have run, so what it would have left listening is not known — which is what a
    /// load balancer in front of such an instance reads beside its ports.
    listening_known: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a unit of the machine's own configuration directory, started by the control \
                   program",
            unit: "health-a",
            directory: "/etc/systemd/system",
            service: "[Service]\nExecStart=/usr/bin/python3 -m http.server 8080 --directory \
                      /srv/a\n"
                .to_string(),
            document_root: "/srv/a",
            start: "systemctl start health-a".to_string(),
            port: Some(8080),
            active: true,
            package: None,
            listening_known: true,
        },
        Row {
            case: "a unit enabled and started at once, spelled with its suffix",
            unit: "health-b",
            directory: "/etc/systemd/system",
            service: "[Service]\nExecStart=/usr/bin/python3 -m http.server 8081 --directory \
                      /srv/b\nRestart=always\n"
                .to_string(),
            document_root: "/srv/b",
            start: "systemctl enable --now health-b.service".to_string(),
            port: Some(8081),
            active: true,
            package: None,
            listening_known: true,
        },
        Row {
            case: "a unit of the runtime directory, serving the directory the unit itself names",
            unit: "health-c",
            directory: "/run/systemd/system",
            service: "[Service]\nWorkingDirectory=/srv/c\nExecStart=/usr/bin/python3 -m \
                      http.server 8082\n"
                .to_string(),
            document_root: "/srv/c",
            start: "systemctl start health-c".to_string(),
            port: Some(8082),
            active: true,
            package: None,
            listening_known: true,
        },
        Row {
            case: "a unit of the directory a package's units are installed into, started \
                   through the System V wrapper",
            unit: "health-d",
            directory: "/usr/lib/systemd/system",
            service: "[Service]\nType=simple\nExecStart=/usr/bin/python3 -m http.server 8083 \
                      --directory /srv/d\n"
                .to_string(),
            document_root: "/srv/d",
            start: "service health-d start".to_string(),
            port: Some(8083),
            active: true,
            package: None,
            listening_known: true,
        },
        Row {
            case: "a service whose command has finished by the time the start returns",
            unit: "health-e",
            directory: "/etc/systemd/system",
            service: "[Service]\nType=oneshot\nExecStart=/usr/bin/yum install -y nginx\n"
                .to_string(),
            document_root: "/srv/e",
            start: "systemctl start health-e".to_string(),
            port: None,
            active: false,
            package: Some("nginx"),
            listening_known: true,
        },
        Row {
            case: "the same service asked to count as active once its command has finished",
            unit: "health-f",
            directory: "/etc/systemd/system",
            service: "[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/bin/yum \
                      install -y nginx\n"
                .to_string(),
            document_root: "/srv/f",
            start: "systemctl start health-f".to_string(),
            port: None,
            active: true,
            package: Some("nginx"),
            listening_known: true,
        },
        Row {
            case: "a unit file that declares no command at all",
            unit: "health-g",
            directory: "/etc/systemd/system",
            service: "[Service]\nType=simple\n".to_string(),
            document_root: "/srv/g",
            start: "systemctl start health-g".to_string(),
            port: None,
            active: false,
            package: None,
            listening_known: true,
        },
        Row {
            case: "a unit whose command is a program this guest does not have",
            unit: "health-h",
            directory: "/etc/systemd/system",
            service: "[Service]\nExecStart=/opt/vendor/agent --serve 8084\n".to_string(),
            document_root: "/srv/h",
            start: "systemctl start health-h".to_string(),
            port: None,
            active: false,
            package: None,
            // The init system of a real machine would have run that command, and it may well
            // have been serving: what this guest listens on is therefore not known.
            listening_known: false,
        },
    ]
}

/// RULE: the units of a guest's init system are the unit files that machine holds, so a unit
/// its own program wrote the file for is started, runs the command that file declares, and is
/// reported active while it runs.
#[tokio::test]
async fn a_unit_the_guests_own_program_declared_is_a_unit_of_the_machine() {
    let (router, engine, image_id) = emulator();
    for row in rows() {
        let case = row.case;
        let instance_id = booted_instance(&router, &engine, case, &image_id).await;
        let mut script = writes_document(row.document_root);
        script.extend(writes_unit(
            &format!("{}/{}.service", row.directory, row.unit),
            &format!("[Unit]\nDescription={}\n{}[Install]\nWantedBy=multi-user.target\n",
                row.unit, row.service),
        ));
        // The reload a program makes a unit file it has just written known with, which has to
        // be a command the machine performs.
        script.push("systemctl daemon-reload".to_string());
        script.push("echo RELOADED=$?".to_string());
        script.push(row.start.clone());
        script.push(format!("echo ACTIVE=$(systemctl is-active {})", row.unit));
        script.push(format!(
            "echo CODE=$(curl -s -o /dev/null -w '%{{http_code}}' \
             http://127.0.0.1:{}{HEALTH_PATH})",
            row.port.unwrap_or(8099)
        ));
        let run = ran(&engine, case, &instance_id, &script);
        assert!(
            run.output.contains("RELOADED=0"),
            "case {case:?}: the init system's own reload must be a command the machine \
             performs, got {run:?}"
        );
        // ... which is also what the machine's standard error says about it: a command the
        // guest's shell could not find is where that reload used to end.
        assert!(
            !run.errors.contains("command not found"),
            "case {case:?}: no command of a deployment script may be one the guest's shell \
             cannot find, got {:?}",
            run.errors
        );
        let expected_active = if row.active { "active" } else { "inactive" };
        assert!(
            run.output.contains(&format!("ACTIVE={expected_active}")),
            "case {case:?}: expected the init system to report the unit {expected_active}, got \
             {run:?}"
        );
        assert_eq!(
            listening_is_known(&engine, &instance_id),
            row.listening_known,
            "case {case:?}: expected the machine's own ports to be known {}, got the other \
             reading after {run:?}",
            row.listening_known
        );
        let Some(port) = row.port else {
            assert!(
                run.output.contains("CODE=000"),
                "case {case:?}: a unit that starts no server leaves nothing to answer on the \
                 machine's own loopback, got {run:?}"
            );
            assert!(
                served(&engine, &instance_id, 8099, HEALTH_PATH).is_none(),
                "case {case:?}: nothing may answer on a port no server of the guest listens on"
            );
            let Some(package) = row.package else {
                // A unit whose command this machine could not run is a job that did not come
                // up, which is what the control program reports.
                assert!(
                    run.output.contains(&format!(
                        "Job for {}.service failed because the control process exited with \
                         error code.",
                        row.unit
                    )),
                    "case {case:?}: expected the init system's own wording for a job that did \
                     not come up, got {run:?}"
                );
                continue;
            };
            // ... and what a unit whose command DID run left on the machine is there for the
            // next program: the package its command installed has a unit of its own, which
            // only a machine that really holds the package can start.
            let started = ran(
                &engine,
                case,
                &instance_id,
                &[
                    format!("systemctl start {package}"),
                    format!("echo ACTIVE=$(systemctl is-active {package})"),
                ],
            );
            assert!(
                started.output.contains("ACTIVE=active"),
                "case {case:?}: the package the unit's own command installed must be the \
                 machine's to start, got {started:?}"
            );
            continue;
        };
        // The guest's own client reached the server the unit started, over the machine's
        // loopback interface.
        assert!(
            run.output.contains("CODE=200"),
            "case {case:?}: expected the unit's own server to answer the machine's own \
             request, got {run:?}"
        );
        // ... and so does the one seam another service reaches this workload by, which is what
        // a load balancer's health check of a target registered as this instance reads.
        let answered = served(&engine, &instance_id, port, HEALTH_PATH);
        assert_eq!(
            answered,
            Some((200, HEALTH_DOCUMENT.to_string())),
            "case {case:?}: expected the document the guest's own program wrote on port \
             {port}, got {answered:?}"
        );
        let elsewhere = served(&engine, &instance_id, port + 100, HEALTH_PATH);
        assert!(
            elsewhere.is_none(),
            "case {case:?}: expected nothing on a port the unit left no server on, got \
             {elsewhere:?}"
        );
    }
}

/// RULE: what one program did to a unit of the machine is what the next one finds — a unit
/// something enabled reads enabled, a unit something stopped stops serving, and a unit started
/// again serves again — while a unit no unit file of the machine declares stays one the init
/// system has no file for.
#[tokio::test]
async fn what_one_program_did_to_a_declared_unit_is_what_the_next_one_finds() {
    let (router, engine, image_id) = emulator();
    let case = "the unit lifecycle";
    let instance_id = booted_instance(&router, &engine, case, &image_id).await;

    // A unit nothing of the machine declares, asked for before any file exists.
    let absent = ran(
        &engine,
        case,
        &instance_id,
        &["systemctl start health-x".to_string()],
    );
    assert_eq!(
        absent.status, NO_SUCH_UNIT,
        "case {case:?}: a unit no file declares is one the init system has no file for, got \
         {absent:?}"
    );
    assert!(
        absent
            .output
            .contains("Unit health-x.service not found."),
        "case {case:?}: expected the init system's own wording, got {absent:?}"
    );

    let mut script = writes_document("/srv/life");
    script.extend(writes_unit(
        "/etc/systemd/system/health-life.service",
        "[Unit]\nDescription=the deployed workload\n\
         [Service]\nExecStart=/usr/bin/python3 -m http.server 8090 --directory /srv/life\n\
         [Install]\nWantedBy=multi-user.target\n",
    ));
    script.push("systemctl daemon-reload".to_string());
    script.push("systemctl enable --now health-life".to_string());
    script.push("echo ENABLED=$(systemctl is-enabled health-life)".to_string());
    script.push("echo ACTIVE=$(systemctl is-active health-life)".to_string());
    let deployed = ran(&engine, case, &instance_id, &script);
    assert!(
        deployed.output.contains("ENABLED=enabled") && deployed.output.contains("ACTIVE=active"),
        "case {case:?}: an enabled and started unit must read enabled and active, got \
         {deployed:?}"
    );
    assert_eq!(
        served(&engine, &instance_id, 8090, HEALTH_PATH),
        Some((200, HEALTH_DOCUMENT.to_string())),
        "case {case:?}: the started unit's server must answer what the guest's storage holds"
    );

    // Stopping it ends the server it was running, for every reader of the machine.
    let stopped = ran(
        &engine,
        case,
        &instance_id,
        &[
            "systemctl stop health-life".to_string(),
            "echo ACTIVE=$(systemctl is-active health-life)".to_string(),
            "echo ENABLED=$(systemctl is-enabled health-life)".to_string(),
        ],
    );
    assert!(
        stopped.output.contains("ACTIVE=inactive"),
        "case {case:?}: a stopped unit must not read active, got {stopped:?}"
    );
    assert!(
        stopped.output.contains("ENABLED=enabled"),
        "case {case:?}: stopping a unit does not disable it, got {stopped:?}"
    );
    assert!(
        served(&engine, &instance_id, 8090, HEALTH_PATH).is_none(),
        "case {case:?}: nothing may answer on the port a stopped unit's server left"
    );

    // ... and starting it again serves again, out of the same storage.
    let restarted = ran(
        &engine,
        case,
        &instance_id,
        &[
            "systemctl restart health-life".to_string(),
            "echo ACTIVE=$(systemctl is-active health-life)".to_string(),
        ],
    );
    assert!(
        restarted.output.contains("ACTIVE=active"),
        "case {case:?}: the unit started again must read active, got {restarted:?}"
    );
    assert_eq!(
        served(&engine, &instance_id, 8090, HEALTH_PATH),
        Some((200, HEALTH_DOCUMENT.to_string())),
        "case {case:?}: the unit started again must serve again"
    );

    // Disabling it leaves the init system no longer starting it on a boot; the unit itself is
    // still the machine's, and `--now` is what ends it.
    let disabled = ran(
        &engine,
        case,
        &instance_id,
        &[
            "systemctl disable --now health-life".to_string(),
            "echo ENABLED=$(systemctl is-enabled health-life)".to_string(),
            "echo ACTIVE=$(systemctl is-active health-life)".to_string(),
        ],
    );
    assert!(
        disabled.output.contains("ENABLED=disabled") && disabled.output.contains("ACTIVE=inactive"),
        "case {case:?}: a disabled unit reads disabled and is no longer running, got \
         {disabled:?}"
    );
    // ... and the STATUS the control program answers for that question is the one it answers
    // for a unit that is not running, which is what a script branches on.
    let asked = ran(
        &engine,
        case,
        &instance_id,
        &["systemctl is-active health-life".to_string()],
    );
    assert_eq!(
        asked.status, UNIT_INACTIVE,
        "case {case:?}: expected the status the control program answers for a unit that is \
         not running, got {asked:?}"
    );
}
