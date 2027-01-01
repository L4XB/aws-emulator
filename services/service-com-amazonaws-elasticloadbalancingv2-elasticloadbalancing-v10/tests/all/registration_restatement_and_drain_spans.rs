// SPDX-License-Identifier: CC0-1.0

//! What a client observes when it registers a target it has ALREADY registered, and how long
//! a deregistration it never configured a delay for drains — the two spans a client that
//! reconciles a target group's membership and then polls `DescribeTargetHealth` is held at.
//!
//! Two rules are asserted here, each over a SET of inputs:
//!
//! * RE-REGISTRATION. A request that names a target the group already holds RE-STATES the
//!   registration that exists rather than making a second one: that registration keeps its
//!   identity and its health-check history, so the group goes on reporting the verdict its
//!   checks reached. `initial` is "the load balancer is still sending the target the minimum
//!   number of health checks required to determine its health status"
//!   (`TargetHealth$State`), which a registration whose checks have already decided is not in
//!   — so re-stating one determines nothing anew and starts no run of checks again. A key the
//!   group does NOT hold is a new registration and does begin its checking; one a
//!   deregistration put in `draining` is returned to service as the SAME registration, since
//!   `draining` is "in the process of being deregistered and the deregistration delay period
//!   has not expired" (`TargetHealth$Reason` `Target.DeregistrationInProgress`), which a target
//!   registered again is not, and the checks of it never stopped — `unhealthy.draining`
//!   (`TargetHealthStateEnum`) is the model's own word for a draining registration whose checks
//!   are failing — so it keeps the verdict those checks reached.
//! * THE DRAIN A DEREGISTRATION WAITS OUT. It is the value the attribute CARRIES for the
//!   group — `deregistration_delay.timeout_seconds`, "the amount of time, in seconds, for
//!   Elastic Load Balancing to wait before changing the state of a deregistering target from
//!   `draining` to `unused`" (`TargetGroupAttribute$Key`): what a caller wrote, and for a
//!   group no caller wrote it on the documented default the attribute collection reports for
//!   it, because that is the drain such a client is told it is waiting out. Only a drain of no
//!   length at all releases the registration at once.
//!
//! The rows differ along what the rules generalise over: for the first, how the second request
//! names the held registration (the same key again, the key with the group's own port stated,
//! the key twice in one request, the key beside a new one, the same id on ANOTHER port — which
//! is another registration — and a key that is draining); for the second, whether a delay was
//! configured at all and what it was (none, the documented default written by hand, a minute,
//! the published maximum, and none at all).
//!
//! Nothing here asserts on elapsed time: a state the clock owes is POLLED for until it holds,
//! under a deadline that is only here so a failure is a failure rather than a hang.

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{
    action, attribute_sequence, call, create_http_target_group, emulator, first_text, health_block,
    members, p,
};
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// The target group attribute both rules are about.
const DEREGISTRATION_DELAY: &str = "deregistration_delay.timeout_seconds";

/// The value `TargetGroupAttribute$Key` documents that attribute is carried at until a write
/// ("the default is 300 seconds"), which is what a READ of the collection answers for a group
/// no caller has written it on.
const DOCUMENTED_DEFAULT_DELAY: &str = "300";

/// The registration every row of the first rule starts from, and the one a row adds beside it.
const HELD: &str = "i-0aaaaaaaaaaaaaaa1";
const FURTHER: &str = "i-0aaaaaaaaaaaaaaa2";

/// The port the groups below take their traffic on ([`create_http_target_group`]), and another
/// port, on which the same id is a DIFFERENT registration ("you can register each EC2 instance
/// or IP address with the same target group multiple times using different ports").
const GROUP_PORT: &str = "80";
const OTHER_PORT: &str = "8080";

/// How long a leg waits for a state the clock owes, and how often it looks. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// Register `targets` — `(id, the port the request states for it, if any)` — with the target
/// group `arn` names.
async fn register(router: &MultiServiceRouter, case: &str, arn: &str, targets: &[(&str, Option<&str>)]) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    for (index, (id, port)) in targets.iter().enumerate() {
        form.push(p(&format!("Targets.member.{}.Id", index + 1), id));
        if let Some(port) = port {
            form.push(p(&format!("Targets.member.{}.Port", index + 1), port));
        }
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Deregister `id` from the target group `arn` names, on the group's own port.
async fn deregister(router: &MultiServiceRouter, case: &str, arn: &str, id: &str) {
    let mut form = action("DeregisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", id));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DeregisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Write one target group attribute.
async fn set_attribute(router: &MultiServiceRouter, case: &str, arn: &str, key: &str, value: &str) {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Attributes.member.1.Key", key));
    form.push(p("Attributes.member.1.Value", value));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );
}

