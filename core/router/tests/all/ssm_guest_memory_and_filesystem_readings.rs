// SPDX-License-Identifier: CC0-1.0

//! What a MANAGED NODE's guest reports about its own MEMORY and its own ROOT FILESYSTEM, read
//! back the way a client reads it: a shell script delivered by Systems Manager Run Command,
//! whose standard output `GetCommandInvocation` reports verbatim, on the whole assembled
//! emulator.
//!
//! RULE under test: the kernel and coreutils introspection surfaces of a managed node's guest
//! ANSWER — the kernel's memory file carries its `MemTotal`, `MemFree`, `Buffers` and `Cached`
//! figures, and the filesystem report program writes the root mount's size, used, available and
//! used share — so a script that reduces them emits a non-empty number, every reader of one
//! machine reads the SAME reading (the kernel's file and the memory report program; the report
//! program's columns and its default report), space a program reserves on the filesystem is
//! space in use from then on, and the CloudWatch agent inside the guest publishes exactly those
//! readings for the measurements its configuration declares and nothing for one it does not.
//!
//! A successful invocation whose marker carries no number at all is the defect this pins: a
//! client cannot tell "this host accounts for no memory" from "the script never read it", since
//! the invocation reports `Success` and a zero `ResponseCode` either way.
//!
//! The suite drives the ASSEMBLED router — every service on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour spans four services: the role
//! and instance profile through IAM, the machine through Amazon EC2, the script through Systems
//! Manager, and the published series through Amazon CloudWatch's own `GetMetricStatistics`.
//! Nothing reaches into a state struct, and the wire harness is the sibling suite's
//! ([`super::cloudwatch_agent_publishes_its_configured_guest_series`]) rather than a second copy
//! of it. Assembling the whole router costs stack, so it is built — and the requests driven — on
//! a sized thread.
//!
//! The rows differ along what the rule generalises over: the MEMORY the machine's instance type
//! gives it, how many bytes the script reserves on its filesystem, and the namespace its agent
//! publishes under. Every expectation is a relation among the guest's own figures — the share
//! against the figures it was reduced from, the published series against the share the guest
//! reports, the risen usage against what was reserved — never a constant of this emulator, so a
//! wrong figure cannot make a case pass.
//!
//! Nothing here waits a fixed time: every span crossed (the move to `running`, the node's
//! registration, the invocation's terminal status, the arrival of a datapoint) is a stored due
//! instant, so a case LOOKS AGAIN until the condition holds or [`DEADLINE`] passes, and no
//! assertion is made about elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_agent_publishes_its_configured_guest_series::{
    create_profile, ec2_ok, image_id, marker, ran_in_guest, series, when_managed, when_published,
    written, AGENT_CONTROL, AGENT_PACKAGE, BOOT_STACK_SIZE, SUCCESS_STATUS,
};
use crate::query_wire::element;

/// How long a case is given for a condition another component's clock owes. Generous on
/// purpose: nothing sleeps for a span, so a case looks again until it holds; all this bound is
/// for is that a move which never comes fails instead of hanging.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How often the agent each row configures takes its measurements, in seconds — short, so a
/// case reads a collection the agent took rather than waiting out a minute of wall clock.
const COLLECTION_INTERVAL: u64 = 1;

/// Where the root filesystem is mounted, which is the resource each row's configuration names
/// and the path its script reports on.
const ROOT_MOUNT: &str = "/";

/// The file the kernel publishes a machine's memory figures at, which is where every guest
/// reader of them looks — spelled out here rather than imported, so a wrong constant in the
/// implementation cannot make a case pass.
const MEMINFO_PATH: &str = "/proc/meminfo";

/// The path a row reserves space at, under a directory every guest of this platform has.
const FILL_PATH: &str = "/var/tmp/fill";

/// The measurement each row's `mem` section declares, and the series it is published as.
/// Written without its section's prefix, which is how the agent's configuration reference
/// writes a measurement.
const MEM_MEASUREMENT: &str = "used_percent";

/// See [`MEM_MEASUREMENT`].
const MEM_SERIES: &str = "mem_used_percent";

/// The measurement each row's `disk` section declares, and the series it is published as.
const DISK_MEASUREMENT: &str = "used_percent";

/// See [`DISK_MEASUREMENT`].
const DISK_SERIES: &str = "disk_used_percent";

/// Measurements no row's configuration declares, which must therefore never be published:
/// one of each section, so neither section is published wholesale.
const UNDECLARED_SERIES: &[&str] = &["mem_total", "disk_free"];

