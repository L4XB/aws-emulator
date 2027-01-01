// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller HAND THIS SERVICE the IAM roles a topic rule's actions name.
//!
//! A rule's action does not reach its target as whoever wrote the rule: each action names "the
//! ARN of the IAM role that grants access to" its target and AWS IoT acts AS that role
//! ([`crate::state::rule_action_role`]). Handing a service a role is the IAM action
//! [`PASS_ROLE_ACTION`] performed on the ROLE, which AWS keeps separate from the permission to
//! make the call itself — "to pass a role to a service, a user must have permission to pass the
//! role to the service" — so a caller whose identity-based policies allow it to write the rule
//! but say nothing about `iam:PassRole` for a role the rule's actions name is refused
//! `AccessDeniedException` (HTTP 403) and NOTHING of the request is stored. Without that
//! separation any principal that may write a rule could make this service act as any role of the
//! account, which is the privilege escalation AWS closes here.
//!
//! The question is asked for EVERY role one write hands over, so a write is accepted or refused
//! as a WHOLE rather than stored for the roles that were granted; a payload whose actions name no
//! role hands nothing over and is decided by nothing here. How many roles that can be is fixed by
//! the model ([`MAX_HANDED_ROLES`]), so one request cannot make this gate do work it chose the
//! size of.
//!
//! The decision carries [`PASSED_TO_SERVICE_KEY`], whose value is the service principal the role
//! is handed to ([`crate::state::SERVICE_PRINCIPAL`]) — the key AWS publishes for this action, so
//! a grant written against it decides this hand-over and withholds the same role being handed to
//! another service.
//!
//! WHO the caller is, what it may do and how the refusal is worded are not this module's: they
//! are the one decision every gate in front of this service takes
//! ([`super::authorization::first_denial_in_context`]), which this module only hands the action,
//! the resources and the context — once for the whole list, so the caller is resolved and its
//! documents read one time however many roles the write names. Whether the role EXISTS is not
//! asked either — IAM decides the hand-over before the service looks at anything the request
//! names — so a refused caller reads that it is not authorized whether or not the account holds
//! that role, and a role it may pass reaches the handler's own reading of whether this service can
//! assume it at all.

use std::collections::BTreeSet;

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};

/// The IAM action a caller performs by handing a role to a service, in IAM's own action
/// namespace rather than this service's: the resource it is performed on is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed to — the one AWS publishes for
/// this action, so a grant can be scoped to the service principals the account means a role to be
/// usable by.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The operations that STORE a topic rule payload, which are the writes that hand this service
/// the roles that payload's actions name (`smithy_query(query="operation",
/// operation="CreateTopicRule,ReplaceTopicRule")`: each binds `topicRulePayload` as its
/// `@httpPayload`, so the request body IS the payload).
const PAYLOAD_WRITE_OPERATIONS: &[&str] = &["CreateTopicRule", "ReplaceTopicRule"];

/// The payload member carrying the actions a rule performs, and the one carrying the action it
/// performs when another fails — an action of the rule like any other, and one that names a role
/// the same way (`smithy_query(query="shape", shape="TopicRulePayload")`).
const ACTIONS_MEMBER: &str = "actions";
const ERROR_ACTION_MEMBER: &str = "errorAction";

/// The member an action names the role it is performed as at, as the model spells it.
///
/// Every action configuration that names a role names it at this one member, and the only role
/// nested deeper is the one an `http` action's `sigv4` authorization signs its delivery under —
/// spelled the same way (`smithy_query(query="closure", operation="CreateTopicRule")`) — so every
/// role a payload hands over is a `roleArn` somewhere under an action, and nothing else under an
/// action is a role.
const ROLE_ARN_MEMBER: &str = "roleArn";

/// How many actions one payload may carry: `TopicRulePayload$actions` is
/// `@length(min: 0, max: 10)` (`smithy_query(query="shape", shape="ActionList")`).
///
/// This gate runs AHEAD of the modelled-constraint check, so the bound is applied HERE as well:
/// the roles read out of a body are the ones the actions the model admits can name, and a body
/// carrying more is refused by that check rather than read further here.
const MAX_ACTIONS: usize = 10;

/// How many roles one write can hand over: one per action the payload may carry
/// ([`MAX_ACTIONS`]), plus the one its single `errorAction` names. The reading stops there, so the
/// work this gate does is fixed by the model rather than by the size of the body a caller sends.
const MAX_HANDED_ROLES: usize = MAX_ACTIONS + 1;

