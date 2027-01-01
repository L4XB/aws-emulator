// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the Change Guardrails Route 53 manages ITSELF: every
//! tier includes them and they are no request's to configure, so EVERY projection of a zone
//! they apply to reports them `ENABLED` — the rows of the account-wide and of the name-ordered
//! LISTING as much as the create's own answer and the single read, from the zone's first moment
//! and across whatever a later request does to the guardrails the caller configures.
//!
//! `HostedZone$Features` carries the zone's `ChangeGuardrails`, a list of `ChangeGuardrail`
//! each of which carries a `Name` and a `Status`
//! (`smithy_query(query="shape", shape="com.amazonaws.route53#ChangeGuardrail")`), and
//! `ChangeGuardrail$Name` describes the two checks over Route 53's OWN name servers — the
//! format check that "rejects an NS record whose value looks like a Route 53 name server but
//! isn't one" and the delegation-authority check that "rejects an NS record that delegates a
//! subdomain to Route 53 name servers that don't host it", which "applies only to public
//! hosted zones" — and closes with "the tier of the hosted zone determines which guardrails it
//! includes and which ones you can turn on", so a tier decides the guardrails a caller
//! configures and nothing about the two the service manages.
//!
//! The sibling suites hold the SINGLE-zone readers and the account-wide listing to that rule;
//! what this one adds is the reader none of them reads the guardrail set of — the name-ordered
//! listing — and the axis a listing is where a client watches: the posture of every zone of
//! the account at once, after each kind of request that moves a zone's guardrails.
//!
//! One zone read by one operation is ONE row of the class, so the table spans what the rule
//! generalises over: both kinds of zone, a create that names a tier and one that names none, a
//! create that names a guardrail list and one that names none, and — after the create — a
//! guardrail turned on, one turned on and off again, a move to the richer tier and a move up
//! and back.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
    HOSTED_ZONE_TIER_STANDARD,
};

// The request bodies, the readers and the expected set all come from the sibling hosted-zone
// suites, so no copy of any of them lives here.
use crate::hosted_zone_change_guardrails::{guardrails_block, update_guardrails};
use crate::hosted_zone_change_history::update_tier_ok;
use crate::hosted_zone_features_envelope::{
    canonical_name, expected_guardrail_set, guardrails_on_a_new_zone, hosted_zone_blocks,
    read_guardrail_set,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::resource_tags::element_text;
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// A VPC the account HOLDS in [`HOME_REGION`]: Route 53 resolves the VPC a private-zone create
/// names against the account's own inventory before associating it.
const HELD_VPC: &str = "vpc-1a2b3c4d";

/// The guardrails Route 53 MANAGES for every hosted zone they apply to, which no request may
/// turn on or off — so every projection of such a zone reports them ON.
///
/// Written out here rather than taken from the service's own set, so this suite pins the names
/// instead of agreeing with whatever the service holds. Source: `ChangeGuardrail$Name`
/// (`smithy_query(query="doc", shape="ChangeGuardrail", member="Name")`), whose text for each
/// of them is a check over Route 53's own name-server namespace.
const SERVICE_MANAGED: [&str; 2] = ["NS_FORMAT_CHECK", "NS_DELEGATION_AUTHORITY_CHECK"];

/// The guardrail of [`SERVICE_MANAGED`] that "applies only to public hosted zones"
/// (`ChangeGuardrail$Name`), which no projection of a private zone reports an entry for.
const PUBLIC_ZONE_ONLY: &str = "NS_DELEGATION_AUTHORITY_CHECK";

/// A guardrail the entry tier leaves to the CALLER, so a request against a zone in either tier
/// may turn it on: the occlusion check, which judges the zone's own name tree.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// What one row's zone is put through AFTER its create, which is what the rule has to hold
/// across: the requests that move the guardrails a caller configures, and the tier moves that
/// decide which of them the zone may have at all.
#[derive(Clone, Copy, Debug)]
enum Then {
    /// Nothing at all: the posture the create left.
    Nothing,
    /// One guardrail the caller configures turned on.
    GuardrailOn,
    /// The same guardrail turned on and then off again.
    GuardrailOnThenOff,
    /// The zone moved to the richer tier.
    MovedUp,
    /// The zone moved to the richer tier and back to the entry one.
    MovedUpAndBack,
}

/// One zone of the table: how it is created, and what happens to it afterwards.
struct Row {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// The tier the create names, or `None` for a create that names none.
    tier: Option<&'static str>,
    /// The guardrail statuses the create's own `ChangeGuardrails` list asks for.
    requested: &'static [(&'static str, &'static str)],
    /// The guardrails the create leaves ON besides the ones Route 53 manages.
    created_on: &'static [&'static str],
    /// What the zone is put through after the create.
    then: Then,
}

