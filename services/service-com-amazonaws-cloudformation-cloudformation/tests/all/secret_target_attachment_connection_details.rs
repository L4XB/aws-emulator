// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::SecretsManager::SecretTargetAttachment` a stack declares really does, read
//! back through AWS Secrets Manager's own wire with that service, Amazon RDS and
//! CloudFormation mounted on one engine.
//!
//! RULE: an attachment between a secret and a database resource MERGES the connection details
//! the service that owns the target published for it — the engine it runs, the host and the
//! port a client dials, and the identifier the target is held under — into the value that
//! secret already holds, leaving every key the secret carried untouched; the resource's own
//! identity is the ARN of that secret, which is what `Ref` and `Fn::GetAtt <attachment>.Id`
//! resolve to; and removing the attachment takes exactly the keys it contributed away again.
//!
//! That is the whole point of the type: a client reads ONE secret and gets both the
//! credentials and where to use them. A stack that reported the resource created while
//! nothing wrote them leaves a secret holding a user name and a password and no address at
//! all, so nothing that deployed the documented database-plus-secret pattern can connect.
//!
//! RULE (the same read, one level up): every entry of a settled stack's `Stacks[].Outputs`
//! carries an `OutputValue` beside its `OutputKey` — the value the declared output resolved to
//! out of the stack's own state — so a client's
//! `{o["OutputKey"]: o["OutputValue"] for o in stack["Outputs"]}` read never raises. Every
//! output of this suite's stack is asserted to carry one, whichever intrinsic its `Value`
//! declares.
//!
//! The rows differ along what the first rule generalises over: WHICH KIND of database the
//! attachment names, which decides the read that reports it (a DB INSTANCE, reported with its
//! address inside its own `Endpoint` structure, and a DB CLUSTER, which reports its address
//! and its port flat) and the identifier key the merged value carries
//! (`dbInstanceIdentifier` against `dbClusterIdentifier`). Every expected value is computed
//! from what the row declares plus what the stack published for the target, never read back
//! out of the secret being checked.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, list_members, member, output_value, router, settled_stack, xml_text,
};
use crate::stack_owned_secret_teardown::secretsmanager;

/// The stack every row is deployed in: one deployment is what the rule is about, so the rows
/// are resources of ONE stack rather than a stack each.
const STACK: &str = "secret-target-attachment";

/// One declared attachment of the stack, with the target it names.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The logical id the secret is declared under, which also names its outputs.
    secret: &'static str,
    /// The user name the secret's declared document carries, which the attachment must leave
    /// exactly where it is.
    username: &'static str,
    /// The logical id the target is declared under.
    target: &'static str,
    /// The target's `Type`, which is also the attachment's `TargetType`.
    target_type: &'static str,
    /// The identifier the target is declared under, which is its physical id.
    target_identifier: &'static str,
    /// The engine the target declares, which the owning service reports back and the merged
    /// value carries under `engine`.
    engine: &'static str,
    /// The key the merged value carries the target's identifier under.
    identifier_key: &'static str,
    /// The target's remaining declared properties, as the JSON text the template carries.
    target_properties: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a secret holding a generated password beside a user name,
        // attached to a DB INSTANCE, which reports its address inside its own `Endpoint`
        // structure.
        case: "a db instance target",
        secret: "InstanceSecret",
        username: "instanceadmin",
        target: "Database",
        target_type: "AWS::RDS::DBInstance",
        target_identifier: "attachment-probe-db",
        engine: "mysql",
        identifier_key: "dbInstanceIdentifier",
        target_properties: r#"{
            "DBInstanceIdentifier": "attachment-probe-db",
            "Engine": "mysql",
            "DBInstanceClass": "db.t4g.micro",
            "AllocatedStorage": "20"
        }"#,
    },
    Row {
        // The same rule over the other kind of target: a DB CLUSTER, which reports its
        // address and its port as members of its own record rather than inside an `Endpoint`
        // structure, and whose identifier the merged value carries under the cluster's own
        // key.
        case: "a db cluster target",
        secret: "ClusterSecret",
        username: "clusteradmin",
        target: "Cluster",
        target_type: "AWS::RDS::DBCluster",
        target_identifier: "attachment-probe-cluster",
        engine: "aurora-mysql",
        identifier_key: "dbClusterIdentifier",
        target_properties: r#"{
            "DBClusterIdentifier": "attachment-probe-cluster",
            "Engine": "aurora-mysql",
            "MasterUsername": "clusteradmin",
            "MasterUserPassword": "a-declared-example"
        }"#,
    },
];

