// SPDX-License-Identifier: CC0-1.0

//! The ORDER a configuration's lists are reported in FOLLOWS the order they were submitted
//! in, end to end over HTTP.
//!
//! RULE: `Origins$Items`, `OriginGroupMembers$Items` and `OriginGroupFailoverCriteria`'s
//! `StatusCodes$Items` are modelled LISTS — ordered sequences
//! (`smithy_query(query="shape",shape="Origins,OriginGroupMembers,StatusCodes")`) — and a
//! `Distribution` payload reports the configuration AS STORED, so each of those lists is
//! reported in the order the request that stored it stated, with every element carrying the
//! members it was submitted with. The order is therefore not canonicalised into one the
//! service chose: a later write that states the same elements in another order moves them, and
//! every projection of the configuration — the write's own echo, `GetDistribution` and
//! `GetDistributionConfig` — reports the order in force.
//!
//! `origin_connection_members.rs` (RULE 2) states the other half of this rule: WHICH members
//! each origin reports, over a table of configurations. This suite pins the ORDER half across
//! a REORDERING write, which no other suite exercises, and the rows span what it generalises
//! over: three and four origins submitted in an order that is neither the one their ids sort in
//! nor its reverse (so neither sorting nor reversing the submitted list answers them), and two
//! origins under an origin group, whose own two lists are states of the same rule. Each origin
//! carries a domain name and a custom header derived from its id, so an element reported out of
//! place is caught by the order assertion and a member reported against the wrong element by
//! the pairing one.
//!
//! The wire harness is the lifecycle suite's, reused rather than copied.
//!
//! One recorded response is known to disagree with the rule above and is NOT evidence against
//! it: the create recorded for
//! `cloudfront-create-distribution-origin-config-bounds-rejected#task#6` answers a request
//! stating two origins in one order with the two reported in the other, and the issue filed for
//! it (replay key `cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig`)
//! was resolved DECLINED, because that permutation follows from no member the model defines —
//! not the submitted order, and not the order the ids or the domain names sort in — and the
//! position of an origin carries no meaning, a behaviour naming its target by `TargetOriginId`.
//! So the order asserted here is the one the model and the stored record give, not one a
//! recording confirmed; see the resolution section of that report under
//! `issues/things-that-now-work/`.

use crate::cache_behavior_target_origin::echoed_origins;
use crate::connection_mode_immutable::get_distribution_config;
use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, update_distribution, Answer, Node,
    API_VERSION, LEGACY_CACHE_KEY,
};

/// The id of the origin group the grouped row states, which its default cache behaviour
/// targets.
const GROUP_ID: &str = "failover-group";

/// The name of the one custom header every origin below adds, so the value alone says which
/// origin reported it.
const HEADER_NAME: &str = "X-Origin-Role";

/// The statuses the origin group states, in an order they do not sort in. Both are statuses
/// CloudFront fails over on
/// (`service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::ORIGIN_GROUP_FAILOVER_STATUS_CODES`),
/// so the criteria is one the service admits.
const FAILOVER_STATUS_CODES: [&str; 2] = ["502", "500"];

/// One row: the origin ids a configuration states, in the order it states them, and whether it
/// carries an origin group over the first two of them.
struct Row {
    case: &'static str,
    ids: Vec<&'static str>,
    grouped: bool,
}

/// Every row the rule is asserted over.
///
/// The ids of each row are submitted in an order that is neither the one they sort in nor its
/// reverse, so no sort of the submitted list and no reversal of it reports these rows back.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "three origins",
            ids: vec!["beta", "alpha", "gamma"],
            grouped: false,
        },
        Row {
            case: "four origins",
            ids: vec!["delta", "bravo", "alpha", "charlie"],
            grouped: false,
        },
        Row {
            case: "two origins under an origin group the default behaviour targets",
            ids: vec!["secondary", "primary"],
            grouped: true,
        },
    ]
}

/// The `DomainName` an origin is submitted with: one derived from its id, so a member reported
/// against another origin is visible.
fn domain_name(id: &str) -> String {
    format!("{id}.origins.example.com")
}

