// SPDX-License-Identifier: CC0-1.0

//! What a custom MAIL FROM domain whose MX record Amazon SES has not read does to a
//! send, end to end over the wire.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so each one is a real
//! awsQuery request: form-urlencoded body in, XML out, one shared engine behind them
//! all. What is asserted is the RULE every send path of this surface follows rather
//! than one recorded request: a send is refused with
//! `MailFromDomainNotVerifiedException` — HTTP 400 and one fixed sentence — when the
//! most granular VERIFIED identity covering the sender carries a custom MAIL FROM
//! domain Amazon SES has not read the MX record for and that setup says
//! `RejectMessage`; the identical send is accepted when the setup says
//! `UseDefaultValue`, when the identity carries no custom MAIL FROM domain at all, and
//! when the setup sits on an identity that does not cover the sender.
//!
//! The rows differ along what the rule generalises over: which send operation carries
//! the message (`SendEmail`, `SendRawEmail`, `SendTemplatedEmail` and
//! `SendBulkTemplatedEmail` all declare the error), which behaviour the setup carries,
//! and which identity of a domain tree the sender sits under — the apex, the verified
//! subdomain that carries the setup, and a label below it.

use crate::harness::{
    call, element, emulator_and_engine, error_envelope, field, grant_production_access,
    settle_verifications, Field,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The error code a send refused for an unread MAIL FROM MX record carries, which is
/// the `awsQueryError` code the model annotates `MailFromDomainNotVerifiedException`
/// with (`smithy_query(query="operation",operation="SendEmail")`).
const MAIL_FROM_DOMAIN_NOT_VERIFIED: &str = "MailFromDomainNotVerifiedException";

/// The sentence that refusal carries, which is fixed text with no variable part.
const DNS_SETUP_INVALID: &str = "DNS setup for MAIL FROM domain is invalid.";

/// The template every templated send of this suite composes from.
const TEMPLATE: &str = "mail-from-template";

/// The one recipient every send of this suite addresses; the account is given
/// production access, so no recipient check is ever the reason a send is refused.
const RECIPIENT: &str = "rcpt@example.net";

/// Which send operation carries a row's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Send {
    /// `SendEmail`, whose `Source` states the sender.
    Email,
    /// `SendRawEmail`, whose message states its own `From` field.
    Raw,
    /// `SendTemplatedEmail`.
    Templated,
    /// `SendBulkTemplatedEmail`, where the MAIL FROM setup governs the CALL's own
    /// sending identity and so refuses the call rather than one destination of it.
    Bulk,
}

impl Send {
    /// The action name on the wire.
    fn action(self) -> &'static str {
        match self {
            Self::Email => "SendEmail",
            Self::Raw => "SendRawEmail",
            Self::Templated => "SendTemplatedEmail",
            Self::Bulk => "SendBulkTemplatedEmail",
        }
    }

    /// The form fields of a send from `sender`, with everything else held fixed.
    fn fields(self, sender: &str) -> Vec<Field> {
        match self {
            Self::Email => vec![
                field("Source", sender),
                field("Destination.ToAddresses.member.1", RECIPIENT),
                field("Message.Subject.Data", "hello"),
                field("Message.Body.Text.Data", "hello"),
            ],
            Self::Raw => vec![
                field("Source", sender),
                field("Destinations.member.1", RECIPIENT),
                field(
                    "RawMessage.Data",
                    ::aws_smithy_types::base64::encode(
                        format!("From: {sender}\r\nTo: {RECIPIENT}\r\nSubject: hello\r\n\r\nhello")
                            .as_bytes(),
                    ),
                ),
            ],
            Self::Templated => vec![
                field("Source", sender),
                field("Destination.ToAddresses.member.1", RECIPIENT),
                field("Template", TEMPLATE),
                field("TemplateData", "{}"),
            ],
            Self::Bulk => vec![
                field("Source", sender),
                field("Template", TEMPLATE),
                field("DefaultTemplateData", "{}"),
                field(
                    "Destinations.member.1.Destination.ToAddresses.member.1",
                    RECIPIENT,
                ),
            ],
        }
    }
}

/// Every send operation the rule holds for, which is every one of this surface that
/// declares `MailFromDomainNotVerifiedException`.
const EVERY_SEND: [Send; 4] = [Send::Email, Send::Raw, Send::Templated, Send::Bulk];

/// `VerifyDomainIdentity`, asserting it was accepted.
async fn verify_domain(router: &MultiServiceRouter, domain: &str) {
    let (status, body) = call(router, "VerifyDomainIdentity", &[field("Domain", domain)]).await;
    assert_eq!(
        status, 200,
        "case VerifyDomainIdentity({domain:?}): expected 200, got {status} with {body}"
    );
}

