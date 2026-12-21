// SPDX-License-Identifier: CC0-1.0

//! What the members of ONE routing group have to agree about.
//!
//! One name and type are answered either by a single simple record set or by a
//! group of record sets with "a routing policy other than simple"
//! (`SetIdentifier`'s own documentation), and the group answers by ONE rule. So
//! the members of a group are held against each other, and against the policy
//! they answer by, before a change batch is applied:
//!
//! * ONE POLICY per name and type: each policy's own member publishes the
//!   exclusion ("You can't create non-latency resource record sets that have the
//!   same values for the `Name` and `Type` elements as latency resource record
//!   sets", `ResourceRecordSet$Region`), so two members answering by two
//!   policies cannot stand at one name and type;
//! * ONE LATENCY member per Region: "you can only create one latency resource
//!   record set for each Amazon EC2 Region" (`ResourceRecordSet$Region`);
//! * ONE TTL across a weighted group: "all of the resource record sets in a
//!   group of weighted resource record sets must have the same value for `TTL`"
//!   (`ResourceRecordSet$Weight`);
//! * `MultiValueAnswer` is the MARK that selects multivalue answer routing:
//!   "create one multivalue answer record for each resource and specify `true`
//!   for `MultiValueAnswer`" (`ResourceRecordSet$MultiValueAnswer`), so a record
//!   set sending `false` marks nothing and names no routing policy at all;
//! * a FAILOVER PRIMARY carries a HEALTH SIGNAL: "to configure failover,
//!   you add the `Failover` element to two resource record sets … In addition,
//!   you include the `HealthCheckId` element and specify the health check that
//!   you want Amazon Route 53 to perform for each resource record set"
//!   (`ResourceRecordSet$Failover`), and for an alias "you must also include the
//!   `EvaluateTargetHealth` element and set the value to true" — so the primary
//!   carries one or the other, the SECONDARY's omission being the one case that
//!   documentation notes.
//!
//! The suite drives the service through the real router with the harness
//! `hosted_zone_records` owns and writes its changes with the builder
//! `record_set_validation` owns, so what is asserted is the HTTP/restXml
//! behaviour a Route 53 client sees.

use crate::failover_group_roles::failover_health_check;
use crate::hosted_zone_records::{create_zone_ok, router};
use crate::record_name_canonical_form::count_named;
use crate::record_set_validation::{change, message, submit, Rrset};

/// The zone every table below works inside.
const ZONE: &str = "example.com";

/// One A record set at `name`, told from its siblings by `identifier`, carrying
/// `routing` and cached for `ttl`.
fn member(name: &str, identifier: &str, routing: &str, ttl: i64) -> Rrset {
    Rrset::new(name, "A")
        .set_identifier(identifier)
        .routing(routing)
        .ttl(ttl)
        .values(&["192.0.2.40"])
}

/// One sibling written beside a seeded group member.
struct SiblingCase {
    label: &'static str,
    /// The routing-policy element(s) of the member seeded first.
    seeded: &'static str,
    /// The routing-policy element(s) of the sibling that may not join it.
    joining: &'static str,
    /// The routing-policy element(s) of a sibling that may.
    free: &'static str,
    /// The refusal the joining sibling draws, with `{name}` where the canonical
    /// record name goes.
    refusal: &'static str,
}

