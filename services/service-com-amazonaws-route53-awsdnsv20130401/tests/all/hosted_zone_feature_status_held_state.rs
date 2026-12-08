// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the feature statuses a hosted-zone projection
//! reports: a projection reports a feature's status only where the zone HOLDS state for
//! that feature, and the status it reports is the state that held setting is in — so a
//! zone nothing has configured the feature on reports NO status for it, on its own read as
//! in the account-wide listings, while the `Features` container around it is still opened.
//!
//! That is the difference between "never configured" and "explicitly off": the OFF status
//! is a state a zone reaches by being DISABLED, so the same zone reports nothing before an
//! update and the OFF status once an accepted disable has settled on it. A client that
//! drives the toggle off what it read therefore sees the enable it has to make, instead of
//! a posture nothing configured.
//!
//! One zone read by one operation is ONE row of that class, so the tables below span it:
//! the states a zone's accelerated-recovery setting can be in (none at all, both settings
//! while they are still moving and both once they have settled) crossed with zones
//! differing in label count, in trailing dot, in whether they carry a comment, in whether
//! the config block names the public flag at all and in public/private — each asserted on
//! every reader that projects a `HostedZone`: the create, the single read, the comment
//! update and both listings.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, ACCELERATED_RECOVERY_DISABLING, ACCELERATED_RECOVERY_ENABLED,
    ACCELERATED_RECOVERY_ENABLING,
};

// The zone shapes, the readers, the request bodies and the poll-until-condition loop all
// come from the sibling hosted-zone suites, so no copy of any of them lives here.
use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{
    canonical_name, hosted_zone_blocks, update_comment, update_features,
};
use crate::hosted_zone_records::{call, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, create_zone, get_zone, vpc_block, HOME_REGION};

