// SPDX-License-Identifier: CC0-1.0

//! Whether a refused member's value may be echoed is decided ONCE, off the model.
//!
//! `src/service.rs` words every constraint violation this service refuses at the
//! boundary, and the subject of the clause it states — `Value` for a member whose value
//! must not be reproduced, `Value '<the value>'` for one that may be — follows from the
//! member's `@sensitive` trait as the framework's validating walk reports it, and from
//! nothing this crate restates beside the model.
//!
//! The rule under test: a constraint violation on a member the MODEL marks `@sensitive`
//! names the member and the requirement it failed and nothing of the value it held, and a
//! violation on any other member of the very same request states that value — one
//! decision, taken from the one signal, for every operation that carries such a member.
//!
//! The table spans that class rather than one request: every operation of this model with
//! a `@sensitive` member (`ImportHypervisorConfiguration`, `TestHypervisorConfiguration`
//! and `UpdateHypervisor`), both sensitive members (`Password` and `Username` —
//! `smithy_query(query="shape",shape="Password,Username")` -> `sensitive: true`, the only
//! sensitive shapes in this model), both constraint classes those members carry
//! (`@pattern` and `@length`), and, through each of those same three operations, a member
//! that is NOT sensitive, whose value the same clause still reports.
//!
//! The harness is `gateway_lifecycle`'s, so each case is a real `POST /` awsJson1_0
//! request dispatched through the router.

use serde_json::{json, Value};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply, REGION};

/// A well-formed `HypervisorArn` for a hypervisor that was never imported: the shape the
/// modelled pattern accepts, so a request carrying it is refused for the member under
/// test rather than for its ARN.
fn hypervisor_arn() -> String {
    format!(
        "arn:aws:backup-gateway:{REGION}:{}:hypervisor/hv-1111111111111111",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The refusal's message, wherever this service's envelope carries it.
fn message_of(reply: &Reply) -> String {
    reply
        .str_at("/message")
        .or_else(|| reply.str_at("/Message"))
        .unwrap_or_else(|| panic!("no message in {:?}", reply.body))
        .to_string()
}

/// One row of the table: what was sent, and the whole message the refusal must state.
struct Case {
    what: &'static str,
    operation: &'static str,
    body: Value,
    /// The message in full, so the subject, the member path and the requirement are all
    /// pinned — and so a value that leaked into any of them fails the case.
    message: String,
}

#[tokio::test]
async fn the_models_sensitive_trait_alone_decides_whether_a_refused_value_is_echoed() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway_arn = create(&router, "gw-redaction").await;
    let hypervisor_arn = hypervisor_arn();
    // Values that satisfy their own member's constraints, so each request below violates
    // exactly the one constraint its case is about: `Host` is length 3..128 pattern `^.+$`
    // and `Name` is length 1..100 pattern `^[a-zA-Z0-9-]*$`
    // (`smithy_query(query="shape",shape="Host,Name")`).
    let host = "198.51.100.10";
    let name = "hv-redaction";
    // A tab is outside both `Password`'s `[ -~]` and `Username`'s class, and 101
    // characters is one past the length maximum both carry.
    let off_pattern = "secret\tvalue";
    let too_long = "p".repeat(101);
    // The two sensitive members' patterns as the clause reproduces them: the modelled
    // expression without the whole-value anchors the model writes around it.
    let password_pattern = "Member must satisfy regular expression pattern: [ -~]+";
    let username_pattern = "Member must satisfy regular expression pattern: \
         [ -\\.0-\\[\\]-~]*[!-\\.0-\\[\\]-~][ -\\.0-\\[\\]-~]*";
    let past_maximum = "Member must have length less than or equal to 100";
    /// The clause for a member whose value must not be reproduced.
    fn redacted(member: &str, requirement: &str) -> String {
        format!(
            "1 validation error detected: Value at '{member}' failed to satisfy \
             constraint: {requirement}"
        )
    }
    /// The clause for a member whose value is reported.
    fn echoed(member: &str, value: &str, requirement: &str) -> String {
        format!(
            "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
             constraint: {requirement}"
        )
    }

    let cases = [
        // Every operation that carries a `@sensitive` member, each member, each class.
        Case {
            what: "an import whose password is outside the modelled pattern",
            operation: "ImportHypervisorConfiguration",
            body: json!({ "Name": name, "Host": host, "Password": off_pattern }),
            message: redacted("password", password_pattern),
        },
        Case {
            what: "an import whose username is past the modelled maximum",
            operation: "ImportHypervisorConfiguration",
            body: json!({ "Name": name, "Host": host, "Username": &too_long }),
            message: redacted("username", past_maximum),
        },
        Case {
            what: "a configuration test whose username is outside the modelled pattern",
            operation: "TestHypervisorConfiguration",
            body: json!({ "GatewayArn": &gateway_arn, "Host": host, "Username": off_pattern }),
            message: redacted("username", username_pattern),
        },
        Case {
            what: "a configuration test whose password is past the modelled maximum",
            operation: "TestHypervisorConfiguration",
            body: json!({ "GatewayArn": &gateway_arn, "Host": host, "Password": &too_long }),
            message: redacted("password", past_maximum),
        },
        Case {
            what: "an update whose password is outside the modelled pattern",
            operation: "UpdateHypervisor",
            body: json!({ "HypervisorArn": &hypervisor_arn, "Password": off_pattern }),
            message: redacted("password", password_pattern),
        },
        Case {
            what: "an update whose username is past the modelled maximum",
            operation: "UpdateHypervisor",
            body: json!({ "HypervisorArn": &hypervisor_arn, "Username": &too_long }),
            message: redacted("username", past_maximum),
        },
        // The control, through those same three operations: a member the model does NOT
        // mark `@sensitive` still has its value reported by the very same clause.
        Case {
            what: "an import whose name is outside the modelled pattern",
            operation: "ImportHypervisorConfiguration",
            body: json!({ "Name": "bad_name", "Host": host }),
            message: echoed(
                "name",
                "bad_name",
                "Member must satisfy regular expression pattern: [a-zA-Z0-9-]*",
            ),
        },
        Case {
            what: "a configuration test whose host is short of the modelled minimum",
            operation: "TestHypervisorConfiguration",
            body: json!({ "GatewayArn": &gateway_arn, "Host": "ab" }),
            message: echoed(
                "host",
                "ab",
                "Member must have length greater than or equal to 3",
            ),
        },
        Case {
            what: "an update whose name is outside the modelled pattern",
            operation: "UpdateHypervisor",
            body: json!({ "HypervisorArn": &hypervisor_arn, "Name": "bad_name" }),
            message: echoed(
                "name",
                "bad_name",
                "Member must satisfy regular expression pattern: [a-zA-Z0-9-]*",
            ),
        },
    ];

    for case in &cases {
        let Case {
            what,
            operation,
            body,
            message,
        } = case;
        let refused = call(&router, operation, body).await;
        assert_eq!(
            (refused.status, refused.code.as_deref()),
            (400, Some("ValidationException")),
            "case {what:?}: a value outside a modelled constraint must be refused with \
             400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        let stated = message_of(&refused);
        assert_eq!(
            &stated, message,
            "case {what:?}: the refusal must state {message:?}, got {stated:?}"
        );
        // Whatever the clause said, nothing a `@sensitive` member held may appear in it.
        for secret in [off_pattern, too_long.as_str()] {
            assert!(
                !stated.contains(secret),
                "case {what:?}: a refused credential must not reach the message, got \
                 {stated:?}"
            );
        }
    }
}
