// SPDX-License-Identifier: CC0-1.0

//! What a user pool's `EmailConfiguration` may say: the Amazon SES Regions the
//! identity it sends FROM may live in, and what the BUILT-IN sending account takes.
//!
//! Two readings of that one structure, both answered from the request alone and both
//! answered BEFORE the identity behind it is resolved anywhere
//! ([`ses_sender_gate`], which asks Amazon SES about an identity this module has
//! already admitted):
//!
//! * the Region field of `EmailConfigurationType.SourceArn` — "the Region value of the
//!   `SourceArn` parameter must indicate a supported Amazon Web Services Region of your
//!   user pool. Typically, the Region in the `SourceArn` and the user pool Region are
//!   the same" (that member in this service's model, which points at the Amazon SES
//!   email configuration Regions of the Amazon Cognito Developer Guide for the rest) —
//!   so a value naming any OTHER Region names an identity this pool could never send
//!   through, whatever that identity is, and the refusal states the Regions this pool
//!   may name one in ([`source_arn_region_message`]);
//! * the members the BUILT-IN sending account has no use for. `COGNITO_DEFAULT` is the
//!   account under which "Amazon Cognito emails your users \[using\] its built-in email
//!   functionality" (`EmailConfigurationType.EmailSendingAccount`), and the two members
//!   that configure the CALLER's own Amazon SES — the `From` address Amazon SES sends
//!   as and the `ConfigurationSet` it publishes that send's events through, each
//!   documented for the `DEVELOPER` account that "uses your Amazon SES configuration" —
//!   are not part of it, so a configuration that names the built-in account beside
//!   either of them is refused rather than stored as event publishing or a sender
//!   address nothing would apply.
//!
//! The sending account a configuration NAMES NONE is the built-in one
//! ([`DEFAULT_EMAIL_SENDING_ACCOUNT`]), so both readings are taken against the account
//! the pool would actually send under rather than against the member's presence.
//!
//! The same questions decide one more write: email message MFA is DELIVERED through
//! the pool's email sender, so a pool sending through the built-in account cannot carry
//! it ([`email_mfa_sender_refusal`]).

use super::*;

/// The Amazon SES Regions a user pool may name an email identity in beside its OWN
/// Region.
///
/// `EmailConfigurationType.SourceArn` states the rule — "the Region value of the
/// `SourceArn` parameter must indicate a supported Amazon Web Services Region of your
/// user pool. Typically, the Region in the `SourceArn` and the user pool Region are the
/// same" (this service's model) — and the three Regions here are the ones a pool can
/// reach Amazon SES in from any Region, which is what makes "typically" rather than
/// "always" the word that member's own documentation uses.
///
/// Stated in the order the Amazon Cognito Developer Guide's email configuration Region
/// mapping lists them, which is the order [`source_arn_region_message`] names them in.
const CROSS_REGION_SES_REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-west-1"];

/// The Amazon SES Regions a pool in `pool_region` may name its email identity in: the
/// Regions every pool can reach ([`CROSS_REGION_SES_REGIONS`]) and the pool's OWN
/// Region, which is the Region the member's documentation calls the typical one.
///
/// The pool's Region is appended rather than inserted, so a pool that already sits in
/// one of the reachable Regions is told about three Regions rather than about the same
/// Region twice.
#[must_use]
pub fn pool_ses_regions(pool_region: &str) -> Vec<String> {
    let mut regions: Vec<String> = CROSS_REGION_SES_REGIONS
        .iter()
        .map(|region| (*region).to_string())
        .collect();
    if !regions
        .iter()
        .any(|region| region.eq_ignore_ascii_case(pool_region))
    {
        regions.push(pool_region.to_string());
    }
    regions
}

/// The sentence a `SourceArn` whose Region a pool in `pool_region` may not send from is
/// refused with.
///
/// Fixed text naming the member, and then the Regions that pool MAY name an identity in
/// ([`pool_ses_regions`]) — the one thing a caller cannot work out from the refusal
/// otherwise. Neither the value the request carried nor the Region it named is restated:
/// what the caller has to learn is the set it missed.
#[must_use]
pub fn source_arn_region_message(pool_region: &str) -> String {
    format!(
        "Invalid EmailConfiguration.SourceArn. Provided SourceArn must be in one of the \
         following SES regions: {}.",
        pool_ses_regions(pool_region).join(", ")
    )
}

/// The refusal an `EmailConfiguration.SourceArn` of `source_arn` owes a pool in
/// `pool_region`, or `None` where its Region is one that pool may send from.
///
/// Asked of a value that names an email identity of this account at all
/// ([`email_identity_named`]): an ARN naming another service, another account or another
/// Amazon SES resource names no identity whose Region could be read, and is answered by
/// the gate that reports it as the foreign value it is
/// ([`FOREIGN_EMAIL_IDENTITY_MESSAGE`]). What is read is the ARN's Region FIELD, so a
/// field naming no single Region — a wildcard, an empty field — is outside the permitted
/// set exactly as a Region outside it is, and is refused the same way rather than as a
/// malformed value.
///
/// A write naming no sender asks nothing.
#[must_use]
pub fn email_sender_region_refusal(pool_region: &str, source_arn: Option<&str>) -> Option<String> {
    let source_arn = source_arn.filter(|arn| !arn.is_empty())?;
    email_identity_named(source_arn)?;
    let named = ::service_common::arn::parse(source_arn)?.region;
    pool_ses_regions(pool_region)
        .iter()
        .all(|region| !region.eq_ignore_ascii_case(named))
        .then(|| source_arn_region_message(pool_region))
}

