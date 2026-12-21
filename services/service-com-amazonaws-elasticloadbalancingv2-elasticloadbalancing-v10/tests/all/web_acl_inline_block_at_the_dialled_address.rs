// SPDX-License-Identifier: CC0-1.0

//! The web ACL in front of a load balancer, read by the ONE client the contract describes: a
//! client that takes the value `CreateLoadBalancer` answered as `DNSName`, opens a connection to
//! it and sends a request.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" —
//! the one address a client is handed — so its host is an interface THIS emulator is reached at
//! and a connection opened there is served that load balancer's plane; and the web ACL
//! `AssociateWebACL` bound to that load balancer's ARN decides every request arriving at that
//! address BEFORE the listener's own action runs, so a request a terminating rule of the web ACL
//! matches is answered at the edge and reaches no listener, while a request the web ACL's
//! `DefaultAction` allows is answered by the listener.**
//!
//! Why the dial is the point. A published address is used by connecting to it, so a value whose
//! host nothing on this machine answers at leaves a client that does exactly what the contract
//! says — read `DNSName`, connect, send — refused before a byte leaves it: it observes neither
//! the answer the listener holds for a request the web ACL allows nor the refusal the web ACL
//! holds for one it blocks, and an associated web ACL is then indistinguishable from none at all.
//!
//! What this suite varies that its siblings do not. The web ACL here carries its blocking rule
//! INLINE — one `Priority` 0 rule whose `Action` is `Block`, which is the smallest web ACL that
//! refuses anything — rather than referencing a rule group of the account
//! ([`crate::web_acl_on_the_published_address`]), and every row is driven over a real connection
//! to the published address rather than through the router's front door
//! ([`crate::web_acl_enforcement`]). The rows span what the rule generalises over: the `Scheme`
//! the load balancer was created with, including a create that names none, since "internal load
//! balancers can route requests only from clients with access to the VPC" and in this emulator
//! every such client reaches it at the one address this emulator serves it on; the request's
//! method and whether it carries a body; and which value the inspected header carries — the one
//! the rule matches, one it does not, and no such header at all — with the allowed request
//! driven again AFTER the refusal, so an address that stopped serving once it refused fails a row.
//!
//! `AssociateWebACLRequest$ResourceArn` names an Application Load Balancer as a protected
//! resource form, and `403` is the status WAF serves a `Block` under
//! ([`crate::web_acl_enforcement::BLOCK_STATUS`]).
//!
//! Everything shared is the crate's own and nothing here restates it: the WAFv2 wire and the web
//! ACL builders (`web_acl_enforcement`), the listener and the probe header
//! (`web_acl_log_records_per_request`), the dial (`alb_desync_mitigation_and_forwarded_for`), the
//! move to `active` (`alb_data_plane::settle`) and the reading of "an address a client can dial"
//! (`load_balancer_dns_name_form`).

use std::time::{Duration, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{body_of, settle};
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::load_balancer_dns_name_form::{dialable_address, is_reachable_authority};
use crate::provisioning_loop::{action, call, p};
use crate::web_acl_enforcement::{byte_match, create_web_acl, rule, waf_ok, WebAcl, BLOCK_STATUS};
use crate::web_acl_log_records_per_request::{
    create_listener, emulator_with_waf_and_logs, PROBE_HEADER, SERVED_BODY, SERVED_STATUS,
};

/// The name of the one inline rule the web ACL carries, which blocks what it matches.
const BLOCK_RULE: &str = "block-the-probe";

/// The value of the inspected header that rule matches EXACTLY, and a value it does not match.
const BLOCKED_PROBE: &str = "deny-me";
const UNMATCHED_PROBE: &str = "let-me-in";

/// One load balancer, reached at the address it published, with its web ACL in front of it.
struct Protected {
    /// The emulator serving it, kept alive for as long as the rows dial it.
    router: MultiServiceRouter,
    /// The ARN the web ACL is bound to, which the disassociation below takes the binding off.
    lb_arn: String,
    /// The ARN of the web ACL in front of it.
    web_acl: String,
    /// The value `CreateLoadBalancer` published, which every row writes as its `Host`.
    dns_name: String,
    /// The address this emulator SERVES that load balancer at, which every row DIALS: the
    /// published value itself where a client outside this process is handed one, and the address
    /// the published name resolves to otherwise
    /// ([`crate::load_balancer_dns_name_form::dialable_address`]).
    dialled: String,
}

/// Create the load balancer `name` under `scheme` (a create that names none for `None`, whose
/// documented default is the public one) and answer its ARN and the value it published.
async fn create_load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    scheme: Option<&str>,
) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    if let Some(scheme) = scheme {
        form.push(p("Scheme", scheme));
    }
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected CreateLoadBalancer to answer 200, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body));
    let dns_name = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body));
    (arn, dns_name)
}

