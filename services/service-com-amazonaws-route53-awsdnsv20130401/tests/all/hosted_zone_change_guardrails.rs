// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: which CHANGE GUARDRAILS a hosted zone has turned on is
//! per-zone state — the set Route 53 turns on for a new zone, changed by the two requests
//! that carry a `ChangeGuardrails` list — and it is read back by every single-zone
//! projection of that zone.
//!
//! `CreateHostedZone$ChangeGuardrails` ("Specify the optional Change Guardrails to turn on
//! for the hosted zone. Each entry specifies the name and status of a guardrail") and
//! `UpdateHostedZoneFeatures$ChangeGuardrails` ("Specify the Change Guardrails to turn on
//! or off for the hosted zone … Guardrails that aren't in the request keep their current
//! status") are the two requests that change it, so the status a read reports for a
//! guardrail is the one the last accepted request left — and a guardrail no accepted
//! request named keeps the status it had, which for a new zone is the one Route 53 created
//! it with.
//!
//! Where the rule STOPS is the catalog's own: a guardrail Route 53 manages itself is not
//! one a request can turn on or off, a guardrail the zone's TIER does not carry cannot be
//! asked for either ("the tier of the hosted zone determines which guardrails it includes
//! and which ones you can turn on", `ChangeGuardrail$Name`), and a guardrail documented as
//! applying only to public hosted zones is reported for no private one and may not be named
//! by a request against one.
//!
//! One guardrail named by one request is ONE row of that class, so the tables below span
//! it: the subsets a request can name (one entry, several, every guardrail the zone's tier
//! carries, in the published order and against it), both statuses an entry can ask for, and
//! the two requests that carry the list, each read back through the create's own answer,
//! the single read and the comment update, because the rule is about the zone's state
//! rather than about one operation.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
    HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_change_history::update_tier_ok;
use crate::hosted_zone_features_envelope::{
    expected_guardrail_set, guardrails_on_a_new_zone, update_comment,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// The VPC the private row's zone is visible in — one the account HOLDS, because Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// A guardrail Route 53 MANAGES for every hosted zone, which no request may turn on or off.
///
/// Source: `ChangeGuardrail$Name`, whose text for it is that it "rejects an NS record whose
/// value looks like a Route 53 name server but isn't one" — a check over Route 53's own
/// name-server namespace rather than over anything about the zone — and the refusal Route 53
/// answers a request naming it with, quoted in [`always_on_refusal`] below.
const ALWAYS_ON_GUARDRAIL: &str = "NS_FORMAT_CHECK";

/// A guardrail only the richer tier carries, which a request against a zone in the entry
/// tier may not name.
const ADVANCED_TIER_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// A guardrail the entry tier carries, so a zone created in it may turn it on.
const ENTRY_TIER_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// A guardrail that applies only to PUBLIC hosted zones: a request against a public zone may
/// name it, a request against a private one may not, and no projection of a private zone
/// reports it.
///
/// Source: `ChangeGuardrail$Name`, whose text for it closes with "This guardrail applies only
/// to public hosted zones".
const PUBLIC_ZONE_ONLY_GUARDRAIL: &str = "NS_DELEGATION_AUTHORITY_CHECK";

/// How the service words the refusal of a request naming a guardrail Route 53 manages for
/// every hosted zone: fixed text with the hosted zone the request addressed and the guardrail
/// it named.
fn always_on_refusal(zone_id: &str, guardrail: &str) -> String {
    format!(
        "Invalid features for hosted zone {zone_id}: {guardrail} is managed by Route 53 and \
         cannot be enabled or disabled for a hosted zone"
    )
}

/// How the service words the refusal of a request naming, for a private hosted zone, a
/// guardrail that applies only to public ones: fixed text with the hosted zone the request
/// addressed and the guardrail it named.
fn public_zone_only_refusal(zone_id: &str, guardrail: &str) -> String {
    format!(
        "Invalid features for hosted zone {zone_id}: {guardrail} applies only to public hosted \
         zones"
    )
}

/// How the service words the refusal of a request naming a feature the zone's tier does not
/// carry: fixed text with the feature named and the tier the zone is in.
fn unavailable_refusal(guardrail: &str, tier: &str) -> String {
    format!("Feature {guardrail} is not available for tier {tier}")
}

/// The `ChangeGuardrails` list element a request carries for `entries`.
///
/// `pub(crate)` so a sibling suite builds its guardrail requests through the SAME element
/// rather than growing a second copy of the request shape.
pub(crate) fn guardrails_block(entries: &[(&str, &str)]) -> String {
    let mut block = String::from("<ChangeGuardrails>");
    for (name, status) in entries {
        block.push_str(&format!(
            "<ChangeGuardrail><Name>{name}</Name><Status>{status}</Status></ChangeGuardrail>"
        ));
    }
    block.push_str("</ChangeGuardrails>");
    block
}

/// `CreateHostedZone` carrying the guardrail statuses `entries` asks for.
///
/// `pub(crate)` for the same reason [`guardrails_block`] is.
pub(crate) async fn create_zone_with_guardrails(
    router: &MultiServiceRouter,
    name: &str,
    caller_reference: &str,
    entries: &[(&str, &str)],
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(name, caller_reference, &guardrails_block(entries)),
    )
    .await
}