/// The refusal this request is answered with when the documents in force on the caller do not
/// allow it to hand this service one of the roles the payload's actions name, and `None` when
/// nothing refuses it.
///
/// `None` for every request this decision is not about: one naming another operation, one whose
/// body is not a JSON object (the framework answers a body it cannot read), and one whose actions
/// name no role at all.
///
/// The roles are asked about in the order the payload names them, so a write handing over several
/// unpassable roles is refused the same way every time.
pub fn refusal<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    req: &WireRequest,
) -> Option<WireResponse> {
    if !PAYLOAD_WRITE_OPERATIONS.contains(&operation) {
        return None;
    }
    let payload: ::serde_json::Value = ::serde_json::from_slice(req.body().bytes()?).ok()?;
    let roles = handed_roles(&payload);
    if roles.is_empty() {
        return None;
    }
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        crate::state::SERVICE_PRINCIPAL.to_string(),
    )];
    super::authorization::first_denial_in_context(engine, ctx, PASS_ROLE_ACTION, &roles, &context)
        .as_ref()
        .map(super::authorization::refusal_response)
}

/// Every role ARN the payload `payload` hands this service, in the order it names them, with each
/// named once and at most [`MAX_HANDED_ROLES`] of them.
///
/// The roles are the `roleArn` members under the payload's actions — its own and the one its
/// `errorAction` names — at whatever depth the action nests them (see [`ROLE_ARN_MEMBER`]). A
/// value that is no IAM role ARN hands over no role: it names no role of any account, and what
/// such a value earns is the refusal the write itself answers for a member it cannot read.
fn handed_roles(payload: &::serde_json::Value) -> Vec<String> {
    let Some(members) = payload.as_object() else {
        return Vec::new();
    };
    let actions = members
        .get(ACTIONS_MEMBER)
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut found = HandedRoles::default();
    for action in actions
        .iter()
        .take(MAX_ACTIONS)
        .chain(members.get(ERROR_ACTION_MEMBER))
    {
        found.collect_from(action);
    }
    found.ordered
}

/// The roles read out of one payload: the order they are named in, and the set that keeps each of
/// them to one entry without rescanning what is already held.
#[derive(Debug, Default)]
struct HandedRoles {
    ordered: Vec<String>,
    seen: BTreeSet<String>,
}

impl HandedRoles {
    /// Whether this holds as many roles as one write can hand over ([`MAX_HANDED_ROLES`]), which
    /// is where the reading stops.
    fn is_full(&self) -> bool {
        self.ordered.len() >= MAX_HANDED_ROLES
    }

    /// Record `role_arn`, unless it is already held.
    fn add(&mut self, role_arn: &str) {
        if self.seen.insert(role_arn.to_string()) {
            self.ordered.push(role_arn.to_string());
        }
    }

