// SPDX-License-Identifier: CC0-1.0

//! `UpdateInstanceMetadataOptions` — configuring the instance metadata service
//! of one Lightsail instance, driven over the wire through the same front door a
//! client uses.
//!
//! Every instance here lives in the one Region whose instances have an IPv6
//! endpoint on their metadata service, so a row may name `httpProtocolIpv6`
//! alongside the other three settings; that member's own Region restriction is
//! the table in `instance_metadata_ipv6_region.rs`.
//!
//! The rule under test: the call records the metadata settings the request NAMES
//! on the ONE stored instance its `instanceName` addresses — a setting the
//! request names no value for keeps the value the instance already had,
//! `httpTokens` included ("If the parameter is not specified in the request, the
//! default state is `optional`" states the default of an instance nobody has
//! configured, which is what its CREATE gives it) — so every later
//! `GetInstance` and `GetInstances` reports the selection; the options are
//! `pending` while the service is putting a new selection in place on a running
//! instance and `applied` once it has; and the change is appended to the
//! operation log under the modelled `UpdateInstanceMetadataOptions` type, as a
//! TERMINAL `Succeeded` entry whichever state the instance is in — the
//! modification is recorded in full as the call answers, and `pending` ->
//! `applied` is reported by the options' own `state` member. A hop limit outside the range the
//! metadata service accepts, a name this account holds no instance under, and
//! an instance that is neither running nor stopped (the two states the
//! operation is documented for) are refused and record nothing.
//!
//! Each case is a TABLE whose rows differ along what the rule generalises over:
//! which of the four settings the request names, and which value each is given —
//! including a hop limit at both published bounds and one past each of them.
//!
//! The HTTP harness, the id shape check and the settle poll are the ones
//! `instance_lifecycle.rs` already publishes to this test target.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::instance_lifecycle::{error_code, is_uuid_shaped, wait_for_state, Emulator};
use crate::instance_metadata_ipv6_region::{logged_updates, IPV6_METADATA_REGION};

/// The `operationType` the log entry of this call carries, the modelled
/// `OperationType` enum's own `UpdateInstanceMetadataOptions` member.
const OPERATION_TYPE: &str = "UpdateInstanceMetadataOptions";

/// The `InstanceMetadataState` values an instance's metadata options report:
/// "`pending` - The metadata options are being updated […] `applied` - The
/// metadata options have been successfully applied to the instance".
const PENDING: &str = "pending";
/// See [`PENDING`].
const APPLIED: &str = "applied";

/// The smallest and largest `httpPutResponseHopLimit` the instance metadata
/// service accepts ("Possible values: Integers from 1 to 64", the hop limit of
/// the instance metadata service a Lightsail instance runs).
const MIN_HOP_LIMIT: i64 = 1;
/// See [`MIN_HOP_LIMIT`].
const MAX_HOP_LIMIT: i64 = 64;

/// The selection every row's instance is seeded with before the row's own
/// request, so a setting the row leaves out is observably MAINTAINED rather than
/// merely equal to what a new instance is created with. Every value but
/// `httpTokens` differs from the creation default (`required`, `enabled`, 2,
/// and — on a dual-stack instance — `enabled`); `httpTokens` is pinned at the
/// hardened state a caller sets and an unrelated later update must not undo,
/// which the sibling table below seeds the other way round so both values of the
/// member are carried across an update that names none.
const SEED_TOKENS: &str = "required";
const SEED_ENDPOINT: &str = "disabled";
const SEED_HOP_LIMIT: i64 = 9;
const SEED_PROTOCOL_IPV6: &str = "disabled";

/// One `UpdateInstanceMetadataOptions` request against a seeded instance, and
/// what the instance must then report.
struct Row {
    case: &'static str,
    /// What the request carries; `None` leaves the member out of the body
    /// entirely.
    http_tokens: Option<&'static str>,
    http_endpoint: Option<&'static str>,
    http_put_response_hop_limit: Option<i64>,
    http_protocol_ipv6: Option<&'static str>,
    /// What `Instance$metadataOptions` must report afterwards.
    expect_http_tokens: &'static str,
    expect_http_endpoint: &'static str,
    expect_http_put_response_hop_limit: i64,
    expect_http_protocol_ipv6: &'static str,
}