/// The sentence a configuration naming the BUILT-IN sending account beside a `From`
/// address is refused with. Fixed text: it names the member that may not be configured
/// and the configuration that may not carry it, and neither the pool nor the address.
pub const DEFAULT_SENDER_FROM_MESSAGE: &str =
    "Cannot configure From email address for default email configuration";

/// The sentence such a configuration is refused with when it names an Amazon SES
/// configuration set. Fixed text, for the same reason.
pub const DEFAULT_SENDER_CONFIGURATION_SET_MESSAGE: &str =
    "Cannot configure SES configuration set for default email configuration";

/// Whether `configuration` sends the pool's email through Amazon Cognito's BUILT-IN
/// email account rather than through the caller's own Amazon SES.
///
/// Read off the account the pool would send under, not off the member's presence: a
/// configuration that names no `EmailSendingAccount` sends under
/// [`DEFAULT_EMAIL_SENDING_ACCOUNT`] ([`effective_email_configuration`] stores exactly
/// that), so it is the built-in account too.
#[must_use]
pub fn sends_with_built_in_email_account(configuration: &EmailConfigurationType) -> bool {
    configuration
        .email_sending_account
        .as_deref()
        .unwrap_or(DEFAULT_EMAIL_SENDING_ACCOUNT)
        == DEFAULT_EMAIL_SENDING_ACCOUNT
}

/// The refusal a pool's `EmailConfiguration` owes the built-in sending account, or
/// `None` where it configures nothing that account has no use for.
///
/// The `From` address is read first: it is the member of the two that decides who the
/// mail appears to come FROM, so a configuration naming both is told about the sender
/// before the event publishing. A pool write that carries no configuration at all
/// configures neither.
#[must_use]
pub fn default_sender_refusal(
    configuration: Option<&EmailConfigurationType>,
) -> Option<&'static str> {
    let configuration = configuration?;
    if !sends_with_built_in_email_account(configuration) {
        return None;
    }
    if configuration.from.is_some() {
        return Some(DEFAULT_SENDER_FROM_MESSAGE);
    }
    configuration
        .configuration_set
        .is_some()
        .then_some(DEFAULT_SENDER_CONFIGURATION_SET_MESSAGE)
}

/// The sentence a request that configures email message MFA on a pool sending through
/// the built-in email account is refused with.
///
/// Fixed text: it names the configuration that was asked for, the setting of the pool
/// that excludes it and what has to change, and nothing of the pool or the request.
pub const EMAIL_MFA_DEFAULT_SENDER_MESSAGE: &str =
    "Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an \
     EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount.";

