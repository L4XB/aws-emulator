// SPDX-License-Identifier: CC0-1.0

//! What a browser that DIALS the address an Application Load Balancer publishes is answered
//! with when it presents a SESSION COOKIE of its own to a listener whose routing action is
//! guarded by an `authenticate-cognito` action — on the emulator as it is ASSEMBLED.
//!
//! RULE: **`LoadBalancer$DNSName` is the one address a client is handed, and what a client does
//! with it is dial it as it stands and send the load balancer its traffic — so this emulator
//! serves that load balancer's listeners at the very value it published, and every request that
//! arrives there is answered by the actions configured on the listener it reached, whatever the
//! request carries. A user-authentication action in front of a routing action therefore answers
//! as its `OnUnauthenticatedRequest` states for every such request, because the session an
//! Application Load Balancer recognises is one IT sealed: no cookie a client presents, under
//! any spelling of the configured session cookie name, is a session that gets the request past
//! that action.**
//!
//! Grounded in the models: `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! — the address `CreateLoadBalancer` and `DescribeLoadBalancers` both publish, which a client
//! resolves and connects to — and `CreateLoadBalancerInput$Scheme` documents that the nodes of
//! an `internet-facing` load balancer "have public IP addresses", so that is the family and
//! scheme a client on this machine addresses directly.
//! `AuthenticateCognitoActionConfig$OnUnauthenticatedRequest` documents the three behaviours
//! ("deny - Return an HTTP 401 Unauthorized error", "allow - Allow the request to be forwarded
//! to the target", "authenticate - Redirect the request to the IdP authorization endpoint. This
//! is the default value"), `$SessionCookieName` is "[t]he name of the cookie used to maintain
//! session information. The default is AWSELBAuthSessionCookie", and `$Scope` is "[t]he set of
//! user claims to be requested from the IdP. The default is `openid`"; the host a domain PREFIX
//! resolves to is Amazon Cognito's own regional name for it — "a prefix value of myprefix for a
//! user pool in the us-east-1 Region results in a domain of
//! myprefix.auth.us-east-1.amazoncognito.com" (`CreateUserPoolDomain$Domain`).
//!
//! Why this suite lives on the assembled router rather than in either crate: the pool, its
//! hosted-UI domain and its app client are Amazon Cognito's resources, created through that
//! service's own API, while the socket the published address is served on belongs to the load
//! balancer — and the two only exist together when one emulator mounts both. Every request here
//! is a REAL TLS connection to the published authority carrying no AWS credential, exactly as a
//! browser sends it, so a published value no client could reach would fail every row before any
//! answer is judged. The pool, the certificate and the load balancer are built through the
//! sibling suite's own setup calls, and dialled through its one dial of a published address
//! (`cognito_hosted_ui_redirect_on_an_albs_published_address`), which asserts what a request
//! carrying NO cookie is answered with; this suite varies what the client PRESENTS.
//!
//! The rows differ along what the rule generalises over: a request carrying no cookie at all,
//! the unindexed spelling of the session cookie and two indexed parts of a split one, a forged
//! session cookie travelling among other cookies, a session cookie under the name the action
//! CONFIGURES rather than the default, the nonce cookie presented as if it were a session, and
//! a forged session presented to a rule that denies and to one that allows.

// The ONE percent-encoder and element reader this test crate keeps for awsQuery suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{element, form_encode};
// The assembled emulator, the EC2 network an internet-facing load balancer needs and the
// published-address assertion, from the suite that made them `pub(crate)` for exactly this — a
// client DIALLING the address a load balancer published.
use crate::elbv2_published_address_enforces_its_web_acl::{build_router, dialable_port, network};
// The setup every row shares and the ONE dial of a published address this crate keeps, from the
// sibling suite that reads each value out of the owning service's own answer.
use crate::cognito_hosted_ui_redirect_on_an_albs_published_address::{
    authenticate_cognito, create_listener, create_rule, dial, elbv2, fixed_response,
    hosted_ui_pool, issued_certificate, load_balancer, p, parameter, PoolClient, AUTHORIZE_PATH,
    CALLBACK_PATH, NONCE_COOKIE, PROTECTED_BODY, REGION,
};

/// The value every cookie a row presents carries: whatever a client writes, it is a session this
/// load balancer did not seal. A row names the cookies alone, so the value under test and the
/// value asserted on cannot disagree.
const FORGED: &str = "forged-by-the-client";

/// The scope an action stating none asks for, which is the member's documented default.
const DEFAULT_SCOPE: &str = "openid";

