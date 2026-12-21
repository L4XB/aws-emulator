// SPDX-License-Identifier: CC0-1.0

//! What AWS Context says about a connection a request REFERENCES from an agent context's
//! `connectionMappings`, rather than one it addresses.
//!
//! One rule: `ConnectionMapping.connectionId` is "The connection, by its ID (which starts
//! with `conn-`) or its full ARN … AWS Context resolves an ID to an ARN in your account and
//! the current Region", so the modelled 404 reports that ARN — in `message` and in
//! `resourceId` alike — and states both ways the reference can fail without choosing
//! between them, because the member's requirement is that each entry "must exist, be owned
//! by your account, and be ACTIVE" and no held connection answers which of the three the
//! request broke. A connection the request ADDRESSES is a different class: that refusal
//! names the identifier as sent, which the last case below contrasts.
//!
//! The rows differ along the identifier FORM the mapping carried (bare id, this account's
//! ARN, another account's ARN), the POSITION of the offending entry, and the OPERATION
//! that resolves it (`CreateAgentContext`, `UpdateAgentContext`).

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, GetConnectionInput, UpdateAgentContextInput,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, GET_CONNECTION_INPUT_SCHEMA,
    UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
};

use crate::context_wire::{expected_connection_arn, mapping, Wire};

/// A `ConnectionIdentifier` satisfying the member's pattern that names nothing.
const ABSENT: &str = "conn-0000000000000000000000000000ffff";

/// `ResourceType`'s value for a connection, which the model lists among its values.
const CONNECTION: &str = "connection";

/// The 404 for a referenced connection reports the resolved ARN in both the sentence and
/// `resourceId`, whatever form the mapping carried and whichever operation resolved it.
#[tokio::test]
async fn a_referenced_connection_this_account_cannot_map_reports_its_arn() {
    let wire = Wire::new();
    let held = wire.create_connection("a held connection", "my-source").await;
    let stored: CreateAgentContextOutput = wire
        .served(
            "an agent context to update",
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&held.id)],
                ..Default::default()
            },
            201,
        )
        .await;

    // (case, the identifiers the mappings carry, the reference the refusal must report)
    let rows: &[(&str, Vec<String>, String)] = &[
        (
            "a bare id, as the only entry",
            vec![ABSENT.to_string()],
            expected_connection_arn(ABSENT),
        ),
        (
            "this account's ARN form of the same id",
            vec![expected_connection_arn(ABSENT)],
            expected_connection_arn(ABSENT),
        ),
        (
            "a bare id behind a held connection",
            vec![held.id.clone(), ABSENT.to_string()],
            expected_connection_arn(ABSENT),
        ),
        (
            "another account's ARN, which is already a reference of its own",
            vec![format!(
                "arn:aws:context:us-west-2:123456789012:connection/{}",
                held.id
            )],
            format!(
                "arn:aws:context:us-west-2:123456789012:connection/{}",
                held.id
            ),
        ),
    ];

    for (case, identifiers, reference) in rows {
        let mappings = identifiers.iter().map(|id| mapping(id)).collect::<Vec<_>>();
        for operation in ["CreateAgentContext", "UpdateAgentContext"] {
            let case = format!("{case} on {operation}");
            let (status, members) = if operation == "CreateAgentContext" {
                wire.refused_members(
                    &case,
                    operation,
                    CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                    &CreateAgentContextInput {
                        connection_mappings: mappings.clone(),
                        ..Default::default()
                    },
                )
                .await
            } else {
                wire.refused_members(
                    &case,
                    operation,
                    UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
                    &UpdateAgentContextInput {
                        agent_context_id: stored.id.clone(),
                        connection_mappings: Some(mappings.clone()),
                        ..Default::default()
                    },
                )
                .await
            };

            let expected = format!("Connection does not exist or is not accessible: {reference}");
            let code = members.get("__type").map(String::as_str).unwrap_or_default();
            let message = members.get("message").map(String::as_str).unwrap_or_default();
            assert_eq!(
                (status, code.rsplit('#').next().unwrap_or_default(), message),
                (404, "ResourceNotFoundException", expected.as_str()),
                "case {case:?}: expected the modelled 404 stating {expected:?}, got \
                 ({status}, {code:?}, {message:?})"
            );
            assert_eq!(
                members.get("resourceId").map(String::as_str),
                Some(reference.as_str()),
                "case {case:?}: expected resourceId to report the resolved reference \
                 {reference:?}, got {:?}",
                members.get("resourceId")
            );
            assert_eq!(
                members.get("resourceType").map(String::as_str),
                Some(CONNECTION),
                "case {case:?}: expected resourceType {CONNECTION:?}, got {:?}",
                members.get("resourceType")
            );
        }
    }
}

/// The connection a read ADDRESSES is refused by the other sentence: the kind, then the
/// identifier as sent. Both sentences are about a connection this account does not hold,
/// so this is what keeps the reference class distinct rather than a reworded copy.
#[tokio::test]
async fn an_addressed_connection_is_refused_by_the_identifier_the_request_sent() {
    let wire = Wire::new();
    let rows: &[(&str, String)] = &[
        ("bare id", ABSENT.to_string()),
        ("full ARN", expected_connection_arn(ABSENT)),
    ];

    for (case, identifier) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetConnection",
                GET_CONNECTION_INPUT_SCHEMA,
                &GetConnectionInput {
                    connection_id: identifier.clone(),
                },
            )
            .await;
        let expected = format!("Connection not found: {identifier}");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
        );
    }
}