/// How many kibibytes one mebibyte is, and how many one gibibyte is — the units the figures
/// below are asked for in.
const KIB_PER_MIB: i64 = 1024;

/// See [`KIB_PER_MIB`].
const KIB_PER_GIB: i64 = 1024 * KIB_PER_MIB;

/// How many bytes one gibibyte is, which is the unit the reservation below is asked for in.
const BYTES_PER_GIB: i64 = 1024 * KIB_PER_GIB;

/// The awk program the documented probe reduces the kernel's memory figures with: the share of
/// the machine's memory in use, as a percentage of its total.
const USED_SHARE_PROGRAM: &str = "/^MemTotal:/{t=$2}/^MemFree:/{f=$2}/^Buffers:/{b=$2}\
     /^Cached:/{c=$2} END{printf \"%.2f\", (t-f-b-c)/t*100}";

/// The same reduction written so awk prints the quotient rather than formatting it, which is the
/// other spelling a client's probe takes.
const PLAIN_SHARE_PROGRAM: &str = "/^MemTotal:/{t=$2}/^MemFree:/{f=$2}/^Buffers:/{b=$2}\
     /^Cached:/{c=$2} END{print (t-f-b-c)/t*100}";

/// One row: a machine to launch, how much space its script reserves, and where its agent
/// publishes.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// The instance type, which is what decides how much memory the machine has.
    instance_type: &'static str,
    /// How many gibibytes the row reserves on the root filesystem.
    fill_gib: i64,
    /// The namespace this row's agent publishes under.
    namespace: &'static str,
}

/// The rows: two machines of different memory sizes, reserving different amounts of space.
const ROWS: &[Row] = &[
    Row {
        case: "a one-gibibyte machine reserving one gibibyte",
        instance_type: "t3.micro",
        fill_gib: 1,
        namespace: "Dcwguest/Micro",
    },
    Row {
        case: "an eight-gibibyte machine reserving two gibibytes",
        instance_type: "m5.large",
        fill_gib: 2,
        namespace: "Dcwguest/Large",
    },
];

/// The markers the script writes its readings under, each read back off the invocation's own
/// standard output.
const SHARE_MARKER: &str = "GUEST-MEM";

/// See [`SHARE_MARKER`].
const PLAIN_SHARE_MARKER: &str = "GUEST-MEM-PLAIN";

/// See [`SHARE_MARKER`].
const FREE_REPORT_TOTAL_MARKER: &str = "FREE-TOTAL";

/// See [`SHARE_MARKER`].
const FREE_REPORT_USED_MARKER: &str = "FREE-USED";

/// See [`SHARE_MARKER`].
const FILL_SIZE_MARKER: &str = "FILL-SIZE";

/// See [`SHARE_MARKER`].
const AGENT_PACKAGE_MARKER: &str = "AGENT-RPM";

/// See [`SHARE_MARKER`].
const AGENT_UNIT_MARKER: &str = "AGENT-UNIT";

/// The marker each `MemTotal:`-style figure of the kernel's file is written under, beside the
/// label it is read from.
const MEMORY_FIGURES: &[(&str, &str)] = &[
    ("MEM-TOTAL", "MemTotal"),
    ("MEM-FREE", "MemFree"),
    ("MEM-BUFFERS", "Buffers"),
    ("MEM-CACHED", "Cached"),
];

/// The configuration document a client writes for the agent of `row`: the namespace, the one
/// dimension it appends, and the one `mem` and one `disk` measurement it declares.
fn agent_document(row: &Row) -> String {
    format!(
        "{{\n\
         \x20 \"agent\": {{\"metrics_collection_interval\": {COLLECTION_INTERVAL}}},\n\
         \x20 \"metrics\": {{\n\
         \x20   \"namespace\": \"{}\",\n\
         \x20   \"append_dimensions\": {{\"InstanceId\": \"${{aws:InstanceId}}\"}},\n\
         \x20   \"metrics_collected\": {{\n\
         \x20     \"mem\": {{\"measurement\": [\"{MEM_MEASUREMENT}\"]}},\n\
         \x20     \"disk\": {{\"resources\": [\"{ROOT_MOUNT}\"], \
         \"measurement\": [\"{DISK_MEASUREMENT}\"]}}\n\
         \x20   }}\n\
         \x20 }}\n\
         }}",
        row.namespace
    )
}