/// The ways one group's members may not stand beside each other.
///
/// The rows span what the rules generalise over: which member of the pair
/// collides (the Region a latency member is measured from, the policy a group
/// answers by), and which policy the sibling that may join answers by.
const SIBLING_CASES: &[SiblingCase] = &[
    SiblingCase {
        label: "a second latency member in a Region the group already answers from",
        seeded: "<Region>us-west-2</Region>",
        joining: "<Region>us-west-2</Region>",
        free: "<Region>us-east-1</Region>",
        refusal: "[RRSet with DNS name {name}, type A, SetIdentifier second cannot be created \
                  because a LATENCY RRSet with the same name, type and region already exists.]",
    },
    SiblingCase {
        label: "a second latency member in the same Region, spelled in upper case",
        seeded: "<Region>eu-west-1</Region>",
        joining: "<Region>EU-WEST-1</Region>",
        free: "<Region>eu-west-2</Region>",
        // A Region code is published in one spelling, so another spelling is no
        // Region the service has at all and is refused before the group is read.
        refusal: "[Cannot find region 'EU-WEST-1'. No changes made.]",
    },
    SiblingCase {
        label: "a weighted member beside a latency group",
        seeded: "<Region>ap-south-1</Region>",
        joining: "<Weight>10</Weight>",
        free: "<Region>ap-northeast-1</Region>",
        refusal: "[RRSet of type A with DNS name {name} is not permitted as it conflicts with \
                  other records with the same DNS name and type in zone example.com.]",
    },
    SiblingCase {
        label: "a failover member beside a weighted group",
        seeded: "<Weight>10</Weight>",
        joining: "<Failover>SECONDARY</Failover>",
        free: "<Weight>20</Weight>",
        refusal: "[RRSet of type A with DNS name {name} is not permitted as it conflicts with \
                  other records with the same DNS name and type in zone example.com.]",
    },
    SiblingCase {
        label: "a geolocation member beside a multivalue answer group",
        seeded: "<MultiValueAnswer>true</MultiValueAnswer>",
        joining: "<GeoLocation><CountryCode>US</CountryCode></GeoLocation>",
        free: "<MultiValueAnswer>true</MultiValueAnswer>",
        refusal: "[RRSet of type A with DNS name {name} is not permitted as it conflicts with \
                  other records with the same DNS name and type in zone example.com.]",
    },
];

#[tokio::test]
async fn one_routing_group_answers_by_one_rule() {
    // The rule: the members of one group answer by ONE routing policy, and a
    // latency group holds one member per Region, so a sibling that answers by
    // another policy or from a Region a sibling already answers from is refused
    // and leaves the group as it was — while a sibling that answers by the same
    // policy from a place of its own joins it.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "group-answers-by-one-rule").await;

    for (index, case) in SIBLING_CASES.iter().enumerate() {
        let label = case.label;
        let name = format!("g{index}.{ZONE}");
        let first = member(&name, "first", case.seeded, 60);
        let seeded = submit(&router, &zone_id, &change("CREATE", &first)).await;
        assert_eq!(
            seeded.status, 200,
            "case {label:?}: the first member must be created, got {} with body {}",
            seeded.status, seeded.body
        );

        let second = member(&name, "second", case.joining, 60);
        let refused = submit(&router, &zone_id, &change("CREATE", &second)).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {label:?}: expected InvalidChangeBatch, got {}",
            refused.body
        );
        let got = message(&refused);
        let expected = case.refusal.replace("{name}", &first.canonical());
        assert_eq!(
            got, expected,
            "case {label:?}: expected the refusal {expected:?}, got {got:?}"
        );
        assert_eq!(
            count_named(&router, &zone_id, &first.canonical()).await,
            1,
            "case {label:?}: the refused batch must leave the group with its one member"
        );

        // The control: a sibling the rules admit joins the group, so what was
        // refused is the collision and not the group.
        let third = member(&name, "third", case.free, 60);
        let accepted = submit(&router, &zone_id, &change("CREATE", &third)).await;
        assert_eq!(
            accepted.status, 200,
            "case {label:?}: an admitted sibling must be accepted, got {} with body {}",
            accepted.status, accepted.body
        );
        assert_eq!(
            count_named(&router, &zone_id, &first.canonical()).await,
            2,
            "case {label:?}: the accepted sibling must be listed beside the first"
        );
    }
}