/// The table. The seeded selection is `required` / `disabled` / 9 / `disabled`,
/// so every expectation below is either the row's own value or the seed's.
const ROWS: &[Row] = &[
    Row {
        case: "every setting named",
        http_tokens: Some("optional"),
        http_endpoint: Some("enabled"),
        http_put_response_hop_limit: Some(32),
        http_protocol_ipv6: Some("enabled"),
        expect_http_tokens: "optional",
        expect_http_endpoint: "enabled",
        expect_http_put_response_hop_limit: 32,
        expect_http_protocol_ipv6: "enabled",
    },
    Row {
        case: "only httpEndpoint named",
        http_tokens: None,
        http_endpoint: Some("enabled"),
        http_put_response_hop_limit: None,
        http_protocol_ipv6: None,
        // An unnamed `httpTokens` keeps the seeded value.
        expect_http_tokens: SEED_TOKENS,
        expect_http_endpoint: "enabled",
        expect_http_put_response_hop_limit: SEED_HOP_LIMIT,
        expect_http_protocol_ipv6: SEED_PROTOCOL_IPV6,
    },
    Row {
        case: "only httpTokens named",
        http_tokens: Some("required"),
        http_endpoint: None,
        http_put_response_hop_limit: None,
        http_protocol_ipv6: None,
        expect_http_tokens: "required",
        expect_http_endpoint: SEED_ENDPOINT,
        expect_http_put_response_hop_limit: SEED_HOP_LIMIT,
        expect_http_protocol_ipv6: SEED_PROTOCOL_IPV6,
    },
    Row {
        case: "only httpProtocolIpv6 named",
        http_tokens: None,
        http_endpoint: None,
        http_put_response_hop_limit: None,
        http_protocol_ipv6: Some("enabled"),
        expect_http_tokens: SEED_TOKENS,
        expect_http_endpoint: SEED_ENDPOINT,
        expect_http_put_response_hop_limit: SEED_HOP_LIMIT,
        expect_http_protocol_ipv6: "enabled",
    },
    Row {
        case: "the hop limit at the published minimum",
        http_tokens: None,
        http_endpoint: None,
        http_put_response_hop_limit: Some(MIN_HOP_LIMIT),
        http_protocol_ipv6: None,
        expect_http_tokens: SEED_TOKENS,
        expect_http_endpoint: SEED_ENDPOINT,
        expect_http_put_response_hop_limit: MIN_HOP_LIMIT,
        expect_http_protocol_ipv6: SEED_PROTOCOL_IPV6,
    },
    Row {
        case: "the hop limit at the published maximum",
        http_tokens: None,
        http_endpoint: None,
        http_put_response_hop_limit: Some(MAX_HOP_LIMIT),
        http_protocol_ipv6: None,
        expect_http_tokens: SEED_TOKENS,
        expect_http_endpoint: SEED_ENDPOINT,
        expect_http_put_response_hop_limit: MAX_HOP_LIMIT,
        expect_http_protocol_ipv6: SEED_PROTOCOL_IPV6,
    },
    Row {
        case: "no setting named at all",
        http_tokens: None,
        http_endpoint: None,
        http_put_response_hop_limit: None,
        http_protocol_ipv6: None,
        expect_http_tokens: SEED_TOKENS,
        expect_http_endpoint: SEED_ENDPOINT,
        expect_http_put_response_hop_limit: SEED_HOP_LIMIT,
        expect_http_protocol_ipv6: SEED_PROTOCOL_IPV6,
    },
];

/// The `UpdateInstanceMetadataOptions` body naming `instance_name` and whichever
/// of the four settings are given.
fn update_body(
    instance_name: &str,
    http_tokens: Option<&str>,
    http_endpoint: Option<&str>,
    http_put_response_hop_limit: Option<i64>,
    http_protocol_ipv6: Option<&str>,
) -> Value {
    let mut body = json!({"instanceName": instance_name});
    if let Some(http_tokens) = http_tokens {
        body["httpTokens"] = json!(http_tokens);
    }
    if let Some(http_endpoint) = http_endpoint {
        body["httpEndpoint"] = json!(http_endpoint);
    }
    if let Some(hop_limit) = http_put_response_hop_limit {
        body["httpPutResponseHopLimit"] = json!(hop_limit);
    }
    if let Some(http_protocol_ipv6) = http_protocol_ipv6 {
        body["httpProtocolIpv6"] = json!(http_protocol_ipv6);
    }
    body
}

/// Create the dual-stack instance `name` WITHOUT waiting for it to settle, so a
/// caller that calls straight away reaches it while the clock is still bringing
/// it up.
///
/// In the Region whose instances have the metadata service's IPv6 endpoint, so
/// every one of the four settings is one this instance has.
async fn create_instance(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": [name],
                "availabilityZone": format!("{IPV6_METADATA_REGION}a"),
                "blueprintId": "amazon_linux_2023",
                "bundleId": "micro_3_0",
                "ipAddressType": "dualstack",
            }),
        )
        .await;
}

