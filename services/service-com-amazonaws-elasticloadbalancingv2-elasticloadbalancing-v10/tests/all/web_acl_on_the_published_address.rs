// SPDX-License-Identifier: CC0-1.0

//! The web ACL in front of a load balancer, reached the way a CUSTOMER of this API reaches it:
//! by dialling the value `CreateLoadBalancer` published as `DNSName`, over a connection of its
//! own.
//!
//! The rule under test: **the address a load balancer publishes as its `DNSName` ("the public DNS
//! name of the load balancer") is an address THIS emulator answers on, so a client that was handed
//! it opens a connection there and is served that load balancer's own plane end to end — the web
//! ACL `AssociateWebACL` bound to that load balancer's ARN decides the request before any listener
//! action runs (a request a `Block` rule matches is answered at the edge and reaches no listener,
//! and a request no rule matches is answered by the listener's own action), and every request that
//! web ACL evaluated leaves one record in the destination its `LoggingConfiguration` names.**
//!
//! Why the dial is the point. A published value is used by opening a connection to it, so a value
//! naming a host nothing on this machine answers at — a name of Elastic Load Balancing's own zone,
//! or a name under the loopback zone, neither of which is a host this emulator is reached on —
//! leaves a client that does exactly what the contract tells it to do (read `DNSName`, connect,
//! send a request) refused before a byte leaves it: it never sees the answer the listener holds,
//! never sees the edge's refusal, and never sees the records those requests should have left. The
//! sibling suites drive the same plane through the router's front door, where a request carries the
//! published value as a header instead of having been routed to it by dialling it; these rows
//! carry it over a real connection, which is the only place a client's own dial exists.
//!
//! `AssociateWebACLRequest$ResourceArn` names an Application Load Balancer as a protected resource
//! form, and a `LoggingConfiguration` "defines an association between logging destinations and a
//! web ACL resource, for logging from WAF", so the records of the traffic decided at that address
//! accumulate in the one destination the configuration names.
//!
//! The rows span what the rule generalises over: which decision the web ACL reaches (a rule inside
//! the referenced rule group terminated the request, or no rule matched and the web ACL's
//! `DefaultAction` decided), WHICH of the group's rules terminated it, the shape of the request
//! dialled (its method, a body beside it, a path with a query string and one without), and a
//! request carrying no inspected header at all beside one carrying a value no rule matches. A
//! second table varies the ADDRESS instead of the request: two load balancers in one emulator,
//! each with its own web ACL and its own destination, so what decides a request is the address it
//! was dialled at.
//!
//! The wire harness, the WAF and CloudWatch Logs resources and the reader of a destination come
//! from `web_acl_log_records_per_request`; the dial (`alb_desync_mitigation_and_forwarded_for`),
//! the move to `active` (`alb_data_plane::settle`) and the reading of "an address a client can
//! dial" (`load_balancer_dns_name_form`) are the crate's own. Nothing here restates them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{body_of, create_load_balancer, settle};
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::load_balancer_dns_name_form::is_reachable_authority;
use crate::web_acl_enforcement::BLOCK_STATUS;
use crate::web_acl_log_records_per_request::{
    create_listener, emulator_with_waf_and_logs, log_destination, log_to, record_for, records_in,
    rule_group, runs_the_group, web_acl_in_front, GroupRule, DEFAULT_ACTION_RULE, GROUP_TYPE,
    PROBE_HEADER, REGULAR_TYPE, SERVED_BODY, SERVED_STATUS, WAF_LOGS_PREFIX,
};

/// The web ACL rule that RUNS the referenced rule group, which is the rule a record names as
/// having ended the evaluation of a request that group terminated.
const RUNS_THE_GROUP: &str = "run-the-group";

/// The two header values a rule group blocks, and the value no rule matches — a request carrying
/// no such header at all is a row of its own.
const BLOCKED_PROBE: &str = "deny-me";
const SECOND_BLOCKED_PROBE: &str = "deny-me-too";
const UNMATCHED_PROBE: &str = "let-me-in";