/// `(target id, port, state)` for every registration the group reports, in the order reported.
async fn reported(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<(String, String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the administrative override beside it carries
            // members of the same names ([`health_block`]).
            let health = health_block(description);
            (
                first_text(description, "Id").unwrap_or_default(),
                first_text(description, "Port").unwrap_or_default(),
                first_text(&health, "State").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at the group until the registration `id` on the group's own port reports `wanted`.
async fn reaching(router: &MultiServiceRouter, case: &str, arn: &str, id: &str, wanted: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let rows = reported(router, case, arn).await;
        if rows
            .iter()
            .any(|(held, port, state)| held == id && port == GROUP_PORT && state == wanted)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {id} to reach {wanted:?}, got {rows:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The instant the store says the registration `id` of `arn` on the group's own port was made,
/// which is what tells a registration that was LEFT ALONE from one that was replaced.
fn registered_at(engine: &Arc<engine::InMemoryEngine>, arn: &str, id: &str) -> SystemTime {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    store
        .target_groups
        .get(arn)
        .expect("the store holds the target group")
        .targets
        .values()
        .find(|target| target.id == id && target.port == Some(80))
        .expect("the group holds the registration")
        .registered_at
}

/// One row of the re-registration table.
struct Restated {
    case: &'static str,
    /// What the second `RegisterTargets` names: `(id, the port it states, if any)`.
    names: &'static [(&'static str, Option<&'static str>)],
    /// Whether the held registration is DRAINING when that request arrives.
    draining: bool,
    /// Every `(id, port, state)` the group then reports.
    expected: &'static [(&'static str, &'static str, &'static str)],
    /// Whether the held registration is still the one that was there — a registration a
    /// re-statement left alone keeps the instant it was made at.
    keeps_its_instant: bool,
}

/// RULE: a request that names a target the group already holds re-states the registration that
/// exists — it keeps its identity and the verdict its health checks reached, whether that
/// registration is in service or draining — while a key the group does not hold is a new
/// registration.
#[tokio::test]
async fn a_re_registration_re_states_the_registration_that_exists() {
    let rows: [Restated; 6] = [
        Restated {
            case: "the same target again",
            names: &[(HELD, None)],
            draining: false,
            expected: &[(HELD, GROUP_PORT, "healthy")],
            keeps_its_instant: true,
        },
        Restated {
            case: "the same target with the group's own port stated",
            names: &[(HELD, Some(GROUP_PORT))],
            draining: false,
            expected: &[(HELD, GROUP_PORT, "healthy")],
            keeps_its_instant: true,
        },
        Restated {
            case: "the same target twice in one request",
            names: &[(HELD, None), (HELD, Some(GROUP_PORT))],
            draining: false,
            expected: &[(HELD, GROUP_PORT, "healthy")],
            keeps_its_instant: true,
        },
        Restated {
            case: "the same target beside one the group does not hold",
            names: &[(HELD, None), (FURTHER, None)],
            draining: false,
            expected: &[
                (HELD, GROUP_PORT, "healthy"),
                // A registration the group did not hold begins its checking, so it is
                // reported in the `initial` the checks have not decided yet, or in the
                // verdict a check made since has reached.
                (FURTHER, GROUP_PORT, "*"),
            ],
            keeps_its_instant: true,
        },
        Restated {
            case: "the same id on another port, which is another registration",
            names: &[(HELD, Some(OTHER_PORT))],
            draining: false,
            expected: &[
                (HELD, GROUP_PORT, "healthy"),
                (HELD, OTHER_PORT, "*"),
            ],
            keeps_its_instant: true,
        },
        Restated {
            case: "a target a deregistration put in draining",
            names: &[(HELD, None)],
            draining: true,
            // Returned to service: the deregistration is cancelled and the registration is the
            // one that was there all along — its checks never stopped, which is what
            // `unhealthy.draining` is the model's word for — so it keeps the verdict they
            // reached.
            expected: &[(HELD, GROUP_PORT, "healthy")],
            keeps_its_instant: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row: each row starts from the same single registration.
        let (router, engine) = emulator();
        let group = create_http_target_group(&router, &format!("restated-tg-{index}")).await;
        let lb = create_load_balancer(&router, &format!("restated-alb-{index}")).await;
        create_listener(&router, &lb, &group, 80).await;
        // A drain the row's deregistration cannot run out inside the test, so a registration
        // reported as still draining really is still draining.
        set_attribute(&router, case, &group, DEREGISTRATION_DELAY, "3600").await;
        register(&router, case, &group, &[(HELD, None)]).await;
        // The verdict the group's own checks reach, polled for rather than waited out.
        reaching(&router, case, &group, HELD, "healthy").await;
        let was = registered_at(&engine, &group, HELD);
        if row.draining {
            deregister(&router, case, &group, HELD).await;
            reaching(&router, case, &group, HELD, "draining").await;
        }

        register(&router, case, &group, row.names).await;

        let rows_now = reported(&router, case, &group).await;
        assert_eq!(
            rows_now.len(),
            row.expected.len(),
            "case {case:?}: expected {} registrations, got {rows_now:?}",
            row.expected.len()
        );
        for (id, port, state) in row.expected {
            let found = rows_now
                .iter()
                .find(|(held, held_port, _)| held == id && held_port == port)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no registration {id}:{port} in {rows_now:?}")
                });
            match *state {
                // The checks decide this one; the row asserts only that it is reported.
                "*" => {}
                // Whatever it is, it is not the state it was in.
                "!draining" => assert_ne!(
                    found.2, "draining",
                    "case {case:?}: {id}:{port} was returned to service, got {found:?}"
                ),
                wanted => assert_eq!(
                    found.2, wanted,
                    "case {case:?}: expected {id}:{port} to report {wanted:?}, got {found:?}"
                ),
            }
        }
        let now = registered_at(&engine, &group, HELD);
        assert_eq!(
            now == was,
            row.keeps_its_instant,
            "case {case:?}: expected the held registration to keep its instant: \
             {}, was {was:?} and is {now:?}",
            row.keeps_its_instant
        );
    }
}

/// One row of the drain table.
struct Drain {
    case: &'static str,
    /// The value written to `deregistration_delay.timeout_seconds`, or `None` for a group no
    /// caller configures a drain on.
    configured: Option<&'static str>,
    /// Whether the registration leaves the group at once, rather than staying in the drain
    /// the group carries.
    leaves: bool,
}

/// RULE: the drain a deregistration waits out is the delay the attribute CARRIES — the value
/// a caller wrote, and for a group no caller wrote one on the documented default the
/// collection reports for it — so only a drain of no length at all releases the registration
/// at once.
#[tokio::test]
async fn the_drain_is_the_delay_the_attribute_carries() {
    let rows: [Drain; 5] = [
        Drain {
            case: "no drain configured at all",
            configured: None,
            leaves: false,
        },
        Drain {
            case: "the documented default written by hand",
            configured: Some(DOCUMENTED_DEFAULT_DELAY),
            leaves: false,
        },
        Drain {
            case: "a one-minute drain",
            configured: Some("60"),
            leaves: false,
        },
        Drain {
            case: "the published maximum drain",
            configured: Some("3600"),
            leaves: false,
        },
        Drain {
            case: "no delay at all",
            configured: Some("0"),
            leaves: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = create_http_target_group(&router, &format!("drain-span-tg-{index}")).await;
        let lb = create_load_balancer(&router, &format!("drain-span-alb-{index}")).await;
        create_listener(&router, &lb, &group, 80).await;
        if let Some(configured) = row.configured {
            set_attribute(&router, case, &group, DEREGISTRATION_DELAY, configured).await;
        }
        register(&router, case, &group, &[(HELD, None), (FURTHER, None)]).await;

        deregister(&router, case, &group, HELD).await;

        if row.leaves {
            // Polled for, not waited out: the registration leaves the group when the clock
            // owes its removal.
            let deadline = Instant::now() + DEADLINE;
            loop {
                let rows_now = reported(&router, case, &group).await;
                if !rows_now.iter().any(|(id, _, _)| id == HELD) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected {HELD} to leave the group, got {rows_now:?}"
                );
                ::tokio::time::sleep(POLL).await;
            }
        } else {
            let rows_now = reported(&router, case, &group).await;
            let found = rows_now
                .iter()
                .find(|(id, _, _)| id == HELD)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {HELD} drains the delay it was given, got {rows_now:?}")
                });
            assert_eq!(
                found.2, "draining",
                "case {case:?}: expected {HELD} to drain the delay the group carries, \
                 got {found:?}"
            );
        }

        // Whatever the drain, the registration the request did not name is untouched.
        let rows_now = reported(&router, case, &group).await;
        assert!(
            rows_now.iter().any(|(id, _, _)| id == FURTHER),
            "case {case:?}: the registration nothing deregistered stays in the group, \
             got {rows_now:?}"
        );

        // ...and what the collection REPORTS for the attribute is the value a caller wrote,
        // else the documented default, whichever span the drain above took.
        let mut form = action("DescribeTargetGroupAttributes");
        form.push(p("TargetGroupArn", &group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from DescribeTargetGroupAttributes, got {} body {}",
            reply.status, reply.body
        );
        let reported_value = attribute_sequence(&reply.body)
            .into_iter()
            .find(|(key, _)| key == DEREGISTRATION_DELAY)
            .map(|(_, value)| value)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no {DEREGISTRATION_DELAY} in {}", reply.body)
            });
        let expected = row.configured.unwrap_or(DOCUMENTED_DEFAULT_DELAY);
        assert_eq!(
            reported_value, expected,
            "case {case:?}: expected the collection to report {expected:?} for \
             {DEREGISTRATION_DELAY}, got {reported_value:?}"
        );
    }
}