/// Create the dual-stack instance `name` and wait until it is running — the
/// state the documented `pending` → `applied` span belongs to.
async fn running_instance(emulator: &Emulator, name: &str) {
    create_instance(emulator, name).await;
    wait_for_state(emulator, name, "running").await;
}

/// The stored instance `name`, as `GetInstance` reports it.
async fn instance(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok("GetInstance", json!({"instanceName": name}))
        .await["instance"]
        .clone()
}

/// The metadata options of the instance `name`.
async fn metadata_options(emulator: &Emulator, name: &str) -> Value {
    instance(emulator, name).await["metadataOptions"].clone()
}

/// Put the seeded selection on `name` and wait until it is applied, so the row's
/// own request starts from a known, non-default configuration.
async fn seed(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "UpdateInstanceMetadataOptions",
            update_body(
                name,
                Some(SEED_TOKENS),
                Some(SEED_ENDPOINT),
                Some(SEED_HOP_LIMIT),
                Some(SEED_PROTOCOL_IPV6),
            ),
        )
        .await;
    wait_for_applied(emulator, name).await;
}

/// Poll `GetInstance` until the metadata options of `name` report `applied`,
/// answering them.
///
/// The transition is owed by the clock, not by the poll: it arrives without
/// anyone asking more than once.
async fn wait_for_applied(emulator: &Emulator, name: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let options = metadata_options(emulator, name).await;
        if options["state"].as_str() == Some(APPLIED) {
            return options;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for {APPLIED} metadata options on {name}: expected them within 5s, \
             got {options:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Assert `options` reports exactly the four settings `row` expects.
fn assert_settings(case: &str, options: &Value, row: &Row) {
    assert_eq!(
        options["httpTokens"].as_str(),
        Some(row.expect_http_tokens),
        "case {case}: expected httpTokens {:?}, got {options:?}",
        row.expect_http_tokens
    );
    assert_eq!(
        options["httpEndpoint"].as_str(),
        Some(row.expect_http_endpoint),
        "case {case}: expected httpEndpoint {:?}, got {options:?}",
        row.expect_http_endpoint
    );
    assert_eq!(
        options["httpPutResponseHopLimit"].as_i64(),
        Some(row.expect_http_put_response_hop_limit),
        "case {case}: expected httpPutResponseHopLimit {}, got {options:?}",
        row.expect_http_put_response_hop_limit
    );
    assert_eq!(
        options["httpProtocolIpv6"].as_str(),
        Some(row.expect_http_protocol_ipv6),
        "case {case}: expected httpProtocolIpv6 {:?}, got {options:?}",
        row.expect_http_protocol_ipv6
    );
}

/// Assert the ONE operation the call answered is the log entry it appended for
/// `resource_name`, answering its id.
///
/// The entry is always TERMINAL: the modification is recorded in full as the call
/// answers, and whether the instance is ready to process metadata traffic under
/// the new selection is reported by the selection's own
/// `InstanceMetadataOptions$state` member rather than by this entry.
fn assert_logged(case: &str, answered: &Value, resource_name: &str) -> String {
    let operation = &answered["operation"];
    assert!(
        operation.is_object(),
        "case {case}: the call acts on one instance, so it answers one operation, got \
         {answered:?}"
    );
    assert_eq!(
        operation["operationType"].as_str(),
        Some(OPERATION_TYPE),
        "case {case}: expected the modelled {OPERATION_TYPE} operation type, got {operation:?}"
    );
    assert_eq!(
        operation["resourceType"].as_str(),
        Some("Instance"),
        "case {case}: expected the entry to be about an Instance, got {operation:?}"
    );
    assert_eq!(
        operation["resourceName"].as_str(),
        Some(resource_name),
        "case {case}: expected the entry to name {resource_name}, got {operation:?}"
    );
    assert_eq!(
        (
            operation["isTerminal"].as_bool(),
            operation["status"].as_str(),
        ),
        (Some(true), Some("Succeeded")),
        "case {case}: expected a terminal Succeeded entry, got {operation:?}"
    );
    let id = operation["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an operation id, got {operation:?}"));
    assert!(
        is_uuid_shaped(id),
        "case {case}: expected a minted operation id, got {id:?}"
    );
    id.to_string()
}

/// RULE: an instance is created with the metadata configuration Lightsail gives
/// it, already `applied` — the endpoint serving, a signed token required of a
/// metadata request and the as-created hop limit, which is NOT the smallest the
/// service accepts — so a client that reads the as-created configuration sees
/// that starting point and an update to another hop count is an observable
/// change rather than a no-op.
#[tokio::test]
async fn a_new_instance_reports_the_as_created_metadata_configuration() {
    let emulator = Emulator::new();

    // The rows differ along what else the create named — every instance of this
    // service is created with the same metadata configuration, whichever bundle,
    // blueprint and addressing it was asked for.
    for (case, name) in [
        ("a dual-stack instance of the IPv6 Region", "as-created-one"),
        (
            "a second instance created beside it",
            "as-created-two",
        ),
    ] {
        running_instance(&emulator, name).await;
        let options = metadata_options(&emulator, name).await;
        assert_eq!(
            (
                options["state"].as_str(),
                options["httpTokens"].as_str(),
                options["httpEndpoint"].as_str(),
                options["httpPutResponseHopLimit"].as_i64(),
            ),
            (
                Some(APPLIED),
                Some(NEW_TOKENS),
                Some(NEW_ENDPOINT),
                Some(NEW_HOP_LIMIT),
            ),
            "case {case}: expected the as-created metadata configuration, got {options:?}"
        );
        assert_ne!(
            options["httpPutResponseHopLimit"].as_i64(),
            Some(MIN_HOP_LIMIT),
            "case {case}: the as-created hop limit is not the smallest the service accepts, so \
             an update to that limit is a change, got {options:?}"
        );

        // Updating it to the smallest limit the service accepts IS a change, and
        // it settles in the record.
        emulator
            .ok(
                "UpdateInstanceMetadataOptions",
                update_body(name, None, None, Some(MIN_HOP_LIMIT), None),
            )
            .await;
        let settled = wait_for_applied(&emulator, name).await;
        assert_eq!(
            settled["httpPutResponseHopLimit"].as_i64(),
            Some(MIN_HOP_LIMIT),
            "case {case}: expected the update to settle at the requested hop limit, got \
             {settled:?}"
        );
    }
}

#[tokio::test]
async fn the_named_settings_are_recorded_and_the_rest_are_maintained() {
    // ONE emulator for every row: each row addresses its own instance, so the
    // rule is also asserted to touch only the instance its request names.
    let emulator = Emulator::new();

    for (position, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("metadata-{position}");
        running_instance(&emulator, &name).await;
        seed(&emulator, &name).await;

        let answered = emulator
            .ok(
                "UpdateInstanceMetadataOptions",
                update_body(
                    &name,
                    row.http_tokens,
                    row.http_endpoint,
                    row.http_put_response_hop_limit,
                    row.http_protocol_ipv6,
                ),
            )
            .await;
        // The modification is recorded in full as the call answers, so the entry
        // is terminal — what the instance still owes is reported by the options'
        // own `state` member, read below.
        let operation_id = assert_logged(case, &answered, &name);

        // The record carries the new selection from the moment the call
        // returned, and reports it as not yet in place.
        let putting_in_place = metadata_options(&emulator, &name).await;
        assert_eq!(
            putting_in_place["state"].as_str(),
            Some(PENDING),
            "case {case}: a running instance is not ready to process metadata traffic with \
             the new selection yet, got {putting_in_place:?}"
        );
        assert_settings(case, &putting_in_place, row);

        // And once the clock has applied them, the same settings are reported
        // with nothing outstanding.
        let applied = wait_for_applied(&emulator, &name).await;
        assert_settings(case, &applied, row);

        // The listing reads the one record the same way the single read does.
        let listed = emulator.ok("GetInstances", json!({})).await;
        let entry = listed["instances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected an instances array, got {listed:?}"))
            .iter()
            .find(|entry| entry["name"].as_str() == Some(name.as_str()))
            .unwrap_or_else(|| panic!("case {case}: expected {name} to be listed, got {listed:?}"))
            .clone();
        assert_settings(case, &entry["metadataOptions"], row);

        // The log entry the call answered is in the log, and it reads back with
        // the terminal status it was answered with.
        let read_back = emulator
            .ok("GetOperation", json!({"operationId": operation_id}))
            .await;
        assert_eq!(
            (
                read_back["operation"]["status"].as_str(),
                read_back["operation"]["isTerminal"].as_bool(),
            ),
            (Some("Succeeded"), Some(true)),
            "case {case}: the entry reads back as the terminal one it was answered as, got \
             {read_back:?}"
        );
        let for_resource = emulator
            .ok("GetOperationsForResource", json!({"resourceName": name}))
            .await;
        let types: Vec<&str> = for_resource["operations"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: expected an operations array, got {for_resource:?}")
            })
            .iter()
            .filter_map(|entry| entry["operationType"].as_str())
            .collect();
        assert!(
            types.contains(&OPERATION_TYPE),
            "case {case}: expected the resource's log to carry a {OPERATION_TYPE} entry, got \
             {types:?}"
        );
    }
}

