// SPDX-License-Identifier: CC0-1.0

//! What the DESYNC MITIGATION MODE of a Classic load balancer does to a request whose framing
//! it refuses when the load balancer HAS a registered instance it may send traffic to — the
//! half of the rule a load balancer with nothing registered cannot show.
//!
//! RULE: `AdditionalAttribute$Key` documents `elb.http.desyncmitigationmode` as determining
//! "how the load balancer handles requests that might pose a security risk to your
//! application", with the values `monitor`, `defensive` and `strictest` and "[t]he default is
//! `defensive`"; a request whose HTTP message framing is not written the one way HTTP/1.1
//! states it is answered by the LOAD BALANCER ITSELF, with no connection to any registered
//! instance and none of that instance's bytes, under the modes that refuse that framing, and
//! is forwarded unchanged — so the client is handed the registered instance's own status and
//! document — under the modes that tolerate it. Which mode is in force is read per request off
//! the attribute the control plane persisted, so the same bytes are answered differently before
//! and after a `ModifyLoadBalancerAttributes` that changes it, and nothing of the decision is
//! written.
//!
//! The rows span what the rule generalises over: the mode in force (the documented default
//! with nothing modified, each published value of the attribute, and a return to a tolerating
//! mode), the framing (a body indicator on a method whose semantics define no payload, two
//! lengths that agree, both framing fields at once, and the compliant framing beside them) and
//! the request method (the one that asks for a document and the one that asks for everything
//! but its body). `desync_mitigation_mode.rs` is the same scale over a load balancer with
//! NOTHING registered, where a tolerated request is answered by the routing path's own
//! no-capacity status; here every tolerated request reaches the backend, which is what shows
//! that a refused one carried none of its bytes.
//!
//! The backend is a real Amazon EC2 instance on the same engine whose own user-data program
//! starts a server on the port the listener forwards traffic to, and the health checks the
//! clock owes its registration are PLACED rather than slept for, exactly as this crate's
//! health suites place them.

use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::HEALTH_IN_SERVICE;
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    call, emulator_with_ec2, kid, kid_text, launch_backend, members, param, parse,
    place_registration, serving_user_data, settle_ec2_transition, SERVED_BODY,
};

/// The region every call below is signed for, and the zone its backend is launched in — the
/// load balancer is enabled for that zone, which is what lets its node send the request there
/// while cross-zone load balancing is off.
const REGION: &str = "us-east-1";
const ZONE: &str = "us-east-1a";

/// The load balancer every row addresses.
const LOAD_BALANCER: &str = "desync-backend-lb";

/// Its listener: the port a client addresses, and the port it forwards traffic to — the port
/// the backend's own program serves, so a forwarded request reaches that server.
const LISTENER_PORT: i32 = 80;
const INSTANCE_PORT: i32 = 8080;

/// The path the backend holds a document at: what its load balancer's health check asks for
/// and what every row below requests, so a forwarded request is answered with the instance's
/// own document ([`SERVED_BODY`]).
const SERVED_PATH: &str = "/ok";

/// The thresholds the health check is configured with, and the checks placed behind the
/// registration so the backend's answered checks have decided it.
const HEALTHY_THRESHOLD: i32 = 2;
const UNHEALTHY_THRESHOLD: i32 = 2;

/// The attribute this suite drives, from `AdditionalAttribute$Key`.
const MODE_KEY: &str = "elb.http.desyncmitigationmode";

/// The status the load balancer answers a request it refuses on its framing with.
const REFUSED: u16 = 400;

/// The status the backend's own server answers the document it holds with.
const SERVED: u16 = 200;

/// One request a row sends: what it exercises, the method, the `Content-Length` field it
/// carries, the `Transfer-Encoding` field, and its body bytes.
struct Framed {
    what: &'static str,
    method: &'static str,
    content_length: Option<&'static str>,
    transfer_encoding: Option<&'static str>,
    body: &'static [u8],
    /// The LOWEST mode on the scale that refuses this framing, and `None` for a framing no
    /// mode refuses.
    refused_from: Option<&'static str>,
}

