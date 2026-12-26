// SPDX-License-Identifier: CC0-1.0

//! The ERROR PAGE a load balancer generates itself, end to end over the wire: what a client
//! that sends traffic to the name a load balancer publishes reads back for an answer the LOAD
//! BALANCER produced rather than a target or an action.
//!
//! The rule under test: **every error answer a load balancer generates ITSELF carries the load
//! balancer's own error page — an HTML document stating the status and the phrase the load
//! balancer words that status with, announced as `text/html` — while an answer a listener's own
//! action renders, and one a target produced, carries that body instead, whatever its status.**
//!
//! That body is what tells a client WHICH END produced a 5xx: a 503 the load balancer generated
//! because the chosen target group holds no registered target names itself in its page, and a
//! 503 a caller configured as a `fixed-response` carries the caller's own message. A client that
//! attributes a failure by reading the body — the attribution the `HTTPCode_ELB_5XX_Count` and
//! `HTTPCode_Target_5XX_Count` split is made on — can tell the two apart only if the page is
//! there.
//!
//! Everything is driven through this service's own operations (`CreateLoadBalancer`,
//! `CreateListener`, `CreateRule`, `CreateTargetGroup`, `RegisterTargets`) and the requests
//! carry no AWS credential, exactly as a client of the published `DNSName` sends them.
//!
//! The rows differ along what the rule generalises over: which END produced the answer (the load
//! balancer, a `fixed-response` action, a `redirect` action), the status it produced (`502`,
//! `503`, and the same `503` from the other end), and the condition that made the load balancer
//! answer (a group holding no registered target, a registration with no server behind it, a load
//! balancer still coming up).

use std::time::{Duration, SystemTime};

use crate::alb_data_plane::{
    add_rule, create_listener, create_load_balancer, fixed_response, path_pattern, redirect_to,
    send, settle, OWN_502_PAGE, OWN_503_PAGE,
};
use crate::provisioning_loop::{action, call, create_http_target_group, emulator, p};

/// The media type the load balancer announces its own error page under.
const PAGE_MEDIA_TYPE: &str = "text/html";

/// The paths the rules below answer, one per end that may produce the answer.
const EMPTY_GROUP_PATH: &str = "/to-an-empty-group";
const UNREACHABLE_TARGET_PATH: &str = "/to-an-unreachable-target";
const CONFIGURED_503_PATH: &str = "/the-callers-own-503";
const REDIRECT_PATH: &str = "/moved";
const SERVED_PATH: &str = "/served";

/// The body the `fixed-response` rules carry, which is the CALLER's and must reach the client
/// exactly as the action stores it.
const CONFIGURED_503_BODY: &str = "the operator's own maintenance notice";
const SERVED_BODY: &str = "the document this listener renders";

/// One request of the table: the path it asks for, the status the answer must carry, the body it
/// must carry, and the media type it must announce.
struct Asked {
    case: &'static str,
    path: &'static str,
    status: u16,
    body: &'static str,
    content_type: Option<&'static str>,
}