/// `CreateHostedZone` with no guardrail list at all, which is the zone Route 53 creates
/// with the set it turns on for a new zone of that kind.
async fn create_plain_zone(
    router: &MultiServiceRouter,
    name: &str,
    caller_reference: &str,
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(name, caller_reference, ""),
    )
    .await
}

/// `UpdateHostedZoneFeatures` carrying the guardrail statuses `entries` asks for.
///
/// `pub(crate)` for the same reason [`guardrails_block`] is.
pub(crate) async fn update_guardrails(
    router: &MultiServiceRouter,
    zone_id: &str,
    entries: &[(&str, &str)],
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/features"),
        &format!(
            "<UpdateHostedZoneFeaturesRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">{}\
             </UpdateHostedZoneFeaturesRequest>",
            guardrails_block(entries)
        ),
    )
    .await
}

/// The `(Name, Status)` pair of every `ChangeGuardrail` entry the FIRST `Features`
/// container of a reply carries, in document order.
///
/// `pub(crate)` so the sibling suite over the guardrails' ENFORCEMENT reads the posture back
/// through the SAME reader rather than growing a second copy of it.
pub(crate) fn reported_set(reply: &Reply) -> Vec<(&str, &str)> {
    let names = reply.all("ChangeGuardrail/Name");
    let statuses = reply.all("ChangeGuardrail/Status");
    assert_eq!(
        names.len(),
        statuses.len(),
        "every guardrail entry carries a Name and a Status, got {names:?} and {statuses:?} \
         with body {}",
        reply.body
    );
    names.into_iter().zip(statuses).collect()
}

/// Assert one reply reports exactly the set `on` leaves the zone in, over the guardrails
/// that apply to a zone of its kind — the SAME expectation the sibling envelope suite holds
/// a container to.
///
/// `pub(crate)` so the sibling suite over the posture a CREATE leaves holds its rows to the
/// same expectation rather than growing a second copy of it.
pub(crate) fn assert_set(case: &str, reader: &str, reply: &Reply, private: bool, on: &[&str]) {
    let reported: Vec<(String, String)> = reported_set(reply)
        .into_iter()
        .map(|(name, status)| (name.to_string(), status.to_string()))
        .collect();
    assert_eq!(
        reported,
        expected_guardrail_set(private, on),
        "case {case:?} read by {reader}: expected the guardrails {on:?} reported on, got \
         {reported:?} with body {}",
        reply.body
    );
}

