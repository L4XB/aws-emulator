// SPDX-License-Identifier: CC0-1.0

//! The two remaining operations of the access source resource — `UpdateAccessSource` and
//! `DeleteAccessSource` — driven end-to-end over this service's own `restJson1` wire
//! through the parent suite's emulator.
//!
//! The rules, each asserted over a table that spans the class rather than one shape:
//!
//! 1. UPDATE. A member the request names replaces the one the record holds, a member it
//!    does not name leaves that part of the source exactly as the store holds it, and the
//!    members the update models none of (the endpoint, the segment, the id, the ARN and the
//!    creation instant) are carried over untouched. The source the update answers with is
//!    the source the next reader sees.
//! 2. REFUSALS. An id that names nothing, a view that names nothing, and a member this
//!    service cannot store are the same refusals a create answers with — and a refused
//!    update leaves the source exactly as the previous caller saw it.
//! 3. LIFECYCLE. An update that CHANGES the source leaves it `UPDATING` until the clock
//!    owes it the terminal status again; one that changes nothing moves no status.
//! 4. DELETE. The deleted source is gone for the next reader, the delete reports the
//!    record it removed as `DELETING`, a second delete of the same id is this service's own
//!    404, and the `clientToken` that minted the dead source mints a new one.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{not_found_by_id, Answer, Emulator, REGION};

/// A Cloud WAN core network ARN of the form the endpoint member's `@pattern` accepts, so a
/// source can name an endpoint of this resolver.
const CORE_NETWORK_ARN: &str =
    "arn:aws:networkmanager::000000000000:core-network/core-network-0123456789abcdef0";

/// The segment of that endpoint the queries of these sources arrive on.
const SEGMENT: &str = "a-segment";

/// How long a poll waits for a transition the clock owes before giving up. Generous: the
/// test looks again for the CONDITION rather than timing the emulator.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long one poll pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(20);

async fn create_source(emulator: &Emulator, body: Value) -> Answer {
    emulator.call("POST", "/access-sources", Some(body)).await
}

async fn read_source(emulator: &Emulator, id: &str) -> Answer {
    emulator
        .call("GET", &format!("/access-sources/{id}"), None)
        .await
}

async fn update_source(emulator: &Emulator, id: &str, body: Value) -> Answer {
    emulator
        .call("PATCH", &format!("/access-sources/{id}"), Some(body))
        .await
}

async fn delete_source(emulator: &Emulator, id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("/access-sources/{id}"), None)
        .await
}