/// RULE: see this module's header.
#[tokio::test]
async fn a_status_the_load_balancer_generates_carries_its_own_error_page() {
    let (router, engine) = emulator();
    let (lb_arn, dns_name) = create_load_balancer(&router, "own-page-alb").await;
    let listener_arn = create_listener(&router, &lb_arn).await;

    // A group holding NO registered target: the condition the load balancer's own 503 names.
    let empty = create_http_target_group(&router, "own-page-empty").await;
    let mut fields = path_pattern(EMPTY_GROUP_PATH);
    fields.extend(forward_action(&empty));
    add_rule(&router, "forward to an empty group", &listener_arn, 10, &fields).await;

    // ... and a group holding a registration this emulator stands no server behind, which is a
    // target the load balancer cannot connect to.
    let unreachable = create_http_target_group(&router, "own-page-unreachable").await;
    register(&router, &unreachable, "i-01234567890abcdef").await;
    let mut fields = path_pattern(UNREACHABLE_TARGET_PATH);
    fields.extend(forward_action(&unreachable));
    add_rule(
        &router,
        "forward to an unreachable target",
        &listener_arn,
        20,
        &fields,
    )
    .await;

    // ... and the SAME status rendered by a listener's own action, whose body is the caller's.
    let mut fields = path_pattern(CONFIGURED_503_PATH);
    fields.extend(fixed_response("503", CONFIGURED_503_BODY, None));
    add_rule(&router, "a configured 503", &listener_arn, 30, &fields).await;

    let mut fields = path_pattern(REDIRECT_PATH);
    fields.extend(redirect_to("HTTP_301", "new.example.com"));
    add_rule(&router, "a redirect", &listener_arn, 40, &fields).await;

    let mut fields = path_pattern(SERVED_PATH);
    fields.extend(fixed_response("200", SERVED_BODY, Some("text/plain")));
    add_rule(&router, "a served document", &listener_arn, 50, &fields).await;

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));

    let rows: &[Asked] = &[
        Asked {
            case: "a forward to a group holding no registered target",
            path: EMPTY_GROUP_PATH,
            status: 503,
            body: OWN_503_PAGE,
            content_type: Some(PAGE_MEDIA_TYPE),
        },
        Asked {
            case: "a forward to a registration with no server behind it",
            path: UNREACHABLE_TARGET_PATH,
            status: 502,
            body: OWN_502_PAGE,
            content_type: Some(PAGE_MEDIA_TYPE),
        },
        Asked {
            case: "the same status rendered by the listener's own action",
            path: CONFIGURED_503_PATH,
            status: 503,
            body: CONFIGURED_503_BODY,
            content_type: Some("text/plain"),
        },
        Asked {
            case: "a redirect, which is no error of the load balancer's",
            path: REDIRECT_PATH,
            status: 301,
            body: "",
            content_type: None,
        },
        Asked {
            case: "a document the listener renders",
            path: SERVED_PATH,
            status: 200,
            body: SERVED_BODY,
            content_type: Some("text/plain"),
        },
        Asked {
            case: "a path no rule matches, answered by the listener's default action",
            path: "/nothing-here",
            status: 404,
            body: "no-match",
            content_type: Some("text/plain"),
        },
    ];

    for row in rows {
        let answered = send(&router, "GET", &dns_name, row.path, &[]).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {}, got {} with body {:?}",
            row.case, row.status, answered.status, answered.body
        );
        assert_eq!(
            answered.body, row.body,
            "case {:?}: expected the body {:?}, got {:?}",
            row.case, row.body, answered.body
        );
        assert_eq!(
            answered.header("content-type"),
            row.content_type,
            "case {:?}: expected the content type {:?}, got {:?}",
            row.case,
            row.content_type,
            answered.header("content-type")
        );
    }

    // And the load balancer still COMING UP answers its own 503 for every path, page and all:
    // it is publishing a name and its listeners are not serving traffic on it yet.
    settle(
        &engine,
        &lb_arn,
        SystemTime::now() + Duration::from_secs(3600),
    );
    for path in [SERVED_PATH, CONFIGURED_503_PATH] {
        let answered = send(&router, "GET", &dns_name, path, &[]).await;
        assert_eq!(
            (answered.status, answered.body.as_str()),
            (503, OWN_503_PAGE),
            "case {path:?} while the load balancer is still coming up: expected the load \
             balancer's own 503 page, got {} {:?}",
            answered.status,
            answered.body
        );
    }
}

/// A `forward` action's fields, naming `target_group_arn`.
fn forward_action(target_group_arn: &str) -> Vec<(String, String)> {
    vec![
        p("Actions.member.1.Type", "forward"),
        p("Actions.member.1.TargetGroupArn", target_group_arn),
    ]
}

/// Register `target_id` with `target_group_arn`, as a client of this service does.
async fn register(
    router: &smithy_server_runtime::MultiServiceRouter,
    target_group_arn: &str,
    target_id: &str,
) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", target_group_arn));
    form.push(p("Targets.member.1.Id", target_id));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup RegisterTargets: expected 200, got {} body {}",
        reply.status, reply.body
    );
}