/// The script line that writes the value of the `label:` line of the kernel's memory file under
/// `name`, which is how a client's probe reads one figure of it.
fn figure_line(name: &str, label: &str) -> String {
    format!("echo \"{name} $(awk '/^{label}:/{{print $2}}' {MEMINFO_PATH})\"")
}

/// The script lines that READ the machine — the kernel's memory file reduced to a share and
/// figure by figure, the memory report program's own table, and the filesystem report program's
/// columns and default report — each written under a marker a client reads it back by.
///
/// One list, used before and after the reservation below, so the two readings are taken by the
/// same probes.
fn reading_lines() -> Vec<String> {
    let mut lines = vec![
        format!("echo \"{SHARE_MARKER} $(awk '{USED_SHARE_PROGRAM}' {MEMINFO_PATH})\""),
        format!("echo \"{PLAIN_SHARE_MARKER} $(awk '{PLAIN_SHARE_PROGRAM}' {MEMINFO_PATH})\""),
    ];
    for (name, label) in MEMORY_FIGURES {
        lines.push(figure_line(name, label));
    }
    lines.push(format!(
        "echo \"{FREE_REPORT_TOTAL_MARKER} $(free -k | awk '/^Mem:/{{print $2}}')\""
    ));
    lines.push(format!(
        "echo \"{FREE_REPORT_USED_MARKER} $(free -k | awk '/^Mem:/{{print $3}}')\""
    ));
    for (name, columns) in FILESYSTEM_COLUMNS {
        lines.push(format!(
            "echo \"{name} $(df --output={columns} {ROOT_MOUNT} | tail -1 | tr -dc 0-9.)\""
        ));
    }
    lines.push(format!(
        "echo \"{DF_AVAIL_MIB_MARKER} $(df --output=avail -m {ROOT_MOUNT} | tail -1 \
         | tr -dc 0-9)\""
    ));
    lines.push(format!(
        "echo \"{DF_DEFAULT_PCENT_MARKER} $(df {ROOT_MOUNT} | tail -1 | tr -s ' ' \
         | cut -d' ' -f5 | tr -dc 0-9)\""
    ));
    lines
}

/// The marker each single-column filesystem figure is written under, beside the column it is
/// asked for (the report program's own `--output` field names).
const FILESYSTEM_COLUMNS: &[(&str, &str)] = &[
    ("DF-PCENT", "pcent"),
    ("DF-USED-KIB", "used"),
    ("DF-SIZE-KIB", "size"),
];

/// The marker the available space in mebibytes is written under.
const DF_AVAIL_MIB_MARKER: &str = "DF-AVAIL-MIB";

/// The marker the share carried by the DEFAULT report's own column is written under.
const DF_DEFAULT_PCENT_MARKER: &str = "DF-DEFAULT-PCENT";

/// The script that installs the agent, hands it `row`'s configuration, starts it and then reads
/// the machine.
fn install_script(row: &Row) -> Vec<String> {
    let mut lines = vec![
        "set -e".to_string(),
        format!("dnf install -y {AGENT_PACKAGE}"),
        "mkdir -p /opt/aws/amazon-cloudwatch-agent/etc".to_string(),
        format!("cat > /tmp/cwagent.json <<'EOF'\n{}\nEOF", agent_document(row)),
        format!("{AGENT_CONTROL} -a fetch-config -m ec2 -s -c file:/tmp/cwagent.json"),
        format!("echo \"{AGENT_PACKAGE_MARKER} $(rpm -q {AGENT_PACKAGE})\""),
        format!(
            "echo \"{AGENT_UNIT_MARKER} $(systemctl is-active {AGENT_PACKAGE} || true)\""
        ),
    ];
    lines.extend(reading_lines());
    lines
}

/// The script that RESERVES `fill_gib` gibibytes on the root filesystem, flushes it, reports the
/// file's own size and reads the machine again.
fn fill_script(fill_gib: i64) -> Vec<String> {
    let mut lines = vec![
        "set -e".to_string(),
        format!("fallocate -l {fill_gib}G {FILL_PATH}"),
        "sync".to_string(),
        format!("echo \"{FILL_SIZE_MARKER} $(stat -c %s {FILL_PATH})\""),
    ];
    lines.extend(reading_lines());
    lines
}

