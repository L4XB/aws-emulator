// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a Change Guardrail a hosted zone has turned ON is
//! EVALUATED against the state the batch would LEAVE, over the subject its own documentation
//! names — and only over that subject, so a change outside it is applied.
//!
//! `ChangeGuardrail$Name` states each subject, and the four this suite drives are the ones
//! whose subject is state the store holds:
//!
//! * `NS_FORMAT_CHECK` "rejects an NS record whose value looks like a Route 53 name server but
//!   isn't one" — so a value that claims Route 53's own name-server namespace without being
//!   one of the names Route 53 publishes is refused, and another operator's name server is
//!   no subject of the check at all;
//! * `NS_DELEGATION_AUTHORITY_CHECK` "rejects an NS record that delegates a subdomain to
//!   Route 53 name servers that don't host it" — so the same four name servers are refused at
//!   a name no hosted zone of theirs stands at and served at the name whose zone they are the
//!   delegation set of;
//! * `NS_OCCLUSION_CHECK` "rejects a change that leaves records under a delegated subdomain,
//!   where resolvers never use them" — with the record sets a delegation ADMITS there: its
//!   own `NS`, the `DS` that authenticates the child, and the glue addresses of the
//!   delegation's own name servers;
//! * `ALIAS_TARGET_CHECK` "rejects deleting a record that an alias record in the same hosted
//!   zone points to" — judged over the state the batch would leave, so a batch that removes
//!   the alias as well removes nothing an alias still names.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
};

use crate::hosted_zone_change_guardrails::{create_zone_with_guardrails, update_guardrails};
use crate::hosted_zone_change_history::update_tier;
use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// A `<Change>` element writing `values` at one name and type.
fn change_of(action: &str, name: &str, rr_type: &str, values: &[&str]) -> String {
    let records: String = values
        .iter()
        .map(|value| format!("<ResourceRecord><Value>{value}</Value></ResourceRecord>"))
        .collect();
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><TTL>300</TTL><ResourceRecords>{records}</ResourceRecords>\
         </ResourceRecordSet></Change>"
    )
}

/// A `<Change>` element over an ALIAS record set routing to `target` inside `zone_id`.
fn alias_change_of(action: &str, name: &str, zone_id: &str, target: &str) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <AliasTarget><HostedZoneId>{zone_id}</HostedZoneId><DNSName>{target}</DNSName>\
         <EvaluateTargetHealth>false</EvaluateTargetHealth></AliasTarget>\
         </ResourceRecordSet></Change>"
    )
}

/// Submit a batch of already-rendered `<Change>` elements to one zone.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// The four name servers a hosted zone is delegated to, as its own read reports them.
async fn name_servers(router: &MultiServiceRouter, zone_id: &str) -> Vec<String> {
    let reply = get_zone(router, zone_id).await;
    let servers: Vec<String> = reply
        .all("NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !servers.is_empty(),
        "a hosted-zone read reports the name servers the zone is delegated to; body {}",
        reply.body
    );
    servers
}

/// Assert one reply is the `InvalidChangeBatch` a guardrail refuses a batch with, naming the
/// guardrail that refused it.
fn assert_guardrail_refusal(case: &str, reply: &Reply, guardrail: &str) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "InvalidChangeBatch"),
        "case {case:?}: expected the batch to be refused, got {} with body {}",
        reply.status,
        reply.body
    );
    let message = reply.first("Error/Message").unwrap_or_default();
    assert!(
        message.contains(guardrail),
        "case {case:?}: the refusal names the guardrail that refused the change, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// NS_FORMAT_CHECK: a value that claims Route 53's name-server namespace
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_format_check_refuses_an_ns_value_that_only_looks_like_a_route53_name_server() {
    // The rule: a value standing in Route 53's OWN name-server namespace without being one of
    // the names Route 53 publishes is refused, and nothing else is the check's subject. The
    // rows span the ways a value can claim that namespace without being one of its names, and
    // the values the check admits.
    let router = router();
    let apex = "nsformat.example.com";
    let zone = create_zone_ok(&router, apex, "ns-format").await;

    // (case, the NS value, the guardrail that refuses it — `None` where the batch is served)
    let rows: [(&str, &str, Option<&str>); 6] = [
        (
            "a host label that is not numbered",
            "nsone.awsdns-00.com.",
            Some("NS_FORMAT_CHECK"),
        ),
        (
            "a namespace label that is not numbered",
            "ns-1.awsdns-xx.com.",
            Some("NS_FORMAT_CHECK"),
        ),
        (
            "a namespace label with no number",
            "ns-1.awsdns.com.",
            Some("NS_FORMAT_CHECK"),
        ),
        (
            "a longer name under the namespace",
            "ns-1234.awsdns-56.org.example.com.",
            Some("NS_FORMAT_CHECK"),
        ),
        (
            // The format check admits it — it IS one of the names Route 53 publishes — and the
            // OTHER delegation check is the one that judges whose zone it hosts.
            "a name Route 53 publishes, at a name no zone of it stands at",
            "ns-2048.awsdns-63.co.uk.",
            Some("NS_DELEGATION_AUTHORITY_CHECK"),
        ),
        (
            "another operator's name server, which claims nothing",
            "ns1.example.net.",
            None,
        ),
    ];
    for (index, (case, value, refused_by)) in rows.into_iter().enumerate() {
        let name = format!("sub{index}.{apex}");
        let reply = submit(&router, &zone, &change_of("CREATE", &name, "NS", &[value])).await;
        let Some(guardrail) = refused_by else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: no guardrail is about this value, so expected 200, got {} with \
                 body {}",
                reply.status, reply.body
            );
            continue;
        };
        assert_guardrail_refusal(case, &reply, guardrail);
        if guardrail == "NS_FORMAT_CHECK" {
            assert!(
                reply.first("Error/Message").unwrap_or_default().contains(value),
                "case {case:?}: the refusal quotes the value it is about; body {}",
                reply.body
            );
        }
    }
}

