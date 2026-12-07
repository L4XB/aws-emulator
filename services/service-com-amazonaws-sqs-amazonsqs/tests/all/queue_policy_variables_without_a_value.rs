// SPDX-License-Identifier: CC0-1.0

//! What a queue policy whose statement is written with a POLICY VARIABLE decides when the
//! key that variable names has no value — end to end, through the same gate every queue
//! operation runs.
//!
//! The rule under test: **a policy variable stands for the value the request carries for the
//! key it names; where the gate MODELS that key and the request carries no single value for
//! it, the variable stands for nothing, so the statement states a value that does not exist
//! and applies to nothing — whichever effect it states — while a variable naming a key this
//! service does not model leaves the statement undecided, which grants nothing and keeps a
//! refusal.**
//!
//! What follows from it, and is what the rows check:
//!
//! * the data-perimeter shape — `Deny` unless the calling principal's organization is the
//!   organization of the resource acted on — is INERT while the account belongs to no
//!   organization, because the comparison the document writes is against a value that does
//!   not exist; it never refuses the owner's own principals on evidence nothing established;
//! * the same document conditioned on a value that DOES exist still decides both ways: a
//!   comparison the request satisfies covers the call, one it does not leaves the `Deny`
//!   inert;
//! * such a variable never turns into a GRANT either: an `Allow` conditioned on one allows
//!   nothing, in both polarities;
//! * the fail-closed reading is kept exactly where this emulator cannot answer: a statement
//!   naming a variable for a key the gate does not model still refuses.
//!
//! The table spans what the rule generalises over: which published key the variable names,
//! which side of the comparison carries it, the operator family (string equality, a wildcard
//! pattern, an ARN comparison, the existence operator), its polarity, its `IfExists` spelling
//! and set qualifier, the effect the conditioned statement states, whether the clause states
//! the variable alone or beside a literal, and whether the key it names is modelled, absent
//! or carries a value. The second test drives the issue's whole document — a service-principal
//! grant, the perimeter `Deny` and a condition-free `Deny` marker — through every operation it
//! names and reads the admitted body back off the queue.
//!
//! Nothing here creates an organization: the account belongs to none, which is what makes the
//! two organization keys modelled-and-absent. The principals are made through IAM's and STS's
//! own operations and the calls carry the credential's access key id the way a client does;
//! the harness is [`super::queue_policy_authorization`]'s, shared rather than re-derived.

use serde_json::{json, Value};

use super::queue_policy_authorization::{
    denial, implicit_denial, policy, Emulator, OWNER_KEY, SESSION_NAME,
};
use super::support::{account, expected_arn};

/// A well-formed organization id (`Organization$Id`, pattern `^o-[a-z0-9]{10,32}$`), which a
/// row naming an organization as a literal states.
const AN_ORGANIZATION: &str = "o-notthisaccount";

/// The ARN STS reports for a session of the role called `role_name`, which is what a refusal
/// names the caller by.
fn session_arn(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME}",
        account()
    )
}

/// One row: the case, the statements the queue policy carries — built from the role the send
/// is made by and the queue's ARN — and what that send must answer.
type Row = (&'static str, fn(&str, &str) -> Value, Outcome);

/// What the send a row makes must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The policy allows it.
    Allowed,
    /// An explicit `Deny` of the queue's policy covers it.
    ExplicitlyDenied,
    /// No statement allows it, so nothing in force grants the action.
    NotAllowed,
}

/// The unconditional `Allow` every deny row carries beside its `Deny`, so the only thing that
/// can refuse the send is the conditioned `Deny` itself.
fn grant(role: &str, arn: &str) -> Value {
    json!({
        "Effect": "Allow",
        "Principal": {"AWS": role},
        "Action": "sqs:SendMessage",
        "Resource": arn,
    })
}

/// The `Deny` of every principal whose `condition` holds, on the send alone.
fn conditional_deny(arn: &str, condition: Value) -> Value {
    json!({
        "Effect": "Deny",
        "Principal": "*",
        "Action": "sqs:SendMessage",
        "Resource": arn,
        "Condition": condition,
    })
}

/// One `Allow` of the role's send, conditioned on `condition` — the only statement a grant row
/// carries, so what the row states is whether that condition grants.
fn conditional_grant(role: &str, arn: &str, condition: Value) -> Value {
    json!({
        "Effect": "Allow",
        "Principal": {"AWS": role},
        "Action": "sqs:SendMessage",
        "Resource": arn,
        "Condition": condition,
    })
}

