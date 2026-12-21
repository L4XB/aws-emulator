// SPDX-License-Identifier: CC0-1.0

//! What a RAW send reads out of the message's own address fields, end to end over the
//! wire.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so each one is a real
//! awsQuery request: form-urlencoded body in, XML out, one shared engine behind them
//! all. Two rules are asserted over a SET of messages rather than one recorded one:
//!
//! * the `From` field of the document is held to the same identity check as the
//!   `Source` parameter — a message whose `From` address this account holds no
//!   verified identity for is refused `MessageRejected`, naming that address, even
//!   where the `Source` beside it is verified, and nothing of the refused address is
//!   recorded as an identity;
//! * a recipient line is an address LIST, so each address it carries is weighed by the
//!   reading a `Destinations` entry is weighed by: a message addressing one well-formed
//!   recipient and one with no `@domain` is refused `InvalidParameterValue` with the
//!   defect in that ADDRESS, whether the recipients come from `Destinations` or from
//!   the message's own `To`, `Cc` or `Bcc` line, while a line whose addresses are all
//!   well formed is accepted however it is written.

use crate::harness::{
    call, element, elements, emulator_and_engine, error_envelope, field, grant_production_access,
    settle_verifications, Field, REGION,
};
use smithy_server_runtime::MultiServiceRouter;

/// The domain this account verifies, which the `Source` of every send below is in.
const VERIFIED_DOMAIN: &str = "verified.example.com";

/// The mailbox every send below names as its `Source`.
const SENDER: &str = "sender@verified.example.com";

/// The one well-formed recipient the recipient rows address.
const RECIPIENT: &str = "rcpt@example.net";

/// The refusal a send whose sending identity is not verified carries.
const MESSAGE_REJECTED: &str = "MessageRejected";

/// The refusal a parameter Amazon SES cannot act on carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How a malformed recipient reads, whichever member or header named it: the mail
/// stack's own report of a value carrying no `@` at all.
const MISSING_FINAL_DOMAIN: &str = "Missing final '@domain'";

/// `SendRawEmail` carrying `raw`, with the `Source` and `Destinations` members the row
/// states.
async fn send_raw(
    router: &MultiServiceRouter,
    source: Option<&str>,
    destinations: &[&str],
    raw: &str,
) -> (u16, String) {
    let mut params: Vec<Field> = vec![field(
        "RawMessage.Data",
        ::aws_smithy_types::base64::encode(raw.as_bytes()),
    )];
    if let Some(source) = source {
        params.push(field("Source", source));
    }
    for (index, destination) in destinations.iter().enumerate() {
        params.push(field(
            format!("Destinations.member.{}", index + 1),
            *destination,
        ));
    }
    call(router, "SendRawEmail", &params).await
}

/// The identities this account holds, as `ListIdentities` reports them.
async fn identities(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "ListIdentities", &[]).await;
    assert_eq!(
        status, 200,
        "case ListIdentities: expected 200, got {status} with {body}"
    );
    elements(&element(&body, "Identities").unwrap_or_default(), "member")
}

/// An emulator holding the verified sending domain, out of the sandbox so no recipient
/// check is ever the reason a send is refused.
async fn emulator_ready() -> MultiServiceRouter {
    let (router, engine) = emulator_and_engine();
    grant_production_access(&engine);
    let (status, body) = call(
        &router,
        "VerifyDomainIdentity",
        &[field("Domain", VERIFIED_DOMAIN)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup VerifyDomainIdentity: expected 200, got {status} with {body}"
    );
    settle_verifications(&engine);
    router
}

#[tokio::test]
async fn the_from_field_is_held_to_the_same_identity_check_as_the_source() {
    let router = emulator_ready().await;
    // The rows differ along what the rule generalises over: whether the `From` address
    // is the verified `Source`, a mailbox of the verified domain, a mailbox of a domain
    // nobody verified, a mailbox of a subdomain of an unverified domain, and whether
    // the field is written bare or behind a display name.
    //
    // (case, the From field as the document writes it, the address the refusal names)
    let rows: [(&str, String, Option<&str>); 5] = [
        ("the verified Source itself", SENDER.to_string(), None),
        (
            "another mailbox of the verified domain",
            format!("ops@{VERIFIED_DOMAIN}"),
            None,
        ),
        (
            "a mailbox of an unverified domain",
            "author@outside.example.org".to_string(),
            Some("author@outside.example.org"),
        ),
        (
            "a display-name form on an unverified domain",
            "\"The Author\" <author@deeper.outside.example.org>".to_string(),
            Some("author@deeper.outside.example.org"),
        ),
        (
            "a mailbox of an unverified subdomain of the verified domain's neighbour",
            format!("author@mail.{VERIFIED_DOMAIN}.example.net"),
            Some("author@mail.verified.example.com.example.net"),
        ),
    ];
    for (case, from, refused_address) in rows {
        let raw = format!("From: {from}\r\nTo: {RECIPIENT}\r\nSubject: hello\r\n\r\nhello");
        let (status, body) = send_raw(&router, Some(SENDER), &[RECIPIENT], &raw).await;
        match refused_address {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected 200, got {status} with {body}"
                );
                assert!(
                    element(&body, "MessageId").is_some(),
                    "case {case}: expected an accepted send to report its message id, got {body}"
                );
            }
            Some(address) => {
                let (code, message) = error_envelope(&body);
                let expected = format!(
                    "Email address is not verified. The following identities failed the check \
                     in region {}: {address}",
                    REGION.to_uppercase()
                );
                assert_eq!(
                    (status, code.as_deref(), message.as_deref()),
                    (400, Some(MESSAGE_REJECTED), Some(expected.as_str())),
                    "case {case}: expected the sender refusal naming {address}, got {status} \
                     with {body}"
                );
            }
        }
    }
    // A refused send records nothing: the addresses it claimed are not identities of
    // this account afterwards.
    assert_eq!(
        identities(&router).await,
        vec![VERIFIED_DOMAIN.to_string()],
        "case after the refused sends: expected only the verified domain in the identity list"
    );
}