impl Row {
    /// The elements this row's create carries beside `Name` and `CallerReference`.
    fn request(&self) -> String {
        let mut config = String::from("<HostedZoneConfig>");
        if self.private {
            config.push_str("<PrivateZone>true</PrivateZone>");
        }
        if let Some(tier) = self.tier {
            config.push_str(&format!("<HostedZoneTier>{tier}</HostedZoneTier>"));
        }
        config.push_str("</HostedZoneConfig>");
        let mut body = config;
        if self.private {
            body.push_str(&vpc_block(Some(HELD_VPC), Some(HOME_REGION)));
        }
        if !self.requested.is_empty() {
            body.push_str(&guardrails_block(self.requested));
        }
        body
    }

    /// The guardrails the zone has ON once [`Row::then`] has run, besides the ones Route 53
    /// manages: a tier move changes nothing about them, and the guardrail a request turned on
    /// is on until one turns it off.
    fn on_afterwards(&self) -> Vec<&'static str> {
        let mut on = self.created_on.to_vec();
        match self.then {
            Then::GuardrailOn => on.push(CONFIGURABLE_GUARDRAIL),
            Then::Nothing
            | Then::GuardrailOnThenOff
            | Then::MovedUp
            | Then::MovedUpAndBack => {}
        }
        on
    }
}

/// The zones the table spans: both kinds, both tiers, a create that names a guardrail list and
/// one that names none, and every kind of request that moves a zone's guardrail posture.
fn rows() -> [Row; 6] {
    [
        Row {
            case: "a public zone created with no feature configuration, left alone",
            name: "listed-public-plain.example.com",
            private: false,
            tier: None,
            requested: &[],
            created_on: &[],
            then: Then::Nothing,
        },
        Row {
            case: "a three-label public zone whose create turns one guardrail on",
            name: "zone.sub.listed-public.example.net",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            created_on: &[CONFIGURABLE_GUARDRAIL],
            then: Then::Nothing,
        },
        Row {
            case: "a public zone in the richer tier that turns one guardrail on and off again",
            name: "listed-public-cycled.example.org.",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            requested: &[],
            created_on: &[],
            then: Then::GuardrailOnThenOff,
        },
        Row {
            case: "a public zone created in the entry tier and moved up and back",
            name: "listed-public-moved.example.com",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
            created_on: &[],
            then: Then::MovedUpAndBack,
        },
        Row {
            case: "a private zone that turns one guardrail on afterwards",
            name: "listed-private-guardrail.example.com",
            private: true,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            requested: &[],
            created_on: &[],
            then: Then::GuardrailOn,
        },
        Row {
            case: "a private zone whose create turns one guardrail on, moved to the richer tier",
            name: "listed-private-moved.example.co.uk",
            private: true,
            tier: None,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            created_on: &[CONFIGURABLE_GUARDRAIL],
            then: Then::MovedUp,
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_row(router: &MultiServiceRouter, row: &Row, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, &row.request()),
    )
    .await
}

/// Ask `UpdateHostedZoneFeatures` for one status of the guardrail the caller configures, and
/// assert the request was served.
async fn turn_guardrail(router: &MultiServiceRouter, case: &str, zone_id: &str, status: &str) {
    let reply = update_guardrails(router, zone_id, &[(CONFIGURABLE_GUARDRAIL, status)]).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from UpdateHostedZoneFeatures turning \
         {CONFIGURABLE_GUARDRAIL} {status}, got {} with body {}",
        reply.status, reply.body
    );
}

/// Put one row's zone through [`Row::then`], asserting every request of it was served.
async fn run_then(router: &MultiServiceRouter, row: &Row, zone_id: &str) {
    match row.then {
        Then::Nothing => {}
        Then::GuardrailOn => {
            turn_guardrail(router, row.case, zone_id, CHANGE_GUARDRAIL_ENABLED).await;
        }
        Then::GuardrailOnThenOff => {
            turn_guardrail(router, row.case, zone_id, CHANGE_GUARDRAIL_ENABLED).await;
            turn_guardrail(router, row.case, zone_id, CHANGE_GUARDRAIL_DISABLED).await;
        }
        Then::MovedUp => {
            update_tier_ok(router, row.case, zone_id, HOSTED_ZONE_TIER_ADVANCED).await;
        }
        Then::MovedUpAndBack => {
            update_tier_ok(router, row.case, zone_id, HOSTED_ZONE_TIER_ADVANCED).await;
            update_tier_ok(router, row.case, zone_id, HOSTED_ZONE_TIER_STANDARD).await;
        }
    }
}

