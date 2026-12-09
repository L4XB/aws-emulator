// SPDX-License-Identifier: CC0-1.0

//! What an instance's GUEST synchronises its clock to — driven through the operations that own
//! the instance (`ec2Query`, the crate's shared [`super::ec2_query`] harness) and the one seam a
//! program of that guest runs through
//! ([`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`]), which is what the
//! agent inside a guest delivers a script to.
//!
//! RULE: a running instance's guest runs the NTP client its image ships, holding the machine's
//! clock on the link-local endpoint of the Amazon Time Sync Service — "available through NTP at
//! the `169.254.169.123` IPv4 address … for any instance running in a VPC" — which the instance
//! reaches through its own hypervisor rather than over the network. So the client of a booted
//! guest reports that source as the one it SELECTED and reports the clock as synchronised to it,
//! and the time the guest reads is the time that source serves. The daemon holding it there is a
//! unit of the image: a program of the guest that stops it leaves the client with no daemon to
//! ask, which is what the client itself reports. The same clock is what the API of the guest's
//! own Region answers with: a request the guest's HTTP client makes to the address that API is
//! reached at carries the instant it was answered at in its `Date` header, which the guest reads
//! back as that instant.
//!
//! The rows differ along what the rule generalises over: WHICH command of the client the script
//! asks (the wait for synchronisation, the sources table, the system clock, the count of
//! sources), the FORM it is asked in (by name and by path, with the client's own options, several
//! commands in one invocation), WHICH name of the API's endpoint the guest addresses, and whether
//! the daemon is running.

use std::time::{Duration, SystemTime};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, GuestRun, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};

/// The Region every call here is signed for; it only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// How long the waits below may go on for before the test gives up: far above the span the
/// condition needs on any host, so a slow host does not fail a claim about the guest.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often those waits look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How far the time the guest reads may be from the time this process reads before the two are no
/// longer the same clock. GENEROUS: the rule is that the guest reads the clock the source serves,
/// and this margin only has to exclude a clock that was never set — it is not a measurement of
/// how fast this host runs.
const SAME_CLOCK_MARGIN: Duration = Duration::from_secs(60);

/// The status a shell answers for a command it could not run, which is what a guest answers for
/// an invocation it performs nothing of.
const COULD_NOT_RUN: i32 = 127;

/// The status the client exits with when there is no daemon to ask.
const NO_DAEMON: i32 = 1;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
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

/// Launch one instance and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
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
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"))
}

/// Run `script` in that instance's guest and answer the whole run, requiring only that the guest
/// ran it at all — what it exited with is what each case below asserts.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> GuestRun {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"))
}

/// Run `script` and answer the lines it wrote, requiring that it succeeded and wrote nothing to
/// its standard error.
fn written_in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let run = in_guest(engine, case, instance_id, script);
    assert_eq!(
        run.status, 0,
        "case {case:?}: expected the program to succeed, got status {status} with output \
         {output:?} and errors {errors:?}",
        status = run.status,
        output = run.output,
        errors = run.errors
    );
    assert!(
        run.errors.is_empty(),
        "case {case:?}: expected nothing on standard error, got {errors:?}",
        errors = run.errors
    );
    run.output
}

/// Wait until the guest's own program can run at all — the instance is `running` and its
/// operating system has come up — looking again until it does or [`GENEROUS_DEADLINE`] passes.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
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
            std::time::Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rule: the client of a booted guest reports the link-local time source as the one it