/// The whole set a zone reports ON: the guardrails Route 53 turns on for a new zone of that
/// kind ([`guardrails_on_a_new_zone`]), with the ones `on` names applied over them — which is
/// how a row of the tables below names only what its own request leaves on.
fn on_over_the_starting_set<'a>(private: bool, on: &[&'a str]) -> Vec<&'a str> {
    let mut held: Vec<&'a str> = guardrails_on_a_new_zone(private).to_vec();
    for guardrail in on {
        if !held.contains(guardrail) {
            held.push(guardrail);
        }
    }
    held
}

/// One row of the table: the guardrail statuses a request names, the tier the zone has to
/// be in to name them, and which guardrails are then on for the zone.
struct SetRow {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is moved to the richer tier before the list is applied, which is
    /// what lets a row name a guardrail the entry tier does not carry.
    advanced: bool,
    /// The entries the request carries, in the order it carries them.
    requested: &'static [(&'static str, &'static str)],
    /// The guardrails the row's own request leaves ON, over the set Route 53 turns on for a
    /// new zone of that kind ([`on_over_the_starting_set`]).
    on: &'static [&'static str],
}

/// The requests a zone in the ENTRY tier can carry: the one guardrail that tier leaves to the
/// caller, asked on and asked off. Each row's `on` is what the request leaves on over the set
/// Route 53 turns on for a new zone of that kind.
///
/// Only ONE published guardrail is both inside the entry tier and the zone's to configure:
/// the other two that tier carries are the delegation checks Route 53 manages for every zone
/// ([`ALWAYS_ON_GUARDRAIL`] and [`PUBLIC_ZONE_ONLY_GUARDRAIL`]), which no request may name at
/// all. The subsets a request can name over SEVERAL guardrails are spanned by the
/// richer-tier table below.
fn entry_tier_rows() -> [SetRow; 2] {
    [
        SetRow {
            case: "one guardrail turned on",
            name: "guardrail-one.example.com",
            advanced: false,
            requested: &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            on: &["NS_OCCLUSION_CHECK"],
        },
        SetRow {
            case: "a guardrail the new zone does not start on, asked off",
            name: "guardrail-off.example.net",
            advanced: false,
            requested: &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
            on: &[],
        },
    ]
}

/// The requests a zone in the RICHER tier can carry, which the entry tier cannot: the
/// guardrails only that tier carries, one at a time and all of them at once. A row's `on` is
/// what the row's own entries leave on, a new zone starting with none of them on.
fn advanced_tier_rows() -> [SetRow; 3] {
    [
        SetRow {
            case: "a guardrail only the richer tier carries, turned on",
            name: "guardrail-advanced-one.example.com",
            advanced: true,
            requested: &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            on: &["ALIAS_TARGET_CHECK"],
        },
        SetRow {
            case: "every guardrail a request may name, turned on at once",
            name: "guardrail-advanced-all.example.net",
            advanced: true,
            requested: &[
                ("NS_OCCLUSION_CHECK", CHANGE_GUARDRAIL_ENABLED),
                ("ALIAS_TARGET_CHECK", CHANGE_GUARDRAIL_ENABLED),
                ("ACTIVE_RECORD_CHECK", CHANGE_GUARDRAIL_ENABLED),
                ("ACTIVE_DELEGATION_CHECK", CHANGE_GUARDRAIL_ENABLED),
            ],
            on: &[
                "NS_OCCLUSION_CHECK",
                "ALIAS_TARGET_CHECK",
                "ACTIVE_RECORD_CHECK",
                "ACTIVE_DELEGATION_CHECK",
            ],
        },
        SetRow {
            case: "a richer-tier guardrail on and an already-off one off",
            name: "guardrail-advanced-mixed.example.org",
            advanced: true,
            requested: &[
                ("ACTIVE_RECORD_CHECK", CHANGE_GUARDRAIL_ENABLED),
                (ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED),
            ],
            on: &["ACTIVE_RECORD_CHECK"],
        },
    ]
}