// ---------------------------------------------------------------------------
// NS_DELEGATION_AUTHORITY_CHECK: who the named name servers actually host
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_delegation_authority_check_refuses_route53_name_servers_that_host_no_such_zone() {
    // The rule: a delegation to Route 53's own name servers resolves only if one of the hosted
    // zones those servers are the delegation set of IS the delegated name, so the SAME four
    // name servers are refused at a name no zone of theirs stands at and served at the name
    // whose zone they belong to.
    let router = router();
    let apex = "dauth.example.com";
    let parent = create_zone_ok(&router, apex, "delegation-authority-parent").await;
    // A hosted zone for one subdomain, whose own four name servers the parent may delegate
    // that subdomain to — and may not delegate any other name to.
    let delegated = format!("served.{apex}");
    let child = create_zone_ok(&router, &delegated, "delegation-authority-child").await;
    let servers = name_servers(&router, &child).await;
    let values: Vec<&str> = servers.iter().map(String::as_str).collect();

    let stray = format!("stray.{apex}");
    let refused = submit(&router, &parent, &change_of("CREATE", &stray, "NS", &values)).await;
    assert_guardrail_refusal(
        "a delegation to the name servers of another name's zone",
        &refused,
        "NS_DELEGATION_AUTHORITY_CHECK",
    );
    let message = refused.first("Error/Message").unwrap_or_default();
    assert!(
        message.contains(&format!("{stray}.")),
        "the refusal names the delegated name it is about, got {message:?}"
    );

    let served = submit(
        &router,
        &parent,
        &change_of("CREATE", &delegated, "NS", &values),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "the same name servers are served at the name whose zone they host, got {} with body {}",
        served.status, served.body
    );
}

// ---------------------------------------------------------------------------
// NS_OCCLUSION_CHECK: what a delegation admits at and under the delegated name
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_occlusion_check_admits_a_delegations_own_glue_and_ds_and_refuses_everything_else() {
    // The rule: with the guardrail on, a record set at or under a delegated name is refused —
    // except the record sets the delegation ADMITS there, which are what makes a delegation
    // publishable at all: its own NS, the DS that authenticates the child, and the glue
    // addresses of its OWN name servers.
    let router = router();
    let apex = "occlusion.example.com";
    let zone = create_zone_ok(&router, apex, "occlusion-exemptions").await;
    let armed = update_guardrails(&router, &zone, &[("NS_OCCLUSION_CHECK", CHANGE_GUARDRAIL_ENABLED)])
        .await;
    assert_eq!(
        armed.status, 200,
        "expected 200 arming NS_OCCLUSION_CHECK, got {} with body {}",
        armed.status, armed.body
    );

    // The delegation, its glue and its DS, all in ONE batch: every one of them is admitted.
    let delegated = format!("lab.{apex}");
    let first_server = format!("ns1.{delegated}");
    let second_server = format!("ns2.{delegated}");
    let publishable = format!(
        "{}{}{}{}",
        change_of(
            "CREATE",
            &delegated,
            "NS",
            &[
                &format!("{first_server}."),
                &format!("{second_server}.")
            ]
        ),
        change_of("CREATE", &first_server, "A", &["192.0.2.11"]),
        change_of("CREATE", &second_server, "AAAA", &["2001:db8::11"]),
        change_of(
            "CREATE",
            &delegated,
            "DS",
            &["12345 13 2 49fd46e6c4b45c55d4ac69cbd3cd34ac1afe51de4cbbd5a1a9dc4b0a0cf5fb0e"]
        ),
    );
    let served = submit(&router, &zone, &publishable).await;
    assert_eq!(
        served.status, 200,
        "a delegation with its own glue and DS is publishable, got {} with body {}",
        served.status, served.body
    );

    // Everything else at or under the delegated name is served by the delegated name servers,
    // never by this zone.
    let rows: [(&str, String, &str, &str); 3] = [
        (
            "a record under the delegated name that is no glue of it",
            format!("www.{delegated}"),
            "A",
            "192.0.2.12",
        ),
        (
            "a record AT the delegated name that is neither its NS nor its DS",
            delegated.clone(),
            "TXT",
            "\"owned\"",
        ),
        (
            "an address record for a name server of some OTHER delegation",
            format!("ns1.other.{delegated}"),
            "A",
            "192.0.2.13",
        ),
    ];
    let before = record_set_count(&router, &zone).await;
    for (case, name, rr_type, value) in rows {
        let refused = submit(&router, &zone, &change_of("CREATE", &name, rr_type, &[value])).await;
        assert_guardrail_refusal(case, &refused, "NS_OCCLUSION_CHECK");
        assert_eq!(
            record_set_count(&router, &zone).await,
            before,
            "case {case:?}: a refused batch writes nothing"
        );
    }
}