async fn listed_sources(emulator: &Emulator) -> Vec<Value> {
    let answer = emulator.call("GET", "/access-sources", None).await;
    assert_eq!(
        answer.status, 200,
        "expected the list to be served, got {} with {}",
        answer.status, answer.body
    );
    answer
        .member("accessSources")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A Global Resolver, a DNS View under it and a core network endpoint of it, for a test to
/// define access sources on.
async fn view_and_endpoint(emulator: &Emulator, label: &str) -> (String, String) {
    let resolver = emulator
        .create_resolver(json!({ "name": format!("{label}-resolver"), "regions": [REGION] }))
        .await;
    assert_eq!(
        resolver.status, 200,
        "case {label:?}: setup must mint a resolver, got {} with {}",
        resolver.status, resolver.body
    );
    let resolver_id = resolver.text("id");
    let view = emulator
        .create_view(&resolver_id, json!({ "name": format!("{label}-view") }))
        .await;
    assert_eq!(
        view.status, 200,
        "case {label:?}: setup must mint a DNS view, got {} with {}",
        view.status, view.body
    );
    let endpoint = emulator
        .call(
            "POST",
            "/core-network-endpoints",
            Some(json!({
                "coreNetworkArn": CORE_NETWORK_ARN,
                "globalResolverId": resolver_id,
                "ipAddresses": [{
                    "ipv4Address": "10.0.0.1",
                    "dnsLabel": label,
                    "regionScope": "ALL",
                }],
            })),
        )
        .await;
    assert_eq!(
        endpoint.status, 200,
        "case {label:?}: setup must mint a core network endpoint, got {} with {}",
        endpoint.status, endpoint.body
    );
    (view.text("id"), endpoint.text("id"))
}

/// A second DNS View under the same resolver as `view_id`'s, for the row that moves a
/// source from one view to another.
async fn second_view(emulator: &Emulator, label: &str) -> String {
    let resolver = emulator
        .create_resolver(json!({ "name": format!("{label}-other-resolver"), "regions": [REGION] }))
        .await;
    assert_eq!(
        resolver.status, 200,
        "case {label:?}: setup must mint the other resolver, got {} with {}",
        resolver.status, resolver.body
    );
    let view = emulator
        .create_view(
            &resolver.text("id"),
            json!({ "name": format!("{label}-other-view") }),
        )
        .await;
    assert_eq!(
        view.status, 200,
        "case {label:?}: setup must mint the other DNS view, got {} with {}",
        view.status, view.body
    );
    view.text("id")
}

/// The members an access source reports once a request has been applied to it: the four an
/// update may name, and the view it is defined on.
struct Reported {
    cidr: String,
    ip_address_type: String,
    protocol: String,
    name: String,
    dns_view_id: String,
}

/// The source as created, before any update is applied.
fn as_created(view_id: &str) -> Reported {
    Reported {
        cidr: "52.94.0.0/16".to_string(),
        ip_address_type: "IPV4".to_string(),
        protocol: "DO53".to_string(),
        name: "source-before".to_string(),
        dns_view_id: view_id.to_string(),
    }
}

/// The create every row of the update table starts from: every member an update may name is
/// set, so a row that names one proves the change and a row that names none proves nothing
/// else moved.
fn create_body(view_id: &str, endpoint_id: &str) -> Value {
    json!({
        "dnsViewId": view_id,
        "protocol": "DO53",
        "cidr": "52.94.0.0/16",
        "ipAddressType": "IPV4",
        "name": "source-before",
        "coreNetworkEndpointId": endpoint_id,
        "segment": SEGMENT,
    })
}

/// Assert that `answer` reports the source `expected` describes, with the members no update
/// can touch still those of the record `created` minted.
fn assert_reports(case: &str, route: &str, answer: &Answer, created: &Answer, expected: &Reported) {
    assert_eq!(
        answer.status, 200,
        "case {case:?} ({route}): expected 200, got {} with {}",
        answer.status, answer.body
    );
    for (member, want) in [
        ("cidr", expected.cidr.as_str()),
        ("ipAddressType", expected.ip_address_type.as_str()),
        ("protocol", expected.protocol.as_str()),
        ("name", expected.name.as_str()),
        ("dnsViewId", expected.dns_view_id.as_str()),
    ] {
        assert_eq!(
            answer.text(member),
            want,
            "case {case:?} ({route}): expected {member} {want:?}, got {:?}",
            answer.member(member)
        );
    }
    // The identity of the source and the members an update models none of are the create's,
    // whatever the request named.
    for member in ["id", "arn", "coreNetworkEndpointId", "segment", "createdAt"] {
        assert_eq!(
            answer.member(member),
            created.member(member),
            "case {case:?} ({route}): expected {member} to stay {:?}, got {:?}",
            created.member(member),
            answer.member(member)
        );
    }
}

#[tokio::test]
async fn an_update_applies_the_members_it_names_and_leaves_every_other_one_alone() {
    let emulator = Emulator::new();
    let (view_id, endpoint_id) = view_and_endpoint(&emulator, "updates").await;
    let other_view_id = second_view(&emulator, "updates").await;

    // Rows span what the rule generalises over: how many members the request names (none,
    // one, several), which member it names, the form of each value (a range of either
    // family and the range member's own empty default, each value of the family and the
    // protocol enums, a renaming), and the view the source is defined on.
    let rows: Vec<(&str, Value, Reported)> = vec![
        ("no member at all", json!({}), as_created(&view_id)),
        (
            "the name alone",
            json!({ "name": "source-after" }),
            Reported {
                name: "source-after".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "the range alone, of the same family",
            json!({ "cidr": "203.0.113.0/24" }),
            Reported {
                cidr: "203.0.113.0/24".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "the range cleared to the member's own default",
            json!({ "cidr": "" }),
            Reported {
                cidr: String::new(),
                ..as_created(&view_id)
            },
        ),
        (
            "the family alone",
            json!({ "ipAddressType": "IPV6" }),
            Reported {
                ip_address_type: "IPV6".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "the family set to NONE",
            json!({ "ipAddressType": "NONE" }),
            Reported {
                ip_address_type: "NONE".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "the protocol alone, over TLS",
            json!({ "protocol": "DOT" }),
            Reported {
                protocol: "DOT".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "the protocol alone, over HTTPS",
            json!({ "protocol": "DOH" }),
            Reported {
                protocol: "DOH".to_string(),
                ..as_created(&view_id)
            },
        ),
        (
            "every member an update may name, at once",
            json!({
                "cidr": "2001:db8::/32",
                "ipAddressType": "IPV6",
                "protocol": "DOH",
                "name": "all-at-once",
            }),
            Reported {
                cidr: "2001:db8::/32".to_string(),
                ip_address_type: "IPV6".to_string(),
                protocol: "DOH".to_string(),
                name: "all-at-once".to_string(),
                dns_view_id: view_id.clone(),
            },
        ),
        (
            "the view the source is defined on",
            json!({ "dnsViewId": other_view_id.clone() }),
            Reported {
                dns_view_id: other_view_id.clone(),
                ..as_created(&view_id)
            },
        ),
    ];

    for (case, body, expected) in rows {
        // A row of its own source, so one row's change cannot be read as another's.
        let created = create_source(&emulator, create_body(&view_id, &endpoint_id)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: setup must mint a source, got {} with {}",
            created.status, created.body
        );
        let id = created.text("id");

        let updated = update_source(&emulator, &id, body).await;
        assert_reports(case, "the update", &updated, &created, &expected);

        // And the source the update answered with is the source the next reader sees.
        let read_back = read_source(&emulator, &id).await;
        assert_reports(case, "the read back", &read_back, &created, &expected);
    }
}

#[tokio::test]
async fn an_update_this_service_cannot_serve_is_the_modelled_refusal_and_changes_nothing() {
    let emulator = Emulator::new();
    let (view_id, endpoint_id) = view_and_endpoint(&emulator, "update-refusals").await;
    let created = create_source(&emulator, create_body(&view_id, &endpoint_id)).await;
    assert_eq!(
        created.status, 200,
        "setup must mint a source, got {} with {}",
        created.status, created.body
    );
    let id = created.text("id");

    // Rows: an id that names nothing and a view that names nothing — the two id lookups of
    // this path, each answered with this service's own not-found sentence — and the members
    // this service reads itself, whose refusals are a create's.
    let rows: Vec<(&str, String, Value, u16, &str, String)> = vec![
        (
            "an access source that names nothing",
            "as-ffffffffffff".to_string(),
            json!({ "name": "renamed" }),
            404,
            "ResourceNotFoundException",
            not_found_by_id("AccessSource", "as-ffffffffffff"),
        ),
        (
            "an access source id of another kind's form",
            "dnsv-0000000000ff".to_string(),
            json!({}),
            404,
            "ResourceNotFoundException",
            not_found_by_id("AccessSource", "dnsv-0000000000ff"),
        ),
        (
            "a DNS view that names nothing",
            id.clone(),
            json!({ "dnsViewId": "dnsv-ffffffffffff" }),
            404,
            "ResourceNotFoundException",
            not_found_by_id("DnsView", "dnsv-ffffffffffff"),
        ),
        (
            "a range with no prefix length",
            id.clone(),
            json!({ "cidr": "10.0.0.0" }),
            400,
            "ValidationException",
            "cidr: ".to_string(),
        ),
        (
            "a range whose prefix is wider than its family",
            id.clone(),
            json!({ "cidr": "2001:db8::/129" }),
            400,
            "ValidationException",
            "cidr: ".to_string(),
        ),
        (
            "a range of only non-routable addresses",
            id.clone(),
            json!({ "cidr": "10.0.0.0/8" }),
            400,
            "ValidationException",
            "[GR-ERR00302] Provided CIDR only includes non-routable IPs".to_string(),
        ),
        (
            "a protocol outside the model's set",
            id.clone(),
            json!({ "protocol": "DOQ" }),
            400,
            "ValidationException",
            "at 'protocol' failed to satisfy constraint".to_string(),
        ),
    ];

    for (case, target, body, status, error_type, message) in rows {
        let answer = update_source(&emulator, &target, body).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status}, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_type, error_type,
            "case {case:?}: expected {error_type}, got {:?}",
            answer.error_type
        );
        assert!(
            answer.text("message").contains(&message),
            "case {case:?}: expected a message stating {message:?}, got {:?}",
            answer.text("message")
        );
        if status == 404 {
            // A not-found refusal of this service carries the sentence alone: the shape's
            // two locator members are not part of what it serializes.
            assert_eq!(
                answer.modelled_members(),
                vec!["message".to_string()],
                "case {case:?}: expected the sentence to be the whole body, got {}",
                answer.body
            );
        }

        // Nothing the refused request named reached the store.
        let read_back = read_source(&emulator, &id).await;
        assert_reports(case, "the read back", &read_back, &created, &as_created(&view_id));
    }
}

#[tokio::test]
async fn the_clock_alone_turns_an_updated_source_operational_again() {
    let emulator = Emulator::new();
    let (view_id, endpoint_id) = view_and_endpoint(&emulator, "update-status").await;
    let created = create_source(&emulator, create_body(&view_id, &endpoint_id)).await;
    assert_eq!(
        created.status, 200,
        "setup must mint a source, got {} with {}",
        created.status, created.body
    );
    let id = created.text("id");

    // The source starts out being provisioned; wait for the CONDITION — the terminal status
    // — rather than for any span of time.
    let settled = poll_until_status(&emulator, &id, "OPERATIONAL", "the created source").await;
    let settled_at = settled.member("updatedAt").clone();

    // An update that CHANGES the source is a reconfiguration: it reports the non-terminal
    // status until the clock owes it the terminal one again.
    let updated = update_source(&emulator, &id, json!({ "name": "being-reconfigured" })).await;
    assert_eq!(
        updated.text("status"),
        "UPDATING",
        "case {:?}: expected the changed source to report UPDATING, got {}",
        "a changed source", updated.body
    );
    let again = poll_until_status(&emulator, &id, "OPERATIONAL", "the changed source").await;
    assert_ne!(
        again.member("updatedAt"),
        &settled_at,
        "case {:?}: expected the change to move updatedAt, got {}",
        "a changed source", again.body
    );

    // And an update that asks for the source the store already holds moves no status: a
    // call that changes nothing is not a reconfiguration.
    let unchanged = update_source(
        &emulator,
        &id,
        json!({ "name": "being-reconfigured", "protocol": "DO53" }),
    )
    .await;
    assert_eq!(
        unchanged.text("status"),
        "OPERATIONAL",
        "case {:?}: expected no status to move, got {}",
        "an update that changes nothing", unchanged.body
    );
    assert_eq!(
        unchanged.member("updatedAt"),
        again.member("updatedAt"),
        "case {:?}: expected updatedAt to stay where it was, got {}",
        "an update that changes nothing", unchanged.body
    );
}

/// The source `id` names once it reports `status`, looked for again until it does or
/// [`SETTLE_DEADLINE`] passes.
async fn poll_until_status(emulator: &Emulator, id: &str, status: &str, case: &str) -> Answer {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = read_source(emulator, id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the source to be served, got {} with {}",
            answer.status, answer.body
        );
        if answer.text("status") == status {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {status} before the deadline, last saw {}",
            answer.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

#[tokio::test]
async fn a_deleted_access_source_is_gone_for_the_next_reader() {
    let emulator = Emulator::new();
    let (view_id, endpoint_id) = view_and_endpoint(&emulator, "deletes").await;

    let token = "a-token-that-minted-a-dead-source";
    let mut body = create_body(&view_id, &endpoint_id);
    body["clientToken"] = json!(token);
    let doomed = create_source(&emulator, body.clone()).await;
    assert_eq!(
        doomed.status, 200,
        "setup must mint the source to delete, got {} with {}",
        doomed.status, doomed.body
    );
    let kept = create_source(
        &emulator,
        json!({ "dnsViewId": view_id, "protocol": "DOT", "name": "the-survivor" }),
    )
    .await;
    assert_eq!(
        kept.status, 200,
        "setup must mint the source to keep, got {} with {}",
        kept.status, kept.body
    );
    let doomed_id = doomed.text("id");
    let kept_id = kept.text("id");

    // The delete reports the record it removed, in the status this call left it in.
    let deleted = delete_source(&emulator, &doomed_id).await;
    assert_reports(
        "the deleted source",
        "the delete",
        &deleted,
        &doomed,
        &as_created(&view_id),
    );
    assert_eq!(
        deleted.text("status"),
        "DELETING",
        "case {:?}: expected the removed record to report DELETING, got {}",
        "the deleted source", deleted.body
    );

    // It is gone for the next reader, by its own id and in the list.
    let read_back = read_source(&emulator, &doomed_id).await;
    assert_eq!(
        read_back.status, 404,
        "case {:?}: expected the modelled 404, got {} with {}",
        "a deleted source", read_back.status, read_back.body
    );
    let listed: Vec<String> = listed_sources(&emulator)
        .await
        .into_iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        listed,
        vec![kept_id.clone()],
        "case {:?}: expected only the source that was kept, got {listed:?}",
        "a deleted source"
    );

    // A second delete of the same id resolves an id that names nothing, which is this
    // service's own 404 with the sentence as the whole body.
    let again = delete_source(&emulator, &doomed_id).await;
    assert_eq!(
        again.status, 404,
        "case {:?}: expected the modelled 404, got {} with {}",
        "a second delete", again.status, again.body
    );
    assert_eq!(
        again.text("message"),
        not_found_by_id("AccessSource", &doomed_id),
        "case {:?}: expected this service's not-found wording, got {:?}",
        "a second delete",
        again.text("message")
    );
    assert_eq!(
        again.modelled_members(),
        vec!["message".to_string()],
        "case {:?}: expected the sentence to be the whole body, got {}",
        "a second delete", again.body
    );

    // And the `clientToken` that minted the dead source mints a new one rather than
    // answering with it: the idempotency record went with the resource.
    let reminted = create_source(&emulator, body).await;
    assert_eq!(
        reminted.status, 200,
        "case {:?}: expected a fresh source, got {} with {}",
        "a token replayed after the delete", reminted.status, reminted.body
    );
    assert_ne!(
        reminted.text("id"),
        doomed_id,
        "case {:?}: expected an id of its own, got {}",
        "a token replayed after the delete", reminted.body
    );
}
