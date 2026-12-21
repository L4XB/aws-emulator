// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of "this host names BOTH placement mechanisms", at both operations
//! that accept a `HostInfoForCreate`.
//!
//! THE RULE under test: a host names both placement mechanisms exactly when both of the
//! members that name one are PRESENT — `placementGroupId`, "The unique ID of the placement
//! group where the host is placed", and `dedicatedHostId`, "The unique ID of the Amazon
//! EC2 Dedicated Host" (`smithy_query(query="shape", shape="HostInfoForCreate")`) — and
//! such a host draws exactly ONE refusal, the one named for the host's own member path,
//! whatever the two ids name: "You cannot use `dedicatedHostId` and `placementGroupId`
//! together in the same `HostInfoForCreate` object. This results in a
//! `ValidationException` response." (`HostInfoForCreate` doc). Because the pair is never
//! usable, NEITHER id is resolved against the account's own Amazon EC2 store for such a
//! host, so an id nothing holds draws no second entry beside the pair's own.
//!
//! Both operations read the pair through the same predicate, so the table below is driven
//! through `CreateEnvironment` — where the host is one `hosts` entry, refused at
//! `hosts[<index>]` — and through `CreateEnvironmentHost` — where it is the single `host`,
//! refused at `host`. The rows span what the reading generalises over: which of the two
//! ids the account HOLDS and which it does not (so resolvability cannot change the
//! reading), and, as the contrast the predicate has to stay narrow enough for, a host
//! naming only ONE of the members, whose id IS resolved and is refused under the member
//! that named it.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_evs_amazonelasticvmwareservice::state::{
    VALIDATION_FAILURE_PREFIX, VALIDATION_FAILURE_SEPARATOR,
};

use crate::environment_lifecycle::{
    call, create_settled, emulator, error_type, four_hosts, Emulator, HOST_KEY_PAIR_NAME,
};

/// A placement group id the account's own Amazon EC2 store HOLDS below, in the short (8
/// hexadecimal digits) form `PlacementGroupId`'s own `^pg-[a-f0-9]{8}([a-f0-9]{9})?$`
/// publishes.
const HELD_GROUP_ID: &str = "pg-0a1b2c3d";
/// A placement group id nothing holds, in the long (17 digits) form that same pattern
/// publishes.
const UNHELD_GROUP_ID: &str = "pg-0123456789abcdef0";
/// A Dedicated Host id the account's own Amazon EC2 store HOLDS below, in the short form
/// `DedicatedHostId`'s own `^h-[a-f0-9]{8}([a-f0-9]{9})?$` publishes.
const HELD_HOST_ID: &str = "h-4e5f6a7b";
/// A Dedicated Host id nothing holds, in the long form that same pattern publishes.
const UNHELD_HOST_ID: &str = "h-0123456789abcdef0";

/// The EC2 bare metal instance type every host below runs on.
const INSTANCE_TYPE: &str = "i4i.metal";

/// What one host of a row names beyond the members every host carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// Both members, each naming a resource the account holds.
    BothHeld,
    /// Both members, each naming an id nothing holds.
    BothUnheld,
    /// Both members: the placement group the account holds, and a Dedicated Host it does
    /// not.
    HeldGroupUnheldHost,
    /// Both members: a placement group the account does not hold, and the Dedicated Host
    /// it holds.
    UnheldGroupHeldHost,
    /// Only `placementGroupId`, naming a group nothing holds.
    UnheldGroupOnly,
    /// Only `dedicatedHostId`, naming a Dedicated Host nothing holds.
    UnheldHostOnly,
    /// Only `placementGroupId`, naming the group the account holds.
    HeldGroupOnly,
}

impl Placement {
    /// The members this placement puts on the host.
    fn members(self) -> Value {
        match self {
            Self::BothHeld => json!({
                "placementGroupId": HELD_GROUP_ID,
                "dedicatedHostId": HELD_HOST_ID,
            }),
            Self::BothUnheld => json!({
                "placementGroupId": UNHELD_GROUP_ID,
                "dedicatedHostId": UNHELD_HOST_ID,
            }),
            Self::HeldGroupUnheldHost => json!({
                "placementGroupId": HELD_GROUP_ID,
                "dedicatedHostId": UNHELD_HOST_ID,
            }),
            Self::UnheldGroupHeldHost => json!({
                "placementGroupId": UNHELD_GROUP_ID,
                "dedicatedHostId": HELD_HOST_ID,
            }),
            Self::UnheldGroupOnly => json!({ "placementGroupId": UNHELD_GROUP_ID }),
            Self::UnheldHostOnly => json!({ "dedicatedHostId": UNHELD_HOST_ID }),
            Self::HeldGroupOnly => json!({ "placementGroupId": HELD_GROUP_ID }),
        }
    }
}