/// Deploy one load balancer of `scheme` named `name`, carrying the HTTP listener every allowed
/// request is answered by, with a web ACL that allows by default and holds ONE inline `Priority`
/// 0 `Block` rule on the inspected header bound to it.
///
/// Every resource is written through the API that owns it — the load balancer and its listener
/// through this service, the web ACL and the association through WAFv2 — so nothing here rests on
/// a record a test invented.
async fn protect(case: &str, name: &str, scheme: Option<&str>) -> Protected {
    let (router, engine) = emulator_with_waf_and_logs();
    let (lb_arn, dns_name) = create_load_balancer(&router, case, name, scheme).await;
    create_listener(&router, &lb_arn).await;
    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    let web_acl = create_web_acl(
        &router,
        name,
        &WebAcl::allowing(json!([rule(
            BLOCK_RULE,
            byte_match(
                json!({ "SingleHeader": { "Name": PROBE_HEADER } }),
                BLOCKED_PROBE,
                "EXACTLY",
            ),
            json!({ "Block": {} }),
        )])),
    )
    .await;
    waf_ok(
        &router,
        "AssociateWebACL",
        json!({ "ResourceArn": lb_arn, "WebACLArn": web_acl }),
    )
    .await;

    // The first half of the rule: what the client was handed leads to an address of this
    // emulator it can open a connection to.
    let dialled = dialable_address(&engine, &dns_name);
    assert!(
        is_reachable_authority(&dialled),
        "case {case:?}: expected an address a client out of this process can dial, got \
         {dialled:?}"
    );
    Protected {
        router,
        lb_arn,
        web_acl,
        dns_name,
        dialled,
    }
}

/// One request a client writes on the connection it dialled, and the answer that address must
/// come back with.
struct Row {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    /// The value of the inspected header the request carries, or `None` for a request carrying
    /// none at all.
    probe: Option<&'static str>,
    /// The bytes the request carries as its body, framed by their own length.
    body: &'static str,
    /// The status the client is answered under.
    status: u16,
    /// Whether the LISTENER's own action answered it: a request the web ACL refused at the edge
    /// reached no listener, so nothing of the listener's own answer is in it.
    served_by_the_listener: bool,
}

/// Every row, in the order one address is driven through them: an allowed request, the refusal,
/// a value no rule matches, a refusal of another shape, and the allowed request again — so an
/// address that answered once and stopped, or one that refused everything after a refusal, fails
/// a row.
const ROWS: &[Row] = &[
    Row {
        case: "a plain GET carrying no inspected header at all",
        method: "GET",
        path: "/",
        probe: None,
        body: "",
        status: SERVED_STATUS,
        served_by_the_listener: true,
    },
    Row {
        case: "a GET carrying the header value the inline Block rule matches",
        method: "GET",
        path: "/",
        probe: Some(BLOCKED_PROBE),
        body: "",
        status: BLOCK_STATUS,
        served_by_the_listener: false,
    },
    Row {
        case: "a GET carrying a header value no rule matches",
        method: "GET",
        path: "/open",
        probe: Some(UNMATCHED_PROBE),
        body: "",
        status: SERVED_STATUS,
        served_by_the_listener: true,
    },
    Row {
        case: "a POST with a body carrying the matched header",
        method: "POST",
        path: "/posted",
        probe: Some(BLOCKED_PROBE),
        body: "{\"sent\":true}",
        status: BLOCK_STATUS,
        served_by_the_listener: false,
    },
    Row {
        case: "the plain GET again, after the refusals",
        method: "GET",
        path: "/",
        probe: None,
        body: "",
        status: SERVED_STATUS,
        served_by_the_listener: true,
    },
];