#[tokio::test]
async fn a_weighted_group_is_cached_for_one_lifetime() {
    // The rule: all the members of a weighted group carry the same TTL, so a
    // member written with another lifetime is refused and the group is left as
    // it was; a member carrying the group's own lifetime joins it, and a batch
    // that retimes the WHOLE group at once is applied.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "group-one-lifetime").await;
    let name = format!("weighted.{ZONE}");
    let weighted = |identifier: &str, weight: u32, ttl: i64| {
        member(&name, identifier, &format!("<Weight>{weight}</Weight>"), ttl)
    };
    let canonical = weighted("a", 10, 60).canonical();

    let seeded = submit(&router, &zone_id, &change("CREATE", &weighted("a", 10, 60))).await;
    assert_eq!(
        seeded.status, 200,
        "the first weighted member must be created, got {} with body {}",
        seeded.status, seeded.body
    );

    // Every lifetime other than the group's own is refused, at either side of
    // it and at the ends of the modelled `@range min 0 max 2147483647`
    // (`smithy_query(query="shape",shape="TTL")`).
    for ttl in [0, 59, 61, 300, 2_147_483_647] {
        let refused = submit(&router, &zone_id, &change("CREATE", &weighted("b", 20, ttl))).await;
        assert_eq!(
            refused.status, 400,
            "case TTL {ttl}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        let got = message(&refused);
        let expected = format!(
            "[RRSet with DNS name {canonical}, type A, SetIdentifier b cannot be created because \
             all of the weighted RRSets with the same name and type must have the same TTL.]"
        );
        assert_eq!(
            got, expected,
            "case TTL {ttl}: expected the refusal {expected:?}, got {got:?}"
        );
        assert_eq!(
            count_named(&router, &zone_id, &canonical).await,
            1,
            "case TTL {ttl}: the refused batch must leave the group as it was"
        );
    }

    // The group's own lifetime is admitted, whatever the weight.
    let accepted = submit(&router, &zone_id, &change("CREATE", &weighted("b", 20, 60))).await;
    assert_eq!(
        accepted.status, 200,
        "a member carrying the group's lifetime must be accepted, got {} with body {}",
        accepted.status, accepted.body
    );

    // Retiming the WHOLE group in one batch is accepted: the rule is about the
    // state the batch leaves, not about the order its changes are written in.
    let retimed = format!(
        "{}{}",
        change("UPSERT", &weighted("a", 10, 120)),
        change("UPSERT", &weighted("b", 20, 120))
    );
    let reply = submit(&router, &zone_id, &retimed).await;
    assert_eq!(
        reply.status, 200,
        "retiming the whole group at once must be accepted, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        count_named(&router, &zone_id, &canonical).await,
        2,
        "the retimed group must still hold both members"
    );
}

#[tokio::test]
async fn multivalue_answer_routing_is_selected_by_the_mark_being_true() {
    // The rule: `MultiValueAnswer` is the mark that selects multivalue answer
    // routing, so the member carries that mark and nothing else — a record set
    // that names it while setting it to `false` marks itself as no multivalue
    // answer record set at all and is refused, whether or not a `SetIdentifier`
    // stands beside it, and nothing is written.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "group-multivalue-mark").await;

    // A record set that marks itself as a multivalue answer is one member of a
    // group, and a second member joins it.
    let marked = member(
        &format!("mv.{ZONE}"),
        "one",
        "<MultiValueAnswer>true</MultiValueAnswer>",
        60,
    );
    let accepted = submit(&router, &zone_id, &change("CREATE", &marked)).await;
    assert_eq!(
        accepted.status, 200,
        "a marked multivalue answer record set must be accepted, got {} with body {}",
        accepted.status, accepted.body
    );
    let sibling = member(
        &format!("mv.{ZONE}"),
        "two",
        "<MultiValueAnswer>true</MultiValueAnswer>",
        60,
    );
    let joined = submit(&router, &zone_id, &change("CREATE", &sibling)).await;
    assert_eq!(
        joined.status, 200,
        "a second marked member must join the group, got {} with body {}",
        joined.status, joined.body
    );
    assert_eq!(
        count_named(&router, &zone_id, &marked.canonical()).await,
        2,
        "the marked group must hold both members"
    );

    // The same member set to false marks nothing: the rows differ along the
    // identifier, the action that would write the record set and the record
    // type it carries.
    let unmarked = [
        ("with an identifier", "one", "CREATE", "A", "192.0.2.41"),
        ("upserted", "edge", "UPSERT", "A", "192.0.2.42"),
        ("on another record type", "two", "CREATE", "AAAA", "2001:db8::7"),
    ];
    for (index, (label, identifier, action, rr_type, value)) in unmarked.into_iter().enumerate() {
        let record = Rrset::new(&format!("mv-false{index}.{ZONE}"), rr_type)
            .set_identifier(identifier)
            .routing("<MultiValueAnswer>false</MultiValueAnswer>")
            .ttl(60)
            .values(&[value]);
        let refused = submit(&router, &zone_id, &change(action, &record)).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {label:?}: expected InvalidChangeBatch, got {}",
            refused.body
        );
        let got = message(&refused);
        let expected = "[Multivalue answer rrset should have MultiValueAnswer set to true. \
                        No changes made.]";
        assert_eq!(
            got, expected,
            "case {label:?}: expected the refusal {expected:?}, got {got:?}"
        );
        assert_eq!(
            count_named(&router, &zone_id, &record.canonical()).await,
            0,
            "case {label:?}: the refused batch must write nothing"
        );
    }
}