/// The refusal email message MFA owes a pool whose stored `EmailConfiguration` is
/// `configuration`, or `None` where that pool can deliver it.
///
/// An email MFA code is an email the POOL sends, so it goes out through the pool's own
/// email sender: the built-in account "allows only a limited number of emails each day
/// for your user pool" (`EmailConfigurationType.EmailSendingAccount`) and is not a path
/// a second authentication factor is delivered over, so the factor is refused on such a
/// pool rather than configured as one nothing would deliver.
#[must_use]
pub fn email_mfa_sender_refusal(configuration: &EmailConfigurationType) -> Option<&'static str> {
    sends_with_built_in_email_account(configuration).then_some(EMAIL_MFA_DEFAULT_SENDER_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a pool may name its email identity in its own Region or in one of the
    /// Regions every pool can reach Amazon SES in, and a `SourceArn` naming any other
    /// Region is refused with the set it missed.
    ///
    /// The rows differ along what the rule generalises over: whether the ARN's Region is
    /// the pool's own, one of the reachable ones, another Region entirely, a field
    /// naming no single Region or an empty field — and along values that name no email
    /// identity of this account at all, which this reading answers nothing about.
    #[test]
    fn only_a_reachable_source_arn_region_is_admitted() {
        let account = ::engine::emulator_account_id();
        let identity = |region: &str| format!("arn:aws:ses:{region}:{account}:identity/example.com");
        let rows: Vec<(&str, &str, Option<String>, bool)> = vec![
            (
                "the pool's own Region, which is also a reachable one",
                "us-west-2",
                Some(identity("us-west-2")),
                true,
            ),
            (
                "the pool's own Region, which is not a reachable one",
                "eu-central-1",
                Some(identity("eu-central-1")),
                true,
            ),
            (
                "a reachable Region other than the pool's",
                "eu-central-1",
                Some(identity("us-east-1")),
                true,
            ),
            (
                "another Region entirely",
                "us-west-2",
                Some(identity("ap-northeast-3")),
                false,
            ),
            (
                "a Region field naming no single Region",
                "us-west-2",
                Some(identity("*")),
                false,
            ),
            (
                "an empty Region field",
                "us-west-2",
                Some(format!("arn:aws:ses::{account}:identity/example.com")),
                false,
            ),
            (
                "an identity Region spelled in upper case",
                "us-west-2",
                Some(identity("US-EAST-1")),
                true,
            ),
            (
                "an ARN of another service in a Region no pool can reach",
                "us-west-2",
                Some(format!("arn:aws:sns:ap-northeast-3:{account}:notifications")),
                true,
            ),
            (
                "an Amazon SES identity of another account elsewhere",
                "us-west-2",
                Some("arn:aws:ses:ap-northeast-3:111111111111:identity/example.com".to_string()),
                true,
            ),
            ("no sender at all", "us-west-2", None, true),
            ("an empty sender", "us-west-2", Some(String::new()), true),
        ];
        for (case, pool_region, source_arn, admitted) in rows {
            let actual = email_sender_region_refusal(pool_region, source_arn.as_deref());
            assert_eq!(
                actual.is_none(),
                admitted,
                "case {case:?}: expected admitted = {admitted} for {source_arn:?} in \
                 {pool_region:?}, got {actual:?}"
            );
            if let Some(message) = actual {
                assert_eq!(
                    message,
                    source_arn_region_message(pool_region),
                    "case {case:?}: the refusal must state the Regions this pool may name"
                );
            }
        }
    }

    /// RULE: the refusal states the pool's own Region and the Regions every pool can
    /// reach, and no other Region.
    ///
    /// The rows differ along whether the pool's Region is one of the reachable ones.
    #[test]
    fn the_region_refusal_states_the_regions_the_pool_may_name() {
        let rows = [
            (
                "a pool in a Region every pool can reach",
                "us-west-2",
                "us-east-1, us-west-2, eu-west-1",
            ),
            (
                "a pool in a Region of its own",
                "eu-central-1",
                "us-east-1, us-west-2, eu-west-1, eu-central-1",
            ),
        ];
        for (case, pool_region, stated) in rows {
            let actual = source_arn_region_message(pool_region);
            let expected = format!(
                "Invalid EmailConfiguration.SourceArn. Provided SourceArn must be in one of the \
                 following SES regions: {stated}."
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the built-in sending account takes neither a `From` address nor an Amazon
    /// SES configuration set, and the account a configuration names none is that one.
    ///
    /// The rows differ along which of the two members is carried, whether both are,
    /// which sending account is named, and whether a configuration is carried at all.
    #[test]
    fn the_built_in_sending_account_takes_neither_member() {
        let configuration = |account: Option<&str>, from: Option<&str>, set: Option<&str>| {
            EmailConfigurationType {
                email_sending_account: account.map(str::to_string),
                from: from.map(str::to_string),
                configuration_set: set.map(str::to_string),
                ..EmailConfigurationType::default()
            }
        };
        let built_in = Some(DEFAULT_EMAIL_SENDING_ACCOUNT);
        let developer = Some("DEVELOPER");
        let rows: Vec<(&str, Option<EmailConfigurationType>, Option<&str>)> = vec![
            (
                "the built-in account with a From address",
                Some(configuration(built_in, Some("Pool <sender@example.com>"), None)),
                Some(DEFAULT_SENDER_FROM_MESSAGE),
            ),
            (
                "the built-in account with a configuration set",
                Some(configuration(built_in, None, Some("newsletters"))),
                Some(DEFAULT_SENDER_CONFIGURATION_SET_MESSAGE),
            ),
            (
                "the built-in account with both",
                Some(configuration(
                    built_in,
                    Some("Pool <sender@example.com>"),
                    Some("newsletters"),
                )),
                Some(DEFAULT_SENDER_FROM_MESSAGE),
            ),
            (
                "no sending account named, with a From address",
                Some(configuration(None, Some("Pool <sender@example.com>"), None)),
                Some(DEFAULT_SENDER_FROM_MESSAGE),
            ),
            (
                "no sending account named, with a configuration set",
                Some(configuration(None, None, Some("newsletters"))),
                Some(DEFAULT_SENDER_CONFIGURATION_SET_MESSAGE),
            ),
            (
                "the built-in account with neither",
                Some(configuration(built_in, None, None)),
                None,
            ),
            (
                "the caller's own Amazon SES with both",
                Some(configuration(
                    developer,
                    Some("Pool <sender@example.com>"),
                    Some("newsletters"),
                )),
                None,
            ),
            ("no configuration at all", None, None),
        ];
        for (case, requested, expected) in rows {
            let actual = default_sender_refusal(requested.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // Email message MFA is delivered through the same sender, so it is refused
            // on exactly the configurations that send through the built-in account.
            if let Some(stored) = requested {
                let built_in = sends_with_built_in_email_account(&stored);
                let mfa = email_mfa_sender_refusal(&stored);
                assert_eq!(
                    mfa.is_some(),
                    built_in,
                    "case {case:?}: email MFA must be refused exactly where the pool sends \
                     through the built-in account ({built_in}), got {mfa:?}"
                );
            }
        }
    }
}