/// `SetIdentityMailFromDomain`, asserting it was accepted. `behavior` is `None` when
/// the request leaves `BehaviorOnMXFailure` out.
async fn set_mail_from(
    router: &MultiServiceRouter,
    identity: &str,
    domain: &str,
    behavior: Option<&str>,
) {
    let mut params = vec![field("Identity", identity), field("MailFromDomain", domain)];
    if let Some(behavior) = behavior {
        params.push(field("BehaviorOnMXFailure", behavior));
    }
    let (status, body) = call(router, "SetIdentityMailFromDomain", &params).await;
    assert_eq!(
        status, 200,
        "case SetIdentityMailFromDomain({identity:?}, {domain:?}, {behavior:?}): expected 200, \
         got {status} with {body}"
    );
}

/// The status the setup of `identity` is reported in, or `None` when the report
/// carries no entry for it.
async fn reported_status(router: &MultiServiceRouter, identity: &str) -> Option<String> {
    let (status, body) = call(
        router,
        "GetIdentityMailFromDomainAttributes",
        &[field("Identities.member.1", identity)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case GetIdentityMailFromDomainAttributes({identity:?}): expected 200, got {status} with \
         {body}"
    );
    element(&body, "MailFromDomainStatus")
}

/// An emulator with the template every templated send needs, the account out of the
/// sandbox, and the engine behind it so a suite can carry a verification through.
async fn emulator_ready() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_and_engine();
    grant_production_access(&engine);
    let (status, body) = call(
        &router,
        "CreateTemplate",
        &[
            field("Template.TemplateName", TEMPLATE),
            field("Template.SubjectPart", "hello"),
            field("Template.TextPart", "hello"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup CreateTemplate: expected 200, got {status} with {body}"
    );
    (router, engine)
}

/// Assert that `send` from `sender` was refused for the MAIL FROM domain's DNS setup.
async fn assert_refused(router: &MultiServiceRouter, send: Send, sender: &str, case: &str) {
    let (status, body) = call(router, send.action(), &send.fields(sender)).await;
    assert_eq!(
        status,
        400,
        "case {case} ({}): expected 400, got {status} with {body}",
        send.action()
    );
    let (code, message) = error_envelope(&body);
    assert_eq!(
        (code.as_deref(), message.as_deref()),
        (
            Some(MAIL_FROM_DOMAIN_NOT_VERIFIED),
            Some(DNS_SETUP_INVALID)
        ),
        "case {case} ({}): expected the MAIL FROM refusal, got {body}",
        send.action()
    );
}

/// Assert that `send` from `sender` was accepted.
async fn assert_accepted(router: &MultiServiceRouter, send: Send, sender: &str, case: &str) {
    let (status, body) = call(router, send.action(), &send.fields(sender)).await;
    assert_eq!(
        status,
        200,
        "case {case} ({}): expected 200, got {status} with {body}",
        send.action()
    );
    assert_eq!(
        element(&body, "Code"),
        None,
        "case {case} ({}): expected no refusal in an accepted send, got {body}",
        send.action()
    );
}

#[tokio::test]
async fn a_reject_message_setup_refuses_every_send_and_the_other_behaviours_do_not() {
    // (case, the behaviour the setup carries, whether a send from the identity is
    //  refused). `None` is an identity with no custom MAIL FROM domain at all.
    let rows: [(&str, Option<&str>, bool); 4] = [
        ("no custom MAIL FROM domain", None, false),
        ("BehaviorOnMXFailure=RejectMessage", Some("RejectMessage"), true),
        (
            "BehaviorOnMXFailure=UseDefaultValue",
            Some("UseDefaultValue"),
            false,
        ),
        // The member is optional and the behaviour a setup recorded without one
        // carries is the one that still delivers the message.
        ("BehaviorOnMXFailure omitted", Some(""), false),
    ];
    for (case, behavior, refused) in rows {
        for send in EVERY_SEND {
            let (router, engine) = emulator_ready().await;
            let identity = "mx.example.com";
            let sender = format!("sender@{identity}");
            verify_domain(&router, identity).await;
            settle_verifications(&engine);
            if let Some(behavior) = behavior {
                let behavior = (!behavior.is_empty()).then_some(behavior);
                set_mail_from(&router, identity, "bounce.mx.example.com", behavior).await;
                // The setup is recorded and still waiting on the MAIL FROM domain's MX
                // record, which is the state the behaviour above describes.
                assert_eq!(
                    reported_status(&router, identity).await.as_deref(),
                    Some("Pending"),
                    "case {case}: expected the setup to be waiting on its MX record"
                );
            }
            if refused {
                assert_refused(&router, send, &sender, case).await;
            } else {
                assert_accepted(&router, send, &sender, case).await;
            }
        }
    }
}

#[tokio::test]
async fn the_setup_applied_is_the_most_granular_verified_identitys() {
    // The apex and a subdomain of it are both verified and only the SUBDOMAIN carries
    // a `RejectMessage` setup, so a sender under the subdomain — the subdomain's own
    // mailboxes and those a label below it — is held to that setup, while a sender at
    // the apex, whose own identity carries none, is unaffected.
    let (router, engine) = emulator_ready().await;
    verify_domain(&router, "example.com").await;
    verify_domain(&router, "sub.example.com").await;
    settle_verifications(&engine);
    set_mail_from(&router, "sub.example.com", "bounce.sub.example.com", Some("RejectMessage")).await;

    // (case, the sender, whether the send is refused)
    let rows: [(&str, &str, bool); 4] = [
        ("the apex, which carries no setup", "sender@example.com", false),
        (
            "the subdomain that carries the setup",
            "sender@sub.example.com",
            true,
        ),
        (
            "a label below the subdomain",
            "sender@deeper.sub.example.com",
            true,
        ),
        (
            "two labels below the subdomain",
            "sender@a.b.sub.example.com",
            true,
        ),
    ];
    for (case, sender, refused) in rows {
        for send in EVERY_SEND {
            if refused {
                assert_refused(&router, send, sender, case).await;
            } else {
                assert_accepted(&router, send, sender, case).await;
            }
        }
    }
}

#[tokio::test]
async fn a_pending_identity_does_not_apply_its_own_setup_until_it_verifies() {
    // The setup is applied by the identity that COVERS the sender, which is the most
    // granular VERIFIED one: while the subdomain's own verification has not completed
    // the sender is covered by the verified apex above it, which carries no setup, and
    // once it completes the subdomain's setup governs the send.
    let (router, engine) = emulator_ready().await;
    verify_domain(&router, "example.com").await;
    settle_verifications(&engine);
    // Asked for AFTER the apex was carried through, so this one is still pending.
    verify_domain(&router, "pending.example.com").await;
    set_mail_from(
        &router,
        "pending.example.com",
        "bounce.pending.example.com",
        Some("RejectMessage"),
    )
    .await;

    let sender = "sender@pending.example.com";
    for send in EVERY_SEND {
        assert_accepted(&router, send, sender, "while the subdomain is pending").await;
    }

    settle_verifications(&engine);
    for send in EVERY_SEND {
        assert_refused(&router, send, sender, "once the subdomain is verified").await;
    }
}

#[tokio::test]
async fn a_configuration_set_the_account_does_not_hold_outranks_the_mail_from_refusal() {
    // The configuration set a send names is resolved BEFORE the sending identity's
    // MAIL FROM setup is weighed, so a send naming a set this account does not hold is
    // told about the set.
    let (router, engine) = emulator_ready().await;
    let identity = "mx.example.com";
    let sender = format!("sender@{identity}");
    verify_domain(&router, identity).await;
    settle_verifications(&engine);
    set_mail_from(&router, identity, "bounce.mx.example.com", Some("RejectMessage")).await;

    for send in EVERY_SEND {
        let mut params = send.fields(&sender);
        params.push(field("ConfigurationSetName", "no-such-set"));
        let (status, body) = call(&router, send.action(), &params).await;
        assert_eq!(
            status,
            400,
            "case an unknown configuration set ({}): expected 400, got {status} with {body}",
            send.action()
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("ConfigurationSetDoesNotExist"),
            "case an unknown configuration set ({}): expected the set's own refusal, got {body}",
            send.action()
        );
    }

    // And with a set the account DOES hold, the MAIL FROM refusal is what the send
    // gets.
    let (status, body) = call(
        &router,
        "CreateConfigurationSet",
        &[field("ConfigurationSet.Name", "live-set")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup CreateConfigurationSet: expected 200, got {status} with {body}"
    );
    for send in EVERY_SEND {
        let mut params = send.fields(&sender);
        params.push(field("ConfigurationSetName", "live-set"));
        let (status, body) = call(&router, send.action(), &params).await;
        let (code, message) = error_envelope(&body);
        assert_eq!(
            (status, code.as_deref(), message.as_deref()),
            (
                400,
                Some(MAIL_FROM_DOMAIN_NOT_VERIFIED),
                Some(DNS_SETUP_INVALID)
            ),
            "case a set the account holds ({}): expected the MAIL FROM refusal, got {status} \
             with {body}",
            send.action()
        );
    }
}