#[tokio::test]
async fn a_failover_pair_fails_over_on_the_primarys_health() {
    // The rule: a failover pair answers from the primary while it is healthy and
    // from the secondary while it is not, so the PRIMARY is the member whose
    // health something has to decide — a health check it is associated with, or
    // an alias target whose health it evaluates. A primary that names neither is
    // refused and nothing is written; the SECONDARY, whose omission the same
    // documentation notes, is free of the rule.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "group-failover-pair").await;
    let check = failover_health_check(&router, "group-failover").await;    let expected = |record: &Rrset, rr_type: &str| {
        format!(
            "[RRSet with DNS name {}, type {rr_type}, SetIdentifier primary cannot be a primary \
             without EvaluateTargetHealth set to true or an associated health check as a \
             secondary would never be returned.]",
            record.canonical()
        )
    };

    // A primary whose health nothing decides is refused: the rows differ along
    // the action that would write it, the record type it carries and whether a
    // sibling already stands beside it.
    let refused_rows = [
        ("created on its own", "CREATE", "A", "192.0.2.44", false),
        ("upserted on its own", "UPSERT", "A", "192.0.2.45", false),
        ("created on another type", "CREATE", "AAAA", "2001:db8::8", false),
        ("created beside its secondary", "CREATE", "A", "192.0.2.46", true),
    ];
    for (index, (label, action, rr_type, value, with_sibling)) in
        refused_rows.into_iter().enumerate()
    {
        let name = format!("fo{index}.{ZONE}");
        if with_sibling {
            let secondary = Rrset::new(&name, rr_type)
                .set_identifier("secondary")
                .routing("<Failover>SECONDARY</Failover>")
                .ttl(60)
                .values(&[value]);
            let seeded = submit(&router, &zone_id, &change("CREATE", &secondary)).await;
            assert_eq!(
                seeded.status, 200,
                "case {label:?}: a secondary naming no health check must be accepted, got {} \
                 with body {}",
                seeded.status, seeded.body
            );
        }
        let primary = Rrset::new(&name, rr_type)
            .set_identifier("primary")
            .routing("<Failover>PRIMARY</Failover>")
            .ttl(60)
            .values(&[value]);
        let refused = submit(&router, &zone_id, &change(action, &primary)).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: expected 400, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {label:?}: expected InvalidChangeBatch, got {}",
            refused.body
        );
        let got = message(&refused);
        let expected = expected(&primary, rr_type);
        assert_eq!(
            got, expected,
            "case {label:?}: expected the refusal {expected:?}, got {got:?}"
        );
        assert_eq!(
            count_named(&router, &zone_id, &primary.canonical()).await,
            usize::from(with_sibling),
            "case {label:?}: the refused batch must write nothing"
        );

        // The control: the same primary associated with a health check is
        // applied, so what was refused is the undecided health.
        let accepted = submit(
            &router,
            &zone_id,
            &change(action, &primary.clone().health_check(&check)),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {label:?}: a primary naming a health check must be accepted, got {} with body \
             {}",
            accepted.status, accepted.body
        );
        assert_eq!(
            count_named(&router, &zone_id, &primary.canonical()).await,
            usize::from(with_sibling) + 1,
            "case {label:?}: the accepted primary must be listed"
        );
    }
}

