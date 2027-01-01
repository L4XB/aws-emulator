// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: the Change Guardrails a hosted zone is CREATED with are
//! the ones its TIER includes — the two checks Route 53 manages itself — with the create's own
//! list applied over them; every other published guardrail starts off, and every single-zone
//! projection reports that per-zone posture rather than a reader's default.
//!
//! `CreateHostedZone$ChangeGuardrails` is "the optional Change Guardrails to turn on for the
//! hosted zone", and closes with "Route 53 turns on the guardrails that the tier of the
//! hosted zone includes, so you don't need to specify them" — so which guardrails a new zone
//! starts with is read off what Route 53 answers a newly created
//! zone's projection with: the two checks over the delegation data Route 53 is authoritative
//! for ON, and every guardrail that rejects a change because of what else relies on a record
//! OFF, each of those being the caller's to turn on. The
//! delegation-authority check "applies only to public hosted zones" by the same
//! documentation, so a private zone reports no entry for it at all.
//!
//! One zone created by one request is ONE row of that class, so the table below spans it:
//! the two kinds of zone, a create that names no guardrail at all, one that turns a further
//! guardrail on, and one that names a guardrail Route 53 manages — each read back
//! through the create's own answer and through `GetHostedZone`, twice, because the posture is
//! the zone's state rather than one answer's.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED,
};

use crate::hosted_zone_change_guardrails::{
    assert_set, guardrails_block, reported_set, update_guardrails,
};
use crate::hosted_zone_features_envelope::guardrails_on_a_new_zone;
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// The VPC a private row's zone is visible in — one the account HOLDS, because Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// The guardrail the richer tier alone carries and that no row names, so every row reports
/// it off: it is an opt-in check the create does not arm.
const ADVANCED_TIER_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// One row of the table: how the zone is created, and the guardrails it must then report ON.
struct PostureRow {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is a PRIVATE one, which decides both which guardrails it reports an
    /// entry for and which of them Route 53 arms.
    private: bool,
    /// The `ChangeGuardrails` entries the create carries, in the order it carries them.
    requested: &'static [(&'static str, &'static str)],
    /// The HTTP status the create must answer: 201 for a list the zone's tier and the
    /// service's own catalog admit, 400 for one they do not.
    created: u16,
    /// The guardrails every projection of the zone must then report ON BESIDE the ones its
    /// tier includes — written out per
    /// row, so the table pins the posture rather than agreeing with the service's own set.
    /// Empty for a row whose create is refused, which leaves no zone to project.
    on: &'static [&'static str],
}

/// The whole set a zone of this kind reports ON: the guardrails its tier includes
/// ([`guardrails_on_a_new_zone`]) with the ones `on` names applied over them.
fn on_over_the_starting_set<'a>(private: bool, on: &[&'a str]) -> Vec<&'a str> {
    let mut held: Vec<&'a str> = guardrails_on_a_new_zone(private).to_vec();
    for guardrail in on {
        if !held.contains(guardrail) {
            held.push(guardrail);
        }
    }
    held
}

/// The zones the table spans: both kinds, a create that names no guardrail, one that turns a
/// further guardrail on, and one that names a guardrail Route 53 manages for every zone —
/// which is refused, and so leaves no zone to report a posture.
fn posture_rows() -> [PostureRow; 5] {
    [
        PostureRow {
            case: "a public zone created with no guardrail list",
            name: "posture-public.example.com",
            private: false,
            requested: &[],
            created: 201,
            on: &[],
        },
        PostureRow {
            case: "a private zone created with no guardrail list",
            name: "posture-private.example.com",
            private: true,
            requested: &[],
            created: 201,
            on: &[],
        },
        PostureRow {
            case: "a public zone whose create turns a further guardrail on",
            name: "posture-public-extra.example.net",
            private: false,
            requested: &[("NS_OCCLUSION_CHECK", CHANGE_GUARDRAIL_ENABLED)],
            created: 201,
            on: &["NS_OCCLUSION_CHECK"],
        },
        PostureRow {
            case: "a public zone whose create names a guardrail Route 53 manages",
            name: "posture-public-off.example.org",
            private: false,
            requested: &[("NS_DELEGATION_AUTHORITY_CHECK", CHANGE_GUARDRAIL_DISABLED)],
            created: 400,
            on: &[],
        },
        PostureRow {
            case: "a private zone whose create turns a further guardrail on",
            name: "posture-private-extra.example.com",
            private: true,
            requested: &[("NS_OCCLUSION_CHECK", CHANGE_GUARDRAIL_ENABLED)],
            created: 201,
            on: &["NS_OCCLUSION_CHECK"],
        },
    ]
}

