// SPDX-License-Identifier: CC0-1.0

//! The address a load balancer PUBLISHES, dialled as a client that was handed it does — and the
//! statuses the LOAD BALANCER ITSELF answers there.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" —
//! the ONE address a client is handed for that load balancer, which the client then sends its
//! traffic to. So the value published is an address THIS emulator SERVES as it stands: a host
//! naming the interface the core bound its listeners on, carrying the port of the socket opened
//! for that load balancer, and the very same value every later read reports. A client that dials
//! exactly that value, sending it as the request's `Host` and carrying no AWS credential, is
//! answered there out of that load balancer's own stored configuration — both the answer its
//! listener's actions hold and the statuses the load balancer GENERATES itself — each answer
//! carrying the load balancer's own `Server` header, and each counted into the
//! `AWS/ApplicationELB` series under the `app/<name>/<id>` dimension value of that load
//! balancer's ARN and never under the ARN itself.**
//!
//! A value naming a host no client of this machine resolves — a name of Elastic Load Balancing's
//! own zone, or a name under the loopback zone, neither of which is a host this emulator answers
//! at — announces an address that answers nowhere, so a client doing exactly what the contract
//! tells it to do (read `DNSName`, connect to it, send a request) reaches no listener at all.
//! That is what these rows dial for.
//!
//! The rows span what the rule generalises over: WHICH END produced the answer the published
//! address serves — the listener's own terminating action, and the load balancer's own status for
//! a `forward` to a target group holding no registered target ("the target groups for the load
//! balancer have no registered targets", the condition its `HTTP 503` names) — plus a request
//! whose FRAMING the load balancer refuses, which it answers itself before any rule is evaluated
//! and with no target reached, and which is counted as "the number of HTTP 4XX client error codes
//! that originate from the load balancer". Each row asserts the status, the load balancer's own
//! `Server` header, and what the request moved in the metric store, so an answer produced by the
//! wrong end — or one no series saw — would fail its row.
//!
//! `RequestCount` is Elastic Load Balancing's count of "the number of requests processed over
//! IPv4 and IPv6", reported for the requests a load balancer CHOSE A TARGET for, so none of these
//! rows moves it: every one of them is answered by the load balancer itself. That is the same
//! reading the per-request series are counted through (`service::request_metrics`), read here
//! through the store those series live in.
//!
//! The wire harness (`provisioning_loop`), the dial (`alb_desync_mitigation_and_forwarded_for`),
//! the move to `active` (`alb_data_plane::settle`), the metric readers (`alb_request_metrics`) and
//! the reading of "an address a client can dial" (`load_balancer_dns_name_form`) are the crate's
//! own; nothing here restates them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    add_rule, body_of, create_load_balancer, forward_to, path_pattern, settle,
};
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::alb_request_metrics::{
    load_balancer_dimension, series_len, series_sum, LOAD_BALANCER_DIMENSION,
};
use crate::load_balancer_dns_name_form::is_reachable_authority;
use crate::provisioning_loop::{action, call, create_http_target_group, emulator, p};

/// The body the listener's own default action answers with — a marker, so an answer anything
/// but this load balancer's own configuration produced fails its row.
const MARKER: &str = "answered-by-its-own-listener";

/// The response header a load balancer names ITSELF in, and the value an Elastic Load Balancing
/// v2 load balancer reports there.
const SERVER_HEADER: &str = "server";
const LOAD_BALANCER_SERVER: &str = "awselb/2.0";

/// The series each row moves: the count of the requests answered by a `fixed-response` action,
/// the two the load balancer's own `503` is counted into, the two its own `400` is, and the
/// count of the requests it chose a target for — which none of these rows did.
const FIXED_RESPONSE_COUNT: &str = "HTTP_Fixed_Response_Count";
const ELB_503_COUNT: &str = "HTTPCode_ELB_503_Count";
const ELB_5XX_COUNT: &str = "HTTPCode_ELB_5XX_Count";
const ELB_4XX_COUNT: &str = "HTTPCode_ELB_4XX_Count";
const REQUEST_COUNT: &str = "RequestCount";