#[tokio::test]
async fn a_stopped_instance_has_nothing_left_to_put_in_place() {
    let emulator = Emulator::new();
    let name = "metadata-stopped";
    running_instance(&emulator, name).await;
    emulator
        .ok("StopInstance", json!({"instanceName": name}))
        .await;
    wait_for_state(&emulator, name, "stopped").await;

    let row = Row {
        case: "a stopped instance",
        http_tokens: Some("required"),
        http_endpoint: Some("disabled"),
        http_put_response_hop_limit: Some(4),
        http_protocol_ipv6: Some("enabled"),
        expect_http_tokens: "required",
        expect_http_endpoint: "disabled",
        expect_http_put_response_hop_limit: 4,
        expect_http_protocol_ipv6: "enabled",
    };
    let answered = emulator
        .ok(
            "UpdateInstanceMetadataOptions",
            update_body(
                name,
                row.http_tokens,
                row.http_endpoint,
                row.http_put_response_hop_limit,
                row.http_protocol_ipv6,
            ),
        )
        .await;
    // An instance that is not running processes no metadata traffic, so there is
    // nothing to put in place: the selection is complete when the call returns,
    // as its entry — terminal for a running instance too — reports.
    assert_logged(row.case, &answered, name);

    let options = metadata_options(&emulator, name).await;
    assert_eq!(
        options["state"].as_str(),
        Some(APPLIED),
        "case {}: a stopped instance has the new selection already, got {options:?}",
        row.case
    );
    assert_settings(row.case, &options, &row);
}

