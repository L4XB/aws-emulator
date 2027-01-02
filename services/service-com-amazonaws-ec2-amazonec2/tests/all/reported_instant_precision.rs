// SPDX-License-Identifier: CC0-1.0

//! The PRECISION an instant leaves this service at.
//!
//! RULE: EC2 writes every timestamp member of a response as ISO 8601 UTC with exactly three
//! fractional-second digits and a `Z` zone — `YYYY-MM-DDTHH:MM:SS.mmmZ` — whatever precision
//! the instant behind the member holds, and wherever the member sits in the body. A finer
//! instant is reported truncated to its whole milliseconds; one that falls on the second is
//! reported with the `.000` group rather than with no fractional group at all. It is the form
//! the API Reference gives for every instant it writes an example of
//! (`DescribeSnapshotsRequest$Filters`' `start-time`: "2013-09-15T17:15:20.000Z";
//! `DescribeImagesRequest$Filters`' deprecation time: "the UTC time zone
//! (YYYY-MM-DDThh:mm:ss.sssZ), for example, 2023-09-29T11:04:43.305Z").
//!
//! The rows differ along what the rule generalises over:
//!
//! 1. the sub-second content of the instant — none at all, a tenth, whole milliseconds, a
//!    single millisecond, a fraction finer than a millisecond, and the finest a clock reads —
//!    asserted as the exact text a report carries for a STORED instant;
//! 2. which member and which operation reports it, and how deep it sits: an operation's own
//!    member (`CreateVolume`'s `createTime`, `CreateSnapshot`'s `startTime`), a member of a
//!    reported shape inside a list (`DescribeVolumes`, `DescribeSnapshots`), two members of one
//!    reported shape (a snapshot's `startTime` and `completionTime`), and a member of a
//!    PUBLISHED record this emulator did not mint (`DescribeFpgaImages`, whose catalog dates
//!    fall on a whole second), over instants the clock read rather than a test wrote.

use std::time::{Duration, UNIX_EPOCH};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The fixed instant the stored rows below are started at: 2026-01-02T03:04:05Z as epoch
/// seconds. Fixed rather than read off the clock, so each row's expected text is the
/// calendar's and not one run's.
const STORED_SECONDS: i64 = 1_767_323_045;

/// The second that instant falls on, as a report writes it up to the fractional group.
const STORED_STEM: &str = "2026-01-02T03:04:05";