/// The VPC the private row's zone is visible in. Which VPC it is is immaterial to the
/// rule — a private zone names one, and the feature cannot be configured on it either way
/// — but it has to be one the account HOLDS, because Route 53 resolves the VPC a
/// private-zone create names against the account's own Amazon EC2 inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-4c3b2a19";

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` block a PUBLIC row's create carries, if any.
    config: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in. The feature
    /// cannot be configured on such a zone, so it never holds a setting of it.
    private: bool,
}

impl ZoneRow {
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block this row's create
    /// carries.
    fn config_block(&self) -> String {
        if self.private {
            return format!(
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
                vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION))
            );
        }
        self.config.to_string()
    }
}

/// The zones every table below spans: label count, trailing dot, comment, an explicit
/// public flag and public/private differ from row to row.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "held-plain.example.com",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone created with a comment",
            name: "held-commented.example.net",
            config: "<HostedZoneConfig><Comment>a comment</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone whose name carries the trailing dot",
            name: "zone.sub.held.example.org.",
            config: "",
            private: false,
        },
        ZoneRow {
            case: "a public zone whose config names the public flag explicitly",
            name: "held-explicit.example.com",
            config: "<HostedZoneConfig><PrivateZone>false</PrivateZone></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a private zone, which the feature cannot be configured on",
            name: "held-private.example.com",
            config: "",
            private: true,
        },
    ]
}

/// One state a zone's accelerated-recovery setting can be in: the settings an accepted
/// update is asked for to reach it, and the status every reader must then report.
struct HeldState {
    case: &'static str,
    /// The settings to ask `UpdateHostedZoneFeatures` for, in order.
    updates: &'static [bool],
    /// The status every reader must report for a zone in this state, which is also the
    /// status to wait for before they are asserted: `None` for a zone that holds no
    /// setting of the feature at all, and so has nothing to settle.
    expected: Option<&'static str>,
}

/// The settled states of the setting, plus the state a zone is created in. The MOVING
/// states are the second test's, because a reader looked at later would already have seen
/// the zone settle.
fn settled_states() -> [HeldState; 3] {
    [
        HeldState {
            case: "nothing ever configured the feature",
            updates: &[],
            expected: None,
        },
        HeldState {
            case: "an accepted enable that settled",
            updates: &[true],
            expected: Some(ACCELERATED_RECOVERY_ENABLED),
        },
        HeldState {
            case: "an accepted enable and then an accepted disable, both settled",
            updates: &[true, false],
            expected: Some(ACCELERATED_RECOVERY_DISABLED),
        },
    ]
}

/// The `AcceleratedRecoveryStatus` values a reply reports, in document order — one per
/// `Features` container that carries the member, and none at all for a reply whose
/// containers report no status for the feature.
fn reported_statuses(reply: &Reply) -> Vec<&str> {
    reply.all("Features/AcceleratedRecoveryStatus")
}

/// Assert the ONE zone a reply projects reports `expected` for the feature, and that the
/// container is still OPENED whether or not it carries the member: the absence under test
/// is the member's, not the container's.
fn assert_single_zone(case: &str, reader: &str, reply: &Reply, expected: Option<&str>) {
    let seen = reported_statuses(reply);
    let want: Vec<&str> = expected.into_iter().collect();
    assert_eq!(
        seen, want,
        "case {case:?} read by {reader}: expected the Features container to report \
         {expected:?} for the accelerated-recovery feature, got {seen:?}; body {}",
        reply.body
    );
    assert!(
        reply.body.contains("<Features"),
        "case {case:?} read by {reader}: the Features container must still be opened; body {}",
        reply.body
    );
}

/// The `AcceleratedRecoveryStatus` a listing reports for the zone it projects under
/// `name`, read INSIDE that zone's own element so no zone can be credited with another's
/// status.
fn listed_status(case: &str, listed: &Reply, name: &str) -> Option<String> {
    let zone = hosted_zone_blocks(&listed.body)
        .into_iter()
        .find(|zone| element_text(zone, "Name").as_deref() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must project the zone {name:?}; body {}",
                listed.body
            )
        });
    element_text(zone, "AcceleratedRecoveryStatus")
}

/// Create one row's zone, drive it to `state` through the API alone and return its bare
/// id. A private zone's update is refused, so such a zone holds no setting whatever the
/// state asked for.
async fn seed_zone(
    router: &MultiServiceRouter,
    row: &ZoneRow,
    state: &HeldState,
    reference: &str,
) -> String {
    let created = create_zone(router, row.name, reference, &row.config_block()).await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    let zone_id = bare_zone_id(&created);
    // A zone is created holding no setting of the feature, whatever its config block
    // says, so the create's own projection reports no status for it.
    assert_single_zone(row.case, "CreateHostedZone", &created, None);

    for enable in state.updates {
        let reply = update_features(router, &zone_id, *enable).await;
        let expected = if row.private { 400 } else { 200 };
        assert_eq!(
            reply.status, expected,
            "case {:?}: expected {expected} from UpdateHostedZoneFeatures(enable={enable}), \
             got {} with body {}",
            row.case, reply.status, reply.body
        );
    }
    zone_id
}

// ---------------------------------------------------------------------------
// Every reader reports the status the zone HOLDS, and none while it holds none
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_reader_reports_only_the_status_the_zone_holds() {
    // The rule: the status is the state the zone HOLDS for the feature, so a zone an
    // accepted update settled reports that setting's status and a zone nothing configured
    // reports no status at all — the same answer from every reader, because they all
    // project the same zone. The rows cross the states the setting can be settled in
    // (none, on, off) with every zone of the table.
    for state in settled_states() {
        for (index, row) in zone_rows().iter().enumerate() {
            // One zone per cell, in its own store, so no cell can read what another left.
            let router = router();
            let case = format!("{} with {}", row.case, state.case);
            let zone_id = seed_zone(&router, row, &state, &format!("held-{index}")).await;
            // A private zone's updates were all refused, so it holds no setting whatever
            // this row asked for.
            let expected = if row.private { None } else { state.expected };

            if let Some(want) = expected {
                let (status, body) = poll_until_status(&router, &zone_id, want).await;
                assert_eq!(
                    status.as_deref(),
                    Some(want),
                    "case {case:?}: the zone must reach {want}, got {status:?}; body {body}"
                );
            }

            let read = get_zone(&router, &zone_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200 from GetHostedZone, got {} with body {}",
                read.status, read.body
            );
            assert_single_zone(&case, "GetHostedZone", &read, expected);

            // A read is a report: reading again reports the same thing, so no reader
            // configured anything on the way past.
            let again = get_zone(&router, &zone_id).await;
            assert_single_zone(&case, "GetHostedZone, read again", &again, expected);

            let updated = update_comment(&router, &zone_id, "a later comment").await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
                updated.status, updated.body
            );
            assert_single_zone(&case, "UpdateHostedZoneComment", &updated, expected);

            // Both listings project the zone from the same state, each row filled from
            // the zone it names.
            for (reader, uri) in [
                ("ListHostedZones", "/2013-04-01/hostedzone"),
                ("ListHostedZonesByName", "/2013-04-01/hostedzonesbyname"),
            ] {
                let listed = call(&router, "GET", uri, "").await;
                assert_eq!(
                    listed.status, 200,
                    "case {case:?}: expected 200 from {reader}, got {} with body {}",
                    listed.status, listed.body
                );
                let seen = listed_status(&case, &listed, &canonical_name(row.name));
                assert_eq!(
                    seen.as_deref(),
                    expected,
                    "case {case:?} read by {reader}: expected {expected:?} for the zone's own \
                     accelerated-recovery status, got {seen:?}; body {}",
                    listed.body
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// One zone, before and after: never configured and explicitly off differ
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_zone_reports_no_status_before_the_disable_that_makes_it_report_the_off_one() {
    // The point of the rule, on ONE zone: it reports no status while nothing configured
    // the feature, and the OFF status once an accepted disable has settled on it — so the
    // two states a client has to tell apart are reported differently by the same reader.
    // The rows span the zones the feature can be configured on.
    let router = router();
    for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
        let created = create_zone(
            &router,
            row.name,
            &format!("before-after-{index}"),
            &row.config_block(),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);

        let before = get_zone(&router, &zone_id).await;
        assert_single_zone(row.case, "GetHostedZone before any update", &before, None);

        for (enable, settles_at) in [
            (true, ACCELERATED_RECOVERY_ENABLED),
            (false, ACCELERATED_RECOVERY_DISABLED),
        ] {
            let reply = update_features(&router, &zone_id, enable).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected 200 from UpdateHostedZoneFeatures(enable={enable}), got {} \
                 with body {}",
                row.case, reply.status, reply.body
            );
            let (status, body) = poll_until_status(&router, &zone_id, settles_at).await;
            assert_eq!(
                status.as_deref(),
                Some(settles_at),
                "case {:?}: the zone must reach {settles_at}, got {status:?}; body {body}",
                row.case
            );
        }

        // The same reader, the same zone: the OFF status now, where it reported nothing
        // before the toggle.
        let after = get_zone(&router, &zone_id).await;
        assert_single_zone(
            row.case,
            "GetHostedZone after a settled disable",
            &after,
            Some(ACCELERATED_RECOVERY_DISABLED),
        );
    }
}

// ---------------------------------------------------------------------------
// While a setting is still propagating, the MOVING status is what is held
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_zone_still_moving_to_a_setting_reports_the_moving_status() {
    // The same rule for the states a zone passes THROUGH: the status reported is the one
    // the held setting is in, so the read that follows the call that started the move
    // reports the moving status — never the settled one, and never nothing. The rows are
    // the settings an update can ask for, crossed with the zones the feature applies to.
    for (case, updates, moving_to) in [
        ("an enable that just started", &[true][..], ACCELERATED_RECOVERY_ENABLING),
        (
            "a disable that just started",
            &[true, false][..],
            ACCELERATED_RECOVERY_DISABLING,
        ),
    ] {
        for (index, row) in zone_rows().iter().filter(|row| !row.private).enumerate() {
            let router = router();
            let case = format!("{} with {case}", row.case);
            let created = create_zone(
                &router,
                row.name,
                &format!("moving-{index}"),
                &row.config_block(),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: expected 201 from CreateHostedZone, got {} with body {}",
                created.status, created.body
            );
            let zone_id = bare_zone_id(&created);

            // Every update but the last is waited out, so the last one is the move the
            // read below observes.
            let (last, earlier) = updates
                .split_last()
                .expect("every row asks for at least one setting");
            for enable in earlier {
                let reply = update_features(&router, &zone_id, *enable).await;
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected 200 from UpdateHostedZoneFeatures(enable={enable}), \
                     got {} with body {}",
                    reply.status, reply.body
                );
                let want = if *enable {
                    ACCELERATED_RECOVERY_ENABLED
                } else {
                    ACCELERATED_RECOVERY_DISABLED
                };
                let (status, body) = poll_until_status(&router, &zone_id, want).await;
                assert_eq!(
                    status.as_deref(),
                    Some(want),
                    "case {case:?}: the zone must reach {want}, got {status:?}; body {body}"
                );
            }

            let reply = update_features(&router, &zone_id, *last).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200 from UpdateHostedZoneFeatures(enable={last}), got {} \
                 with body {}",
                reply.status, reply.body
            );
            // The propagation span is never zero, so the zone is reported MOVING to the
            // setting straight after the call that started it.
            let moving = get_zone(&router, &zone_id).await;
            assert_single_zone(&case, "GetHostedZone", &moving, Some(moving_to));
        }
    }
}