/// `CreateHostedZone` for one row: the kind of zone it names, and its guardrail list.
async fn create_row(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &PostureRow,
    caller_reference: &str,
) -> Reply {
    let kind = if row.private {
        format!(
            "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
            vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION))
        )
    } else {
        String::new()
    };
    let list = if row.requested.is_empty() {
        String::new()
    } else {
        guardrails_block(row.requested)
    };
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, caller_reference, &format!("{kind}{list}")),
    )
    .await
}

#[tokio::test]
async fn a_new_zone_is_armed_with_the_guardrails_route53_turns_on_for_a_zone_of_its_kind() {
    // The rule: the posture a create leaves is the set Route 53 arms for a zone of that KIND
    // with the create's own list applied over it, and every projection of the zone reports
    // that set. The rows span both kinds of zone and the three shapes a create's list can
    // take (absent, turning a further guardrail on, asking an always-on one off — which is
    // refused and creates no zone at all).
    let router = router();
    for (index, row) in posture_rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("posture-{index}")).await;
        assert_eq!(
            created.status, row.created,
            "case {:?}: expected {} from CreateHostedZone, got {} with body {}",
            row.case, row.created, created.status, created.body
        );
        if row.created != 201 {
            continue;
        }
        assert_set(
            row.case,
            "CreateHostedZone",
            &created,
            row.private,
            &on_over_the_starting_set(row.private, row.on),
        );

        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_set(
            row.case,
            "GetHostedZone",
            &read,
            row.private,
            &on_over_the_starting_set(row.private, row.on),
        );

        // A read is a report: reading the zone again reports the same posture, so the read
        // above armed or disarmed nothing on the way past.
        let again = get_zone(&router, &zone_id).await;
        assert_set(
            row.case,
            "GetHostedZone, read again",
            &again,
            row.private,
            &on_over_the_starting_set(row.private, row.on),
        );

        // The guardrail the entry tier does not carry is one no create of these rows arms:
        // what a create leaves on is its own list and nothing else. A private zone reports
        // no entry for a guardrail nothing turned on for it, so the check is read off the
        // public rows, where every published guardrail has an entry.
        if !row.private {
            let reported = reported_set(&again);
            let advanced = reported
                .iter()
                .find(|(name, _)| *name == ADVANCED_TIER_GUARDRAIL)
                .map(|(_, status)| *status);
            assert_eq!(
                advanced,
                Some(CHANGE_GUARDRAIL_DISABLED),
                "case {:?}: {ADVANCED_TIER_GUARDRAIL} is an opt-in check no create named, so the \
                 zone must report it {CHANGE_GUARDRAIL_DISABLED}, got {advanced:?} with body {}",
                row.case,
                again.body
            );
        }
    }
}

#[tokio::test]
async fn a_features_update_moves_the_posture_a_new_zone_was_armed_with() {
    // The same rule along the axis it generalises over: the armed set is per-zone STATE, so a
    // features update that turns a further guardrail on leaves the posture every later read
    // reports — the zone beside it in the same account keeping the set it was created with.
    let router = router();
    let row = &posture_rows()[0];
    let created = create_row(&router, row, "posture-update").await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    let untouched = create_row(
        &router,
        &PostureRow {
            case: "the zone beside the updated one",
            name: "posture-untouched.example.net",
            private: false,
            requested: &[],
            created: 201,
            on: row.on,
        },
        "posture-untouched",
    )
    .await;
    assert_eq!(
        untouched.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        untouched.status, untouched.body
    );
    let untouched_id = bare_zone_id(&untouched);

    let updated = update_guardrails(
        &router,
        &zone_id,
        &[("NS_OCCLUSION_CHECK", CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
        updated.status, updated.body
    );

    assert_set(
        "a zone whose update moved the posture it was armed with",
        "GetHostedZone",
        &get_zone(&router, &zone_id).await,
        false,
        &on_over_the_starting_set(false, &["NS_OCCLUSION_CHECK"]),
    );
    assert_set(
        "the zone beside the updated one",
        "GetHostedZone",
        &get_zone(&router, &untouched_id).await,
        false,
        &on_over_the_starting_set(false, row.on),
    );
}
