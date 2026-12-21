// SPDX-License-Identifier: CC0-1.0

//! `StartRemediationExecution`: how the clause about a resource-key list past its maximum
//! QUOTES the list the request carried.
//!
//! The rule pinned here: this refusal quotes the submitted list element by element
//! (`[<element>, <element>, …]`), and each element of it is quoted as the MODELLED
//! STRUCTURE the request carried — `ResourceKey(resourceType=<type>, resourceId=<id>)`, the
//! shape's own name over the members the request set — rather than as the object the
//! request was read into, which is how the refusals this service states at the protocol
//! boundary quote such an element (`submitted_list_and_exception_read_refusals` pins
//! those).
//!
//! The table spans what the rule generalises over: how far past the maximum the list runs
//! and which resource types and ids its keys name.
//!
//! Every case drives the emulator the way a client does, through the same
//! `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_connectors::refusal;
use crate::config_setup_and_rule_loop::Emulator;

/// The published maximum of `ResourceKeys`
/// (`smithy_query(query="shape", shape="ResourceKeys")`: `@length` min 1, max 100).
const MAX_RESOURCE_KEYS: usize = 100;

/// Resource types a key names, from `smithy_query(query="shape", shape="ResourceType")`.
const SNS_TOPIC: &str = "AWS::SNS::Topic";
/// See [`SNS_TOPIC`].
const S3_BUCKET: &str = "AWS::S3::Bucket";

/// The `ResourceKey` member names, as the model declares them
/// (`smithy_query(query="shape", shape="ResourceKey")`: `resourceType` and `resourceId`).
const DECLARED_MEMBERS: [&str; 2] = ["resourceType", "resourceId"];

#[tokio::test]
async fn a_resource_key_list_clause_quotes_each_key_as_the_structure_it_is() {
    // (case, the resource type the keys name, how many keys the request carries)
    let cases: [(&str, &str, usize); 3] = [
        ("one past the maximum", SNS_TOPIC, MAX_RESOURCE_KEYS + 1),
        ("well past the maximum", S3_BUCKET, MAX_RESOURCE_KEYS + 37),
        (
            "one past the maximum, another type",
            S3_BUCKET,
            MAX_RESOURCE_KEYS + 1,
        ),
    ];

    let emulator = Emulator::new();
    for (case, resource_type, submitted) in cases {
        let ids: Vec<String> = (0..submitted)
            .map(|index| format!("remediated-resource-{index:03}"))
            .collect();
        let keys: Vec<Value> = ids
            .iter()
            .map(|resource_id| json!({ "resourceType": resource_type, "resourceId": resource_id }))
            .collect();

        let (status, code, message) = refusal(
            &emulator,
            "StartRemediationExecution",
            &json!({ "ConfigRuleName": "remediated-rule", "ResourceKeys": keys }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a list past its declared maximum is refused, got {status} {code} \
             with {message:?}"
        );

        let quoted: Vec<String> = ids
            .iter()
            .map(|resource_id| {
                let [resource_type_member, resource_id_member] = DECLARED_MEMBERS;
                format!(
                    "ResourceKey({resource_type_member}={resource_type}, \
                     {resource_id_member}={resource_id})"
                )
            })
            .collect();
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'resourceKeys' failed to satisfy \
             constraint: Member must have length less than or equal to {MAX_RESOURCE_KEYS}",
            quoted.join(", "),
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause to quote each submitted key as the structure \
             it is, got {message:?}"
        );
        // The size summary is text no service emits, so it appears nowhere.
        assert!(
            !message.contains(" items"),
            "case {case:?}: the clause states the list and not its size, got {message:?}"
        );
    }
}