/// The name of the rule group rule that blocks `probe`, which is what a record of a request that
/// rule terminated names inside the group's own entry.
fn group_rule_name(probe: &str) -> String {
    format!("block-{probe}")
}

/// One load balancer reached at an address of its own, with its web ACL in front of it and its own
/// logging destination behind it.
struct Protected {
    /// The value `CreateLoadBalancer` published, which every row DIALS.
    dns_name: String,
    /// The ARN of the web ACL bound to it, which its records name.
    web_acl: String,
    /// The ARN of the rule group that web ACL runs, which its records name too.
    group_arn: String,
    /// The log group its records are delivered to.
    destination_group: String,
}

/// Deploy one load balancer named `name` whose web ACL runs a rule group blocking each of `blocked`
/// on the probe header, allows everything else by default, and logs into a destination of its own.
///
/// Every resource is written through the API that owns it — the load balancer and its listener
/// through this service, the rule group, the web ACL, the association and the logging configuration
/// through WAFv2, the destination through CloudWatch Logs — so nothing here rests on a record a
/// test invented.
async fn protect(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    blocked: &[&str],
) -> Protected {
    let (lb_arn, dns_name) = create_load_balancer(router, name).await;
    create_listener(router, &lb_arn).await;
    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    let names: Vec<String> = blocked.iter().copied().map(group_rule_name).collect();
    let rules: Vec<GroupRule<'_>> = blocked
        .iter()
        .zip(names.iter())
        .map(|(probe, rule)| GroupRule {
            name: rule.as_str(),
            probe,
            action: json!({ "Block": {} }),
        })
        .collect();
    let group_arn = rule_group(router, &format!("{name}-group"), &rules).await;
    let web_acl = web_acl_in_front(
        router,
        name,
        json!([runs_the_group(RUNS_THE_GROUP, 0, &group_arn)]),
        &lb_arn,
    )
    .await;
    let destination_group = format!("{WAF_LOGS_PREFIX}{name}");
    let destination = log_destination(router, &destination_group).await;
    log_to(router, &web_acl, &destination).await;

    // The first half of the rule: the value handed to the client is an address a client out of
    // this process dials as it stands.
    assert!(
        is_reachable_authority(&dns_name),
        "case {name:?}: expected an address a client out of this process can dial, got \
         {dns_name:?}"
    );
    Protected {
        dns_name,
        web_acl,
        group_arn,
        destination_group,
    }
}

/// Which decision the web ACL reaches about one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    /// A rule INSIDE the referenced rule group terminated the request with a `Block`, so the edge
    /// answered it and the listener never ran. The value carried is the probe that rule matches.
    BlockedByTheGroup(&'static str),
    /// No rule matched, so the web ACL's `DefaultAction` allowed the request through to the
    /// listener.
    AllowedByDefault,
}

impl Decision {
    /// The status the client that dialled the published address is answered under.
    fn status(self) -> u16 {
        match self {
            Self::BlockedByTheGroup(_) => BLOCK_STATUS,
            Self::AllowedByDefault => SERVED_STATUS,
        }
    }

    /// The `action` the record names.
    fn action(self) -> &'static str {
        match self {
            Self::BlockedByTheGroup(_) => "BLOCK",
            Self::AllowedByDefault => "ALLOW",
        }
    }

    /// The `terminatingRuleId` and `terminatingRuleType` the record names: the web ACL rule that
    /// ran the group for a request the group terminated, and the web ACL's own default action for a
    /// request no rule matched.
    fn terminating(self) -> (&'static str, &'static str) {
        match self {
            Self::BlockedByTheGroup(_) => (RUNS_THE_GROUP, GROUP_TYPE),
            Self::AllowedByDefault => (DEFAULT_ACTION_RULE, REGULAR_TYPE),
        }
    }

    /// What the record's entry for the referenced rule group must say that group did: the group's
    /// own rule for a request it terminated, and nothing for a request it left alone.
    fn terminating_rule_of_the_group(self) -> Value {
        match self {
            Self::BlockedByTheGroup(probe) => {
                json!({ "ruleId": group_rule_name(probe), "action": "BLOCK" })
            }
            Self::AllowedByDefault => Value::Null,
        }
    }
}

