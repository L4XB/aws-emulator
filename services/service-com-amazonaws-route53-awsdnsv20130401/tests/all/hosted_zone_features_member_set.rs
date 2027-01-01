// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of WHICH members a single-zone projection's `Features` container
//! carries, as the whole member set rather than one member at a time.
//!
//! THE RULE: `HostedZone$Features` is "the features configuration for the hosted zone", so
//! every projected zone carries the container, and what is INSIDE it is the status of each
//! feature a zone of its KIND has:
//!
//! * a PUBLIC zone carries the Change History status its tier decides, one entry per
//!   change guardrail of the service's catalog, and the accelerated-recovery status that
//!   zone is in — the status an accepted `UpdateHostedZoneFeatures` left, and the off status
//!   until one has;
//! * a PRIVATE zone is "visible only in the VPCs that you specify"
//!   (`HostedZoneConfig$PrivateZone`): the one feature documented for such a zone is public
//!   DNS fallback, "supported only for private hosted zones"
//!   (`CreateHostedZone$EnablePublicDNSFallback`), so it reports the status that feature is
//!   in — off until a request turns it on — beside the Change History status its tier decides
//!   and an entry for each guardrail that applies
//!   to it, and no status of a feature only a public zone has;
//! * no projection carries `FailureReasons`, because no features change this
//!   store accepts fails, nor the member its kind of zone has no feature for.
//!
//! The member names are written out here from
//! `smithy_query(query="shape", shape="com.amazonaws.route53#HostedZoneFeatures")` rather
//! than read off the service, so a projection that grows or drops a member fails.
//!
//! The rows span what the rule generalises over: public and private zones, one to three
//! labels, with and without a comment, with and without a trailing dot, and the VPC Region
//! a private zone names; the readers span every single-zone projection of a `HostedZone`,
//! with the account-wide listing beside them — one shape, so a row carries the member set
//! of its own kind of zone too.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{
    features_of, hosted_zone_blocks, update_comment, update_features,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, get_zone};

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_DISABLED, ACCELERATED_RECOVERY_ENABLED, PUBLIC_DNS_FALLBACK_DISABLED,
};

/// The member of `HostedZoneFeatures` only a PRIVATE zone carries: public DNS fallback is
/// "supported only for private hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`), so
/// such a zone reports "the current status of public DNS fallback for the hosted zone"
/// (`HostedZoneFeatures$PublicDNSFallbackStatus`) — the off status until a request turns it
/// on — and a public zone reports no status of it.
const MEMBER_ONLY_A_PRIVATE_ZONE_CARRIES: &str = "PublicDNSFallbackStatus";

/// The member of `HostedZoneFeatures` only a PUBLIC zone carries: accelerated recovery lets a
/// caller "update DNS records in your public hosted zone even
/// when the us-east-1 region is unavailable" (`UpdateHostedZoneFeatures`, which refuses to
/// configure it on a private zone at all), so a public zone reports the status an accepted
/// update left it in — the off status until one has — and a private zone
/// reports no status of it.
const MEMBER_ONLY_A_PUBLIC_ZONE_CARRIES: &str = "AcceleratedRecoveryStatus";

/// The members of `HostedZoneFeatures` EVERY single-zone projection carries: the guardrail
/// set, which a public zone reports the whole catalog in and a private zone the entries that
/// apply to it, and the Change History status the zone's tier decides.
const MEMBERS_EVERY_ZONE_CARRIES: [&str; 2] = ["ChangeGuardrails", "ChangeHistory"];

/// The member of `HostedZoneFeatures` no single-zone projection carries: the failure
/// reasons of a features change that failed.
const MEMBERS_NO_READER_CARRIES: [&str; 1] = ["FailureReasons"];

/// One zone of the table: how it is created, and whether it is private.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig` (and, for a private zone, `VPC`) block the create carries.
    extra: &'static str,
    private: bool,
}

/// The zones the table spans.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "member-set-plain.example.com",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a three-label public zone with a comment",
            name: "zone.sub.member-set.example.net",
            extra: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            private: false,
        },
        ZoneRow {
            case: "a public zone named with a trailing dot",
            name: "member-set-dotted.example.org.",
            extra: "",
            private: false,
        },
        ZoneRow {
            case: "a private zone with one VPC",
            name: "member-set-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            private: true,
        },
        ZoneRow {
            case: "a private zone with a comment, in another Region",
            name: "member-set-private-commented.example.co.uk",
            extra: "<HostedZoneConfig><Comment>private</Comment>\
                    <PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>",
            private: true,
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_zone(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, row.extra),
    )
    .await
}

/// Assert one container carries exactly the members a zone of this kind reports while
/// nothing has configured the accelerated-recovery feature on it. `private` is the zone's
/// kind, which decides the fallback member.
fn assert_member_set(case: &str, container: &str, private: bool) {
    for member in MEMBERS_NO_READER_CARRIES {
        assert!(
            !container.contains(&format!("<{member}>")),
            "case {case:?}: no projection reports {member}, got {container:?}"
        );
    }
    for member in MEMBERS_EVERY_ZONE_CARRIES {
        assert!(
            container.contains(&format!("<{member}>")),
            "case {case:?}: {member} is reported for every zone, got {container:?}"
        );
    }
    // The feature documented for a PUBLIC zone: such a zone has it, so it reports the status
    // it is in, off until a request asks for it, and a private zone — which the update refuses
    // to configure it on — reports none.
    let accelerated = element_text(container, MEMBER_ONLY_A_PUBLIC_ZONE_CARRIES);
    assert_eq!(
        accelerated.as_deref(),
        (!private).then_some(ACCELERATED_RECOVERY_DISABLED),
        "case {case:?}: {MEMBER_ONLY_A_PUBLIC_ZONE_CARRIES} is reported for every public zone \
         and for no private one, got {accelerated:?} in {container:?}"
    );
    // The one member documented FOR a private zone: such a zone has the feature, so it
    // reports the status it is in, off until a request turns it on, and a public zone — which
    // the feature is not supported for — reports none.
    let fallback = element_text(container, MEMBER_ONLY_A_PRIVATE_ZONE_CARRIES);
    assert_eq!(
        fallback.as_deref(),
        private.then_some(PUBLIC_DNS_FALLBACK_DISABLED),
        "case {case:?}: {MEMBER_ONLY_A_PRIVATE_ZONE_CARRIES} is reported for every private zone \
         and for no public one, got {fallback:?} in {container:?}"
    );
}