/// Every series a row reads, so the ARN-keyed read below asks for all of them at once.
const READ_SERIES: [&str; 5] = [
    FIXED_RESPONSE_COUNT,
    ELB_503_COUNT,
    ELB_5XX_COUNT,
    ELB_4XX_COUNT,
    REQUEST_COUNT,
];

/// One row: what the client sends to the published address, the status the load balancer must
/// answer it with, the body it must carry, and the series that one request must have moved to.
struct Row {
    case: &'static str,
    /// The request as the CLIENT frames it, with `{host}` standing for the published value the
    /// row dials — so the request carries the published address as its own `Host`, exactly as a
    /// client that resolved that name sends it.
    request: &'static str,
    status: u16,
    /// The body the answer must carry, or `None` for a row that asserts no body: a status the
    /// load balancer generated itself is not a document this emulator holds.
    body: Option<&'static str>,
    /// The series this row's request must leave at these sums, read after it is answered. Every
    /// series not named here is asserted unchanged.
    moved: &'static [(&'static str, f64)],
}

const ROWS: &[Row] = &[
    Row {
        case: "a path the listener's own default action answers",
        request: "GET /warm/ok HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
        status: 200,
        body: Some(MARKER),
        moved: &[(FIXED_RESPONSE_COUNT, 1.0)],
    },
    Row {
        case: "a forward to a target group holding no registered target",
        request: "GET /empty/m HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
        status: 503,
        body: None,
        moved: &[(ELB_503_COUNT, 1.0), (ELB_5XX_COUNT, 1.0)],
    },
    Row {
        // Two framings of one request body, which a load balancer's own
        // `routing.http.desync_mitigation_mode` refuses at its default value: the load balancer
        // answers it, so no rule of the listener runs and no target is reached. "The number of
        // HTTP 4XX client error codes that originate from the load balancer" is what such a
        // refusal is counted as, and no series of a target's moves for it.
        case: "a request framed two ways, which the load balancer refuses itself",
        request: "POST /warm/ok HTTP/1.1\r\nHost: {host}\r\nContent-Length: 2\r\n\
                  Transfer-Encoding: chunked\r\nConnection: close\r\n\r\nhi",
        status: 400,
        body: None,
        moved: &[(ELB_4XX_COUNT, 1.0)],
    },
];

/// The HTTP:80 listener every row is answered by: its default action is the fixed response above,
/// and one rule forwards a path of its own to the target group holding no registered target.
async fn create_listener(router: &MultiServiceRouter, lb_arn: &str, empty_group: &str) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", lb_arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        "200",
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.MessageBody",
        MARKER,
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup CreateListener: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let listener = reply
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("setup CreateListener: no ListenerArn in {}", reply.body));
    let mut fields = path_pattern("/empty/*");
    fields.extend(forward_to(empty_group));
    add_rule(router, "the empty group's own path", &listener, 1, &fields).await;
}

/// The `DNSName` a later read reports for the load balancer `arn` names.
async fn described_dns_name(router: &MultiServiceRouter, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup DescribeLoadBalancers: expected 200, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("setup DescribeLoadBalancers: no DNSName in {}", reply.body))
}