/// One row: the request a client writes on the connection it dialled, and the decision the web ACL
/// in front of that address must reach about it.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The path, which is both what the request line asks for and what the record's `uri` names —
    /// one per row, so no record can stand in for another's.
    path: &'static str,
    /// The query string the request line carries after the path, which the record reports as its
    /// `args`; empty for a row that sends none.
    query: &'static str,
    /// The value of the inspected header the request carries, or `None` for a request carrying none
    /// at all.
    probe: Option<&'static str>,
    /// The bytes the request carries as its body, framed by their own length.
    body: &'static str,
    decision: Decision,
}

const ROWS: &[Row] = &[
    Row {
        case: "a GET a rule of the group blocks",
        method: "GET",
        path: "/edge/blocked",
        query: "",
        probe: Some(BLOCKED_PROBE),
        body: "",
        decision: Decision::BlockedByTheGroup(BLOCKED_PROBE),
    },
    Row {
        case: "a GET no rule matches, which the default action allows",
        method: "GET",
        path: "/edge/allowed",
        query: "",
        probe: Some(UNMATCHED_PROBE),
        body: "",
        decision: Decision::AllowedByDefault,
    },
    Row {
        case: "a GET carrying no inspected header at all",
        method: "GET",
        path: "/edge/bare",
        query: "",
        probe: None,
        body: "",
        decision: Decision::AllowedByDefault,
    },
    Row {
        case: "a POST with a body, blocked by the group's second rule",
        method: "POST",
        path: "/edge/second",
        query: "",
        probe: Some(SECOND_BLOCKED_PROBE),
        body: "{\"sent\":true}",
        decision: Decision::BlockedByTheGroup(SECOND_BLOCKED_PROBE),
    },
    Row {
        case: "a POST with a body the default action allows",
        method: "POST",
        path: "/edge/posted",
        query: "",
        probe: Some(UNMATCHED_PROBE),
        body: "hello",
        decision: Decision::AllowedByDefault,
    },
    Row {
        case: "a blocked request carrying a query string",
        method: "GET",
        path: "/edge/query",
        query: "a=1&b=2",
        probe: Some(BLOCKED_PROBE),
        body: "",
        decision: Decision::BlockedByTheGroup(BLOCKED_PROBE),
    },
    Row {
        case: "an allowed request carrying a query string",
        method: "GET",
        path: "/edge/open",
        query: "pass=yes",
        probe: Some(UNMATCHED_PROBE),
        body: "",
        decision: Decision::AllowedByDefault,
    },
];