/// The statements each row writes. `role` is the principal the send speaks for and `arn` the
/// queue's ARN.
fn rows() -> Vec<Row> {
    vec![
        (
            // The organization perimeter as it is written: deny every principal whose
            // organization is not the organization of the resource acted on. The account
            // belongs to no organization, so the variable stands for nothing and the deny
            // states a comparison against a value that does not exist.
            "a perimeter deny comparing the principal's organization with the resource's",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEquals": {"aws:PrincipalOrgID": "${aws:ResourceOrgID}"},
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            // The same comparison written the other way round, which must decide alike.
            "a perimeter deny comparing the resource's organization with the principal's",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEquals": {"aws:ResourceOrgID": "${aws:PrincipalOrgID}"},
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            // A client's own request is made for no other service's resource, so the
            // source-ARN key carries no value and a variable naming it stands for nothing.
            "a deny whose positive comparison names such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({"StringEquals": {"aws:PrincipalArn": "${aws:SourceArn}"}}),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            // The role carries no tags, and the gate reads every tag a principal carries, so
            // a variable naming one of its tag keys stands for nothing.
            "a deny pattern-matching such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotLike": {
                                "aws:PrincipalArn": "${aws:PrincipalTag/team}*",
                            },
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            "a deny comparing an ARN with such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({"ArnNotEquals": {"aws:PrincipalArn": "${aws:SourceArn}"}}),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            // One value of the clause names a literal and the other a variable standing for
            // nothing: the clause is settled by its whole value set, so it states a
            // comparison the request cannot complete.
            "a deny stating a literal beside such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEquals": {
                                "aws:PrincipalOrgID": [
                                    AN_ORGANIZATION,
                                    "${aws:ResourceOrgID}",
                                ],
                            },
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            // IAM's `IfExists` suffix says what to do when the clause's KEY has no value, and
            // presupposes a value to compare it against; where the clause itself states none,
            // the statement is about nothing before any key is read.
            "a deny whose IfExists spelling names such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEqualsIfExists": {
                                "aws:PrincipalOrgID": "${aws:ResourceOrgID}",
                            },
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            "a deny under a set qualifier naming such a variable",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "ForAnyValue:StringLike": {
                                "aws:PrincipalOrgPaths": "${aws:ResourceOrgID}/*",
                            },
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            "a grant conditioned on such a variable, which grants nothing",
            |role, arn| {
                json!([conditional_grant(
                    role,
                    arn,
                    json!({"StringEquals": {"aws:ResourceAccount": "${aws:ResourceOrgID}"}}),
                )])
            },
            Outcome::NotAllowed,
        ),
        (
            "a grant conditioned negatively on such a variable, which grants nothing",
            |role, arn| {
                json!([conditional_grant(
                    role,
                    arn,
                    json!({
                        "StringNotEquals": {"aws:ResourceAccount": "${aws:ResourceOrgID}"},
                    }),
                )])
            },
            Outcome::NotAllowed,
        ),
        (
            // The fail-closed arm: this gate models no key naming the caller's unique id, so
            // absence there means the emulator cannot answer rather than that the request
            // carries no value — and a refusal is never weakened on that.
            "a deny naming a variable for a key this service does not model",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({"StringNotEquals": {"aws:PrincipalArn": "${aws:userid}"}}),
                    ),
                ])
            },
            Outcome::ExplicitlyDenied,
        ),
        (
            // The premise of the rows above, asserted through the existence operator: the
            // resource-organization key really does carry no value here.
            "a deny asking the resource organization key to be absent",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(arn, json!({"Null": {"aws:ResourceOrgID": "true"}})),
                ])
            },
            Outcome::ExplicitlyDenied,
        ),
        (
            // A variable whose key DOES carry a value decides as it always did: the queue is
            // the caller's own account's, so the account perimeter covers nothing.
            "a deny comparing the resource's account with the principal's, which agree",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEquals": {
                                "aws:ResourceAccount": "${aws:PrincipalAccount}",
                            },
                        }),
                    ),
                ])
            },
            Outcome::Allowed,
        ),
        (
            "a deny comparing two keys that carry values and differ",
            |role, arn| {
                json!([
                    grant(role, arn),
                    conditional_deny(
                        arn,
                        json!({
                            "StringNotEquals": {
                                "aws:PrincipalArn": "${aws:PrincipalAccount}",
                            },
                        }),
                    ),
                ])
            },
            Outcome::ExplicitlyDenied,
        ),
    ]
}

/// How many messages the queue at `url` holds, as `GetQueueAttributes` reports it.
async fn depth(emulator: &Emulator, case: &str, url: &str) -> String {
    emulator
        .attributes(case, url)
        .await
        .get("ApproximateNumberOfMessages")
        .cloned()
        .unwrap_or_default()
}

