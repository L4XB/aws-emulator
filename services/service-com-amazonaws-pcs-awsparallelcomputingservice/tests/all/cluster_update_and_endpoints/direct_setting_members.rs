// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the compute node group members that hold a configuration made
//! DIRECTLY on the group, driven over the awsJson1_0 wire through the same router the
//! emulator serves from, on the harness [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: a member that holds a configuration made directly on a resource is
//! reported only while the resource carries one, and the update path takes it against a
//! target that admits the EMPTY value — so a request carrying that empty value leaves the
//! resource with NO such configuration (every later read reports the member absent), any
//! other value it carries replaces the stored one, and a request that omits the member leaves
//! the stored one alone. Where the CREATE path takes the same member against a target that
//! does not admit the empty value, the empty value is refused and nothing is stored.
//!
//! The rows span every member of that class in this service's model, and for each one the
//! forms the rule generalises over: a first value, a value that replaces it, the empty value,
//! an update that omits the member, and — for a list member — one and several entries.
//!
//! Nothing here waits on the wall clock: a transition this service owes is materialised
//! before the next request is answered.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{call, create_cluster, create_compute_node_group, emulator};

/// One member of the class under test.
struct Member {
    /// The member's name, as the wire spells it.
    name: &'static str,
    /// A value the member can hold.
    first: Value,
    /// A second value, which replaces the first.
    second: Value,
    /// The EMPTY value the member's UPDATE target admits.
    empty: Value,
    /// Whether the member's CREATE target admits that same empty value.
    create_admits_empty: bool,
}

/// Every member of a compute node group whose update target admits the empty value, with the
/// create target that decides whether a create may carry it.
///
/// Source: the members of `UpdateComputeNodeGroupRequest` whose target is an `…OrEmpty` shape
/// paired with the target `CreateComputeNodeGroupRequest` gives the same member
/// (`smithy_query(query="shape",shape="UpdateComputeNodeGroupRequest,CreateComputeNodeGroupRequest")`):
/// `amiId` (`AmiIdOrEmpty`, whose `@pattern` admits the empty string, against the create's
/// `AmiId`, which does not), `securityGroupIds` (`SecurityGroupIdListOrEmpty`, against the
/// create's `SecurityGroupIdList`, which bounds no length either way) and `sshKeyName`
/// (`KeyPairNameOrEmpty`, whose `@length` minimum is 0, against the create's `KeyPairName`,
/// whose minimum is 1).
fn members() -> Vec<Member> {
    vec![
        Member {
            name: "amiId",
            first: json!("ami-0123456789abcdef0"),
            second: json!("ami-00f1e2d3c4b5a6978"),
            empty: json!(""),
            create_admits_empty: false,
        },
        Member {
            name: "securityGroupIds",
            first: json!(["sg-0123456789abcde1"]),
            second: json!(["sg-0123456789abcde2", "sg-0123456789abcde3"]),
            empty: json!([]),
            create_admits_empty: true,
        },
        Member {
            name: "sshKeyName",
            first: json!("pcs-key-alpha"),
            second: json!("pcs-key-beta"),
            empty: json!(""),
            create_admits_empty: false,
        },
    ]
}

/// A cluster that has finished provisioning, so it can take a compute node group: the request
/// after the create observes the resource settled, so there is nothing to wait for.
async fn active_cluster(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(router, "CreateCluster", &create_cluster(name, "SMALL")).await;
    assert_eq!(
        status, 200,
        "setup {name}: expected CreateCluster to be served, got {status} with {created}"
    );
    let id = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, read) = call(router, "GetCluster", &json!({"clusterIdentifier": &id})).await;
    assert_eq!(
        status, 200,
        "setup {name}: expected GetCluster to be served, got {status} with {read}"
    );
    id
}

/// The stored compute node group, as `GetComputeNodeGroup` reports it. Reading it is also what
/// settles a transition a previous request left owed.
async fn stored_group(router: &MultiServiceRouter, cluster: &str, group: &str) -> Value {
    let (status, read) = call(
        router,
        "GetComputeNodeGroup",
        &json!({"clusterIdentifier": cluster, "computeNodeGroupIdentifier": group}),
    )
    .await;
    assert_eq!(
        status, 200,
        "read back {group}: expected GetComputeNodeGroup to be served, got {status} with {read}"
    );
    read["computeNodeGroup"].clone()
}

/// `patch` as a whole `UpdateComputeNodeGroup` request about `group` in `cluster`.
fn update_group_with(cluster: &str, group: &str, patch: &Value) -> Value {
    let mut request = json!({
        "clusterIdentifier": cluster,
        "computeNodeGroupIdentifier": group,
    });
    if let (Some(target), Some(members)) = (request.as_object_mut(), patch.as_object()) {
        for (member, value) in members {
            target.insert(member.clone(), value.clone());
        }
    }
    request
}

/// Assert that `reported` carries `expected` for `member` — a `null` expectation meaning the
/// member is ABSENT from the answer.
fn assert_member(case: &str, where_from: &str, reported: &Value, member: &str, expected: &Value) {
    let got = &reported[member];
    assert_eq!(
        got, expected,
        "case {case} ({where_from}): expected {member} to be {expected}, got {got:?} in \
         {reported}"
    );
}

