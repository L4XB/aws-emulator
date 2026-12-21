// SPDX-License-Identifier: CC0-1.0

//! How a paginated listing refuses a `NextToken` it never issued.
//!
//! A cursor is minted by whoever owns the collection being paged, so the refusal of
//! one that was never minted is THAT component's refusal, and which component it is
//! decides the sentence a caller reads:
//!
//! * a listing over this service's OWN records (the Resolvers on an Outpost) is
//!   refused by Route 53 Resolver itself, with its coded "invalid next token"
//!   sentence ([`coded_next_token_validation`]), and a listing over the DNS FIREWALL
//!   records (the domain lists, rule groups, rules and associations) with the fixed
//!   sentence DNS Firewall words the same fault with
//!   ([`firewall_next_token_validation`]);
//! * the per-VPC firewall configuration listing pages the account's Amazon EC2 VPC
//!   inventory, whose cursors that service mints and validates, so the refusal is
//!   EC2's own `InvalidParameterValue` sentence as the SDK layer that relayed the
//!   call renders it ([`relayed_next_token_validation`]).
//!
//! Both close with the trace clause of the request, like every other refusal of this
//! service ([`traced_message`]), and both travel as the `ValidationException` those
//! listings model: none of them declares `InvalidNextTokenException`
//! (`smithy_query(query="operation",operation="ListFirewallConfigs")`), which is the
//! shape the listings that DO declare it answer through [`invalid_next_token`].

use super::*;

/// The sentence that states a `NextToken` the service did not issue, worded by the
/// component that validates the cursor — the value it was handed, the parameter it
/// was handed as, and what was wrong with it.
///
/// The submitted token is its one variable part, so two tokens give two sentences.
/// Shared by both refusals here and by [`invalid_next_token_parameter`], so the
/// fixed text is written once.
pub fn unissued_next_token_sentence(next_token: &str) -> String {
    format!("Value ( {next_token} ) for parameter NextToken is invalid. The token is invalid.")
}

/// The `ValidationException` a listing over the account's VPC inventory answers for a
/// cursor that inventory never issued.
///
/// The collection is the account's VPCs, which Amazon EC2 owns, so the cursor is
/// resolved by CALLING that service and the refusal that comes back is its own: the
/// sentence EC2 words for the value ([`unissued_next_token_sentence`]), reported the
/// way this service reports every refusal it relays from that inventory
/// ([`relayed_ec2_message`]) and under the error code EC2 refuses a parameter value
/// it will not read with.
pub fn relayed_next_token_validation(next_token: &str, trace_root: &str) -> ValidationException {
    ValidationException {
        message: Some(relayed_ec2_message(
            &unissued_next_token_sentence(next_token),
            EC2_CODE_INVALID_PARAMETER_VALUE,
            trace_root,
        )),
    }
}