/// The output key a row's secret ARN is published under.
fn secret_output(row: &Row) -> String {
    format!("{}Arn", row.secret)
}

/// The output key a row's `Ref` of the attachment is published under.
fn attachment_ref_output(row: &Row) -> String {
    format!("{}AttachmentRef", row.target)
}

/// The output key a row's `Fn::GetAtt <attachment>.Id` is published under.
fn attachment_id_output(row: &Row) -> String {
    format!("{}AttachmentId", row.target)
}

/// The output key the address the target published is read back under.
fn host_output(row: &Row) -> String {
    format!("{}Host", row.target)
}

/// The output key the port it published is read back under.
fn port_output(row: &Row) -> String {
    format!("{}Port", row.target)
}

/// The logical id a row's attachment is declared under.
fn attachment(row: &Row) -> String {
    format!("{}Attachment", row.target)
}

/// The secret and the target of every row, which both templates below declare.
fn resources() -> serde_json::Map<String, Value> {
    let mut resources = serde_json::Map::new();
    for row in ROWS {
        resources.insert(
            row.secret.to_string(),
            json!({
                "Type": "AWS::SecretsManager::Secret",
                "Properties": {
                    "GenerateSecretString": {
                        "SecretStringTemplate": format!("{{\"username\":\"{}\"}}", row.username),
                        "GenerateStringKey": "password",
                        "PasswordLength": 24
                    }
                },
            }),
        );
        let properties: Value = serde_json::from_str(row.target_properties)
            .unwrap_or_else(|error| panic!("case {:?}: {error}", row.case));
        resources.insert(
            row.target.to_string(),
            json!({ "Type": row.target_type, "Properties": properties }),
        );
    }
    resources
}

/// The outputs both templates publish: each secret's ARN and each target's published address
/// and port, every one of them a value the attachment's own contract is checked against.
fn outputs() -> serde_json::Map<String, Value> {
    let mut outputs = serde_json::Map::new();
    for row in ROWS {
        outputs.insert(secret_output(row), json!({"Value": {"Ref": row.secret}}));
        outputs.insert(
            host_output(row),
            json!({"Value": {"Fn::GetAtt": [row.target, "Endpoint.Address"]}}),
        );
        outputs.insert(
            port_output(row),
            json!({"Value": {"Fn::GetAtt": [row.target, "Endpoint.Port"]}}),
        );
    }
    outputs
}

/// The template that declares the attachments, publishing each one's `Ref` and its `Id`
/// attribute beside the values above.
fn template_with_attachments() -> String {
    let mut resources = resources();
    let mut outputs = outputs();
    for row in ROWS {
        resources.insert(
            attachment(row),
            json!({
                "Type": "AWS::SecretsManager::SecretTargetAttachment",
                "Properties": {
                    "SecretId": {"Ref": row.secret},
                    "TargetId": {"Ref": row.target},
                    "TargetType": row.target_type,
                },
            }),
        );
        outputs.insert(
            attachment_ref_output(row),
            json!({"Value": {"Ref": attachment(row)}}),
        );
        outputs.insert(
            attachment_id_output(row),
            json!({"Value": {"Fn::GetAtt": [attachment(row), "Id"]}}),
        );
    }
    json!({"Resources": resources, "Outputs": outputs}).to_string()
}

/// The SAME stack with every attachment dropped: what an update that removes the resource
/// leaves of the secret is the inverse half of the rule.
fn template_without_attachments() -> String {
    json!({"Resources": resources(), "Outputs": outputs()}).to_string()
}

/// The value AWS Secrets Manager holds for `secret_id`, as the JSON object a client parses the
/// `SecretString` into.
async fn held_value(
    router: &MultiServiceRouter,
    case: &str,
    secret_id: &str,
) -> serde_json::Map<String, Value> {
    let (status_code, answered) =
        secretsmanager(router, "GetSecretValue", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected Secrets Manager to serve the secret the stack created, got \
         {status_code} {answered}"
    );
    let value = answered
        .get("SecretString")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no SecretString in {answered}"));
    match serde_json::from_str(value) {
        Ok(Value::Object(held)) => held,
        other => panic!("case {case:?}: expected a JSON object value, got {other:?}"),
    }
}

/// The keys one held value carries.
fn keys(held: &serde_json::Map<String, Value>) -> BTreeSet<String> {
    held.keys().cloned().collect()
}