/// One recipient row: where the recipients come from and what the send is answered
/// with.
struct Recipients<'row> {
    /// What makes this row different from the others.
    case: &'row str,
    /// The message's own recipient line, when the row states the recipients there.
    to_line: Option<&'row str>,
    /// The `Destinations` member, when the row states them in the request.
    destinations: &'row [&'row str],
    /// The defect the send is refused with, and `None` when it is accepted.
    defect: Option<&'row str>,
}

#[tokio::test]
async fn each_address_of_a_recipient_line_is_weighed_on_its_own() {
    let router = emulator_ready().await;
    // The rows differ along what the rule generalises over: where the recipients come
    // from (the `Destinations` member or the message's own `To`, `Cc` and `Bcc`
    // lines), how many addresses the line lists, where the malformed one sits in it,
    // and whether an address is written bare, behind a display name or behind a
    // display name carrying a comma of its own.
    let rows: [Recipients<'_>; 9] = [
        Recipients {
            case: "one well-formed recipient in Destinations",
            to_line: None,
            destinations: &[RECIPIENT],
            defect: None,
        },
        Recipients {
            case: "a malformed recipient in Destinations",
            to_line: None,
            destinations: &[RECIPIENT, "nodomain"],
            defect: Some(MISSING_FINAL_DOMAIN),
        },
        Recipients {
            case: "one well-formed To address",
            to_line: Some(RECIPIENT),
            destinations: &[],
            defect: None,
        },
        Recipients {
            case: "two well-formed To addresses",
            to_line: Some("first@example.net, second@example.net"),
            destinations: &[],
            defect: None,
        },
        Recipients {
            case: "a display name carrying a comma",
            to_line: Some("\"Doe, John\" <john@example.net>, second@example.net"),
            destinations: &[],
            defect: None,
        },
        Recipients {
            case: "a malformed To address after a well-formed one",
            to_line: Some("rcpt@example.net, nodomain"),
            destinations: &[],
            defect: Some(MISSING_FINAL_DOMAIN),
        },
        Recipients {
            case: "a malformed To address before a well-formed one",
            to_line: Some("nodomain, rcpt@example.net"),
            destinations: &[],
            defect: Some(MISSING_FINAL_DOMAIN),
        },
        Recipients {
            case: "a malformed address behind a display name",
            to_line: Some("rcpt@example.net, \"No Domain\" <nodomain>"),
            destinations: &[],
            defect: Some(MISSING_FINAL_DOMAIN),
        },
        Recipients {
            case: "a malformed address between two well-formed ones",
            to_line: Some("first@example.net, nodomain, second@example.net"),
            destinations: &[],
            defect: Some(MISSING_FINAL_DOMAIN),
        },
    ];
    for row in rows {
        let case = row.case;
        let to = row.to_line.unwrap_or(RECIPIENT);
        let raw = format!("From: {SENDER}\r\nTo: {to}\r\nSubject: hello\r\n\r\nhello");
        let (status, body) = send_raw(&router, Some(SENDER), row.destinations, &raw).await;
        match row.defect {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected 200, got {status} with {body}"
                );
                assert!(
                    element(&body, "MessageId").is_some(),
                    "case {case}: expected an accepted send to report its message id, got {body}"
                );
            }
            Some(defect) => {
                let (code, message) = error_envelope(&body);
                assert_eq!(
                    (status, code.as_deref(), message.as_deref()),
                    (400, Some(INVALID_PARAMETER_VALUE), Some(defect)),
                    "case {case}: expected the address defect {defect:?}, got {status} with {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_malformed_address_on_any_recipient_line_refuses_the_whole_message() {
    let router = emulator_ready().await;
    // The same rule on each of the three lines a recipient may sit on, since "a
    // recipient address includes any address on the To:, CC:, or BCC: lines".
    for header in ["To", "Cc", "Bcc"] {
        let raw = format!(
            "From: {SENDER}\r\nTo: {RECIPIENT}\r\n{header}: {RECIPIENT}, nodomain\r\n\
             Subject: hello\r\n\r\nhello"
        );
        let (status, body) = send_raw(&router, Some(SENDER), &[], &raw).await;
        let (code, message) = error_envelope(&body);
        assert_eq!(
            (status, code.as_deref(), message.as_deref()),
            (400, Some(INVALID_PARAMETER_VALUE), Some(MISSING_FINAL_DOMAIN)),
            "case a malformed address on the {header} line: expected the address defect, got \
             {status} with {body}"
        );
    }
}