impl Row {
    /// The request this row writes on the connection, byte for byte, addressed to `published` as a
    /// client that was handed that value addresses it.
    fn request(&self, published: &str) -> String {
        let target = match self.query.is_empty() {
            true => self.path.to_string(),
            false => format!("{}?{}", self.path, self.query),
        };
        let mut written = format!(
            "{method} {target} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n",
            method = self.method
        );
        if let Some(probe) = self.probe {
            written.push_str(&format!("{PROBE_HEADER}: {probe}\r\n"));
        }
        if !self.body.is_empty() {
            written.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        written.push_str("\r\n");
        written.push_str(self.body);
        written
    }
}

/// Assert everything the record of one request must say about the decision it was given and about
/// the request it describes.
fn assert_record(case: &str, protected: &Protected, row: &Row, record: &Value) {
    assert_eq!(
        record["webaclId"],
        json!(protected.web_acl),
        "case {case:?}: expected the record to name the web ACL that decided, got {record}"
    );
    assert_eq!(
        record["action"],
        json!(row.decision.action()),
        "case {case:?}: expected the record to read {:?}, got {record}",
        row.decision.action()
    );
    let (terminating, terminating_type) = row.decision.terminating();
    assert_eq!(
        record["terminatingRuleId"],
        json!(terminating),
        "case {case:?}: expected the terminating rule {terminating:?}, got {record}"
    );
    assert_eq!(
        record["terminatingRuleType"],
        json!(terminating_type),
        "case {case:?}: expected the terminating rule type {terminating_type:?}, got {record}"
    );
    let groups = record["ruleGroupList"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        groups.len(),
        1,
        "case {case:?}: expected the one rule group the web ACL ran to be reported, got {record}"
    );
    assert_eq!(
        groups[0]["ruleGroupId"],
        json!(protected.group_arn),
        "case {case:?}: expected the rule group the web ACL ran to be named, got {record}"
    );
    assert_eq!(
        groups[0]["terminatingRule"],
        row.decision.terminating_rule_of_the_group(),
        "case {case:?}: expected the record to report what that rule group did, got {record}"
    );
    // And the request as WAF inspected it, which is the request the client wrote on the
    // connection it dialled.
    assert_eq!(
        record["httpRequest"]["httpMethod"],
        json!(row.method),
        "case {case:?}: expected the method the client sent, got {record}"
    );
    assert_eq!(
        record["httpRequest"]["uri"],
        json!(row.path),
        "case {case:?}: expected the path the client asked for, got {record}"
    );
    assert_eq!(
        record["httpRequest"]["args"],
        json!(row.query),
        "case {case:?}: expected the query string the client sent, got {record}"
    );
}

/// Dial `protected`'s published address, write `row`'s request on the connection and assert the
/// answer that address comes back with, under `case`.
async fn dial(case: &str, protected: &Protected, row: &Row) {
    let written = row.request(&protected.dns_name);
    let (status, raw) = raw_exchange(case, &protected.dns_name, &written).await;
    assert_eq!(
        status,
        row.decision.status(),
        "case {case:?}: expected the address it published to answer {}, got {status} in {raw:?}",
        row.decision.status()
    );
    let answered = body_of(case, &raw);
    match row.decision {
        // The edge answered it, so nothing of the listener's own configuration is in the answer.
        Decision::BlockedByTheGroup(_) => assert!(
            !answered.contains(SERVED_BODY),
            "case {case:?}: expected a request refused at the edge to reach no listener, got \
             {answered:?}"
        ),
        Decision::AllowedByDefault => assert_eq!(
            answered.trim(),
            SERVED_BODY,
            "case {case:?}: expected the listener's own answer, got {answered:?}"
        ),
    }
}

/// RULE: see the module docs — a client that dials the value a load balancer published is decided
/// by the web ACL bound to that load balancer before any listener action runs, and every request it
/// evaluated leaves one record in the destination its logging configuration names.
#[tokio::test]
async fn the_published_address_is_decided_by_the_web_acl_in_front_of_it() {
    let (router, engine) = emulator_with_waf_and_logs();
    let protected = protect(
        &router,
        &engine,
        "waf-dialed-alb",
        &[BLOCKED_PROBE, SECOND_BLOCKED_PROBE],
    )
    .await;

    // One request at a time: after the nth dial the destination holds n records and no more, so a
    // request that logs nothing fails here and so does one that logs twice.
    for (index, row) in ROWS.iter().enumerate() {
        dial(row.case, &protected, row).await;
        let want = index + 1;
        let records = records_in(&router, row.case, &protected.destination_group, want).await;
        assert_eq!(
            records.len(),
            want,
            "case {:?}: {want} dialled requests are {want} records, got {records:?}",
            row.case
        );
    }

    // Every record is the record of its own request, naming the decision that request was given.
    let records = records_in(
        &router,
        "every dialled request",
        &protected.destination_group,
        ROWS.len(),
    )
    .await;
    for row in ROWS {
        let record = record_for(row.case, &records, row.path);
        assert_record(row.case, &protected, row, record);
    }
}

/// Which of the two load balancers of the second table a row dials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    First,
    Second,
}