/// What a row expects of the operation it is driven through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Served: HTTP 200, and the host is really stored.
    Served,
    /// Refused with a `ValidationException` whose `fieldList` names exactly the host's own
    /// member path with each of these suffixes appended — `""` being that path itself.
    Refused(&'static [&'static str]),
}

/// (the case, what the host names, what the operation answers).
///
/// One table, driven through both operations, because both read the pair the same way.
fn rows() -> Vec<(&'static str, Placement, Expected)> {
    vec![
        (
            "both members, each naming a resource the account holds",
            Placement::BothHeld,
            Expected::Refused(&[""]),
        ),
        (
            "both members, each naming an id nothing holds",
            Placement::BothUnheld,
            Expected::Refused(&[""]),
        ),
        (
            "both members: a held placement group and a Dedicated Host nothing holds",
            Placement::HeldGroupUnheldHost,
            Expected::Refused(&[""]),
        ),
        (
            "both members: a placement group nothing holds and a held Dedicated Host",
            Placement::UnheldGroupHeldHost,
            Expected::Refused(&[""]),
        ),
        (
            "only placementGroupId, naming a group nothing holds",
            Placement::UnheldGroupOnly,
            Expected::Refused(&[".placementGroupId"]),
        ),
        (
            "only dedicatedHostId, naming a Dedicated Host nothing holds",
            Placement::UnheldHostOnly,
            Expected::Refused(&[".dedicatedHostId"]),
        ),
        (
            "only placementGroupId, naming the group the account holds",
            Placement::HeldGroupOnly,
            Expected::Served,
        ),
    ]
}

/// Assert that `body` is the refusal a row expects: HTTP 400, a `ValidationException`,
/// and exactly one `fieldList` entry per expected member path — so a host that names the
/// pair draws the pair's entry and NOTHING else — with the top-level `message` joining
/// exactly those entries.
///
/// `prefix` is the path the operation names its host by (`hosts[0]` or `host`) and each
/// suffix is appended to it, `""` being that path itself. The aggregation rule itself is
/// `tests/all/create_environment_validation.rs`'s.
fn assert_refused(case: &str, status: u16, body: &Value, prefix: &str, suffixes: &[&str]) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} ({}) {body}",
        error_type(body)
    );
    assert!(
        error_type(body).contains("ValidationException"),
        "case {case:?}: expected a ValidationException, got {}",
        error_type(body)
    );
    let entries = body["fieldList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no fieldList in {body}"));
    let names: BTreeSet<String> = entries
        .iter()
        .filter_map(|entry| entry["name"].as_str().map(str::to_string))
        .collect();
    let expected: BTreeSet<String> = suffixes
        .iter()
        .map(|suffix| format!("{prefix}{suffix}"))
        .collect();
    assert_eq!(
        names, expected,
        "case {case:?}: expected one fieldList entry per failed precondition ({expected:?}), got \
         {names:?} in {body}"
    );
    assert_eq!(
        entries.len(),
        expected.len(),
        "case {case:?}: expected {} fieldList entries, got {} in {body}",
        expected.len(),
        entries.len()
    );
    let texts: Vec<&str> = entries
        .iter()
        .map(|entry| {
            entry["message"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a fieldList entry with no message: {entry}")
            })
        })
        .collect();
    let joined = format!(
        "{VALIDATION_FAILURE_PREFIX}{}",
        texts.join(VALIDATION_FAILURE_SEPARATOR)
    );
    assert_eq!(
        body["message"],
        json!(joined),
        "case {case:?}: expected the message to join every fieldList entry ({joined:?}), got {}",
        body["message"]
    );
}