/// The `ResourceRecordSetCount` a hosted-zone read reports.
async fn record_set_count(router: &MultiServiceRouter, zone_id: &str) -> i64 {
    let reply = get_zone(router, zone_id).await;
    reply
        .first("ResourceRecordSetCount")
        .unwrap_or_else(|| {
            panic!(
                "a hosted-zone read reports ResourceRecordSetCount, got body {}",
                reply.body
            )
        })
        .parse()
        .expect("ResourceRecordSetCount is an integer")
}

// ---------------------------------------------------------------------------
// ALIAS_TARGET_CHECK: what an alias of the zone still routes to
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_alias_target_check_refuses_deleting_a_record_an_alias_still_routes_to() {
    // The rule: with the guardrail on, deleting a record set an alias record of the SAME zone
    // routes to is refused — and it is judged over the state the batch would LEAVE, so a batch
    // that removes the alias as well is served and a record no alias names is deletable.
    let router = router();
    let apex = "aliasguard.example.net";
    let created = create_zone_with_guardrails(
        &router,
        apex,
        "alias-target-guardrail",
        &[("ALIAS_TARGET_CHECK", CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        created.status, 400,
        "the entry tier does not offer ALIAS_TARGET_CHECK, so the create naming it is refused, \
         got {} with body {}",
        created.status, created.body
    );
    // The guardrail belongs to the richer tier, so the zone is created in it.
    let created = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &crate::hosted_zone_records::create_zone_body(
            apex,
            "alias-target-guardrail-advanced",
            &format!(
                "<HostedZoneConfig><HostedZoneTier>{HOSTED_ZONE_TIER_ADVANCED}</HostedZoneTier>\
                 </HostedZoneConfig><ChangeGuardrails><ChangeGuardrail>\
                 <Name>ALIAS_TARGET_CHECK</Name><Status>{CHANGE_GUARDRAIL_ENABLED}</Status>\
                 </ChangeGuardrail></ChangeGuardrails>"
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone = bare_zone_id(&created);
    // The zone was CREATED in the tier this suite needs, so a request to move it there asks
    // for no move at all and is refused — which is what keeps this fixture independent of
    // how the zone reached that tier.
    let same = update_tier(&router, &zone, HOSTED_ZONE_TIER_ADVANCED, false).await;
    assert_eq!(
        same.status, 400,
        "expected the already-on-tier refusal from UpdateHostedZoneTier, got {} with body {}",
        same.status, same.body
    );

    let origin = format!("origin.{apex}");
    let spare = format!("spare.{apex}");
    let alias = format!("www.{apex}");
    let seeded = submit(
        &router,
        &zone,
        &format!(
            "{}{}{}",
            change_of("CREATE", &origin, "A", &["192.0.2.21"]),
            change_of("CREATE", &spare, "A", &["192.0.2.22"]),
            alias_change_of("CREATE", &alias, &zone, &origin),
        ),
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "expected 200 seeding the zone, got {} with body {}",
        seeded.status, seeded.body
    );

    // The record the alias routes to cannot be deleted on its own.
    let refused = submit(&router, &zone, &change_of("DELETE", &origin, "A", &["192.0.2.21"])).await;
    assert_guardrail_refusal(
        "deleting the record an alias routes to",
        &refused,
        "ALIAS_TARGET_CHECK",
    );
    assert!(
        refused
            .first("Error/Message")
            .unwrap_or_default()
            .contains(&format!("{origin}.")),
        "the refusal names the record set it is about; body {}",
        refused.body
    );

    // A record set NO alias of the zone names is deletable, so the check is about the alias
    // rather than about the delete.
    let deleted = submit(&router, &zone, &change_of("DELETE", &spare, "A", &["192.0.2.22"])).await;
    assert_eq!(
        deleted.status, 200,
        "a record set no alias names is deletable, got {} with body {}",
        deleted.status, deleted.body
    );

    // And removing the alias in the SAME batch leaves nothing routing to the record, so the
    // batch is served.
    let together = submit(
        &router,
        &zone,
        &format!(
            "{}{}",
            alias_change_of("DELETE", &alias, &zone, &origin),
            change_of("DELETE", &origin, "A", &["192.0.2.21"]),
        ),
    )
    .await;
    assert_eq!(
        together.status, 200,
        "a batch that removes the alias as well is served, got {} with body {}",
        together.status, together.body
    );
}