#[tokio::test]
async fn a_failover_alias_evaluates_the_health_of_its_target() {
    // The rule: the health signal is the PRIMARY's to carry, and for an alias
    // primary the element that carries it is `EvaluateTargetHealth` — so an alias
    // primary that does not evaluate its target is refused and nothing is
    // written, while the same alias evaluating its target is accepted and an
    // alias SECONDARY, whose omission the same documentation notes, is free of
    // the rule.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "group-failover-alias").await;
    let target = Rrset::new(&format!("origin.{ZONE}"), "A")
        .ttl(60)
        .values(&["192.0.2.42"]);
    let seeded = submit(&router, &zone_id, &change("CREATE", &target)).await;
    assert_eq!(
        seeded.status, 200,
        "the alias target must be created, got {} with body {}",
        seeded.status, seeded.body
    );

    // The alias PRIMARY: refused while nothing decides its health.
    let name = format!("fo-primary.{ZONE}");
    let alias = Rrset::new(&name, "A")
        .set_identifier("one")
        .routing("<Failover>PRIMARY</Failover>")
        .alias(&zone_id, &target.canonical());
    let refused = submit(&router, &zone_id, &change("CREATE", &alias)).await;
    assert_eq!(
        refused.status, 400,
        "case \"an alias primary\": expected 400, got {} with body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        "InvalidChangeBatch",
        "case \"an alias primary\": expected InvalidChangeBatch, got {}",
        refused.body
    );
    let got = message(&refused);
    let expected = format!(
        "[RRSet with DNS name {}, type A, SetIdentifier one cannot be a primary without \
         EvaluateTargetHealth set to true or an associated health check as a secondary would \
         never be returned.]",
        alias.canonical()
    );
    assert_eq!(
        got, expected,
        "case \"an alias primary\": expected the refusal {expected:?}, got {got:?}"
    );
    assert_eq!(
        count_named(&router, &zone_id, &alias.canonical()).await,
        0,
        "case \"an alias primary\": the refused batch must write nothing"
    );

    // The control: the same alias evaluating its target's health is accepted, so
    // what was refused is the missing health signal.
    let evaluating = change("CREATE", &alias).replace(
        "<EvaluateTargetHealth>false</EvaluateTargetHealth>",
        "<EvaluateTargetHealth>true</EvaluateTargetHealth>",
    );
    let accepted = submit(&router, &zone_id, &evaluating).await;
    assert_eq!(
        accepted.status, 200,
        "case \"an alias primary that evaluates its target\": expected 200, got {} with body {}",
        accepted.status, accepted.body
    );
    assert_eq!(
        count_named(&router, &zone_id, &alias.canonical()).await,
        1,
        "case \"an alias primary that evaluates its target\": the accepted alias must be listed"
    );

    // The SECONDARY is free of the rule: "if you omit the HealthCheckId element
    // for the secondary resource record set, and if the primary resource record
    // set is unhealthy, Route 53 always responds to DNS queries with the
    // applicable value from the secondary", so an alias secondary that evaluates
    // nothing is stored.
    let secondary = Rrset::new(&format!("fo-secondary.{ZONE}"), "A")
        .set_identifier("one")
        .routing("<Failover>SECONDARY</Failover>")
        .alias(&zone_id, &target.canonical());
    let stored = submit(&router, &zone_id, &change("CREATE", &secondary)).await;
    assert_eq!(
        stored.status, 200,
        "case \"an alias secondary\": expected 200, got {} with body {}",
        stored.status, stored.body
    );
    assert_eq!(
        count_named(&router, &zone_id, &secondary.canonical()).await,
        1,
        "case \"an alias secondary\": the accepted alias must be listed"
    );
}