/// Write the placement group and the Dedicated Host the rows call HELD into the account's
/// own Amazon EC2 store — the store Amazon EVS resolves a host's placement references
/// against, because it creates neither resource itself.
///
/// The group carries the `cluster` strategy, one of the two a host may be placed in ("You
/// can use the `placementGroupId` parameter to specify a cluster or partition placement
/// group", `CreateEnvironmentHost` doc), so a host naming it alone is placeable.
fn register_held_placement(emulator: &Emulator) {
    let ec2_state = ec2::state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries the account's EC2 store");
    let mut store = ec2_state.lock();
    store.placement_groups.insert(
        HELD_GROUP_ID.to_string(),
        ec2::ops::types::PlacementGroup {
            group_id: Some(HELD_GROUP_ID.to_string()),
            group_name: Some("evs-pair-predicate".to_string()),
            state: Some(ec2::state::PLACEMENT_GROUP_STATE_AVAILABLE.to_string()),
            strategy: Some(ec2::state::PLACEMENT_STRATEGY_CLUSTER.to_string()),
            ..Default::default()
        },
    );
    store.dedicated_hosts.insert(
        HELD_HOST_ID.to_string(),
        ec2::ops::types::Host {
            host_id: Some(HELD_HOST_ID.to_string()),
            ..Default::default()
        },
    );
}

/// How many hosts the environment holds, so a refused host create can be shown to have
/// stored none.
async fn host_count(emulator: &Emulator, case: &str, environment_id: &str) -> usize {
    let (status, body) = call(
        emulator,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentHosts expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .len()
}

/// RULE, at `CreateEnvironment`: a `hosts` entry naming both placement members is refused
/// once, at the entry's own path, and has neither of its ids resolved.
#[tokio::test]
async fn a_create_environment_entry_naming_both_placement_members_is_refused_once() {
    for (case, placement, expected) in rows() {
        // One store per row: the environment a served row creates is the only one of its
        // account, so a refused row can be shown to have created nothing at all.
        let emulator = emulator();
        register_held_placement(&emulator);
        let mut request = emulator.create_request(Some("placement-pair-predicate"));
        request["hosts"] = four_hosts(placement.members());
        let (status, body) = call(&emulator, "CreateEnvironment", &request).await;

        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: CreateEnvironment expected HTTP 200, got {status} ({}) {body}",
                    error_type(&body)
                );
                let environment_id = body["environment"]["environmentId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
                    .to_string();
                crate::environment_lifecycle::settle(&emulator);
                assert_eq!(
                    host_count(&emulator, case, &environment_id).await,
                    4,
                    "case {case:?}: the served create must hold its four hosts"
                );
            }
            Expected::Refused(suffixes) => {
                assert_refused(case, status, &body, "hosts[0]", suffixes);
                assert_eq!(
                    crate::create_environment_validation::environment_count(&emulator).await,
                    0,
                    "case {case:?}: a refused create must store no environment"
                );
            }
        }
    }
}

/// RULE, at `CreateEnvironmentHost`: the single `host` naming both placement members is
/// refused once, at `host`, and has neither of its ids resolved.
#[tokio::test]
async fn a_create_environment_host_naming_both_placement_members_is_refused_once() {
    for (case, placement, expected) in rows() {
        let emulator = emulator();
        register_held_placement(&emulator);
        let environment_id = create_settled(&emulator, Some("placement-pair-predicate")).await;
        let mut host = json!({
            "hostName": "esx-pair",
            "keyName": HOST_KEY_PAIR_NAME,
            "instanceType": INSTANCE_TYPE,
        });
        for (member, value) in placement
            .members()
            .as_object()
            .expect("the row's members are an object")
        {
            host[member] = value.clone();
        }
        let (status, body) = call(
            &emulator,
            "CreateEnvironmentHost",
            &json!({ "environmentId": environment_id, "host": host }),
        )
        .await;

        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: CreateEnvironmentHost expected HTTP 200, got {status} ({}) \
                     {body}",
                    error_type(&body)
                );
                assert_eq!(
                    host_count(&emulator, case, &environment_id).await,
                    1,
                    "case {case:?}: the served host create must store its host"
                );
            }
            Expected::Refused(suffixes) => {
                assert_refused(case, status, &body, "host", suffixes);
                assert_eq!(
                    host_count(&emulator, case, &environment_id).await,
                    0,
                    "case {case:?}: a refused host create must store no host"
                );
            }
        }
    }
}