/// The `Origin` element a client submits for `id`. The members are emitted in the order
/// `Origin` declares them (`smithy_query(query="shape",shape="Origin")`).
fn origin_xml(id: &str) -> String {
    format!(
        "<Origin><Id>{id}</Id><DomainName>{}</DomainName>\
         <CustomHeaders><Quantity>1</Quantity><Items><OriginCustomHeader>\
         <HeaderName>{HEADER_NAME}</HeaderName><HeaderValue>{id}</HeaderValue>\
         </OriginCustomHeader></Items></CustomHeaders>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin>",
        domain_name(id)
    )
}

/// The `DistributionConfig` document a row submits, with its origins stated in the order
/// `ids` lists them.
///
/// The members are emitted in the order `DistributionConfig` declares them
/// (`smithy_query(query="shape",shape="DistributionConfig")`), and the price class is stated
/// because the same document is submitted to an update, which carries the configuration whole.
fn config_xml(reference: &str, ids: &[&str], grouped: bool) -> String {
    let mut out = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>{}</Quantity><Items>",
        ids.len()
    );
    for id in ids {
        out.push_str(&origin_xml(id));
    }
    out.push_str("</Items></Origins>");
    let target = if grouped {
        out.push_str(&format!(
            "<OriginGroups><Quantity>1</Quantity><Items><OriginGroup><Id>{GROUP_ID}</Id>\
             <FailoverCriteria><StatusCodes><Quantity>{}</Quantity><Items>",
            FAILOVER_STATUS_CODES.len()
        ));
        for status in FAILOVER_STATUS_CODES {
            out.push_str(&format!("<StatusCode>{status}</StatusCode>"));
        }
        out.push_str(
            "</Items></StatusCodes></FailoverCriteria><Members><Quantity>2</Quantity><Items>",
        );
        for id in ids.iter().take(2) {
            out.push_str(&format!(
                "<OriginGroupMember><OriginId>{id}</OriginId></OriginGroupMember>"
            ));
        }
        out.push_str("</Items></Members></OriginGroup></Items></OriginGroups>");
        GROUP_ID.to_string()
    } else {
        ids.first().map(|id| (*id).to_string()).unwrap_or_default()
    };
    out.push_str(&format!(
        "<DefaultCacheBehavior><TargetOriginId>{target}</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <AllowedMethods><Quantity>2</Quantity><Items><Method>GET</Method>\
         <Method>HEAD</Method></Items></AllowedMethods>{LEGACY_CACHE_KEY}\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    ));
    out
}

/// The `DistributionConfig` element of a `Distribution` payload.
fn config_of(answer: &Answer) -> Node {
    answer
        .root()
        .at("DistributionConfig")
        .unwrap_or_else(|| {
            panic!(
                "expected the answer to carry the distribution's configuration, got {}",
                answer.raw
            )
        })
        .clone()
}

/// Hold one projection of a stored configuration to the rule: its origins in the order `ids`
/// states them, each still carrying the members submitted with that id.
fn assert_order(case: &str, context: &str, config: &Node, ids: &[&str], raw: &str) {
    let quantity = config.text_at("Origins/Quantity").unwrap_or_default();
    assert_eq!(
        quantity,
        ids.len().to_string(),
        "case {case} ({context}): expected Origins/Quantity {}, got {quantity:?} in {raw}",
        ids.len()
    );

    let origins = echoed_origins(config);
    let reported: Vec<&str> = origins
        .iter()
        .map(|origin| origin.text_at("Id").unwrap_or_default())
        .collect();
    assert_eq!(
        reported, ids,
        "case {case} ({context}): expected the origins in the order the request stated them \
         ({ids:?}), got {reported:?} in {raw}"
    );

    // The members submitted WITH each id travel with it, so the order above is an order of
    // whole origins rather than of ids alone.
    for origin in &origins {
        let id = origin.text_at("Id").unwrap_or_default();
        for (path, expected) in [
            ("DomainName", domain_name(id)),
            (
                "CustomHeaders/Items/OriginCustomHeader/HeaderValue",
                id.to_string(),
            ),
        ] {
            let answered = origin.text_at(path).unwrap_or_default();
            assert_eq!(
                answered, expected,
                "case {case} ({context}): expected the origin {id} to carry {path} as \
                 {expected:?}, got {answered:?} in {raw}"
            );
        }
    }
}

/// Hold the two lists an origin group states to the same rule: its members in the order the
/// request stated them, and its failover statuses in the order the criteria stated them.
fn assert_group_order(case: &str, context: &str, config: &Node, ids: &[&str], raw: &str) {
    let group = config
        .at("OriginGroups/Items/OriginGroup")
        .unwrap_or_else(|| {
            panic!(
                "case {case} ({context}): expected the configuration to report its origin group, \
                 got {raw}"
            )
        });
    let members: Vec<&str> = group
        .at("Members/Items")
        .map(|items| {
            items
                .children_named("OriginGroupMember")
                .into_iter()
                .map(|member| member.text_at("OriginId").unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    let submitted: Vec<&str> = ids.iter().take(2).copied().collect();
    assert_eq!(
        members, submitted,
        "case {case} ({context}): expected the group's members in the order the request stated \
         them ({submitted:?}), got {members:?} in {raw}"
    );
    let statuses: Vec<&str> = group
        .at("FailoverCriteria/StatusCodes/Items")
        .map(|items| {
            items
                .children_named("StatusCode")
                .into_iter()
                .map(Node::text)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        statuses,
        FAILOVER_STATUS_CODES.to_vec(),
        "case {case} ({context}): expected the failover statuses in the order the criteria \
         stated them ({FAILOVER_STATUS_CODES:?}), got {statuses:?} in {raw}"
    );
}

/// Every projection of the configuration in force reports its lists in the order the write that
/// stored them stated — including after a write that states the same elements in ANOTHER order,
/// which moves them rather than being canonicalised.
#[tokio::test]
async fn the_reported_list_order_follows_the_submitted_one() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let reference = format!("list-order-{index}");
        let created = create_distribution(&router, &config_xml(&reference, &row.ids, row.grouped))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected the configuration to be stored, got {} with {}",
            created.status, created.raw
        );
        let id = created.root().text_at("Id").unwrap_or_default().to_string();
        let etag = created.header("etag").to_string();

        // The create's echo and both reads, over the order the create stated.
        let echoed = config_of(&created);
        assert_order(case, "CreateDistribution", &echoed, &row.ids, &created.raw);
        let read = get_distribution(&router, &id).await;
        let read_config = config_of(&read);
        assert_order(case, "GetDistribution", &read_config, &row.ids, &read.raw);
        let read_only = get_distribution_config(&router, &id).await;
        assert_order(
            case,
            "GetDistributionConfig",
            read_only.root(),
            &row.ids,
            &read_only.raw,
        );
        if row.grouped {
            assert_group_order(case, "CreateDistribution", &echoed, &row.ids, &created.raw);
        }

        // The same elements, rotated: one configuration of the same distribution, stated in
        // another order.
        let mut reordered = row.ids.clone();
        reordered.rotate_left(1);
        let updated = update_distribution(
            &router,
            &id,
            &config_xml(&reference, &reordered, row.grouped),
            Some(&etag),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected the reordered configuration to be stored, got {} with {}",
            updated.status, updated.raw
        );

        let echoed = config_of(&updated);
        assert_order(case, "UpdateDistribution", &echoed, &reordered, &updated.raw);
        let read = get_distribution(&router, &id).await;
        let read_config = config_of(&read);
        assert_order(
            case,
            "GetDistribution after the update",
            &read_config,
            &reordered,
            &read.raw,
        );
        let read_only = get_distribution_config(&router, &id).await;
        assert_order(
            case,
            "GetDistributionConfig after the update",
            read_only.root(),
            &reordered,
            &read_only.raw,
        );
        if row.grouped {
            assert_group_order(case, "UpdateDistribution", &echoed, &reordered, &updated.raw);
            assert_group_order(
                case,
                "GetDistribution after the update",
                &read_config,
                &reordered,
                &read.raw,
            );
        }
    }
}