/// selected, in every form a script asks it.
#[tokio::test]
async fn a_booted_guest_is_synchronised_to_the_link_local_time_source() {
    let case = "a booted guest asking its own NTP client";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    // (case, the script a client delivers, text every answer must carry)
    let rows: [(&str, &str, &[&str]); 7] = [
        (
            "the wait for synchronisation, with the status it exited with",
            "chronyc waitsync 30 0.1 0.0 1; echo waitsync_rc=$?",
            &["waitsync_rc=0"],
        ),
        (
            "the wait for synchronisation with no bound at all",
            "chronyc waitsync; echo waitsync_rc=$?",
            &["waitsync_rc=0", "try: 1"],
        ),
        (
            "the sources table",
            "chronyc sources",
            &["MS Name/IP address", "^* 169.254.169.123"],
        ),
        (
            "the sources table, addresses numeric, the client by its path",
            "/usr/bin/chronyc -n sources",
            &["^* 169.254.169.123"],
        ),
        (
            "the system clock",
            "chronyc tracking",
            &[
                "Reference ID    : A9FEA97B (169.254.169.123)",
                "Stratum         : 2",
                "Leap status     : Normal",
            ],
        ),
        (
            "the count of sources",
            "chronyc activity",
            &["1 sources online", "0 sources offline"],
        ),
        (
            "several commands in one invocation",
            "chronyc -m tracking activity",
            &["Reference ID    : A9FEA97B", "1 sources online"],
        ),
    ];
    for (form, script, carried) in rows {
        let case = format!("{case}: {form}");
        let written = written_in_guest(&engine, &case, &instance_id, script).join("\n");
        for wanted in carried {
            assert!(
                written.contains(wanted),
                "case {case:?}: expected {wanted:?} in what the guest wrote, got {written:?}"
            );
        }
    }

    // A command of that client this guest reports nothing of runs nothing, rather than
    // answering a reading nothing took.
    let case = format!("{case}: a command of the client this guest has no reading of");
    let run = in_guest(&engine, &case, &instance_id, "chronyc dump");
    assert_eq!(
        run.status, COULD_NOT_RUN,
        "case {case:?}: expected the status of a command that could not be run, got {run:?}"
    );
    assert!(
        run.output.is_empty(),
        "case {case:?}: a command that did not run wrote nothing, got {output:?}",
        output = run.output
    );
}

/// The rule, on the clock itself: the time the guest reads is the time the source serves, so a
/// client reading the machine's clock and this process reading its own read one clock.
#[tokio::test]
async fn the_time_the_guest_reads_is_the_time_the_source_serves() {
    let case = "a booted guest reading its own clock";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    // The guest synchronises first, exactly as a script that is about to stamp its work does,
    // and then reads the clock — both in the one session, so the reading is taken by a guest
    // whose client has just reported the source.
    let written = written_in_guest(
        &engine,
        case,
        &instance_id,
        "chronyc waitsync 30 0.1 0.0 1 >/dev/null; echo waitsync_rc=$?; date -u +%s",
    );
    let joined = written.join("\n");
    assert!(
        joined.contains("waitsync_rc=0"),
        "case {case:?}: the client must reach synchronisation, got {joined:?}"
    );
    let read: u64 = written
        .last()
        .unwrap_or_else(|| panic!("case {case:?}: the guest must write the epoch seconds"))
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected epoch seconds, got {joined:?}"));
    let served = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("this process's clock is past the epoch")
        .as_secs();
    let apart = served.abs_diff(read);
    assert!(
        apart <= SAME_CLOCK_MARGIN.as_secs(),
        "case {case:?}: the guest reads the clock the source serves, so the two are within \
         {margin} seconds; the guest read {read} and the source serves {served}, {apart} apart",
        margin = SAME_CLOCK_MARGIN.as_secs()
    );
}