/// An update that carries none of the members under test, so what it leaves them at is what
/// the rule says an omitted member keeps. It names a member every group holds already, so the
/// update is a change rather than a request for nothing.
fn update_of_another_member() -> Value {
    json!({"scalingConfiguration": {"minInstanceCount": 1, "maxInstanceCount": 5}})
}

#[tokio::test]
async fn an_update_replaces_a_direct_setting_and_its_empty_value_removes_it() {
    let router = emulator();
    let cluster = active_cluster(&router, "direct-settings").await;

    for (index, member) in members().iter().enumerate() {
        let group = format!("direct-{index}");
        let (status, created) = call(
            &router,
            "CreateComputeNodeGroup",
            &create_compute_node_group(&cluster, &group),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: expected the create to be served, got {status} with {created}",
            member.name
        );
        assert_member(
            member.name,
            "the create's answer",
            &created["computeNodeGroup"],
            member.name,
            &json!(null),
        );

        // (case, the members the update carries, what every answer reports for the member
        // under test afterwards). The rows run in order against the one group, so each starts
        // from what the row before it stored.
        let rows: Vec<(String, Value, Value)> = vec![
            (
                format!("{} set by an update", member.name),
                json!({member.name: member.first.clone()}),
                member.first.clone(),
            ),
            (
                format!("an update that omits {} keeps it", member.name),
                update_of_another_member(),
                member.first.clone(),
            ),
            (
                format!("{} replaced by another value", member.name),
                json!({member.name: member.second.clone()}),
                member.second.clone(),
            ),
            (
                format!("the empty value removes {}", member.name),
                json!({member.name: member.empty.clone()}),
                json!(null),
            ),
            (
                format!("{} stays removed when the next update omits it", member.name),
                update_of_another_member(),
                json!(null),
            ),
            (
                format!("{} configured directly again", member.name),
                json!({member.name: member.first.clone()}),
                member.first.clone(),
            ),
        ];

        for (case, patch, expected) in &rows {
            let (status, updated) = call(
                &router,
                "UpdateComputeNodeGroup",
                &update_group_with(&cluster, &group, patch),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: expected the update to be served, got {status} with {updated}"
            );
            assert_member(
                case,
                "the update's answer",
                &updated["computeNodeGroup"],
                member.name,
                expected,
            );

            // The update answered from the STORED record, so the next read answers the same —
            // and that read is what settles the group back to ACTIVE for the next row.
            let read = stored_group(&router, &cluster, &group).await;
            assert_member(case, "GetComputeNodeGroup", &read, member.name, expected);
        }
    }
}

#[tokio::test]
async fn a_create_stores_a_direct_setting_and_takes_the_empty_value_only_where_its_target_admits_one()
{
    let router = emulator();
    let cluster = active_cluster(&router, "created-direct").await;

    for (index, member) in members().iter().enumerate() {
        let group = format!("created-{index}");
        let mut request = create_compute_node_group(&cluster, &group);
        if let Some(target) = request.as_object_mut() {
            target.insert(member.name.to_string(), member.first.clone());
        }
        let (status, created) = call(&router, "CreateComputeNodeGroup", &request).await;
        assert_eq!(
            status, 200,
            "case {} on the create: expected it to be served, got {status} with {created}",
            member.name
        );
        assert_member(
            member.name,
            "the create's answer",
            &created["computeNodeGroup"],
            member.name,
            &member.first,
        );
        let read = stored_group(&router, &cluster, &group).await;
        assert_member(
            member.name,
            "GetComputeNodeGroup",
            &read,
            member.name,
            &member.first,
        );

        // The same member carrying the EMPTY value on the create, which only a create target
        // that admits it takes: where it does, the created group carries no such
        // configuration; where it does not, the modelled constraint refuses the create and
        // nothing of it is stored.
        let empty_group = format!("created-empty-{index}");
        let mut request = create_compute_node_group(&cluster, &empty_group);
        if let Some(target) = request.as_object_mut() {
            target.insert(member.name.to_string(), member.empty.clone());
        }
        let (status, answer) = call(&router, "CreateComputeNodeGroup", &request).await;
        if member.create_admits_empty {
            assert_eq!(
                status, 200,
                "case {} empty on the create: expected it to be served, got {status} with \
                 {answer}",
                member.name
            );
            assert_member(
                member.name,
                "the create's answer",
                &answer["computeNodeGroup"],
                member.name,
                &json!(null),
            );
            let read = stored_group(&router, &cluster, &empty_group).await;
            assert_member(member.name, "GetComputeNodeGroup", &read, member.name, &json!(null));
        } else {
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {} empty on the create: expected it to be refused, got {status} with \
                 {answer}",
                member.name
            );
            let (status, read) = call(
                &router,
                "GetComputeNodeGroup",
                &json!({
                    "clusterIdentifier": &cluster,
                    "computeNodeGroupIdentifier": &empty_group,
                }),
            )
            .await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {} empty on the create: expected no group to have been stored, got \
                 {status} with {read}",
                member.name
            );
        }
    }
}