/// One `action` call signed for the Region this suite works in.
async fn op(router: &MultiServiceRouter, action: &str, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Whether `text` is an instant in the form the rule names: `YYYY-MM-DDTHH:MM:SS.mmmZ`, with
/// exactly three fractional digits and the `Z` zone.
///
/// Checked as the FORM rather than by re-parsing: a parser accepts every width RFC 3339 admits,
/// and the width is what is under test here.
fn is_fixed_width(text: &str) -> bool {
    let Some(body) = text.strip_suffix('Z') else {
        return false;
    };
    let Some((second, fraction)) = body.rsplit_once('.') else {
        return false;
    };
    fraction.len() == 3
        && fraction.bytes().all(|digit| digit.is_ascii_digit())
        && second.len() == STORED_STEM.len()
        && second.as_bytes()[10] == b'T'
}

/// Assert that every value of `member` in `body` is an instant in that form, and that there is
/// at least one — a member reported as nothing at all would satisfy the form vacuously.
fn assert_fixed_width(case: &str, member: &str, body: &str) {
    let reported = elements(body, member);
    assert!(
        !reported.is_empty(),
        "case {case:?}: expected the response to report {member}, got {body}"
    );
    for value in &reported {
        assert!(
            is_fixed_width(value),
            "case {case:?}: expected {member} as ISO 8601 UTC with exactly three fractional \
             digits and a Z, got {value:?}"
        );
    }
}

/// Create one volume in the Region's first zone and answer its id.
async fn create_volume(router: &MultiServiceRouter, case: &str) -> String {
    let params = vec![p("AvailabilityZone", zone_name(0)), p("Size", "1")];
    let (status, body) = op(router, "CreateVolume", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVolume must succeed, got {status} with body {body}"
    );
    assert_fixed_width(case, "createTime", &body);
    element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports the volume it minted"))
}

/// Store one COMPLETED snapshot of `volume_id` started at `STORED_SECONDS` plus `nanos`, and
/// answer its id.
///
/// Seeded through the store rather than by timing a create, so the instant under test is one
/// this suite chose and the case never depends on how fast the host runs: the completion the
/// clock owes it is already due, so the record reports both of its instants.
fn stored_snapshot(engine: &engine::InMemoryEngine, volume_id: &str, nanos: u32) -> String {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let view = ec2::state::SnapshotView {
        volume_id: Some(volume_id.to_string()),
        volume_size: Some(1),
        owner_id: Some(engine::emulator_account_id().to_string()),
        encrypted: Some(false),
        ..Default::default()
    };
    let started_at = UNIX_EPOCH
        + Duration::new(
            u64::try_from(STORED_SECONDS).expect("an instant after the Unix epoch"),
            nanos,
        );
    store.insert_snapshot_completing_at(REGION, view, started_at, std::time::Instant::now())
}

/// RULE, over the sub-second content of a STORED instant: the report carries that instant's
/// whole milliseconds, three digits of them, for every fraction an instant can hold.
#[tokio::test]
async fn a_reported_instant_carries_the_whole_milliseconds_of_the_instant_stored() {
    // (case, the sub-second part of the stored instant, the fractional group reported)
    let rows: [(&str, u32, &str); 8] = [
        ("an instant on the second", 0, "000"),
        ("a single millisecond", 1_000_000, "001"),
        ("a tenth of a second", 400_000_000, "400"),
        ("whole milliseconds", 250_000_000, "250"),
        ("the last whole millisecond of the second", 999_000_000, "999"),
        (
            "a fraction finer than a millisecond, which is truncated",
            123_456_000,
            "123",
        ),
        (
            "a fraction under a millisecond, which truncates to none",
            999_999,
            "000",
        ),
        (
            "the finest fraction an instant holds",
            999_999_999,
            "999",
        ),
    ];

    let (router, engine) = super::ec2_query::emulator();
    let volume_id = create_volume(&router, "the volume the stored snapshots are taken of").await;

    for (case, nanos, fraction) in rows {
        let snapshot_id = stored_snapshot(&engine, &volume_id, nanos);
        let (status, body) = op(&router, "DescribeSnapshots", &[p("SnapshotId.1", &snapshot_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSnapshots must succeed, got {status} with body {body}"
        );
        let expected = format!("{STORED_STEM}.{fraction}Z");
        for member in ["startTime", "completionTime"] {
            let reported = element(&body, member).unwrap_or_else(|| {
                panic!("case {case:?}: expected a completed snapshot to report {member}: {body}")
            });
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} {expected:?}, got {reported:?}"
            );
        }
    }
}

/// RULE, over the members and operations of the EBS surface: every instant the create and the
/// read of a volume and of its snapshot report is written in that one form, over instants the
/// CLOCK read.
#[tokio::test]
async fn every_instant_the_ebs_surface_reports_is_written_in_one_form() {
    let case = "a volume and the snapshot taken of it";
    let (router, _engine) = super::ec2_query::emulator();
    let volume_id = create_volume(&router, case).await;

    let (status, body) = op(&router, "DescribeVolumes", &[p("VolumeId.1", &volume_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeVolumes must succeed, got {status} with body {body}"
    );
    assert_fixed_width(case, "createTime", &body);

    let (status, body) = op(&router, "CreateSnapshot", &[p("VolumeId", &volume_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSnapshot must succeed, got {status} with body {body}"
    );
    assert_fixed_width(case, "startTime", &body);
    let snapshot_id = element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSnapshot reports the snapshot it minted"));

    // The completion is a move the CLOCK owes the snapshot, so this waits for the member to be
    // reported at all rather than for a span of time.
    let deadline = std::time::Instant::now() + super::ec2_query::poll_deadline();
    let completion = loop {
        let (status, body) = op(
            &router,
            "DescribeSnapshots",
            &[p("SnapshotId.1", &snapshot_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSnapshots must succeed, got {status} with body {body}"
        );
        assert_fixed_width(case, "startTime", &body);
        if let Some(completion) = element(&body, "completionTime") {
            break completion;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the snapshot must complete and report its completionTime, got {body}"
        );
        tokio::time::sleep(super::ec2_query::POLL_INTERVAL).await;
    };
    assert!(
        is_fixed_width(&completion),
        "case {case:?}: expected completionTime as ISO 8601 UTC with exactly three fractional \
         digits and a Z, got {completion:?}"
    );
}

/// RULE, over a record this emulator did not mint: the published FPGA image catalog dates fall
/// on a whole second, and the report carries each of them with the `.000` group — the padding
/// the form requires, on an operation the EBS surface has nothing to do with.
///
/// The expected text is the catalog's own published date
/// (`crate::state::published_fpga_images`), which states it in that same form.
#[tokio::test]
async fn a_published_catalog_date_on_a_whole_second_is_reported_with_three_digits() {
    let case = "the published FPGA image catalog";
    let (router, _engine) = super::ec2_query::emulator();
    let (status, body) = op(
        &router,
        "DescribeFpgaImages",
        &[p("Owner.1", "aws-marketplace")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFpgaImages must succeed, got {status} with body {body}"
    );
    for member in ["createTime", "updateTime"] {
        assert_fixed_width(case, member, &body);
        for value in elements(&body, member) {
            assert!(
                value.ends_with(".000Z"),
                "case {case:?}: a catalog date falls on a whole second, so {member} carries the \
                 `.000` group, got {value:?}"
            );
        }
    }
}

/// A timestamp FILTER compares against the instant as the report carries it: the value a caller
/// reads off a response and sends straight back selects the resource it was read from.
///
/// The rows differ along which spelling of one instant the caller sends — the millisecond form
/// the response carries, and the same instant with no fractional group at all, which is what
/// RFC 3339 writes for an instant on the second and what the API Reference's own filter
/// examples are written in.
#[tokio::test]
async fn a_timestamp_filter_compares_against_the_reported_instant() {
    let case = "the create-time of a stored volume";
    let (router, engine) = super::ec2_query::emulator();
    let volume_id = create_volume(&router, case).await;
    let snapshot_id = stored_snapshot(&engine, &volume_id, 0);

    let (status, body) = op(
        &router,
        "DescribeSnapshots",
        &[p("SnapshotId.1", &snapshot_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSnapshots must succeed, got {status} with body {body}"
    );
    let reported = element(&body, "startTime")
        .unwrap_or_else(|| panic!("case {case:?}: the report carries a startTime: {body}"));

    let whole_second = format!("{STORED_STEM}Z");
    for (spelling, value) in [
        ("the form the response carries", reported.as_str()),
        ("the spelling with no fractional group", whole_second.as_str()),
    ] {
        let (status, body) = op(
            &router,
            "DescribeSnapshots",
            &[
                p("Owner.1", "self"),
                p("Filter.1.Name", "start-time"),
                p("Filter.1.Value.1", value),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {spelling:?}: DescribeSnapshots must succeed, got {status} with body {body}"
        );
        let selected = elements(&body, "snapshotId");
        assert!(
            selected.contains(&snapshot_id),
            "case {spelling:?}: expected the start-time filter {value:?} to select \
             {snapshot_id}, got {selected:?}"
        );
    }

    let (status, body) = op(
        &router,
        "DescribeSnapshots",
        &[
            p("Owner.1", "self"),
            p("Filter.1.Name", "start-time"),
            p("Filter.1.Value.1", "2020-01-01T00:00:00.000Z"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "another instant: DescribeSnapshots must succeed, got {status} with body {body}"
    );
    let selected = elements(&body, "snapshotId");
    assert!(
        !selected.contains(&snapshot_id),
        "another instant: expected no snapshot to be selected by an instant none was started \
         at, got {selected:?}"
    );
}