/// The rule, from the API's side: a guest's own HTTP client reaches the API of its Region — at
/// the host that endpoint is published at, and at the address this emulator is served at — and
/// the `Date` the response carries is an instant the guest reads back as the clock it is
/// synchronised to.
#[tokio::test]
async fn the_api_the_guest_reaches_answers_with_the_clock_the_guest_reads() {
    let case = "a booted guest fetching an API response";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    // The address this emulator is served at, which the service records for every request it
    // serves — the launch above is one, so it is recorded by now.
    let served_at = {
        let state = ec2::state::service_state(&*engine).expect("the EC2 store");
        let store = state.lock();
        store
            .emulator_api_endpoint()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the address this emulator is served at must be recorded")
            })
            .to_string()
    };
    // (case, the address the guest's client asks) — the two names of one endpoint.
    let rows = [
        (
            "the host this service's endpoint is published at",
            "https://ec2.us-west-2.amazonaws.com/".to_string(),
        ),
        (
            "the address this emulator is served at",
            format!("https://{served_at}/"),
        ),
    ];
    for (form, url) in rows {
        let case = format!("{case}: {form}");
        // The invocation a script that wants the server's own clock writes: the headers on the
        // client's own output, the document discarded.
        let written = written_in_guest(
            &engine,
            &case,
            &instance_id,
            &format!("curl -sS -m 20 -D - -o /dev/null {url}"),
        );
        assert!(
            written
                .first()
                .is_some_and(|line| line.starts_with("HTTP/1.1 ")),
            "case {case:?}: expected the status line of the response, got {written:?}"
        );
        let served = written
            .iter()
            .find_map(|line| line.strip_prefix("Date: "))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the response must carry the instant it was answered at, got \
                     {written:?}"
                )
            })
            .to_string();
        // The guest reads that header as an instant — which is what a script comparing its own
        // clock with the service's does — and it is the same clock the guest's own `date` reads.
        let read = written_in_guest(
            &engine,
            &case,
            &instance_id,
            &format!("date -u -d '{served}' +%s"),
        );
        let header_epoch: i64 = read
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the guest must read the header's instant"))
            .trim()
            .parse()
            .unwrap_or_else(|_| {
                panic!("case {case:?}: expected the epoch seconds of {served:?}, got {read:?}")
            });
        let own = written_in_guest(&engine, &case, &instance_id, "date -u +%s");
        let guest_epoch: i64 = own
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the guest must read its own clock"))
            .trim()
            .parse()
            .unwrap_or_else(|_| {
                panic!("case {case:?}: the guest's own clock reads as epoch seconds, got {own:?}")
            });
        let apart = guest_epoch.abs_diff(header_epoch);
        assert!(
            apart <= SAME_CLOCK_MARGIN.as_secs(),
            "case {case:?}: the service's own clock and the guest's are one clock, so they are \
             within {margin} seconds; the header carried {served:?} ({header_epoch}) and the \
             guest read {guest_epoch}, {apart} apart",
            margin = SAME_CLOCK_MARGIN.as_secs()
        );
    }
}

/// The rule, from the other side: the daemon holding the clock there is a unit of the image, so
/// it is running until a program of the guest stops it — and a client with no daemon to ask says
/// so rather than reporting a synchronisation.
#[tokio::test]
async fn stopping_the_daemon_leaves_the_client_with_nothing_to_ask() {
    let case = "a guest whose image ships the NTP daemon enabled";
    let (router, engine, image_id) = emulator();
    let instance_id = launch(&router, case, &image_id).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    let active = written_in_guest(
        &engine,
        case,
        &instance_id,
        "systemctl is-active chronyd",
    );
    assert_eq!(
        active.first().map(String::as_str),
        Some("active"),
        "case {case:?}: the unit the image ships enabled is running, got {active:?}"
    );

    let case = "a guest whose own program stopped that daemon";
    let stopped = in_guest(
        &engine,
        case,
        &instance_id,
        "systemctl stop chronyd; chronyc tracking",
    );
    assert_eq!(
        stopped.status, NO_DAEMON,
        "case {case:?}: expected the status of a client that reached no daemon, got {stopped:?}"
    );
    assert!(
        stopped
            .errors
            .iter()
            .any(|line| line.contains("506 Cannot talk to daemon")),
        "case {case:?}: expected the client's own report that it could not ask the daemon, got \
         {errors:?}",
        errors = stopped.errors
    );
    assert!(
        stopped.output.is_empty(),
        "case {case:?}: nothing of a reading that was not taken is written, got {output:?}",
        output = stopped.output
    );
    let inactive = in_guest(&engine, case, &instance_id, "systemctl is-active chronyd");
    assert_eq!(
        inactive.output.first().map(String::as_str),
        Some("inactive"),
        "case {case:?}: a stopped unit is reported inactive, got {inactive:?}"
    );

    // ... and the clock is held on the source again the moment the daemon is started again.
    let case = "a guest that started the daemon again";
    let written = written_in_guest(
        &engine,
        case,
        &instance_id,
        "systemctl start chronyd; chronyc waitsync 30 0.1 0.0 1; echo waitsync_rc=$?",
    )
    .join("\n");
    assert!(
        written.contains("waitsync_rc=0"),
        "case {case:?}: the client reaches the daemon and the clock is synchronised again, got \
         {written:?}"
    );
}