/// The framings every mode below is driven with (see the module docs for what they span).
const FRAMINGS: &[Framed] = &[
    Framed {
        what: "a GET carrying a length",
        method: "GET",
        content_length: Some("5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framed {
        what: "a HEAD carrying a length",
        method: "HEAD",
        content_length: Some("5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framed {
        what: "a GET stating two lengths that agree",
        method: "GET",
        content_length: Some("5, 5"),
        transfer_encoding: None,
        body: b"hello",
        refused_from: Some("strictest"),
    },
    Framed {
        what: "a GET carrying both framing fields",
        method: "GET",
        content_length: Some("5"),
        transfer_encoding: Some("chunked"),
        body: b"hello",
        refused_from: Some("defensive"),
    },
    Framed {
        what: "a GET stating no length at all",
        method: "GET",
        content_length: None,
        transfer_encoding: None,
        body: b"",
        refused_from: None,
    },
    Framed {
        what: "a HEAD stating no length at all",
        method: "HEAD",
        content_length: None,
        transfer_encoding: None,
        body: b"",
        refused_from: None,
    },
];

/// The scale the three modes form, strictest last: a framing is refused from the mode it
/// names upwards.
const SCALE: &[&str] = &["monitor", "defensive", "strictest"];

/// One answered request: its status and the document it carried.
struct Answered {
    status: u16,
    body: String,
}

/// Send one unsigned request to the address the load balancer published, framed as the row
/// says — which is the request a client that holds nothing but `DNSName` sends.
async fn send(router: &MultiServiceRouter, host: &str, framing: &Framed) -> Answered {
    let mut builder = http::Request::builder()
        .method(framing.method)
        .uri(format!("http://{host}{SERVED_PATH}"))
        .header("host", host);
    if let Some(content_length) = framing.content_length {
        builder = builder.header("content-length", content_length);
    }
    if let Some(transfer_encoding) = framing.transfer_encoding {
        builder = builder.header("transfer-encoding", transfer_encoding);
    }
    let request = builder
        .body(bytes::Bytes::from_static(framing.body))
        .expect("the data-plane request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).into_owned(),
    }
}

/// Create the load balancer with one HTTP listener forwarding to the backend's own port, and
/// answer the address it published.
async fn create_load_balancer(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Listeners.member.1.Protocol", "HTTP"),
            param(
                "Listeners.member.1.LoadBalancerPort",
                &LISTENER_PORT.to_string(),
            ),
            param("Listeners.member.1.InstanceProtocol", "HTTP"),
            param("Listeners.member.1.InstancePort", &INSTANCE_PORT.to_string()),
            param("AvailabilityZones.member.1", ZONE),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName")
        .unwrap_or_else(|| panic!("the create must answer a DNSName, got {}", created.body))
}

/// Configure the health check against the port and path the backend serves.
async fn configure_health_check(router: &MultiServiceRouter) {
    let configured = call(
        router,
        REGION,
        "ConfigureHealthCheck",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("HealthCheck.Target", &format!("HTTP:{INSTANCE_PORT}{SERVED_PATH}")),
            param("HealthCheck.Interval", "5"),
            param("HealthCheck.Timeout", "2"),
            param(
                "HealthCheck.UnhealthyThreshold",
                &UNHEALTHY_THRESHOLD.to_string(),
            ),
            param(
                "HealthCheck.HealthyThreshold",
                &HEALTHY_THRESHOLD.to_string(),
            ),
        ],
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "ConfigureHealthCheck must answer 200, got {}",
        configured.body
    );
}

/// Register `instance_id` with the load balancer.
async fn register(router: &MultiServiceRouter, instance_id: &str) {
    let registered = call(
        router,
        REGION,
        "RegisterInstancesWithLoadBalancer",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "RegisterInstancesWithLoadBalancer must answer 200, got {}",
        registered.body
    );
}

/// The `State` the load balancer reports for `instance_id` now.
async fn reported_state(router: &MultiServiceRouter, instance_id: &str) -> Option<String> {
    let answer = call(
        router,
        REGION,
        "DescribeInstanceHealth",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "DescribeInstanceHealth must answer 200, got {}",
        answer.body
    );
    let doc = parse(&answer.body);
    let states = members(answer.result(&doc), "InstanceStates");
    states.first().and_then(|member| kid_text(member, "State"))
}

/// The value `DescribeLoadBalancerAttributes` reports for the mode attribute now, or `None`
/// when it reports no such entry at all.
async fn reported_mode(router: &MultiServiceRouter) -> Option<String> {
    let answer = call(
        router,
        REGION,
        "DescribeLoadBalancerAttributes",
        &[param("LoadBalancerName", LOAD_BALANCER)],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "DescribeLoadBalancerAttributes must answer 200, got {}",
        answer.body
    );
    let doc = parse(&answer.body);
    let attributes = kid(answer.result(&doc), "LoadBalancerAttributes")
        .unwrap_or_else(|| panic!("no LoadBalancerAttributes in {}", answer.body));
    members(attributes, "AdditionalAttributes")
        .into_iter()
        .find(|member| kid_text(member, "Key").as_deref() == Some(MODE_KEY))
        .and_then(|member| kid_text(member, "Value"))
}

/// Set the mode through the attribute's own operation.
async fn set_mode(router: &MultiServiceRouter, mode: &str) {
    let modified = call(
        router,
        REGION,
        "ModifyLoadBalancerAttributes",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param(
                "LoadBalancerAttributes.AdditionalAttributes.member.1.Key",
                MODE_KEY,
            ),
            param(
                "LoadBalancerAttributes.AdditionalAttributes.member.1.Value",
                mode,
            ),
        ],
    )
    .await;
    assert_eq!(
        modified.status, 200,
        "case {mode:?}: ModifyLoadBalancerAttributes must answer 200, got {}",
        modified.body
    );
}