/// The keys a secret carrying only its own credentials has.
fn credential_keys() -> BTreeSet<String> {
    ["username".to_string(), "password".to_string()]
        .into_iter()
        .collect()
}

#[tokio::test]
async fn a_target_attachment_writes_the_targets_connection_details_into_its_secret() {
    let router = router();
    let (status_code, body) =
        create_stack(&router, STACK, &template_with_attachments(), &[]).await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack(&router, "the stack", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "expected the create to complete, got {described}"
    );

    // Every declared output of a settled stack carries the value it resolved to, whichever
    // intrinsic its `Value` states: a client that indexes `OutputValue` on each entry reads a
    // value for every one of them.
    let entries = list_members(&described, "Outputs");
    assert_eq!(
        entries.len(),
        outputs().len() + 2 * ROWS.len(),
        "expected one entry per declared output, got {described}"
    );
    for entry in &entries {
        let key = xml_text(entry, "OutputKey").unwrap_or_default();
        assert!(
            xml_text(entry, "OutputValue").is_some(),
            "case {key:?}: expected the output to carry its resolved OutputValue, got {entry}"
        );
    }

    for row in ROWS {
        let case = row.case;
        let arn = output_value(&described, &secret_output(row))
            .unwrap_or_else(|| panic!("case {case:?}: no secret ARN in {described}"));
        let host = output_value(&described, &host_output(row))
            .unwrap_or_else(|| panic!("case {case:?}: no target address in {described}"));
        let port = output_value(&described, &port_output(row))
            .unwrap_or_else(|| panic!("case {case:?}: no target port in {described}"))
            .parse::<u64>()
            .unwrap_or_else(|error| panic!("case {case:?}: the published port is a number: {error}"));

        // The attachment's identity is the ARN of the secret it attached the target to, which
        // is the handle a consumer of the stack's output calls Secrets Manager with.
        for (described_as, key) in [
            ("Ref", attachment_ref_output(row)),
            ("Fn::GetAtt Id", attachment_id_output(row)),
        ] {
            let published = output_value(&described, &key);
            assert_eq!(
                published.as_deref(),
                Some(arn.as_str()),
                "case {case:?}: expected {described_as} of the attachment to be the secret ARN \
                 {arn:?}, got {published:?}"
            );
        }

        let held = held_value(&router, case, &arn).await;
        let mut expected = credential_keys();
        expected.extend(
            ["engine", "host", "port", row.identifier_key]
                .into_iter()
                .map(ToString::to_string),
        );
        assert_eq!(
            keys(&held),
            expected,
            "case {case:?}: expected the credentials beside the connection details, got {held:?}"
        );
        assert_eq!(
            held.get("username").and_then(Value::as_str),
            Some(row.username),
            "case {case:?}: expected the declared user name to be left where it is, got {held:?}"
        );
        assert_eq!(
            held.get("engine").and_then(Value::as_str),
            Some(row.engine),
            "case {case:?}: expected the target's engine, got {held:?}"
        );
        assert_eq!(
            held.get("host").and_then(Value::as_str),
            Some(host.as_str()),
            "case {case:?}: expected the address the target published, got {held:?}"
        );
        assert_eq!(
            held.get("port").and_then(Value::as_u64),
            Some(port),
            "case {case:?}: expected the port the target published, as a number, got {held:?}"
        );
        assert_eq!(
            held.get(row.identifier_key).and_then(Value::as_str),
            Some(row.target_identifier),
            "case {case:?}: expected the identifier the target is held under, got {held:?}"
        );
    }

    // The inverse half: an update that drops the attachments takes exactly the keys they
    // contributed away again, leaving each secret with the value it carried before.
    let (status_code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &template_without_attachments()),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "UpdateStack must answer 200, got {status_code} {body}"
    );
    let updated = settled_stack(&router, "the update", STACK).await;
    assert_eq!(
        xml_text(&updated, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "expected the update to complete, got {updated}"
    );
    for row in ROWS {
        let case = row.case;
        let arn = output_value(&updated, &secret_output(row))
            .unwrap_or_else(|| panic!("case {case:?}: no secret ARN in {updated}"));
        let held = held_value(&router, case, &arn).await;
        assert_eq!(
            keys(&held),
            credential_keys(),
            "case {case:?}: expected the removal to leave the credentials alone, got {held:?}"
        );
        assert_eq!(
            held.get("username").and_then(Value::as_str),
            Some(row.username),
            "case {case:?}: expected the declared user name to survive the removal, got {held:?}"
        );
    }
}