/// One reading of a machine, as its own script wrote it.
#[derive(Debug, Clone, PartialEq)]
struct Reading {
    /// The share of memory in use, as the formatted reduction wrote it.
    share: f64,
    /// The same share as the unformatted reduction wrote it.
    plain_share: f64,
    /// The kernel's own figures, in the order [`MEMORY_FIGURES`] names them: total, free,
    /// buffers and cached, each in the kibibytes the kernel states them in.
    figures: Vec<i64>,
    /// What the memory report program reports as the machine's total, in kibibytes.
    report_total_kib: i64,
    /// What it reports as in use.
    report_used_kib: i64,
    /// The share of the root filesystem in use, from its own `pcent` column.
    df_pcent: f64,
    /// The kibibytes of it in use.
    df_used_kib: i64,
    /// Its size, in kibibytes.
    df_size_kib: i64,
    /// What is available on it, in mebibytes.
    df_avail_mib: i64,
    /// The share the DEFAULT report's own column carries.
    df_default_pcent: f64,
}

impl Reading {
    /// The machine's total memory, as the kernel's file states it.
    fn total_kib(&self) -> i64 {
        self.figures[0]
    }

    /// What the kernel's file states as free.
    fn free_kib(&self) -> i64 {
        self.figures[1]
    }

    /// The share the kernel's OWN figures reduce to, which is what the script's reduction has
    /// to come to.
    #[allow(clippy::cast_precision_loss)]
    fn share_of_figures(&self) -> f64 {
        let [total, free, buffers, cached] = [0, 1, 2, 3].map(|index| self.figures[index]);
        (total - free - buffers - cached) as f64 / total as f64 * 100.0
    }
}

/// The value the marker `name` carries in `output`, which must be there and must not be empty:
/// a marker whose value is the empty string is a successful invocation that read nothing.
fn value_of(case: &str, output: &str, name: &str) -> String {
    let held = marker(output, name).unwrap_or_else(|| {
        panic!("case {case:?}: the guest must write the marker {name}, stdout was {output:?}")
    });
    assert!(
        !held.is_empty(),
        "case {case:?}: the marker {name} must carry a value, got an empty one; stdout was \
         {output:?}"
    );
    held
}

/// The reading the markers of `output` carry.
fn reading_of(case: &str, output: &str) -> Reading {
    let figure = |name: &str| -> f64 {
        let held = value_of(case, output, name);
        held.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: {name} must be a figure, got {held:?}; stdout was {output:?}")
        })
    };
    let whole = |name: &str| -> i64 {
        let held = value_of(case, output, name);
        held.parse().unwrap_or_else(|_| {
            panic!(
                "case {case:?}: {name} must be a whole number, got {held:?}; stdout was \
                 {output:?}"
            )
        })
    };
    Reading {
        share: figure(SHARE_MARKER),
        plain_share: figure(PLAIN_SHARE_MARKER),
        figures: MEMORY_FIGURES.iter().map(|(name, _)| whole(name)).collect(),
        report_total_kib: whole(FREE_REPORT_TOTAL_MARKER),
        report_used_kib: whole(FREE_REPORT_USED_MARKER),
        df_pcent: figure(FILESYSTEM_COLUMNS[0].0),
        df_used_kib: whole(FILESYSTEM_COLUMNS[1].0),
        df_size_kib: whole(FILESYSTEM_COLUMNS[2].0),
        df_avail_mib: whole(DF_AVAIL_MIB_MARKER),
        df_default_pcent: figure(DF_DEFAULT_PCENT_MARKER),
    }
}

/// Whether `held` and `expected` are the same figure to within one block, which is what two
/// figures stated in whole blocks may differ by.
fn within_a_block(held: i64, expected: i64) -> bool {
    (held - expected).abs() <= 1
}

