// SPDX-License-Identifier: CC0-1.0

//! What a bulk send does with ONE destination's replacement values, end to end over
//! the wire.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so each one is a real
//! awsQuery request: form-urlencoded body in, XML out. What is asserted is the RULE
//! the operation follows rather than one recorded request: the values a destination's
//! message is rendered over are its own `ReplacementTemplateData` where it states one
//! and the call's `DefaultTemplateData` otherwise, both of them "a JSON object,
//! typically consisting of key-value pairs", and a destination whose values are no such
//! object fails only its OWN slot — `{"Status": "InvalidParameterValue", "Error": "The
//! template data is invalid"}` — in request order, while the destinations beside it are
//! each accepted with a message id of their own.
//!
//! The rows differ along what the rule generalises over: how the value fails to be a
//! JSON object (a key=value pair, bare text, a truncated document, a JSON array, a JSON
//! scalar), where the failing destination sits in the list, and whether the values come
//! from the destination or from the call's defaults.

use crate::harness::{
    call, element, elements, emulator_and_engine, field, grant_production_access,
    settle_verifications, xml_text, Field,
};
use smithy_server_runtime::MultiServiceRouter;

/// The template every call of this suite composes from.
const TEMPLATE: &str = "bulk-replacement-template";

/// The verified mailbox every call of this suite sends from.
const SENDER: &str = "sender@bulk.example.com";

/// How a destination whose replacement values are no JSON object is reported.
const INVALID_TEMPLATE_DATA: &str = "The template data is invalid";

/// How a destination whose address carries no `@domain` is reported, which is the
/// slot-level failure this one is reported beside.
const MISSING_FINAL_DOMAIN: &str = "Missing final '@domain'";

/// `BulkEmailStatus$InvalidParameterValue`, the status both carry.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// One destination of a call: its recipient and the replacement values it states, if
/// any.
struct Dest<'row> {
    /// The one recipient this destination addresses.
    recipient: &'row str,
    /// `ReplacementTemplateData`, when the destination states one.
    replacement: Option<&'row str>,
}