#[tokio::test]
async fn a_hop_limit_the_metadata_service_does_not_accept_is_refused() {
    let emulator = Emulator::new();
    let name = "metadata-hop-limit";
    running_instance(&emulator, name).await;
    seed(&emulator, name).await;
    let seeded = metadata_options(&emulator, name).await;

    // One past each published bound, and the two values a caller most easily
    // sends by mistake.
    for hop_limit in [MIN_HOP_LIMIT - 1, MAX_HOP_LIMIT + 1, -1, i64::from(i32::MIN)] {
        let case = format!("hop limit {hop_limit}");
        let (status, body) = emulator
            .call(
                "UpdateInstanceMetadataOptions",
                update_body(name, None, None, Some(hop_limit), None),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the request to be refused, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case}: expected the modelled input refusal, got {body:?}"
        );
        // A refused request changes nothing: the seeded selection still stands.
        let after = metadata_options(&emulator, name).await;
        assert_eq!(
            after, seeded,
            "case {case}: a refused request must leave the options alone, expected {seeded:?}, \
             got {after:?}"
        );
    }

    // The log carries only the seed's entry, so nothing was recorded for the
    // refused requests.
    let for_resource = emulator
        .ok("GetOperationsForResource", json!({"resourceName": name}))
        .await;
    let entries: Vec<&str> = for_resource["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected an operations array, got {for_resource:?}"))
        .iter()
        .filter_map(|entry| entry["operationType"].as_str())
        .filter(|operation_type| *operation_type == OPERATION_TYPE)
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "expected only the seed's {OPERATION_TYPE} entry, got {entries:?}"
    );
}