/// Every relation one reading of a machine has to hold on its own, whenever it was taken: the
/// share is the reduction of the figures beside it, both spellings of that reduction agree, the
/// memory report program reports the same machine, and the filesystem's columns come to its
/// size.
#[allow(clippy::cast_precision_loss)]
fn assert_consistent(case: &str, when: &str, held: &Reading) {
    let case = format!("{case} ({when})");
    assert!(
        held.total_kib() > 0 && held.free_kib() > 0 && held.free_kib() < held.total_kib(),
        "case {case:?}: expected the kernel's figures to be a reading of a machine, got {held:?}"
    );
    let expected = held.share_of_figures();
    assert!(
        (held.share - expected).abs() <= 0.01,
        "case {case:?}: expected the share to be the reduction of the figures beside it \
         ({expected}), got {held:?}"
    );
    assert!(
        (held.plain_share - held.share).abs() <= 0.01,
        "case {case:?}: expected both spellings of the reduction to agree, got {held:?}"
    );
    assert!(
        held.share > 0.0 && held.share < 100.0,
        "case {case:?}: expected a share strictly inside (0, 100), got {held:?}"
    );
    // One machine, two readers: the report program states the same total, and what it reports
    // in use is the rest of what the kernel's file states free.
    assert_eq!(
        held.report_total_kib,
        held.total_kib(),
        "case {case:?}: expected the report program to state the machine's own total, got \
         {held:?}"
    );
    assert_eq!(
        held.report_total_kib - held.report_used_kib,
        held.free_kib(),
        "case {case:?}: expected what the report program leaves free to be what the kernel's \
         file states free, got {held:?}"
    );
    // The filesystem's own columns: what is used and what is available come to its size, the
    // same figure asked for in mebibytes is that figure, and the share is the used share
    // rounded up to the whole per cent, which is what the utility writes.
    assert!(
        held.df_size_kib > 0 && held.df_used_kib > 0 && held.df_used_kib < held.df_size_kib,
        "case {case:?}: expected the filesystem report to be a reading of a filesystem, got \
         {held:?}"
    );
    assert!(
        within_a_block(
            held.df_avail_mib,
            (held.df_size_kib - held.df_used_kib) / KIB_PER_MIB
        ),
        "case {case:?}: expected what is available to be the rest of the filesystem, got {held:?}"
    );
    let share_of_columns = (held.df_used_kib * 100) as f64 / held.df_size_kib as f64;
    assert!(
        held.df_pcent >= share_of_columns && held.df_pcent < share_of_columns + 2.0,
        "case {case:?}: expected the share to be the used share ({share_of_columns}) rounded up, \
         got {held:?}"
    );
    assert!(
        held.df_pcent > 0.0 && held.df_pcent < 100.0,
        "case {case:?}: expected a filesystem share strictly inside (0, 100), got {held:?}"
    );
    assert!(
        (held.df_default_pcent - held.df_pcent).abs() < f64::EPSILON,
        "case {case:?}: expected the default report to carry the same share, got {held:?}"
    );
}

/// Launch one instance of `row`'s type running as `profile`, as the instance id Amazon EC2
/// answered with.
fn launch_of_type(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    row: &Row,
    image: &str,
    profile: &str,
) -> String {
    let launched = ec2_ok(
        router,
        runtime,
        row.case,
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", row.instance_type),
            ("IamInstanceProfile.Name", profile),
            ("Monitoring.Enabled", "true"),
        ],
    );
    element(&launched, "instanceId")
}

/// Run `commands` in the guest of `instance_id` through Run Command, which must end in a
/// successful invocation, and answer what it wrote on standard output.
fn ran_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> String {
    let report: Value = ran_in_guest(router, runtime, case, instance_id, commands);
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the script must succeed, got {report}"
    );
    assert_eq!(
        report["ResponseCode"].as_i64(),
        Some(0),
        "case {case:?}: a successful invocation must report a zero response code, got {report}"
    );
    written(&report)
}

/// The reading a published series has to carry, and how far from it a datapoint may be: the
/// agent's figure is derived from the same machine the guest read, so the tolerance only covers
/// how each side rounds its own figure.
struct Near {
    /// The reading the guest's own script reported.
    expected: f64,
    /// How far from it the published datapoint may be.
    tolerance: f64,
}

