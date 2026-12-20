// SPDX-License-Identifier: CC0-1.0

//! What a STORED TRAFFIC MIRROR SESSION blocks, driven over the ec2Query wire the service
//! speaks (`Action=<Operation>` in an `application/x-www-form-urlencoded` POST, answered with
//! XML — README.md / OPERATIONS.md "Wire protocol"), with every resource of the estate minted
//! by the operation that mints it rather than seeded into the store.
//!
//! The rule under test: "You cannot delete a Traffic Mirror filter that is in use by a Traffic
//! Mirror session" (`DeleteTrafficMirrorFilter`) and "You cannot delete a Traffic Mirror target
//! that is in use by a Traffic Mirror session" (`DeleteTrafficMirrorTarget`) — a delete of a
//! Traffic Mirroring resource a stored session still references is refused HTTP 400 with THAT
//! RESOURCE'S OWN in-use code (`TrafficMirrorFilterInUse`, `TrafficMirrorTargetInUse`), never
//! the generic `DependencyViolation` the VPC-family deletes answer, in the sentence `Cannot
//! delete <resource-id>. <Filter|Target> is in use by <session-id>`, whose two variable parts
//! are the id THE REQUEST named and the id of the session the STORE still holds against it; the
//! same delete succeeds once no session references the resource any more.
//!
//! The rows vary what the rule generalises over: which half of a mirroring session the delete
//! names (the filter, the target), how many sessions reference it (one, two), which kind of
//! destination the target has (a network interface, a Network Load Balancer), whether the
//! request carries a `DryRun` probe and with which value, and — in
//! [`the_blocking_session_the_sentence_names_follows_the_store`] — how many of the referencing
//! sessions are still stored when the delete is asked again. A resource NO session references is
//! a row of its own, so the refusal is never the answer to every delete.
//!
//! What a delete does with an id nothing holds, with a probe that would have succeeded, and with
//! the record it removes is the subject of the per-operation suites
//! (`delete_traffic_mirror_filter`, `traffic_mirror_targets`); this one holds the dependency
//! refusal of both halves side by side, end to end through `CreateTrafficMirrorSession`.

use ec2::state::{TRAFFIC_MIRROR_FILTER_IN_USE, TRAFFIC_MIRROR_TARGET_IN_USE};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for. None of these shapes names a Region, so the Region
/// only selects the envelope.
const REGION: &str = "us-west-2";

/// The code the VPC-family deletes answer for a resource something still references — the code a
/// Traffic Mirroring delete must NOT reach for, since that family publishes one per resource.
const DEPENDENCY_VIOLATION: &str = "DependencyViolation";

/// Which half of a mirroring session a row deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resource {
    /// The filter a session mirrors BY.
    Filter,
    /// The target a session mirrors TO.
    Target,
}

impl Resource {
    /// The operation that deletes this half.
    fn action(self) -> &'static str {
        match self {
            Self::Filter => "DeleteTrafficMirrorFilter",
            Self::Target => "DeleteTrafficMirrorTarget",
        }
    }

    /// The request parameter that names this half.
    fn id_parameter(self) -> &'static str {
        match self {
            Self::Filter => "TrafficMirrorFilterId",
            Self::Target => "TrafficMirrorTargetId",
        }
    }

    /// The in-use code Traffic Mirroring publishes for this half.
    fn code(self) -> &'static str {
        match self {
            Self::Filter => TRAFFIC_MIRROR_FILTER_IN_USE,
            Self::Target => TRAFFIC_MIRROR_TARGET_IN_USE,
        }
    }

    /// The word the refusal sentence names this half with.
    fn noun(self) -> &'static str {
        match self {
            Self::Filter => "Filter",
            Self::Target => "Target",
        }
    }

    /// The element a successful delete reports the removed id in.
    fn reported_id(self) -> &'static str {
        match self {
            Self::Filter => "trafficMirrorFilterId",
            Self::Target => "trafficMirrorTargetId",
        }
    }
}