/// `SendBulkTemplatedEmail` over `destinations`, as the `(Status, Error, MessageId)`
/// of each reported slot in request order.
async fn send_bulk(
    router: &MultiServiceRouter,
    default_template_data: &str,
    destinations: &[Dest<'_>],
) -> Vec<(Option<String>, Option<String>, Option<String>)> {
    let mut params: Vec<Field> = vec![
        field("Source", SENDER),
        field("Template", TEMPLATE),
        field("DefaultTemplateData", default_template_data),
    ];
    for (index, destination) in destinations.iter().enumerate() {
        let at = format!("Destinations.member.{}", index + 1);
        params.push(field(
            format!("{at}.Destination.ToAddresses.member.1"),
            destination.recipient,
        ));
        if let Some(replacement) = destination.replacement {
            params.push(field(format!("{at}.ReplacementTemplateData"), replacement));
        }
    }
    let (status, body) = call(router, "SendBulkTemplatedEmail", &params).await;
    assert_eq!(
        status, 200,
        "case SendBulkTemplatedEmail: expected 200, got {status} with {body}"
    );
    // The list element and each entry's own status member are both named `Status`, so
    // the `<member>` entries are read out of the response directly: they are the only
    // list entries this operation's response carries.
    elements(&body, "member")
        .into_iter()
        .map(|slot| {
            (
                element(&slot, "Status"),
                element(&slot, "Error").map(|text| xml_text(&text)),
                element(&slot, "MessageId"),
            )
        })
        .collect()
}

/// An emulator holding the verified sender and the template, out of the sandbox so no
/// recipient check is ever the reason a slot fails.
async fn emulator_ready() -> MultiServiceRouter {
    let (router, engine) = emulator_and_engine();
    grant_production_access(&engine);
    for (action, params) in [
        (
            "VerifyEmailIdentity",
            vec![field("EmailAddress", SENDER)],
        ),
        (
            "CreateTemplate",
            vec![
                field("Template.TemplateName", TEMPLATE),
                field("Template.SubjectPart", "hello"),
                field("Template.TextPart", "hello"),
            ],
        ),
    ] {
        let (status, body) = call(&router, action, &params).await;
        assert_eq!(
            status, 200,
            "case setup {action}: expected 200, got {status} with {body}"
        );
    }
    settle_verifications(&engine);
    router
}

#[tokio::test]
async fn replacement_values_that_are_no_json_object_fail_only_their_own_destination() {
    let router = emulator_ready().await;
    // (case, the ReplacementTemplateData the middle destination states, whether that
    //  slot fails)
    let rows: [(&str, Option<&str>, bool); 10] = [
        ("an object", Some(r#"{"ticket":"T-3"}"#), false),
        ("a nested object", Some(r#"{"a":{"b":["c"]}}"#), false),
        ("the empty object", Some("{}"), false),
        // A destination that states an EMPTY value states none, which is how this wire
        // carries an omitted string: the call's own defaults apply.
        ("an empty value", Some(""), false),
        ("no value at all", None, false),
        ("a key=value pair", Some("ticket=T-3"), true),
        ("bare text", Some("not json at all"), true),
        ("a truncated document", Some(r#"{"ticket":"#), true),
        ("a JSON array", Some(r#"["ticket"]"#), true),
        ("a JSON scalar", Some("42"), true),
    ];
    for (case, replacement, fails) in rows {
        let destinations = [
            Dest {
                recipient: "first@example.net",
                replacement: Some(r#"{"ticket":"T-1"}"#),
            },
            Dest {
                recipient: "middle@example.net",
                replacement,
            },
            Dest {
                recipient: "last@example.net",
                replacement: None,
            },
        ];
        let slots = send_bulk(&router, "{}", &destinations).await;
        assert_eq!(
            slots.len(),
            destinations.len(),
            "case {case}: expected one slot per destination, got {slots:?}"
        );
        // The destinations beside it are each accepted with a message id of their own.
        for position in [0, 2] {
            let (status, error, message_id) = &slots[position];
            assert_eq!(
                (status.as_deref(), error.as_deref()),
                (Some("Success"), None),
                "case {case}: expected destination {position} to be accepted, got {slots:?}"
            );
            assert!(
                message_id.as_deref().is_some_and(|id| !id.is_empty()),
                "case {case}: expected destination {position} to report a message id, got \
                 {slots:?}"
            );
        }
        let (status, error, message_id) = &slots[1];
        if fails {
            assert_eq!(
                (status.as_deref(), error.as_deref(), message_id.as_deref()),
                (
                    Some(INVALID_PARAMETER_VALUE),
                    Some(INVALID_TEMPLATE_DATA),
                    None
                ),
                "case {case}: expected the middle destination to fail on its replacement values, \
                 got {slots:?}"
            );
        } else {
            assert_eq!(
                (status.as_deref(), error.as_deref()),
                (Some("Success"), None),
                "case {case}: expected the middle destination to be accepted, got {slots:?}"
            );
        }
    }
}

#[tokio::test]
async fn each_failing_destination_is_reported_in_request_order_beside_the_others() {
    let router = emulator_ready().await;
    // One call carrying the two slot-level failures this operation reports — a
    // malformed address and replacement values that are no JSON object — and a
    // well-formed destination between them, so the order of the report is the order of
    // the request whichever failure a slot has.
    let destinations = [
        Dest {
            recipient: "nodomain",
            replacement: Some(r#"{"ticket":"T-1"}"#),
        },
        Dest {
            recipient: "valid@example.net",
            replacement: Some(r#"{"ticket":"T-2"}"#),
        },
        Dest {
            recipient: "broken-data@example.net",
            replacement: Some("ticket=T-3"),
        },
    ];
    let slots = send_bulk(&router, "{}", &destinations).await;
    let reported: Vec<(Option<&str>, Option<&str>)> = slots
        .iter()
        .map(|(status, error, _)| (status.as_deref(), error.as_deref()))
        .collect();
    assert_eq!(
        reported,
        vec![
            (Some(INVALID_PARAMETER_VALUE), Some(MISSING_FINAL_DOMAIN)),
            (Some("Success"), None),
            (Some(INVALID_PARAMETER_VALUE), Some(INVALID_TEMPLATE_DATA)),
        ],
        "case one call carrying both slot failures: got {slots:?}"
    );
    assert!(
        slots[1].2.as_deref().is_some_and(|id| !id.is_empty()),
        "case one call carrying both slot failures: expected the valid destination to report a \
         message id, got {slots:?}"
    );
}

#[tokio::test]
async fn a_destination_falling_back_on_the_calls_defaults_is_weighed_on_those() {
    let router = emulator_ready().await;
    // The values a destination's message is rendered over are the call's
    // `DefaultTemplateData` where the destination states none, so a default that is no
    // JSON object fails exactly the destinations that fall back on it.
    let destinations = [
        Dest {
            recipient: "own-values@example.net",
            replacement: Some(r#"{"ticket":"T-1"}"#),
        },
        Dest {
            recipient: "falls-back@example.net",
            replacement: None,
        },
        Dest {
            recipient: "empty-value@example.net",
            replacement: Some(""),
        },
    ];
    let slots = send_bulk(&router, "ticket=T-default", &destinations).await;
    let reported: Vec<(Option<&str>, Option<&str>)> = slots
        .iter()
        .map(|(status, error, _)| (status.as_deref(), error.as_deref()))
        .collect();
    assert_eq!(
        reported,
        vec![
            (Some("Success"), None),
            (Some(INVALID_PARAMETER_VALUE), Some(INVALID_TEMPLATE_DATA)),
            (Some(INVALID_PARAMETER_VALUE), Some(INVALID_TEMPLATE_DATA)),
        ],
        "case a default that is no JSON object: got {slots:?}"
    );
}