/// Look again until the agent's `metric` carries a value as near the guest's reading as `near`
/// allows, answering it.
fn when_published_near(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    namespace: &str,
    metric: &str,
    instance_id: &str,
    near: &Near,
) -> f64 {
    let Near {
        expected,
        tolerance,
    } = *near;
    let until = Instant::now() + DEADLINE;
    loop {
        let held = when_published(router, runtime, case, namespace, metric, instance_id)
            .maximum
            .unwrap_or_default();
        if (held - expected).abs() <= tolerance {
            return held;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {namespace}/{metric} to carry the reading the guest reports \
             ({expected}), last read {held}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

#[test]
fn a_managed_nodes_guest_answers_for_its_memory_and_its_root_filesystem() {
    std::thread::Builder::new()
        .name("ssm-guest-readings".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            // Signatures are not what this suite is about; the router still reads the SigV4
            // credential scope, which is where each call's Region comes from.
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            let profile = "cwguest-node";
            create_profile(&router, &runtime, profile, "cwguest-node-role");
            let image = image_id(&router, &runtime);

            for row in ROWS {
                let case = row.case;
                let node = launch_of_type(&router, &runtime, row, &image, profile);
                when_managed(&router, &runtime, case, &node);

                // The invocation that installs the agent reads the machine in the same script,
                // so what the guest reports and what its agent publishes are one reading.
                let output = ran_ok(&router, &runtime, case, &node, &install_script(row));
                let rpm = value_of(case, &output, AGENT_PACKAGE_MARKER);
                assert!(
                    rpm.starts_with(&format!("{AGENT_PACKAGE}-")),
                    "case {case:?}: the guest must report the installed agent package, got \
                     {rpm:?}; stdout was {output:?}"
                );
                assert_eq!(
                    value_of(case, &output, AGENT_UNIT_MARKER),
                    "active",
                    "case {case:?}: the agent's unit must be active once it is started, stdout \
                     was {output:?}"
                );
                let before = reading_of(case, &output);
                assert_consistent(case, "before the reservation", &before);
                // There is room for what this row is about to reserve.
                assert!(
                    before.df_avail_mib >= row.fill_gib * KIB_PER_MIB,
                    "case {case:?}: expected room for {} GiB, got {before:?}",
                    row.fill_gib
                );

                // The agent's own measurements of the SAME machine, which is what an alarm
                // built on either series watches.
                let published_memory = when_published_near(
                    &router,
                    &runtime,
                    case,
                    row.namespace,
                    MEM_SERIES,
                    &node,
                    &Near {
                        expected: before.share,
                        tolerance: 0.5,
                    },
                );
                assert!(
                    published_memory > 0.0 && published_memory < 100.0,
                    "case {case:?}: expected a published memory share strictly inside (0, 100), \
                     got {published_memory}"
                );
                let published_disk = when_published_near(
                    &router,
                    &runtime,
                    case,
                    row.namespace,
                    DISK_SERIES,
                    &node,
                    &Near {
                        expected: before.df_pcent,
                        tolerance: 1.0,
                    },
                );

                // RESERVING space on the filesystem is space in use from then on: the file
                // reports the size reserved for it, the used figure rises by exactly that, the
                // share rises with it and the filesystem's size is unchanged.
                let output = ran_ok(&router, &runtime, case, &node, &fill_script(row.fill_gib));
                let after = reading_of(case, &output);
                assert_consistent(case, "after the reservation", &after);
                let reserved_bytes = row.fill_gib * BYTES_PER_GIB;
                let reported_size: i64 = value_of(case, &output, FILL_SIZE_MARKER)
                    .parse()
                    .unwrap_or_else(|_| {
                        panic!("case {case:?}: the file's size must be a figure: {output:?}")
                    });
                assert_eq!(
                    reported_size, reserved_bytes,
                    "case {case:?}: expected the file to be the size reserved for it, got \
                     {reported_size}"
                );
                assert!(
                    within_a_block(
                        after.df_used_kib - before.df_used_kib,
                        reserved_bytes / 1024
                    ),
                    "case {case:?}: expected the used figure to rise by what was reserved, got \
                     {after:?} against {before:?}"
                );
                assert!(
                    after.df_pcent > before.df_pcent,
                    "case {case:?}: expected the share in use to rise, got {after:?} against \
                     {before:?}"
                );
                assert_eq!(
                    after.df_size_kib, before.df_size_kib,
                    "case {case:?}: expected the filesystem's size to be unchanged, got {after:?}"
                );
                // ... and the agent publishes that risen share, above the one it published
                // before the reservation.
                let risen = when_published_near(
                    &router,
                    &runtime,
                    case,
                    row.namespace,
                    DISK_SERIES,
                    &node,
                    &Near {
                        expected: after.df_pcent,
                        tolerance: 1.0,
                    },
                );
                assert!(
                    risen > published_disk,
                    "case {case:?}: expected the published share to rise with the filesystem, \
                     got {risen} against {published_disk}"
                );

                // A measurement no configuration declares is never published, whatever the
                // guest can read.
                for undeclared in UNDECLARED_SERIES {
                    let held = series(&router, &runtime, case, row.namespace, undeclared, &node);
                    assert!(
                        held.is_empty(),
                        "case {case:?}: a measurement no configuration declares must never \
                         appear, got {held:?} for {undeclared}"
                    );
                }
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}