/// The `Cookie` field a row presents: each of `cookies` carrying [`FORGED`], or `None` for a row
/// that presents none at all.
fn cookie_field(cookies: &[&str]) -> Option<String> {
    match cookies.is_empty() {
        true => None,
        false => Some(
            cookies
                .iter()
                .map(|name| format!("{name}={FORGED}"))
                .collect::<Vec<String>>()
                .join("; "),
        ),
    }
}

/// One row: the path the client dials, the cookie it presents, how the action behind that path
/// is configured, and what the answer on the published address must be.
struct Row {
    case: &'static str,
    /// The path the client dials, which is also what the rule behind it matches. `/` is the
    /// listener's own default action.
    path: &'static str,
    /// The cookies the client presents, by NAME: each carries [`FORGED`], and an empty list is
    /// a request presenting no cookie at all.
    cookies: &'static [&'static str],
    /// The `SessionCookieName` the action states, where it states one.
    session_cookie_name: Option<&'static str>,
    /// The `OnUnauthenticatedRequest` the action states, where it states one.
    on_unauthenticated: Option<&'static str>,
    status: u16,
    /// Whether the answer must be the authorization redirect, which is the only answer that
    /// hands out a nonce.
    redirected: bool,
}

/// The authentication action this row configures, followed by the routing action it guards.
fn actions(pool: &PoolClient, row: &Row) -> Vec<(String, String)> {
    let mut members = authenticate_cognito(pool, None, row.on_unauthenticated);
    if let Some(name) = row.session_cookie_name {
        members.push(p(
            "Actions.member.1.AuthenticateCognitoConfig.SessionCookieName",
            name,
        ));
    }
    members.extend(fixed_response());
    members
}