#[tokio::test]
async fn an_instance_the_account_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    // A name that was never created, and one that was created and then deleted:
    // neither addresses an instance this account holds.
    let deleted = "metadata-deleted";
    running_instance(&emulator, deleted).await;
    emulator
        .ok("DeleteInstance", json!({"instanceName": deleted}))
        .await;

    for name in ["metadata-never-created", deleted] {
        let case = format!("instance {name}");
        let (status, body) = emulator
            .call(
                "UpdateInstanceMetadataOptions",
                update_body(name, Some("required"), None, None, None),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the service's not-found envelope, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "NotFoundException",
            "case {case}: expected the modelled not-found error, got {body:?}"
        );
        assert_eq!(
            body["code"].as_str(),
            Some("DoesNotExist"),
            "case {case}: expected the DoesNotExist code a client branches on, got {body:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The two states the operation is documented for
// ---------------------------------------------------------------------------

/// The metadata options a new dual-stack instance of the IPv6 Region is created
/// with — a signed token required, the endpoint serving, the as-created hop
/// limit, and the IPv6 endpoint its dual-stack addressing reaches — which is what
/// a setting a request below leaves out keeps.
///
/// SOURCE for the token requirement and the hop limit: recorded behaviour. A
/// freshly created Lightsail instance settles with its metadata options
/// `applied`, a signed token required of a metadata request, and this hop limit,
/// which is one more than the single hop that reaches the instance itself.
const NEW_TOKENS: &str = "required";
/// See [`NEW_TOKENS`].
const NEW_ENDPOINT: &str = "enabled";
/// See [`NEW_TOKENS`].
const NEW_HOP_LIMIT: i64 = 2;
/// See [`NEW_TOKENS`].
const NEW_PROTOCOL_IPV6: &str = "enabled";


/// One state the clock is still moving an instance through, with the request
/// made while the instance is there.
struct Transient {
    /// Whether the instance is asked to stop before the call: a just-created
    /// instance is still coming up, and one just asked to stop is on its way
    /// down.
    stop_first: bool,
    /// The `InstanceState` name it reports when the call is made.
    state: &'static str,
    /// The state the clock settles it into, in which the identical call is
    /// served.
    settled: &'static str,
    /// The request, and what the instance reports once that call is served.
    request: Row,
}

/// The table. The rows differ along the state the instance is in when the call
/// is made (the two the modelled `InstanceState` has besides `running` and
/// `stopped`), which of the four settings the request names, and which value
/// each is given — including the hop limit at both published bounds.
const TRANSIENT: &[Transient] = &[
    Transient {
        stop_first: false,
        state: "pending",
        settled: "running",
        request: Row {
            case: "an instance still coming up, every setting named",
            http_tokens: Some("required"),
            http_endpoint: Some("disabled"),
            http_put_response_hop_limit: Some(MAX_HOP_LIMIT),
            http_protocol_ipv6: Some("disabled"),
            expect_http_tokens: "required",
            expect_http_endpoint: "disabled",
            expect_http_put_response_hop_limit: MAX_HOP_LIMIT,
            expect_http_protocol_ipv6: "disabled",
        },
    },
    Transient {
        stop_first: false,
        state: "pending",
        settled: "running",
        request: Row {
            case: "an instance still coming up, only the hop limit named",
            http_tokens: None,
            http_endpoint: None,
            http_put_response_hop_limit: Some(MIN_HOP_LIMIT),
            http_protocol_ipv6: None,
            expect_http_tokens: NEW_TOKENS,
            expect_http_endpoint: NEW_ENDPOINT,
            expect_http_put_response_hop_limit: MIN_HOP_LIMIT,
            expect_http_protocol_ipv6: NEW_PROTOCOL_IPV6,
        },
    },
    Transient {
        stop_first: true,
        state: "stopping",
        settled: "stopped",
        request: Row {
            case: "an instance on its way down, only httpTokens named",
            http_tokens: Some("required"),
            http_endpoint: None,
            http_put_response_hop_limit: None,
            http_protocol_ipv6: None,
            expect_http_tokens: "required",
            expect_http_endpoint: NEW_ENDPOINT,
            expect_http_put_response_hop_limit: NEW_HOP_LIMIT,
            expect_http_protocol_ipv6: NEW_PROTOCOL_IPV6,
        },
    },
    Transient {
        stop_first: true,
        state: "stopping",
        settled: "stopped",
        request: Row {
            case: "an instance on its way down, the endpoint settings named",
            http_tokens: None,
            http_endpoint: Some("disabled"),
            http_put_response_hop_limit: Some(32),
            http_protocol_ipv6: Some("disabled"),
            expect_http_tokens: NEW_TOKENS,
            expect_http_endpoint: "disabled",
            expect_http_put_response_hop_limit: 32,
            expect_http_protocol_ipv6: "disabled",
        },
    },
];

/// The `message` of a failure body.
fn refusal_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or("<no message>")
        .to_string()
}

/// RULE: the call modifies "the Amazon Lightsail instance metadata parameters on
/// a running or stopped instance", so an instance the clock is still moving —
/// one coming up, or one on its way down — is refused as an operation failure
/// before anything is written: the options it already reports stand, nothing is
/// appended to its operation log, and the identical request is served once that
/// instance has settled.
#[tokio::test]
async fn an_instance_that_is_neither_running_nor_stopped_is_refused() {
    let emulator = Emulator::new();

    for (position, transient) in TRANSIENT.iter().enumerate() {
        let row = &transient.request;
        let case = row.case;
        let name = format!("metadata-transient-{position}");
        create_instance(&emulator, &name).await;
        if transient.stop_first {
            wait_for_state(&emulator, &name, "running").await;
            emulator
                .ok("StopInstance", json!({"instanceName": &name}))
                .await;
        }

        // The instance really is in the state this row is about, and these are
        // the options a refused call has to leave exactly as they are.
        let before = instance(&emulator, &name).await;
        assert_eq!(
            before["state"]["name"].as_str(),
            Some(transient.state),
            "case {case}: expected {name} to be {}, got {before:?}",
            transient.state
        );
        let options_before = before["metadataOptions"].clone();

        let (status, body) = emulator
            .call(
                "UpdateInstanceMetadataOptions",
                update_body(
                    &name,
                    row.http_tokens,
                    row.http_endpoint,
                    row.http_put_response_hop_limit,
                    row.http_protocol_ipv6,
                ),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "OperationFailureException"),
            "case {case}: expected the operation-failure rejection, got {body:?}"
        );
        let answered = refusal_message(&body);
        assert!(
            answered.contains(&format!("The instance {name} is {}", transient.state)),
            "case {case}: expected a message naming the instance and its state '{}', got \
             {answered:?}",
            transient.state
        );
        assert!(
            answered.contains("running or stopped"),
            "case {case}: expected a message naming the two states the call is served for, got \
             {answered:?}"
        );

        // Nothing was written: the options the instance already reported stand,
        // and no entry was appended for the refused call.
        let after = metadata_options(&emulator, &name).await;
        assert_eq!(
            after, options_before,
            "case {case}: a refused request must leave the options alone, expected \
             {options_before:?}, got {after:?}"
        );
        let logged = logged_updates(&emulator, &name).await;
        assert_eq!(
            logged, 0,
            "case {case}: a refused request records nothing, expected 0 {OPERATION_TYPE} \
             entries, got {logged}"
        );

        // And once the instance has settled, the identical request is served:
        // the refusal was about the state, not about the request. A stopped
        // instance processes no metadata traffic, so its selection is in place
        // when the call returns; a running one is still putting it in place,
        // which the options' own `state` member reports — the entry is terminal
        // either way.
        wait_for_state(&emulator, &name, transient.settled).await;
        let answered = emulator
            .ok(
                "UpdateInstanceMetadataOptions",
                update_body(
                    &name,
                    row.http_tokens,
                    row.http_endpoint,
                    row.http_put_response_hop_limit,
                    row.http_protocol_ipv6,
                ),
            )
            .await;
        assert_logged(case, &answered, &name);
        let applied = wait_for_applied(&emulator, &name).await;
        assert_settings(case, &applied, row);
    }
}