/// The sentence Route 53 Resolver words for a `NextToken` it never issued: the
/// service error code for that fault ([`RSLVR_CODE_INVALID_NEXT_TOKEN`]), the fixed
/// text, and the token the request sent double-quoted inside it as its one variable
/// part.
///
/// The ONE spelling of it, so the two shapes that carry this fault — the
/// `InvalidNextTokenException` the listings that model it answer
/// ([`invalid_next_token`]) and the `ValidationException` the listings that model no
/// such shape answer ([`coded_next_token_validation`]) — cannot word it two ways.
pub fn coded_next_token_message(next_token: &str) -> String {
    rslvr_message(
        RSLVR_CODE_INVALID_NEXT_TOKEN,
        &format!(r#"Invalid next token: "{next_token}", invalid version"#),
    )
}

/// The service error code `ListResolverDnssecConfigs` reports a `NextToken` it
/// never issued under.
///
/// Which of its two modelled token refusals a listing answers, and under which
/// code, is the LISTING's and not uniform across the service: the recorded
/// refusals show this listing answering the PARAMETER fault under this code where
/// the endpoint-IP listing answers `InvalidNextTokenException` under
/// [`RSLVR_CODE_INVALID_NEXT_TOKEN`]. See [`unissued_next_token_parameter`].
pub const RSLVR_CODE_DNSSEC_CONFIG_NEXT_TOKEN: &str = "RSLVR-01801";

/// The service error code `ListResolverQueryLogConfigs` reports a `NextToken` it
/// never issued under, carried for the same reason as
/// [`RSLVR_CODE_DNSSEC_CONFIG_NEXT_TOKEN`].
pub const RSLVR_CODE_QUERY_LOG_CONFIG_NEXT_TOKEN: &str = "RSLVR-00301";

/// The `InvalidParameterException` a listing answers for a `NextToken` it never
/// issued, where the refusal that listing records is the PARAMETER fault under
/// its own service error code.
///
/// The body is ENTIRELY fixed text behind `code`: the rejected token is NOT
/// echoed — unlike [`coded_next_token_message`], whose sentence quotes it — so a
/// caller resuming a stale cursor is told which parameter is at fault without the
/// value it sent being reflected back into the error body. The parameter is named
/// in the sentence, so no `FieldName` is added beside it, as for
/// [`invalid_next_token_parameter`], which words the same fault the way the
/// listings whose recorded refusal comes from the VPC inventory state it.
pub fn unissued_next_token_parameter(code: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: rslvr_message(code, "The value of NextToken is invalid"),
        field_name: None,
    }
}

/// [`unissued_next_token_parameter`] closed with the trace clause of the request,
/// for the listing whose slice reports every refusal with it
/// ([`traced_invalid_filter_name`] states why).
pub fn traced_unissued_next_token_parameter(
    code: &str,
    trace_root: &str,
) -> InvalidParameterException {
    let stated = unissued_next_token_parameter(code);
    InvalidParameterException {
        message: traced_message(stated.message, trace_root),
        ..stated
    }
}

/// The `ValidationException` a listing over this service's own records answers for a
/// cursor it never issued.
///
/// The collection is this service's, so the refusal is this service's: the sentence it
/// words that fault with ([`coded_next_token_message`]), closed with the trace clause
/// of the request. It states the same fault as [`invalid_next_token`] and differs from
/// it only in the shape it travels as, which is the one these listings model.
pub fn coded_next_token_validation(next_token: &str, trace_root: &str) -> ValidationException {
    ValidationException {
        message: Some(traced_message(
            coded_next_token_message(next_token),
            trace_root,
        )),
    }
}

/// The Route 53 Resolver service error code a DNS FIREWALL listing reports a
/// `NextToken` it never issued under.
///
/// Which of its token refusals a listing answers, and under which code, is the
/// LISTING's and not uniform across the service ([`unissued_next_token_parameter`]
/// states the same for the two that answer the parameter fault): the recorded
/// refusals show the DNS Firewall listings answering this code where the listings
/// over the Resolver endpoints, rules and associations answer
/// [`RSLVR_CODE_INVALID_NEXT_TOKEN`].
pub const RSLVR_CODE_FIREWALL_NEXT_TOKEN: &str = "RSLVR-02009";

/// The `ValidationException` a DNS Firewall listing answers for a cursor it never
/// issued.
///
/// The body is ENTIRELY fixed text behind the code DNS Firewall states for the
/// fault ([`RSLVR_CODE_FIREWALL_NEXT_TOKEN`]): the token is NOT echoed — unlike
/// [`coded_next_token_message`], whose sentence quotes it — so a caller resuming a
/// cursor these listings never minted is told what to do about it without the
/// value it sent being reflected back into the error body. Closed with the trace
/// clause of the request, as every other DNS Firewall refusal is
/// ([`traced_message`]), which is the only part of it that is not fixed text.
pub fn firewall_next_token_validation(trace_root: &str) -> ValidationException {
    ValidationException {
        message: Some(traced_message(
            rslvr_message_sentences(
                RSLVR_CODE_FIREWALL_NEXT_TOKEN,
                &[
                    "The NextToken included in the request isn’t valid",
                    "Delete it, and try again",
                ],
            ),
            trace_root,
        )),
    }
}