    /// Record every IAM role ARN standing at [`ROLE_ARN_MEMBER`] anywhere under `value`, keeping
    /// the order they are named in and stopping once this is full.
    ///
    /// The walk follows the document the codec already read, whose nesting the JSON reader itself
    /// bounds before this sees it, so the depth is the one that parse admitted rather than one a
    /// caller can grow.
    fn collect_from(&mut self, value: &::serde_json::Value) {
        if self.is_full() {
            return;
        }
        match value {
            ::serde_json::Value::Object(members) => {
                for (name, member) in members {
                    match member.as_str() {
                        Some(text)
                            if name == ROLE_ARN_MEMBER
                                && ::service_common::iam_role::is_role_arn(text) =>
                        {
                            self.add(text);
                        }
                        _ => self.collect_from(member),
                    }
                    if self.is_full() {
                        return;
                    }
                }
            }
            ::serde_json::Value::Array(entries) => {
                for entry in entries {
                    self.collect_from(entry);
                    if self.is_full() {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An IAM role ARN of this account under `name`.
    fn role_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id())
    }

    /// `count` republish actions, each naming a role of its own.
    fn many_actions(count: usize) -> ::serde_json::Value {
        (0..count)
            .map(|index| {
                ::serde_json::json!({
                    "republish": {
                        "roleArn": role_arn(&format!("bulk-{index}")),
                        "topic": format!("c/{index}"),
                    },
                })
            })
            .collect()
    }

    /// RULE: the roles a write hands over are the IAM role ARNs its actions name at `roleArn`, at
    /// whatever depth, each once and in the order the payload names them — and nothing else in
    /// the payload is one.
    ///
    /// The rows differ along WHERE a role stands and WHAT stands there: one action, several
    /// actions of differing types, a role nested under an `http` action's `sigv4` authorization,
    /// the `errorAction`'s own role, the same role named twice, a payload whose actions name no
    /// role, a `roleArn` outside the actions, a value that is no role ARN, and a payload that is
    /// no JSON object.
    #[test]
    fn the_handed_roles_are_the_role_arns_the_actions_name() {
        let rules = role_arn("rules-engine");
        let errors = role_arn("rules-errors");
        let signer = role_arn("rules-signer");
        // (case, the payload, the roles it hands over)
        let rows: Vec<(&str, ::serde_json::Value, Vec<String>)> = vec![
            (
                "a republish action",
                ::serde_json::json!({
                    "sql": "SELECT * FROM 'a/b'",
                    "actions": [{ "republish": { "roleArn": rules, "topic": "c/d", "qos": 0 } }],
                }),
                vec![rules.clone()],
            ),
            (
                "two actions of differing types",
                ::serde_json::json!({
                    "actions": [
                        { "republish": { "roleArn": rules, "topic": "c/d" } },
                        { "sqs": { "roleArn": errors, "queueUrl": "https://queue" } },
                    ],
                }),
                vec![rules.clone(), errors.clone()],
            ),
            (
                "a role an http action's sigv4 authorization nests",
                ::serde_json::json!({
                    "actions": [{
                        "http": {
                            "url": "https://example.test",
                            "auth": { "sigv4": { "roleArn": signer, "signingRegion": "us-east-1",
                                                 "serviceName": "execute-api" } },
                        },
                    }],
                }),
                vec![signer.clone()],
            ),
            (
                "the error action's own role",
                ::serde_json::json!({
                    "actions": [{ "republish": { "roleArn": rules, "topic": "c/d" } }],
                    "errorAction": { "sns": { "roleArn": errors, "targetArn": "arn:aws:sns:::t" } },
                }),
                vec![rules.clone(), errors.clone()],
            ),
            (
                "the same role named by two actions",
                ::serde_json::json!({
                    "actions": [
                        { "republish": { "roleArn": rules, "topic": "c/d" } },
                        { "s3": { "roleArn": rules, "bucketName": "b", "key": "k" } },
                    ],
                }),
                vec![rules.clone()],
            ),
            (
                "an action that names no role",
                ::serde_json::json!({
                    "actions": [{ "lambda": { "functionArn": "arn:aws:lambda:::function:f" } }],
                }),
                Vec::new(),
            ),
            (
                "a roleArn standing outside the actions",
                ::serde_json::json!({ "roleArn": rules, "actions": [] }),
                Vec::new(),
            ),
            (
                "a value that is no IAM role ARN",
                ::serde_json::json!({
                    "actions": [{ "republish": { "roleArn": "rules-engine", "topic": "c/d" } }],
                }),
                Vec::new(),
            ),
            (
                "a payload carrying no actions at all",
                ::serde_json::json!({ "sql": "SELECT * FROM 'a/b'" }),
                Vec::new(),
            ),
            (
                "a payload that is no JSON object",
                ::serde_json::json!([]),
                Vec::new(),
            ),
            (
                // More actions than the model admits, each naming its own role: the reading stops
                // at the bound, and such a payload is refused by the modelled constraint this gate
                // runs ahead of whatever is read here.
                "more actions than the model admits, each naming its own role",
                ::serde_json::json!({ "actions": many_actions(MAX_ACTIONS + 4) }),
                (0..MAX_ACTIONS)
                    .map(|index| role_arn(&format!("bulk-{index}")))
                    .collect(),
            ),
            (
                "an errorAction beside the most actions the model admits",
                ::serde_json::json!({
                    "actions": many_actions(MAX_ACTIONS),
                    "errorAction": { "sns": { "roleArn": errors, "targetArn": "arn:aws:sns:::t" } },
                }),
                (0..MAX_ACTIONS)
                    .map(|index| role_arn(&format!("bulk-{index}")))
                    .chain([errors.clone()])
                    .collect(),
            ),
        ];

        for (case, payload, expected) in rows {
            let actual = handed_roles(&payload);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the handed roles {expected:?}, got {actual:?}"
            );
        }
    }
}