impl Row {
    /// The request this row writes on the connection, byte for byte, addressed to `published` as
    /// a client that was handed that value addresses it.
    fn request(&self, published: &str) -> String {
        let mut written = format!(
            "{method} {path} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n",
            method = self.method,
            path = self.path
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

/// Dial `protected`'s published address, write `request` on the connection and answer the status
/// and the body it came back with, under `case`.
async fn dial(case: &str, protected: &Protected, request: &str) -> (u16, String) {
    let (status, raw) = raw_exchange(case, &protected.dialled, request).await;
    (status, body_of(case, &raw))
}

/// Drive `row` at `protected`'s published address and judge the answer against it.
async fn drive(case: &str, protected: &Protected, row: &Row) {
    let written = row.request(&protected.dns_name);
    let (status, answered) = dial(case, protected, &written).await;
    assert_eq!(
        status, row.status,
        "case {case:?}: expected the published address to answer {}, got {status} body \
         {answered:?}",
        row.status
    );
    match row.served_by_the_listener {
        true => assert_eq!(
            answered.trim(),
            SERVED_BODY,
            "case {case:?}: expected the listener's own answer, got {answered:?}"
        ),
        false => assert!(
            !answered.contains(SERVED_BODY),
            "case {case:?}: expected a request refused at the edge to reach no listener, got \
             {answered:?}"
        ),
    }
}

/// The `Scheme` each deployment is created with, and the name it is created under: both values
/// `LoadBalancerSchemeEnum` names, and a create that spells none out.
const SCHEMES: &[(&str, Option<&str>, &str)] = &[
    (
        "an internet-facing load balancer",
        Some("internet-facing"),
        "waf-inline-public",
    ),
    (
        "an internal load balancer",
        Some("internal"),
        "waf-inline-private",
    ),
    (
        "a load balancer naming no scheme",
        None,
        "waf-inline-default",
    ),
];

/// RULE: see the module docs — the value a load balancer publishes is an address a client dials,
/// and the web ACL bound to that load balancer decides every request arriving there before the
/// listener's own action runs.
#[tokio::test]
async fn the_dialled_address_is_decided_by_the_inline_rule_of_its_web_acl() {
    for (scheme_case, scheme, name) in SCHEMES {
        let protected = protect(scheme_case, name, *scheme).await;
        for row in ROWS {
            let case = format!("{scheme_case}: {}", row.case);
            drive(&case, &protected, row).await;
        }
    }
}

/// RULE: the same rule read over the BINDING — what refuses a request at that address is the web
/// ACL `AssociateWebACL` bound to the load balancer, so once `DisassociateWebACL` takes the
/// binding away the very request that was refused is served by the listener, at the very same
/// address.
#[tokio::test]
async fn the_binding_is_what_decides_at_that_address() {
    let case = "the bound web ACL";
    let protected = protect(case, "waf-inline-bound", Some("internet-facing")).await;
    let blocked = Row {
        case: "the matched header",
        method: "GET",
        path: "/",
        probe: Some(BLOCKED_PROBE),
        body: "",
        status: BLOCK_STATUS,
        served_by_the_listener: false,
    };
    drive(case, &protected, &blocked).await;

    waf_ok(
        &protected.router,
        "DisassociateWebACL",
        json!({ "ResourceArn": protected.lb_arn }),
    )
    .await;
    // The web ACL itself is untouched by the disassociation: what changed is that nothing binds
    // it to this address any more.
    assert!(
        !protected.web_acl.is_empty(),
        "case {case:?}: expected the web ACL to have an ARN of its own"
    );

    let written = blocked.request(&protected.dns_name);
    let (status, answered) = dial("the disassociated web ACL", &protected, &written).await;
    assert_eq!(
        status, SERVED_STATUS,
        "case {case:?}: expected the listener to answer {SERVED_STATUS} once nothing binds a web \
         ACL to the address, got {status} body {answered:?}"
    );
    assert_eq!(
        answered.trim(),
        SERVED_BODY,
        "case {case:?}: expected the listener's own answer once the binding is gone, got \
         {answered:?}"
    );
}