/// The name of each of them, and the one probe value its own web ACL blocks: the value blocked at
/// the first address matches no rule of the second web ACL, and the other way round.
const FIRST: (&str, &str) = ("waf-dialed-first", BLOCKED_PROBE);
const SECOND: (&str, &str) = ("waf-dialed-second", SECOND_BLOCKED_PROBE);

/// One row of the second table: which address it dials, and the request and decision as the first
/// table states them.
struct Crossed {
    which: Which,
    row: Row,
}

/// Each address dialled with BOTH probe values, on a path of its own — so what decides a request is
/// the address it was dialled at and not the request itself.
const CROSSED: &[Crossed] = &[
    Crossed {
        which: Which::First,
        row: Row {
            case: "the first address, dialled with the value its own web ACL blocks",
            method: "GET",
            path: "/first/blocked",
            query: "",
            probe: Some(BLOCKED_PROBE),
            body: "",
            decision: Decision::BlockedByTheGroup(BLOCKED_PROBE),
        },
    },
    Crossed {
        which: Which::First,
        row: Row {
            case: "the first address, dialled with the other web ACL's value",
            method: "GET",
            path: "/first/allowed",
            query: "",
            probe: Some(SECOND_BLOCKED_PROBE),
            body: "",
            decision: Decision::AllowedByDefault,
        },
    },
    Crossed {
        which: Which::Second,
        row: Row {
            case: "the second address, dialled with the value its own web ACL blocks",
            method: "GET",
            path: "/second/blocked",
            query: "",
            probe: Some(SECOND_BLOCKED_PROBE),
            body: "",
            decision: Decision::BlockedByTheGroup(SECOND_BLOCKED_PROBE),
        },
    },
    Crossed {
        which: Which::Second,
        row: Row {
            case: "the second address, dialled with the other web ACL's value",
            method: "GET",
            path: "/second/allowed",
            query: "",
            probe: Some(BLOCKED_PROBE),
            body: "",
            decision: Decision::AllowedByDefault,
        },
    },
];

/// RULE: the same rule read over the ADDRESS instead of the request — a request is decided by the
/// web ACL bound to the load balancer whose published address it was dialled at, and its record
/// goes to that web ACL's own destination.
#[tokio::test]
async fn each_published_address_is_decided_by_its_own_load_balancers_web_acl() {
    let (router, engine) = emulator_with_waf_and_logs();
    let first = protect(&router, &engine, FIRST.0, &[FIRST.1]).await;
    let second = protect(&router, &engine, SECOND.0, &[SECOND.1]).await;
    assert_ne!(
        first.dns_name, second.dns_name,
        "expected each load balancer to publish an address of its own, both got {:?}",
        first.dns_name
    );
    let at = |which: Which| match which {
        Which::First => &first,
        Which::Second => &second,
    };

    for crossed in CROSSED {
        dial(crossed.row.case, at(crossed.which), &crossed.row).await;
    }

    // Each record went to the destination of the web ACL that decided it, and to no other.
    for which in [Which::First, Which::Second] {
        let protected = at(which);
        let mine: Vec<&Row> = CROSSED
            .iter()
            .filter(|crossed| crossed.which == which)
            .map(|crossed| &crossed.row)
            .collect();
        let owner = format!("{which:?}");
        let records = records_in(&router, &owner, &protected.destination_group, mine.len()).await;
        assert_eq!(
            records.len(),
            mine.len(),
            "case {owner:?}: expected the {} requests dialled at its address to leave {} records \
             in its own destination, got {records:?}",
            mine.len(),
            mine.len()
        );
        for row in mine {
            let record = record_for(row.case, &records, row.path);
            assert_record(row.case, protected, row, record);
        }
    }
}