/// Assert the guardrail entries one projection of one row's zone reports: one entry per
/// guardrail a zone of its kind HAS, each carrying the status that zone holds it in — the ones
/// Route 53 manages on, the ones a request turned on on, and the rest off.
///
/// `block` is the XML the zone is projected as, which is the whole reply for a single-zone
/// reader and the zone's own element for a listing row.
fn assert_guardrails(case: &str, reader: &str, block: &str, private: bool, on: &[&str]) {
    let case = format!("{case} projected by {reader}");
    let reported = read_guardrail_set(block).unwrap_or_else(|| {
        panic!("case {case:?}: the projection must carry the zone's guardrail set; {block:?}")
    });
    let mut held: Vec<&str> = guardrails_on_a_new_zone(private).to_vec();
    for guardrail in on {
        if !held.contains(guardrail) {
            held.push(guardrail);
        }
    }
    let expected = expected_guardrail_set(private, &held);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the guardrail entries {expected:?}, in the published order, \
         got {reported:?}; projection {block:?}"
    );
    // The two halves of the rule, asserted on the entries themselves: a guardrail Route 53
    // manages that applies to a zone of this kind is reported ON, and the one that applies
    // only to public zones is reported for no private one.
    for guardrail in SERVICE_MANAGED {
        let status = reported
            .iter()
            .find(|(name, _)| name == guardrail)
            .map(|(_, status)| status.as_str());
        let wanted =
            (!private || guardrail != PUBLIC_ZONE_ONLY).then_some(CHANGE_GUARDRAIL_ENABLED);
        assert_eq!(
            status, wanted,
            "case {case:?}: {guardrail} is managed by Route 53, so every zone it applies to \
             reports it {CHANGE_GUARDRAIL_ENABLED} and a zone it does not apply to reports no \
             entry at all, got {status:?}; projection {block:?}"
        );
    }
}

/// The element one listing projects the zone named `name` as.
fn listed_zone<'a>(case: &str, reader: &str, body: &'a str, name: &str) -> &'a str {
    let wanted = canonical_name(name);
    hosted_zone_blocks(body)
        .into_iter()
        .find(|zone| element_text(zone, "Name").as_deref() == Some(wanted.as_str()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} must project the zone {wanted:?}; body {body}")
        })
}

#[tokio::test]
async fn every_projection_of_a_zone_reports_the_managed_guardrails_on() {
    // The rule over every reader and every request that moves a zone's guardrails: the create's
    // own answer, the single read and BOTH listings report the guardrails Route 53 manages on,
    // whatever the create asked for and whatever a later features update or tier move did to
    // the guardrails the caller configures.
    let router = router();
    let rows = rows();

    for (index, row) in rows.iter().enumerate() {
        let created = create_row(&router, row, &format!("managed-guardrails-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        // The posture the create itself answers with, before anything else touches the zone.
        assert_guardrails(
            row.case,
            "CreateHostedZone",
            &created.body,
            row.private,
            row.created_on,
        );

        let zone_id = bare_zone_id(&created);
        run_then(&router, row, &zone_id).await;

        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_guardrails(
            row.case,
            "GetHostedZone",
            &read.body,
            row.private,
            &row.on_afterwards(),
        );
    }

    // Both listings project the same `HostedZone` the single readers do, so each row carries
    // the posture of its OWN zone: the account's zones are paired with their table rows by the
    // Name they are listed under, so the assertion does not depend on the order a listing
    // serves the account in.
    for (reader, uri) in [
        ("ListHostedZones", "/2013-04-01/hostedzone"),
        ("ListHostedZonesByName", "/2013-04-01/hostedzonesbyname"),
    ] {
        let listed = call(&router, "GET", uri, "").await;
        assert_eq!(
            listed.status, 200,
            "expected 200 from {reader}, got {} with body {}",
            listed.status, listed.body
        );
        assert_eq!(
            hosted_zone_blocks(&listed.body).len(),
            rows.len(),
            "{reader} must project the {} zones of the account, got {}; body {}",
            rows.len(),
            hosted_zone_blocks(&listed.body).len(),
            listed.body
        );
        for row in rows.iter() {
            let zone = listed_zone(row.case, reader, &listed.body, row.name);
            assert_guardrails(row.case, reader, zone, row.private, &row.on_afterwards());
        }
    }
}