// ---------------------------------------------------------------------------
// A new zone starts with the guardrails Route 53 arms for it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_new_zone_reports_the_guardrails_route53_turned_on_for_it() {
    // The rule's starting point: "Route 53 turns on the guardrails that the tier of the
    // hosted zone includes, so you don't need to specify them", and every other published
    // guardrail is an opt-in check, so a create that names no guardrail at all answers with
    // exactly that set on and the rest off — and every later projection of the zone reports
    // the same set, because the posture is the zone's own state rather than each reader's
    // default.
    let router = router();
    let created = create_plain_zone(&router, "guardrail-new.example.com", "guardrail-new").await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);
    assert_set(
        "a zone created with no guardrail list",
        "CreateHostedZone",
        &created,
        false,
        guardrails_on_a_new_zone(false),
    );
    for (reader, reply) in [
        ("GetHostedZone", get_zone(&router, &zone_id).await),
        (
            "UpdateHostedZoneComment",
            update_comment(&router, &zone_id, "a later comment").await,
        ),
        ("GetHostedZone, read again", get_zone(&router, &zone_id).await),
    ] {
        assert_set(
            "a zone created with no guardrail list",
            reader,
            &reply,
            false,
            guardrails_on_a_new_zone(false),
        );
    }
}

// ---------------------------------------------------------------------------
// The create's list is state: every projection of the zone reports it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_guardrails_a_create_turns_on_are_reported_by_every_projection_of_the_zone() {
    // The rule: the statuses an accepted request leaves are the zone's own state, so the
    // create's own answer and every later single-zone projection of that zone report them.
    // The rows span the subsets a request can name and both statuses an entry can ask for,
    // over the guardrails a zone created in the entry tier may name.
    let router = router();
    for (index, row) in entry_tier_rows().iter().enumerate() {
        let created = create_zone_with_guardrails(
            &router,
            row.name,
            &format!("guardrail-create-{index}"),
            row.requested,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_set(row.case, "CreateHostedZone", &created, false, &on_over_the_starting_set(false, row.on));

        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_set(row.case, "GetHostedZone", &read, false, &on_over_the_starting_set(false, row.on));

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_set(
            row.case,
            "UpdateHostedZoneComment",
            &updated,
            false,
            &on_over_the_starting_set(false, row.on),
        );

        // A read is a report: reading the zone again reports the same posture, so no
        // reader above changed it on the way past.
        let again = get_zone(&router, &zone_id).await;
        assert_set(
            row.case,
            "GetHostedZone, read again",
            &again,
            false,
            &on_over_the_starting_set(false, row.on),
        );
    }
}