/// The sentence a delete of `id` is refused with while `session_id` still references it: fixed
/// text around the id the request named and the session id the store answered with.
fn in_use_message(resource: Resource, id: &str, session_id: &str) -> String {
    format!(
        "Cannot delete {id}. {noun} is in use by {session_id}",
        noun = resource.noun(),
    )
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn reported(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One resource minted by `action`, as the id it reported in `id_element`.
async fn minted(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    id_element: &str,
) -> String {
    let body = ok(case, router, action, params).await;
    reported(case, &body, id_element)
}

/// A Network Load Balancer ARN: a load balancer belongs to ANOTHER service, which this store
/// holds none of, so the target create holds the value to the FORM of such an ARN and no
/// further.
fn network_load_balancer_arn() -> String {
    format!(
        "arn:aws:elasticloadbalancing:{REGION}:{account}:loadbalancer/net/mirror/0123456789abcdef",
        account = engine::emulator_account_id(),
    )
}

/// One stored Traffic Mirror session of the estate: the id it was minted with and the two
/// resources it references.
#[derive(Clone, Debug)]
struct Session {
    id: String,
    traffic_mirror_filter_id: String,
    traffic_mirror_target_id: String,
}

/// The estate a mirroring session needs, every resource of it created through the operation
/// that mints it: two filters, three targets — one of each destination kind that a session
/// references and one nothing references — and the sessions between them.
#[derive(Clone, Debug)]
struct Estate {
    /// The filter two sessions mirror by.
    shared_filter_id: String,
    /// The filter one session mirrors by.
    lone_filter_id: String,
    /// The interface target two sessions mirror to.
    shared_target_id: String,
    /// The load balancer target one session mirrors to.
    lone_target_id: String,
    /// A target no session mirrors to.
    unused_target_id: String,
    /// The sessions, in creation order.
    sessions: Vec<Session>,
}

impl Estate {
    /// The ids of the stored sessions that reference `id`, lowest first — which is the order the
    /// store holds them in, so the first of them is the one a refusal names.
    fn sessions_referencing(&self, resource: Resource, id: &str) -> Vec<String> {
        let mut found: Vec<String> = self
            .sessions
            .iter()
            .filter(|session| {
                let referenced = match resource {
                    Resource::Filter => &session.traffic_mirror_filter_id,
                    Resource::Target => &session.traffic_mirror_target_id,
                };
                referenced == id
            })
            .map(|session| session.id.clone())
            .collect();
        found.sort();
        found
    }
}

/// Build the estate over the wire: a VPC and a subnet, the interfaces the sessions mirror from
/// and to, the filters, the targets, and one session per `(filter, target)` pair below.
async fn estate(case: &str, router: &MultiServiceRouter) -> Estate {
    let vpc_id = minted(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let subnet_id = minted(
        case,
        router,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.0.1.0/24")],
        "subnetId",
    )
    .await;

    // Three sources and two destinations: one destination for the target the sessions mirror
    // to, one for the target nothing mirrors to.
    let mut interfaces: Vec<String> = Vec::new();
    for _ in 0..5 {
        interfaces.push(
            minted(
                case,
                router,
                "CreateNetworkInterface",
                &[param("SubnetId", &subnet_id)],
                "networkInterfaceId",
            )
            .await,
        );
    }

    let shared_filter_id = minted(case, router, "CreateTrafficMirrorFilter", &[], "trafficMirrorFilterId").await;
    let lone_filter_id = minted(case, router, "CreateTrafficMirrorFilter", &[], "trafficMirrorFilterId").await;

    let shared_target_id = minted(
        case,
        router,
        "CreateTrafficMirrorTarget",
        &[param("NetworkInterfaceId", &interfaces[3])],
        "trafficMirrorTargetId",
    )
    .await;
    let lone_target_id = minted(
        case,
        router,
        "CreateTrafficMirrorTarget",
        &[param("NetworkLoadBalancerArn", &network_load_balancer_arn())],
        "trafficMirrorTargetId",
    )
    .await;
    let unused_target_id = minted(
        case,
        router,
        "CreateTrafficMirrorTarget",
        &[param("NetworkInterfaceId", &interfaces[4])],
        "trafficMirrorTargetId",
    )
    .await;

    // (the source interface, the filter, the target): the shared filter is referenced by two
    // sessions and the shared target by two, so no refusal can name "the only session there is".
    let pairs = [
        (&interfaces[0], &shared_filter_id, &shared_target_id),
        (&interfaces[1], &shared_filter_id, &lone_target_id),
        (&interfaces[2], &lone_filter_id, &shared_target_id),
    ];
    let mut sessions: Vec<Session> = Vec::new();
    for (index, (source, filter_id, target_id)) in pairs.into_iter().enumerate() {
        let id = minted(
            case,
            router,
            "CreateTrafficMirrorSession",
            &[
                param("NetworkInterfaceId", source),
                param("TrafficMirrorFilterId", filter_id),
                param("TrafficMirrorTargetId", target_id),
                param("SessionNumber", &(index + 1).to_string()),
            ],
            "trafficMirrorSessionId",
        )
        .await;
        sessions.push(Session {
            id,
            traffic_mirror_filter_id: filter_id.clone(),
            traffic_mirror_target_id: target_id.clone(),
        });
    }

    Estate {
        shared_filter_id,
        lone_filter_id,
        shared_target_id,
        lone_target_id,
        unused_target_id,
        sessions,
    }
}

/// Every session id `DescribeTrafficMirrorSessions` reports — the STORE's own answer, which the
/// session id a refusal names has to be one of.
async fn stored_session_ids(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(case, router, "DescribeTrafficMirrorSessions", &[]).await;
    elements(&body, "trafficMirrorSessionId")
}

/// Pin that deleting `id` is refused with the in-use code of `resource` naming `session_id`,
/// whether or not the request carries a `DryRun` probe.
async fn refused_in_use(
    case: &str,
    router: &MultiServiceRouter,
    resource: Resource,
    id: &str,
    session_id: &str,
) {
    let expected = in_use_message(resource, id, session_id);
    for probe in [None, Some("true"), Some("false")] {
        let probed = match probe {
            Some(flag) => format!("{case} with DryRun={flag}"),
            None => format!("{case} with no DryRun"),
        };
        let mut params = vec![param(resource.id_parameter(), id)];
        if let Some(flag) = probe {
            params.push(param("DryRun", flag));
        }
        let (status, body) = call(router, resource.action(), &params).await;
        assert_eq!(
            status, 400,
            "case {probed:?}: expected HTTP 400 from {action}, got {status} with body {body}",
            action = resource.action()
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            resource.code(),
            "case {probed:?}: expected the code {expected_code}, got {code:?} in {body}",
            expected_code = resource.code()
        );
        assert_ne!(
            code, DEPENDENCY_VIOLATION,
            "case {probed:?}: Traffic Mirroring publishes an in-use code per resource, got \
             {code:?} in {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {probed:?}: expected the message {expected:?}, got {message:?}"
        );
    }
}

/// Delete the session `id`, which has to succeed.
async fn delete_session(case: &str, router: &MultiServiceRouter, id: &str) {
    let body = ok(
        case,
        router,
        "DeleteTrafficMirrorSession",
        &[param("TrafficMirrorSessionId", id)],
    )
    .await;
    let answered = reported(case, &body, "trafficMirrorSessionId");
    assert_eq!(
        answered, id,
        "case {case:?}: expected the delete to report {id}, got {answered:?}"
    );
}

/// Delete the `resource` `id`, which has to succeed and report the id it removed.
async fn delete_resource(case: &str, router: &MultiServiceRouter, resource: Resource, id: &str) {
    let body = ok(
        case,
        router,
        resource.action(),
        &[param(resource.id_parameter(), id)],
    )
    .await;
    let answered = reported(case, &body, resource.reported_id());
    assert_eq!(
        answered, id,
        "case {case:?}: expected {action} to report {id}, got {answered:?}",
        action = resource.action()
    );
}

/// The rule, over every half of a mirroring session: a delete of a resource a stored session
/// still references is refused with that resource's OWN in-use code naming the blocking session,
/// a resource nothing references is deleted, and the refused deletes succeed once no session
/// references them.
#[tokio::test]
async fn an_in_use_delete_answers_the_resources_own_code_and_names_the_blocking_session() {
    let case = "a mirroring estate of three sessions";
    let (router, _engine) = super::ec2_query::emulator();
    let estate = estate(case, &router).await;
    let stored = stored_session_ids(case, &router).await;
    assert_eq!(
        stored.len(),
        estate.sessions.len(),
        "case {case:?}: expected the store to hold every created session, got {stored:?}"
    );

    // (what the row deletes, which half it is, how the row is named)
    let rows: [(&str, Resource, &str); 4] = [
        (
            &estate.shared_filter_id,
            Resource::Filter,
            "a filter two sessions mirror by",
        ),
        (
            &estate.lone_filter_id,
            Resource::Filter,
            "a filter one session mirrors by",
        ),
        (
            &estate.shared_target_id,
            Resource::Target,
            "an interface target two sessions mirror to",
        ),
        (
            &estate.lone_target_id,
            Resource::Target,
            "a load balancer target one session mirrors to",
        ),
    ];

    for (id, resource, row) in rows {
        let referencing = estate.sessions_referencing(resource, id);
        let blocking = referencing
            .first()
            .unwrap_or_else(|| panic!("case {row:?}: every refused row has a referencing session"));
        assert!(
            stored.contains(blocking),
            "case {row:?}: the session a refusal names is one the store reports, got {blocking} \
             against {stored:?}"
        );
        refused_in_use(row, &router, resource, id, blocking).await;
    }

    // A target NO session mirrors to is deleted while all three sessions stand, so the refusal
    // is a fact of the reference rather than of the resource kind.
    delete_resource(
        "a target no session mirrors to",
        &router,
        Resource::Target,
        &estate.unused_target_id,
    )
    .await;

    // With the sessions gone, every delete the reference refused succeeds.
    for session in &estate.sessions {
        delete_session(case, &router, &session.id).await;
    }
    for (id, resource, row) in rows {
        delete_resource(row, &router, resource, id).await;
    }
}

/// The session the sentence names is read off the STORE at each delete: with two sessions
/// referencing one resource the refusal names the first of them, and once that session is gone
/// the very same delete is refused naming the other — the resource is only released when the
/// last reference to it is.
#[tokio::test]
async fn the_blocking_session_the_sentence_names_follows_the_store() {
    // Both halves that two sessions reference, each walked down to its last reference on an
    // estate of its own, so one row's deletes are never what another row observes.
    let rows: [(Resource, &str); 2] = [
        (Resource::Filter, "the filter two sessions mirror by"),
        (Resource::Target, "the target two sessions mirror to"),
    ];

    for (resource, row) in rows {
        let (router, _engine) = super::ec2_query::emulator();
        let estate = estate(row, &router).await;
        let id: &str = match resource {
            Resource::Filter => &estate.shared_filter_id,
            Resource::Target => &estate.shared_target_id,
        };
        let referencing = estate.sessions_referencing(resource, id);
        assert_eq!(
            referencing.len(),
            2,
            "case {row:?}: expected two referencing sessions, got {referencing:?}"
        );
        // While both stand, the refusal names the first the store holds.
        refused_in_use(row, &router, resource, id, &referencing[0]).await;
        delete_session(row, &router, &referencing[0]).await;
        // With one reference left, the SAME delete is refused naming the one that remains.
        refused_in_use(
            &format!("{row}, one of them deleted"),
            &router,
            resource,
            id,
            &referencing[1],
        )
        .await;
        delete_session(row, &router, &referencing[1]).await;
        // Nothing references it any more, so the delete that was refused twice succeeds.
        delete_resource(
            &format!("{row}, both of them deleted"),
            &router,
            resource,
            id,
        )
        .await;
    }
}