/// RULE: with a registered instance in service behind it, a load balancer answers a request
/// its mode refuses ITSELF — the refusal status and none of the backend's bytes — and relays
/// the backend's own status and document for every request its mode tolerates.
#[tokio::test]
async fn a_refused_framing_is_answered_by_the_load_balancer_and_never_by_its_backend() {
    let (router, engine) = emulator_with_ec2();

    // A backend whose own program serves the port the listener forwards traffic to.
    let instance_id = launch_backend(
        &router,
        REGION,
        Some(ZONE),
        "desync-backend",
        Some(&serving_user_data(INSTANCE_PORT, &[SERVED_PATH])),
    )
    .await;
    settle_ec2_transition().await;

    let published = create_load_balancer(&router).await;

    // The mode a new load balancer reads back, before anything is modified: the documented
    // default.
    let default_mode = reported_mode(&router).await;
    assert_eq!(
        default_mode.as_deref(),
        Some("defensive"),
        "a new load balancer must read back the documented default mode, got {default_mode:?}"
    );

    configure_health_check(&router).await;
    register(&router, &instance_id).await;
    // The checks the backend answered, placed rather than waited for: the registration has
    // owed exactly the healthy threshold's worth of them.
    place_registration(
        &engine,
        REGION,
        LOAD_BALANCER,
        &instance_id,
        u32::try_from(HEALTHY_THRESHOLD).expect("a configured threshold"),
    );
    let settled = reported_state(&router, &instance_id).await;
    assert_eq!(
        settled.as_deref(),
        Some(HEALTH_IN_SERVICE.state),
        "the backend that answers its checks must be in service before any request, got \
         {settled:?}"
    );

    // The documented default first, read with nothing modified, then each published value of
    // the attribute, and a return to a tolerating one: the mode is read per request.
    let modes: &[(&str, Option<&str>, &str)] = &[
        (
            "the documented default, with nothing modified",
            None,
            "defensive",
        ),
        ("monitor", Some("monitor"), "monitor"),
        ("strictest", Some("strictest"), "strictest"),
        ("defensive", Some("defensive"), "defensive"),
        ("monitor again", Some("monitor"), "monitor"),
    ];

    for (mode_case, modified, in_force) in modes {
        if let Some(mode) = modified {
            set_mode(&router, mode).await;
            let stored = reported_mode(&router).await;
            assert_eq!(
                stored.as_deref(),
                Some(*mode),
                "case {mode_case:?}: the attribute must read back what was stored, got \
                 {stored:?}"
            );
        }
        let reached = SCALE
            .iter()
            .position(|mode| mode == in_force)
            .expect("every mode in force is on the scale");
        for framing in FRAMINGS {
            let refuses = framing.refused_from.is_some_and(|from| {
                SCALE
                    .iter()
                    .position(|mode| *mode == from)
                    .is_some_and(|lowest| reached >= lowest)
            });
            let answered = send(&router, &published, framing).await;
            let expected = match refuses {
                true => REFUSED,
                false => SERVED,
            };
            assert_eq!(
                answered.status, expected,
                "case {mode_case:?} with {}: expected {expected}, got {} carrying {:?}",
                framing.what, answered.status, answered.body
            );
            // A refused request never reached the instance, so none of its bytes can be in
            // the answer; a tolerated one was answered BY the instance, so the document it
            // holds is — except for the method that asks for everything but the body.
            let carries = answered.body.contains(SERVED_BODY);
            let expected_bytes = !refuses && framing.method != "HEAD";
            assert_eq!(
                carries, expected_bytes,
                "case {mode_case:?} with {}: expected the backend's bytes present \
                 {expected_bytes}, got {:?}",
                framing.what, answered.body
            );
        }
    }

    // Serving traffic decides nothing about health: the registered instance is still in
    // service, and still the one registration the load balancer holds.
    let after = reported_state(&router, &instance_id).await;
    assert_eq!(
        after.as_deref(),
        Some(HEALTH_IN_SERVICE.state),
        "answering requests must not move the backend's health, got {after:?}"
    );
}