// ---------------------------------------------------------------------------
// A partial update modifies exactly the members it names
// ---------------------------------------------------------------------------

/// The four settings an instance's metadata service reports, in the order the
/// request names them: `httpTokens`, `httpEndpoint`,
/// `httpPutResponseHopLimit`, `httpProtocolIpv6`.
type Settings = (&'static str, &'static str, i64, &'static str);

/// One partial update: the selection the instance carries when the call arrives,
/// the members the call names, and the settings it must report afterwards.
struct Partial {
    case: &'static str,
    /// The selection seeded on the instance before the row's own request, named
    /// in full, so every member that request leaves out carries a value that was
    /// SET rather than one the create happened to give it.
    prior: Settings,
    /// The members the request carries; `None` leaves the member out of the body
    /// entirely.
    request: (
        Option<&'static str>,
        Option<&'static str>,
        Option<i64>,
        Option<&'static str>,
    ),
    /// What the instance must report once the call has settled.
    expect: Settings,
}

/// The table. The rows differ along WHICH members the update names, how many it
/// leaves out, where in the selection those sit, and — for each member of this
/// input that targets an enum — WHICH of that enum's two values the instance was
/// carrying when the update arrived, so a member cannot pass by happening to
/// hold the value a reset would land on.
const PARTIAL: &[Partial] = &[
    Partial {
        case: "a hardened instance adjusting only its hop limit",
        prior: ("required", "enabled", 2, "enabled"),
        request: (None, None, Some(MIN_HOP_LIMIT), None),
        expect: ("required", "enabled", MIN_HOP_LIMIT, "enabled"),
    },
    Partial {
        case: "a hardened instance adjusting the endpoint and the hop limit",
        prior: ("required", "enabled", 9, "enabled"),
        request: (None, Some("disabled"), Some(MIN_HOP_LIMIT), None),
        expect: ("required", "disabled", MIN_HOP_LIMIT, "enabled"),
    },
    Partial {
        case: "an instance on optional tokens naming only the IPv6 endpoint",
        prior: ("optional", "disabled", 4, "enabled"),
        request: (None, None, None, Some("disabled")),
        expect: ("optional", "disabled", 4, "disabled"),
    },
    Partial {
        case: "only the token state named",
        prior: ("optional", "disabled", 7, "disabled"),
        request: (Some("required"), None, None, None),
        expect: ("required", "disabled", 7, "disabled"),
    },
    Partial {
        case: "every member named",
        prior: ("required", "enabled", 2, "enabled"),
        request: (
            Some("optional"),
            Some("disabled"),
            Some(MAX_HOP_LIMIT),
            Some("disabled"),
        ),
        expect: ("optional", "disabled", MAX_HOP_LIMIT, "disabled"),
    },
    Partial {
        case: "nothing but the instance named",
        prior: ("required", "disabled", MAX_HOP_LIMIT, "disabled"),
        request: (None, None, None, None),
        expect: ("required", "disabled", MAX_HOP_LIMIT, "disabled"),
    },
];

/// The four settings `options` reports, as the table writes them.
fn reported_settings(options: &Value) -> (Option<&str>, Option<&str>, Option<i64>, Option<&str>) {
    (
        options["httpTokens"].as_str(),
        options["httpEndpoint"].as_str(),
        options["httpPutResponseHopLimit"].as_i64(),
        options["httpProtocolIpv6"].as_str(),
    )
}

/// The same four as the table's expectation, for comparing against
/// [`reported_settings`].
fn expected_settings(
    settings: Settings,
) -> (Option<&'static str>, Option<&'static str>, Option<i64>, Option<&'static str>) {
    (
        Some(settings.0),
        Some(settings.1),
        Some(settings.2),
        Some(settings.3),
    )
}

/// RULE: every member of this request but `instanceName` is optional, and one
/// the request leaves out asks nothing of the metadata service — so a partial
/// update modifies exactly the members it names and each of the others keeps the
/// value the instance already carries, whichever value that is. The two sibling
/// members say so in the model ("If this parameter is not specified, the
/// existing state is maintained"), and `httpTokens`' own default ("the default
/// state is optional") is the state of an instance nobody has configured, not a
/// reset applied by every later update.
#[tokio::test]
async fn a_partial_update_leaves_every_member_it_does_not_name_alone() {
    // ONE emulator for every row: each row addresses its own instance, so an
    // update is also asserted to touch only the instance its request names.
    let emulator = Emulator::new();

    for (position, row) in PARTIAL.iter().enumerate() {
        let case = row.case;
        let name = format!("metadata-partial-{position}");
        running_instance(&emulator, &name).await;

        // The starting point, named in full.
        emulator
            .ok(
                "UpdateInstanceMetadataOptions",
                update_body(
                    &name,
                    Some(row.prior.0),
                    Some(row.prior.1),
                    Some(row.prior.2),
                    Some(row.prior.3),
                ),
            )
            .await;
        let seeded = wait_for_applied(&emulator, &name).await;
        assert_eq!(
            reported_settings(&seeded),
            expected_settings(row.prior),
            "case {case}: expected the instance to start from {:?}, got {:?}",
            row.prior,
            reported_settings(&seeded)
        );

        // The partial update, and what the instance reports once it has settled.
        emulator
            .ok(
                "UpdateInstanceMetadataOptions",
                update_body(
                    &name,
                    row.request.0,
                    row.request.1,
                    row.request.2,
                    row.request.3,
                ),
            )
            .await;
        let applied = wait_for_applied(&emulator, &name).await;
        assert_eq!(
            reported_settings(&applied),
            expected_settings(row.expect),
            "case {case}: expected {:?} after the partial update, got {:?}",
            row.expect,
            reported_settings(&applied)
        );

        // The listing reads the same record the single read does, so neither
        // read path reports a member the request never named.
        let listed = emulator.ok("GetInstances", json!({})).await;
        let entry = listed["instances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected an instances array, got {listed:?}"))
            .iter()
            .find(|entry| entry["name"].as_str() == Some(name.as_str()))
            .unwrap_or_else(|| panic!("case {case}: expected {name} to be listed, got {listed:?}"))
            .clone();
        assert_eq!(
            reported_settings(&entry["metadataOptions"]),
            expected_settings(row.expect),
            "case {case}: expected the listing to report {:?} as well, got {:?}",
            row.expect,
            reported_settings(&entry["metadataOptions"])
        );
    }
}