/// Every row of [`rows`], each on its own queue and its own role, driven through the send the
/// conditioned statement is about.
#[tokio::test]
async fn a_statement_naming_a_variable_without_a_value_decides_the_send() {
    for (index, (case, statements, expected)) in rows().into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("variable-without-a-value-{index}");
        let url = emulator.queue(case, &name).await;
        let arn = expected_arn(&name);
        let role_name = format!("variable-without-a-value-role-{index}");
        let (role_arn, key) = emulator.assumed_role(case, &role_name, &[]).await;
        emulator
            .set_policy(case, &url, &policy(statements(&role_arn, &arn)))
            .await;

        let reply = emulator
            .sqs(
                &key,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": format!("body of {case}")}),
            )
            .await;

        if expected == Outcome::Allowed {
            assert_eq!(
                reply.0, 200,
                "case {case:?}: the conditioned statement must not cover the send, got {} \
                 with {}",
                reply.0, reply.1
            );
            assert!(
                reply.1["MessageId"].is_string(),
                "case {case:?}: an allowed send must answer a MessageId, got {}",
                reply.1
            );
            let held = depth(&emulator, case, &url).await;
            assert_eq!(
                held, "1",
                "case {case:?}: an allowed send must leave its message in the queue, got \
                 {held:?} messages"
            );
            continue;
        }

        let session = session_arn(&role_name);
        let message = denial(case, reply);
        let wanted = match expected {
            Outcome::ExplicitlyDenied => format!(
                "User: {session} is not authorized to perform: sqs:sendmessage on resource: \
                 {arn} with an explicit deny in a resource-based policy"
            ),
            _ => implicit_denial(&session, "sqs:sendmessage", &arn),
        };
        assert_eq!(
            message, wanted,
            "case {case:?}: expected {wanted:?}, got {message:?}"
        );
        let held = depth(&emulator, case, &url).await;
        assert_eq!(
            held, "0",
            "case {case:?}: a refused send must enqueue nothing, got {held:?} messages"
        );
    }
}

/// The whole perimeter document, not only the send: a service-principal grant pinned by the
/// resource a delivery is made for, the perimeter `Deny` written on the organization keys, and
/// a condition-free `Deny` marker on one read action. Every operation the document names is
/// decided from it, and the admitted body is read back off the queue.
#[tokio::test]
async fn a_perimeter_document_decides_every_operation_it_names() {
    let case = "a perimeter deny beside a service grant and a condition-free marker";
    let emulator = Emulator::new();
    let name = "variable-without-a-value-document";
    let url = emulator.queue(case, name).await;
    let arn = expected_arn(name);
    let (role_arn, key) = emulator
        .assumed_role(case, "variable-without-a-value-document-role", &[])
        .await;
    let body = "a send the perimeter does not cover";
    emulator
        .set_policy(
            case,
            &url,
            &policy(json!([
                {
                    "Effect": "Allow",
                    "Principal": {"Service": "sns.amazonaws.com"},
                    "Action": "sqs:SendMessage",
                    "Resource": arn,
                    "Condition": {
                        "ArnEquals": {
                            "aws:SourceArn": format!(
                                "arn:aws:sns:us-east-1:{}:a-topic",
                                account()
                            ),
                        },
                    },
                },
                {
                    "Effect": "Allow",
                    "Principal": {"AWS": role_arn},
                    "Action": ["sqs:SendMessage", "sqs:ListQueueTags"],
                    "Resource": arn,
                },
                {
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "sqs:SendMessage",
                    "Resource": arn,
                    "Condition": {
                        "StringNotEquals": {"aws:PrincipalOrgID": "${aws:ResourceOrgID}"},
                    },
                },
                {
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "sqs:GetQueueAttributes",
                    "Resource": arn,
                },
            ])),
        )
        .await;

    // The marker: the action the condition-free `Deny` names is refused for this session
    // while the sibling read it does not name is answered, which is what says the document is
    // the one in force.
    let refused = emulator
        .sqs(
            &key,
            "GetQueueAttributes",
            &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        )
        .await;
    let message = denial(case, refused);
    let session = session_arn("variable-without-a-value-document-role");
    assert_eq!(
        message,
        format!(
            "User: {session} is not authorized to perform: sqs:getqueueattributes on \
             resource: {arn} with an explicit deny in a resource-based policy"
        ),
        "case {case:?}: the condition-free deny must refuse the action it names, got \
         {message:?}"
    );
    emulator
        .sqs_ok(case, &key, "ListQueueTags", json!({"QueueUrl": url}))
        .await;

    let sent = emulator
        .sqs_ok(
            case,
            &key,
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": body}),
        )
        .await;
    assert!(
        sent["MessageId"].is_string(),
        "case {case:?}: the send the perimeter leaves alone must answer a MessageId, got \
         {sent}"
    );

    let received = emulator
        .sqs_ok(case, OWNER_KEY, "ReceiveMessage", json!({"QueueUrl": url}))
        .await;
    assert_eq!(
        received["Messages"][0]["Body"].as_str(),
        Some(body),
        "case {case:?}: the admitted send's body must be in the queue, got {received}"
    );
}