#[tokio::test]
async fn every_single_zone_projection_carries_the_member_set_of_its_kind_of_zone() {
    let router = router();
    let rows = zone_rows();

    for (index, row) in rows.iter().enumerate() {
        let created = create_zone(&router, row, &format!("member-set-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );

        for (reader, reply) in [
            ("CreateHostedZone", &created),
            ("GetHostedZone", &read),
            ("UpdateHostedZoneComment", &updated),
        ] {
            let case = format!("{} projected by {reader}", row.case);
            // The container itself is reported for every zone, carrying that zone's own
            // statuses.
            assert!(
                reply.body.contains("<Features"),
                "case {case:?}: every projected zone opens its Features container; body {}",
                reply.body
            );
            let container = features_of(&case, reply, 1)[0];
            assert_member_set(&case, container, row.private);
        }
    }

    // And the account-wide listing is no second projection: `HostedZone` is one shape, so a
    // row carries the member set of its own kind of zone, exactly as that zone's read does.
    // Each row's kind is read off the row itself, so the assertion does not depend on the
    // order the listing serves the account in.
    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "the account-wide listing: expected 200, got {} with body {}",
        listed.status, listed.body
    );
    let projected = hosted_zone_blocks(&listed.body);
    assert_eq!(
        projected.len(),
        rows.len(),
        "the account-wide listing: expected one row per zone of the account ({}), got {}; \
         body {}",
        rows.len(),
        projected.len(),
        listed.body
    );
    for block in projected {
        let name = element_text(block, "Name").unwrap_or_else(|| {
            panic!("the account-wide listing: every row carries its Name; row {block:?}")
        });
        let private = element_text(block, "PrivateZone").as_deref() == Some("true");
        let container = element_text(block, "Features").unwrap_or_else(|| {
            panic!("the account-wide listing: every row carries its Features; row {block:?}")
        });
        assert_member_set(
            &format!("{name} projected by ListHostedZones"),
            &container,
            private,
        );
    }
}

#[tokio::test]
async fn the_configured_zone_is_the_one_whose_status_moves() {
    // The contrast that makes the member above a report of the zone rather than a constant:
    // once an accepted `UpdateHostedZoneFeatures` has turned accelerated recovery on for a
    // zone, every projection of THAT zone reports the on status, while the zone beside it,
    // which nothing configured, still reports the off status. The rows are the public zones
    // of the table, which are the zones the feature can be configured on.
    let router = router();
    let rows = zone_rows();
    let public: Vec<&ZoneRow> = rows.iter().filter(|row| !row.private).collect();
    let untouched = {
        let created = create_zone(&router, public[0], "configured-contrast-untouched").await;
        assert_eq!(
            created.status, 201,
            "the contrast zone: expected 201 from CreateHostedZone, got {} with body {}",
            created.status, created.body
        );
        bare_zone_id(&created)
    };

    for (index, row) in public.iter().enumerate().skip(1) {
        let created = create_zone(&router, row, &format!("configured-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let accepted = update_features(&router, &zone_id, true).await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            row.case, accepted.status, accepted.body
        );
        // Looked for until the setting has settled, so the member asserted on below is
        // there whatever the propagation span is showing on this host.
        let (status, body) =
            poll_until_status(&router, &zone_id, ACCELERATED_RECOVERY_ENABLED).await;
        assert_eq!(
            status.as_deref(),
            Some(ACCELERATED_RECOVERY_ENABLED),
            "case {:?}: the zone must reach {ACCELERATED_RECOVERY_ENABLED}, got {status:?}; \
             body {body}",
            row.case
        );

        let read = get_zone(&router, &zone_id).await;
        let updated = update_comment(&router, &zone_id, "a later comment").await;
        for (reader, reply) in [("GetHostedZone", &read), ("UpdateHostedZoneComment", &updated)] {
            let case = format!("{} projected by {reader}", row.case);
            let container = features_of(&case, reply, 1)[0];
            let seen = element_text(container, MEMBER_ONLY_A_PUBLIC_ZONE_CARRIES);
            assert_eq!(
                seen.as_deref(),
                Some(ACCELERATED_RECOVERY_ENABLED),
                "case {case:?}: a zone an accepted enable settled on reports \
                 {ACCELERATED_RECOVERY_ENABLED}, got {seen:?} in {container:?}"
            );
        }
    }

    // The zone nothing configured still reports the off status, so the member tracks the
    // zone and not the account.
    let read = get_zone(&router, &untouched).await;
    let container = features_of("the contrast zone", &read, 1)[0];
    let seen = element_text(container, MEMBER_ONLY_A_PUBLIC_ZONE_CARRIES);
    assert_eq!(
        seen.as_deref(),
        Some(ACCELERATED_RECOVERY_DISABLED),
        "the contrast zone: a zone nothing configured the feature on reports it off, \
         got {seen:?} in {container:?}"
    );
}