/// One response header of an answer read off the connection, lower-cased as HTTP names compare —
/// `None` for an answer carrying none under that name.
fn header_of(raw: &str, name: &str) -> Option<String> {
    let head = raw.split("\r\n\r\n").next().unwrap_or(raw);
    head.lines().skip(1).find_map(|line| {
        let (field, value) = line.split_once(':')?;
        field
            .trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

/// Every read series' sum under one dimension value.
fn sums(
    engine: &Arc<engine::InMemoryEngine>,
    dimension: &str,
) -> std::collections::BTreeMap<&'static str, f64> {
    READ_SERIES
        .iter()
        .map(|metric| {
            (
                *metric,
                series_sum(
                    engine,
                    metric,
                    &[(LOAD_BALANCER_DIMENSION, dimension.to_string())],
                ),
            )
        })
        .collect()
}

/// RULE: see the module docs — the published value is an address this emulator serves, every read
/// reports it, a client dialling it is answered by that load balancer's own listener and by its
/// own generated statuses, each carrying the load balancer's own `Server` header, and each answer
/// is counted under the `app/<name>/<id>` dimension value of its ARN and under no ARN-keyed
/// series.
#[tokio::test]
async fn the_published_address_serves_this_load_balancers_own_answers() {
    let (router, engine) = emulator();
    let (lb_arn, published) = create_load_balancer(&router, "own-answers-alb").await;
    let empty_group = create_http_target_group(&router, "own-answers-empty").await;
    create_listener(&router, &lb_arn, &empty_group).await;
    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    // The value published is an address a client out of this process dials AS IT STANDS, and the
    // read reports the stored value rather than recomposing one.
    assert!(
        is_reachable_authority(&published),
        "expected an address a client out of this process can dial, got {published:?}"
    );
    let described = described_dns_name(&router, &lb_arn).await;
    assert_eq!(
        described, published,
        "expected a read to report the value the create published, got {described:?}"
    );

    // How an Elastic Load Balancing dimension names this load balancer, beside the ARN that
    // dimension never carries.
    let dimension = load_balancer_dimension(&lb_arn);
    assert!(
        dimension.starts_with("app/") && !dimension.contains(':'),
        "expected the dimension value to be the ARN's own `app/<name>/<id>` path, got \
         {dimension:?}"
    );

    let mut expected = sums(&engine, &dimension);
    for row in ROWS {
        let request = row.request.replace("{host}", &published);
        let (status, raw) = raw_exchange(row.case, &published, &request).await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {} from the address it published, got {status} in {raw:?}",
            row.case, row.status
        );
        let served = header_of(&raw, SERVER_HEADER);
        assert_eq!(
            served.as_deref(),
            Some(LOAD_BALANCER_SERVER),
            "case {:?}: expected the load balancer's own {SERVER_HEADER} header, got {served:?} \
             in {raw:?}",
            row.case
        );
        if let Some(body) = row.body {
            let answered = body_of(row.case, &raw);
            assert_eq!(
                answered.trim(),
                body,
                "case {:?}: expected the body this load balancer's own listener holds, got \
                 {answered:?}",
                row.case
            );
        }
        // What that one request moved, and what it left alone: a series the row does not name is
        // a series this request gave no value to.
        for (metric, moved) in row.moved {
            let was = expected.get(metric).copied().unwrap_or_default();
            expected.insert(metric, was + moved);
        }
        let counted = sums(&engine, &dimension);
        assert_eq!(
            counted, expected,
            "case {:?}: expected the series under {LOAD_BALANCER_DIMENSION} {dimension:?} to \
             read {expected:?}, got {counted:?}",
            row.case
        );
        // And none of them is keyed by the ARN: the dimension value is the resource path of it.
        for metric in READ_SERIES {
            let held = series_len(
                &engine,
                metric,
                &[(LOAD_BALANCER_DIMENSION, lb_arn.clone())],
            );
            assert_eq!(
                held, 0,
                "case {:?}: expected no {metric} datapoint keyed by the load balancer ARN, got \
                 {held}",
                row.case
            );
        }
    }

    // Nothing of this answered any request by choosing a target, which is what `RequestCount`
    // reports — so the series the rows never moved is still where it started.
    let processed = series_sum(
        &engine,
        REQUEST_COUNT,
        &[(LOAD_BALANCER_DIMENSION, dimension.clone())],
    );
    assert_eq!(
        processed, 0.0,
        "expected {REQUEST_COUNT} to count no request the load balancer answered itself, got \
         {processed}"
    );
}