/// RULE: a load balancer publishes an address this emulator answers on, and the
/// `authenticate-cognito` action of the listener reached there answers every request as its
/// `OnUnauthenticatedRequest` states — no cookie the client presents, under any spelling of the
/// configured session cookie name, is a session that gets it past that action.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_cookie_a_client_presents_gets_past_the_published_addresss_authentication_action() {
    let router = build_router();
    let certificate = issued_certificate(&router, "forged-session-alb.example.com").await;
    let (subnets, security_group) = network(&router).await;
    let (lb_arn, published) =
        load_balancer(&router, "forged-session-alb", &subnets, &security_group).await;
    // The published address is asserted to be one of this emulator's own BEFORE anything is
    // dialled: a name in Elastic Load Balancing's own zone would resolve to nothing here, so no
    // client of this load balancer could reach it at all.
    let port = dialable_port("the address the create published", &published);
    // The callback the identity provider returns the authorization answer to: the load
    // balancer's own authentication endpoint on the address the client dialled.
    let callback = format!("https://{published}{CALLBACK_PATH}");

    let pools = hosted_ui_pool(
        &router,
        REGION,
        "the pool the listener's actions name",
        "forged-session-pool",
        "forged-session",
        &callback,
        &["storefront"],
    )
    .await;
    let pool = &pools[0];

    let rows: &[Row] = &[
        Row {
            case: "a request carrying no cookie at all",
            path: "/",
            cookies: &[],
            session_cookie_name: None,
            on_unauthenticated: None,
            status: 302,
            redirected: true,
        },
        Row {
            case: "the first part of a forged session cookie",
            path: "/sealed-first",
            cookies: &["AWSELBAuthSessionCookie-0"],
            session_cookie_name: None,
            on_unauthenticated: Some("authenticate"),
            status: 302,
            redirected: true,
        },
        Row {
            case: "a later part of a forged session cookie",
            path: "/sealed-later",
            cookies: &["AWSELBAuthSessionCookie-7"],
            session_cookie_name: None,
            on_unauthenticated: Some("authenticate"),
            status: 302,
            redirected: true,
        },
        Row {
            case: "the unindexed spelling of the session cookie",
            path: "/sealed",
            cookies: &["AWSELBAuthSessionCookie"],
            session_cookie_name: None,
            on_unauthenticated: None,
            status: 302,
            redirected: true,
        },
        Row {
            case: "a forged session cookie among other cookies",
            path: "/mixed",
            cookies: &["cart", "AWSELBAuthSessionCookie-0", "theme"],
            session_cookie_name: None,
            on_unauthenticated: Some("authenticate"),
            status: 302,
            redirected: true,
        },
        Row {
            case: "a session cookie under the name the action configures",
            path: "/configured",
            cookies: &["ShopSession-0"],
            session_cookie_name: Some("ShopSession"),
            on_unauthenticated: Some("authenticate"),
            status: 302,
            redirected: true,
        },
        Row {
            case: "the nonce cookie presented as if it were a session",
            path: "/nonce",
            cookies: &["AWSALBAuthNonce"],
            session_cookie_name: None,
            on_unauthenticated: Some("authenticate"),
            status: 302,
            redirected: true,
        },
        Row {
            case: "a forged session cookie on a rule that denies",
            path: "/deny",
            cookies: &["AWSELBAuthSessionCookie-0"],
            session_cookie_name: None,
            on_unauthenticated: Some("deny"),
            status: 401,
            redirected: false,
        },
        Row {
            case: "a forged session cookie on a rule that allows",
            path: "/allow",
            cookies: &["AWSELBAuthSessionCookie-0"],
            session_cookie_name: None,
            on_unauthenticated: Some("allow"),
            status: 200,
            redirected: false,
        },
    ];

    // The first row's action is the listener's own DEFAULT; every other row is a rule of its
    // own, matched by the path it dials.
    let first = &rows[0];
    let listener = create_listener(&router, &lb_arn, &certificate, &actions(pool, first)).await;
    for (index, row) in rows.iter().enumerate().skip(1) {
        create_rule(
            &router,
            &listener,
            i32::try_from(index).expect("a rule priority") * 10,
            row.path,
            &actions(pool, row),
        )
        .await;
    }

    for row in rows {
        let answered = dial(row.case, &published, row.path, cookie_field(row.cookies).as_deref())
            .await;
        assert_eq!(
            answered.status, row.status,
            "case {:?} ({}): expected HTTP {} on {published}, got {} with {:?} and body {:?}",
            row.case, pool.case, row.status, answered.status, answered.location, answered.body
        );
        if !row.redirected {
            // A request the action answered itself without sending the client anywhere, and one
            // it let through to the action behind it: neither is handed a nonce, because neither
            // is one leg of a sign-in.
            assert!(
                !answered.set_cookie.contains(NONCE_COOKIE),
                "case {:?}: expected no nonce cookie, got {:?}",
                row.case,
                answered.set_cookie
            );
            // What the cookie did NOT do: only the action's own behaviour decides whether the
            // guarded action answers, so the body behind the gate is served for the row that
            // allows and for no other.
            let served = answered.body.contains(PROTECTED_BODY);
            assert_eq!(
                served,
                row.on_unauthenticated == Some("allow"),
                "case {:?}: expected the guarded action's own body {PROTECTED_BODY:?} to be \
                 served {}, got body {:?}",
                row.case,
                row.on_unauthenticated == Some("allow"),
                answered.body
            );
            continue;
        }
        // The cookie bought the client nothing: the answer is the authorization request a
        // request carrying none is answered with.
        assert!(
            !answered.body.contains(PROTECTED_BODY),
            "case {:?}: the cookie must not get the request past the action, got the guarded \
             body {:?}",
            row.case,
            answered.body
        );
        let endpoint = format!(
            "https://{host}{AUTHORIZE_PATH}?",
            host = pool.hosted_ui_host()
        );
        assert!(
            answered.location.starts_with(&endpoint),
            "case {:?} ({}): expected a redirect to {endpoint:?}, got {:?}",
            row.case,
            pool.case,
            answered.location
        );
        // Every parameter is compared against the value the OTHER service answered with (the
        // app client id Amazon Cognito minted, the callback on the address the load balancer
        // published), percent-encoded as a query component.
        for (name, expected) in [
            ("client_id", pool.client_id.clone()),
            ("redirect_uri", callback.clone()),
            ("response_type", "code".to_string()),
            ("scope", DEFAULT_SCOPE.to_string()),
        ] {
            let read = parameter(&answered.location, name);
            assert_eq!(
                read.as_deref(),
                Some(form_encode(&expected).as_str()),
                "case {:?}: expected {name}={expected:?} in {:?}",
                row.case,
                answered.location
            );
        }
        assert!(
            parameter(&answered.location, "state").is_some_and(|state| !state.is_empty()),
            "case {:?}: the authorization request must carry a state value tying the answer to \
             it, got {:?}",
            row.case,
            answered.location
        );
        assert!(
            answered.set_cookie.contains(NONCE_COOKIE),
            "case {:?}: the redirect must hand out the {NONCE_COOKIE} cookie, got {:?}",
            row.case,
            answered.set_cookie
        );
        // And the nonce is this leg's own: it carries none of the value the client presented.
        assert!(
            !answered.set_cookie.contains(FORGED),
            "case {:?}: the nonce must be the load balancer's own, got {:?}",
            row.case,
            answered.set_cookie
        );
    }

    // The address stayed the load balancer's own throughout: the port every row dialled is the
    // one the published address still names.
    let described = elbv2(
        &router,
        "DescribeLoadBalancers",
        &[p("LoadBalancerArns.member.1", &lb_arn)],
    )
    .await;
    assert_eq!(
        dialable_port("the address a later read reports", &element(&described, "DNSName")),
        port,
        "case \"a later read\": expected the published address to keep naming the port it is \
         served on, got {described}"
    );
}