// ---------------------------------------------------------------------------
// A features update applies its list to the set the zone holds
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_features_update_applies_its_list_and_leaves_the_guardrails_it_does_not_name() {
    // The rule's other half: an update asks for the statuses of SOME guardrails, so it is
    // applied to the set the zone holds — "Guardrails that aren't in the request keep their
    // current status" — rather than replacing it. The rows span the subsets a request can
    // name in each tier, over a zone created with the set Route 53 gives it.
    let router = router();
    for (index, row) in entry_tier_rows()
        .iter()
        .chain(advanced_tier_rows().iter())
        .enumerate()
    {
        let created = create_plain_zone(&router, row.name, &format!("guardrail-update-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        assert_set(
            row.case,
            "CreateHostedZone",
            &created,
            false,
            guardrails_on_a_new_zone(false),
        );
        if row.advanced {
            // The guardrails a request may name are the ones the zone's tier carries, so a
            // row naming one of the richer tier's moves the zone there first.
            update_tier_ok(&router, row.case, &zone_id, HOSTED_ZONE_TIER_ADVANCED).await;
        }

        let updated = update_guardrails(&router, &zone_id, row.requested).await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            row.case, updated.status, updated.body
        );
        let read = get_zone(&router, &zone_id).await;
        assert_set(
            row.case,
            "GetHostedZone",
            &read,
            false,
            &on_over_the_starting_set(false, row.on),
        );

        // A second update names ONE guardrail, so the statuses the row left for every other
        // guardrail are the ones that stay.
        let kept = update_guardrails(
            &router,
            &zone_id,
            &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        assert_eq!(
            kept.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            row.case, kept.status, kept.body
        );
        let mut on: Vec<&str> = on_over_the_starting_set(false, row.on);
        if !on.contains(&ENTRY_TIER_GUARDRAIL) {
            on.push(ENTRY_TIER_GUARDRAIL);
        }
        let read = get_zone(&router, &zone_id).await;
        assert_set(
            row.case,
            "GetHostedZone after the second update",
            &read,
            false,
            &on,
        );
    }
}

// ---------------------------------------------------------------------------
// A list the service cannot apply changes nothing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_list_naming_an_unusable_entry_is_refused_and_leaves_the_set_as_it_was() {
    // The rule's boundary: the names are the SERVICE's published set and the statuses are
    // the modelled pair, so an entry outside either names no guardrail status; a guardrail
    // Route 53 manages for every zone is not one a request may name at all; and a guardrail
    // outside the zone's tier is not a feature of that zone. Each is refused as invalid input,
    // leaving the posture the zone already held. The rows span the ways an entry can be
    // unusable.
    let router = router();
    for (index, (case, entries)) in [
        (
            "a name outside the published set",
            &[("NO_SUCH_CHECK", CHANGE_GUARDRAIL_ENABLED)][..],
        ),
        (
            "a status outside the modelled pair",
            &[(ENTRY_TIER_GUARDRAIL, "ENABLING")][..],
        ),
        (
            "the same guardrail named twice",
            &[
                (ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
                (ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED),
            ][..],
        ),
        (
            "a usable entry beside an unusable one",
            &[
                (ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
                ("NO_SUCH_CHECK", CHANGE_GUARDRAIL_ENABLED),
            ][..],
        ),
        (
            "a guardrail Route 53 manages, asked ON",
            &[(ALWAYS_ON_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)][..],
        ),
        (
            "a guardrail Route 53 manages, asked OFF",
            &[(ALWAYS_ON_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)][..],
        ),
        (
            "a guardrail the zone's tier does not carry, asked ON",
            &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)][..],
        ),
        (
            "a guardrail the zone's tier does not carry, asked OFF",
            &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let created = create_zone_with_guardrails(
            &router,
            "guardrail-refusal.example.com",
            &format!("guardrail-refusal-{index}"),
            &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201 from CreateHostedZone, got {} with body {}",
            created.status, created.body
        );
        let zone_id = bare_zone_id(&created);
        let mut held: Vec<&str> = guardrails_on_a_new_zone(false).to_vec();
        held.push(ENTRY_TIER_GUARDRAIL);

        let refusal = update_guardrails(&router, &zone_id, entries).await;
        assert_eq!(
            refusal.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            refusal.status, refusal.body
        );
        assert_eq!(
            refusal.error_code(),
            "InvalidInput",
            "case {case:?}: expected error code InvalidInput, got {:?} with body {}",
            refusal.error_code(),
            refusal.body
        );
        // The two refusals the service words for a guardrail that is not the zone's to
        // configure name the guardrail — and, for the managed one, the zone addressed.
        let expected_message = match entries[0].0 {
            ALWAYS_ON_GUARDRAIL => Some(always_on_refusal(&zone_id, ALWAYS_ON_GUARDRAIL)),
            ADVANCED_TIER_GUARDRAIL => Some(unavailable_refusal(
                ADVANCED_TIER_GUARDRAIL,
                HOSTED_ZONE_TIER_STANDARD,
            )),
            _ => None,
        };
        if let Some(expected) = expected_message {
            assert_eq!(
                refusal.first("Error/Message"),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {:?} with body {}",
                refusal.first("Error/Message"),
                refusal.body
            );
        }

        let read = get_zone(&router, &zone_id).await;
        assert_set(case, "GetHostedZone after the refusal", &read, false, &held);

        // The create refuses the same list for the same reason, and creates no zone.
        let refused_create = create_zone_with_guardrails(
            &router,
            "guardrail-refused-create.example.com",
            &format!("guardrail-refused-create-{index}"),
            entries,
        )
        .await;
        assert_eq!(
            refused_create.status, 400,
            "case {case:?}: expected HTTP 400 from CreateHostedZone, got {} with body {}",
            refused_create.status, refused_create.body
        );
    }
}

// ---------------------------------------------------------------------------
// A private zone reports the guardrails that apply to it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_private_zone_reports_the_guardrails_that_apply_to_it() {
    // The same rule where the catalog's own boundary runs: a private hosted zone is "visible
    // only in the VPCs that you specify", so what its projection reports is the set Route 53
    // turns on for such a zone with whatever has been turned ON for it over that — and never
    // the guardrail that "applies only to public hosted zones" by its own documentation, which
    // has no subject there and may not be named by a request against such a zone.
    let router = router();
    let created = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            "guardrail-private.example.com",
            "guardrail-private",
            &format!(
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>{}",
                vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION))
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    for (reader, reply) in [
        ("CreateHostedZone", created),
        ("GetHostedZone", get_zone(&router, &zone_id).await),
        (
            "UpdateHostedZoneComment",
            update_comment(&router, &zone_id, "a later comment").await,
        ),
    ] {
        let reported: Vec<(String, String)> = reported_set(&reply)
            .into_iter()
            .map(|(name, status)| (name.to_string(), status.to_string()))
            .collect();
        assert_eq!(
            reported,
            expected_guardrail_set(true, guardrails_on_a_new_zone(true)),
            "case {:?} read by {reader}: expected the guardrails that apply to a private zone, \
             got {reported:?} with body {}",
            "a private zone created with no guardrail list",
            reply.body
        );
        assert!(
            !reported
                .iter()
                .any(|(name, _)| name == PUBLIC_ZONE_ONLY_GUARDRAIL),
            "case {:?} read by {reader}: {PUBLIC_ZONE_ONLY_GUARDRAIL} applies only to public \
             hosted zones, so no projection of a private one reports it, got {reported:?}",
            "a private zone created with no guardrail list"
        );
    }

    // A guardrail turned ON for that zone IS reported, so what the projection above carries
    // is the zone's own state rather than a reader's default.
    let turned_on = update_guardrails(
        &router,
        &zone_id,
        &[(ENTRY_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        turned_on.status, 200,
        "expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
        turned_on.status, turned_on.body
    );
    assert_set(
        "a private zone one guardrail was turned on for",
        "GetHostedZone",
        &get_zone(&router, &zone_id).await,
        true,
        &on_over_the_starting_set(true, &[ENTRY_TIER_GUARDRAIL]),
    );

    // ... and a request naming it for that zone is refused as invalid input, in the
    // service's own wording, leaving the set the zone held.
    let refusal = update_guardrails(
        &router,
        &zone_id,
        &[(PUBLIC_ZONE_ONLY_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        refusal.status, 400,
        "expected HTTP 400 from UpdateHostedZoneFeatures, got {} with body {}",
        refusal.status, refusal.body
    );
    assert_eq!(
        refusal.error_code(),
        "InvalidInput",
        "expected error code InvalidInput, got {:?} with body {}",
        refusal.error_code(),
        refusal.body
    );
    let expected = public_zone_only_refusal(&zone_id, PUBLIC_ZONE_ONLY_GUARDRAIL);
    assert_eq!(
        refusal.first("Error/Message"),
        Some(expected.as_str()),
        "expected the message {expected:?}, got {:?} with body {}",
        refusal.first("Error/Message"),
        refusal.body
    );
    assert_set(
        "a private zone whose request was refused",
        "GetHostedZone after the refusal",
        &get_zone(&router, &zone_id).await,
        true,
        &on_over_the_starting_set(true, &[ENTRY_TIER_GUARDRAIL]),
    );
}
