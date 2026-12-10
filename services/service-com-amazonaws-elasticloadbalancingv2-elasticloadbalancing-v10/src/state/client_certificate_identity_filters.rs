// SPDX-License-Identifier: CC0-1.0

//! The CLIENT CERTIFICATE IDENTITY FILTERS a listener admits a connection by, and which
//! requests may state one at all.
//!
//! `MutualAuthenticationAttributes$ClientCertificateIdentityFilters` is "[Network Load
//! Balancers] The client certificate identity filters. The load balancer admits a connection
//! only if the client certificate matches at least one filter. If you don't specify any
//! filters, the load balancer admits every client certificate that passes trust store
//! validation and revocation checks. You can specify filters only when the mode is `verify`."
//! (`smithy_query(query="shape",shape="MutualAuthenticationAttributes")`). Each filter states
//! the certificate field it matches, how it matches and the value it matches against, and the
//! value's own form is documented with it: "The value must be 1–256 printable ASCII
//! characters. If the field is `san-uri`, the value must begin with a letter. Before the first
//! colon, the value can contain only letters, digits, plus signs (+), hyphens (-), or periods
//! (.). If the match type is `exact`, the value must contain a colon."
//! (`shape="ClientCertificateIdentityFilter"`, member `Value`).
//!
//! RULE: a filter is stored only where the configuration carrying it could admit a connection
//! by it — on a listener of the family the member is bracketed to, under the one mode that
//! judges the client's own certificate, and with a value of the form the field it matches
//! admits — and every other request stating one is refused with this service's own input
//! refusal (`400` `ValidationError`), naming what the caller has to fix, rather than stored.
//! The model states each of those clauses in the member's own documentation and declares no
//! error shape for any of them, which is the channel every other documented bracket of a
//! listener's client certificate handling is refused through
//! ([`super::check_mutual_authentication`]).
//!
//! A configuration stating NO filter is outside the rule entirely: it is the documented form
//! of a listener that admits every certificate its trust store vouches for, so nothing here
//! refuses it and nothing fills a filter in for it.
//!
//! Read here ONCE, so the create that first stores a configuration and the modification that
//! replaces it refuse the same requests in the same words. How many filters one listener holds
//! ("up to 100 filters per listener") and how long one value may be are the member's own
//! `@length` bounds, enforced by the validating walk every request crosses before a handler
//! runs, so they are not restated here.

use super::{
    unsupported_listener_member_message, LoadBalancerFamily, MutualAuthenticationAttributes,
    DEFAULT_MUTUAL_AUTHENTICATION_MODE,
};
use crate::ops::types::ClientCertificateIdentityFilter;

/// The client certificate handling method that judges the client's own certificate, and so
/// the one a filter can be stated under: "You can specify filters only when the mode is
/// `verify`."
pub const CLIENT_CERTIFICATE_VERIFY_MODE: &str = "verify";

/// How a refusal about the filters NAMES them: the member in the prose
/// [`unsupported_listener_member_message`] is worded in, so a filter stated for a family that
/// carries none is refused in the one sentence every member of a listener under that rule is.
pub const CLIENT_CERTIFICATE_IDENTITY_FILTER_MEMBER: &str = "client certificate identity filter";

/// The `ClientCertificateIdentityFilterField` value whose values are URIs — "`san-uri` – A URI
/// in the subject alternative name (SAN)" — the one field the value's own form is documented
/// for.
pub const SAN_URI_FIELD: &str = "san-uri";

/// The `ClientCertificateIdentityFilterMatchType` value that matches a WHOLE field value, as
/// against the `prefix` that matches its beginning: the one the documented colon clause holds
/// for.
pub const EXACT_MATCH_TYPE: &str = "exact";

/// The characters a URI scheme is written in, after the letter it begins with: "Before the
/// first colon, the value can contain only letters, digits, plus signs (+), hyphens (-), or
/// periods (.)."
const SCHEME_PUNCTUATION: &[char] = &['+', '-', '.'];

/// Whether a listener of a load balancer of `family` admits client certificate identity
/// filters at all.
///
/// The member is bracketed "[Network Load Balancers]", and the bracket is the family rather
/// than the protocol: an Application Load Balancer's listener handles client certificates
/// (its mode may be `passthrough`, which no other family's may) and still admits no filter.
pub fn family_admits_client_certificate_identity_filters(family: LoadBalancerFamily) -> bool {
    family == LoadBalancerFamily::Network
}

/// The filters `mutual_authentication` STATES — none for a configuration that is absent, that
/// names the member not at all, or that names it holding no filter, which the member's own
/// `@length` (`0..100`) admits and which admits a connection by no certificate field.
pub fn stated_client_certificate_identity_filters(
    mutual_authentication: Option<&MutualAuthenticationAttributes>,
) -> &[ClientCertificateIdentityFilter] {
    mutual_authentication
        .and_then(|configuration| {
            configuration
                .client_certificate_identity_filters
                .as_deref()
        })
        .unwrap_or_default()
}

/// Enforce the clauses a filter is judged by from the REQUEST alone: the mode it may be stated
/// under, and the form of each value.
///
/// Judged against the configuration the call LEAVES on the listener, which is the one the
/// request carries: the member replaces a listener's client certificate handling outright
/// wherever it is set, so the mode a filter is read against is the mode of the same
/// configuration — [`DEFAULT_MUTUAL_AUTHENTICATION_MODE`] for one that names none, which is
/// the mode such a listener is effectively under
/// ([`super::ListenerRecord::effective_mutual_authentication`]).
pub fn check_client_certificate_identity_filters(
    mutual_authentication: Option<&MutualAuthenticationAttributes>,
) -> Result<(), String> {
    let filters = stated_client_certificate_identity_filters(mutual_authentication);
    if filters.is_empty() {
        return Ok(());
    }
    let mode = mutual_authentication
        .and_then(|configuration| configuration.mode.as_deref())
        .unwrap_or(DEFAULT_MUTUAL_AUTHENTICATION_MODE);
    if mode != CLIENT_CERTIFICATE_VERIFY_MODE {
        return Err(filter_mode_message(mode));
    }
    for filter in filters {
        check_client_certificate_identity_filter_value(filter)?;
    }
    Ok(())
}

/// Enforce the FAMILY bracket on the filters, for a listener of a load balancer of `family`
/// left carrying `mutual_authentication`.
///
/// `Ok(())` for every configuration stating no filter, whatever the family, and for a filter
/// stated on a listener of the family the member is bracketed to; otherwise the sentence
/// [`unsupported_listener_member_message`] words for a member of a listener its family carries
/// none of.
pub fn check_client_certificate_identity_filters_family(
    family: LoadBalancerFamily,
    mutual_authentication: Option<&MutualAuthenticationAttributes>,
) -> Result<(), String> {
    if stated_client_certificate_identity_filters(mutual_authentication).is_empty()
        || family_admits_client_certificate_identity_filters(family)
    {
        return Ok(());
    }
    Err(unsupported_listener_member_message(
        CLIENT_CERTIFICATE_IDENTITY_FILTER_MEMBER,
        family,
    ))
}

/// The sentence a request stating a filter under a mode that judges no client certificate is
/// refused with: the rule, and the mode the configuration leaves the listener under.
///
/// Both halves are stated because the caller has to fix one of the two members from this text
/// alone — drop the filters, or ask for the mode that uses them — and the mode is the
/// configuration's own rather than one recorded call's.
pub fn filter_mode_message(mode: &str) -> String {
    format!(
        "ClientCertificateIdentityFilters can be specified only when Mode is \
         '{CLIENT_CERTIFICATE_VERIFY_MODE}', and this configuration's mode is '{mode}'"
    )
}

/// Enforce the form one filter's value holds: printable ASCII for every field, and the
/// scheme-shaped beginning the `san-uri` field's values carry.
///
/// The value is quoted in each refusal, because the rule is about the value the request gave
/// and the caller has to see which one of them is being refused; the field and the match type
/// are named where the clause is theirs.
pub fn check_client_certificate_identity_filter_value(
    filter: &ClientCertificateIdentityFilter,
) -> Result<(), String> {
    let value = filter.value.as_str();
    // The character rule first, so a value that is no printable ASCII at all is told that
    // rather than a URI clause about characters it does not have.
    if !is_printable_ascii(value) {
        return Err(format!(
            "Client certificate identity filter value '{value}' must contain only printable \
             ASCII characters"
        ));
    }
    if filter.field != SAN_URI_FIELD {
        return Ok(());
    }
    if !has_uri_scheme_form(value) {
        return Err(format!(
            "Client certificate identity filter value '{value}' must begin with a letter and, \
             before the first colon, contain only letters, digits, plus signs (+), hyphens (-), \
             or periods (.)"
        ));
    }
    if filter.match_type == EXACT_MATCH_TYPE && !value.contains(':') {
        return Err(format!(
            "Client certificate identity filter value '{value}' must contain a colon when \
             MatchType is '{EXACT_MATCH_TYPE}'"
        ));
    }
    Ok(())
}

/// Whether every character of `value` is printable ASCII — the graphic characters and the
/// space, which a certificate subject is written with ("The value must be 1–256 printable
/// ASCII characters").
fn is_printable_ascii(value: &str) -> bool {
    value
        .chars()
        .all(|character| character.is_ascii_graphic() || character == ' ')
}

/// Whether `value` begins the way a URI does: a letter, then only the characters a scheme is
/// written in, up to the first colon — the whole value when it holds no colon, which is the
/// beginning of a scheme a `prefix` match states.
fn has_uri_scheme_form(value: &str) -> bool {
    let scheme = value.split(':').next().unwrap_or_default();
    scheme
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic())
        && scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || SCHEME_PUNCTUATION.contains(&character)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One filter, by the four members `ClientCertificateIdentityFilter` requires.
    fn filter(field: &str, match_type: &str, value: &str) -> ClientCertificateIdentityFilter {
        ClientCertificateIdentityFilter {
            field: field.to_string(),
            // "The only supported action is `accept`", so no row differs in it.
            action: "accept".to_string(),
            match_type: match_type.to_string(),
            value: value.to_string(),
        }
    }

    /// A configuration at `mode` carrying `filters`.
    fn configuration(
        mode: Option<&str>,
        filters: Vec<ClientCertificateIdentityFilter>,
    ) -> MutualAuthenticationAttributes {
        MutualAuthenticationAttributes {
            mode: mode.map(str::to_string),
            client_certificate_identity_filters: Some(filters),
            ..MutualAuthenticationAttributes::default()
        }
    }

    /// RULE: a filter may be stated only under the mode that judges the client's own
    /// certificate, and a configuration stating none is outside the rule whatever its mode.
    ///
    /// The rows span what the rule generalises over: every documented mode, the configuration
    /// that names no mode at all, the configuration that is absent, and — at each of those —
    /// whether a filter is stated, including the empty list the member's own length admits.
    #[test]
    fn a_filter_is_stated_only_under_the_mode_that_judges_a_certificate() {
        let one = || vec![filter("subject-cn", "exact", "client.example.com")];
        let rows: Vec<(&str, Option<MutualAuthenticationAttributes>, bool)> = vec![
            ("no configuration at all", None, true),
            ("verify with one filter", Some(configuration(Some(CLIENT_CERTIFICATE_VERIFY_MODE), one())), true),
            (
                "verify with several filters",
                Some(configuration(
                    Some(CLIENT_CERTIFICATE_VERIFY_MODE),
                    vec![
                        filter("san-dns", "prefix", "edge."),
                        filter("subject-ou", "exact", "payments team"),
                    ],
                )),
                true,
            ),
            ("off with one filter", Some(configuration(Some("off"), one())), false),
            (
                "passthrough with one filter",
                Some(configuration(Some("passthrough"), one())),
                false,
            ),
            ("no mode with one filter", Some(configuration(None, one())), false),
            ("off with no filter", Some(configuration(Some("off"), Vec::new())), true),
            ("no mode with no filter", Some(configuration(None, Vec::new())), true),
            (
                "verify with no filter",
                Some(configuration(Some(CLIENT_CERTIFICATE_VERIFY_MODE), Vec::new())),
                true,
            ),
        ];
        for (case, configured, admitted) in &rows {
            let answer = check_client_certificate_identity_filters(configured.as_ref());
            assert_eq!(
                answer.is_ok(),
                *admitted,
                "case {case}: expected admitted={admitted}, got {answer:?}"
            );
        }
    }

    /// RULE: the refusal about the mode states the rule and the mode the configuration leaves
    /// the listener under, and nothing else.
    #[test]
    fn the_mode_refusal_states_the_rule_and_the_mode_it_judged() {
        for mode in ["off", "passthrough"] {
            let stated = filter_mode_message(mode);
            assert_eq!(
                stated,
                format!(
                    "ClientCertificateIdentityFilters can be specified only when Mode is \
                     'verify', and this configuration's mode is '{mode}'"
                ),
                "case {mode}: unexpected refusal {stated:?}"
            );
        }
    }

    /// RULE: a filter is stated only on a listener of the family the member is bracketed to,
    /// and a configuration stating none is served for every family.
    ///
    /// The rows span every family `LoadBalancerTypeEnum` names, crossed with stating a filter
    /// and stating none.
    #[test]
    fn a_filter_is_stated_only_for_the_family_the_member_is_bracketed_to() {
        let configured = configuration(
            Some(CLIENT_CERTIFICATE_VERIFY_MODE),
            vec![filter("subject-cn", "exact", "client.example.com")],
        );
        let none = configuration(Some(CLIENT_CERTIFICATE_VERIFY_MODE), Vec::new());
        let rows: &[(&str, LoadBalancerFamily, bool, Option<&str>)] = &[
            ("a network listener stating a filter", LoadBalancerFamily::Network, true, None),
            (
                "an application listener stating a filter",
                LoadBalancerFamily::Application,
                true,
                Some("A client certificate identity filter cannot be specified for application listeners"),
            ),
            (
                "a gateway listener stating a filter",
                LoadBalancerFamily::Gateway,
                true,
                Some("A client certificate identity filter cannot be specified for gateway listeners"),
            ),
            ("a network listener stating none", LoadBalancerFamily::Network, false, None),
            (
                "an application listener stating none",
                LoadBalancerFamily::Application,
                false,
                None,
            ),
            ("a gateway listener stating none", LoadBalancerFamily::Gateway, false, None),
        ];
        for (case, family, states_filter, expected) in rows {
            let configured = if *states_filter { &configured } else { &none };
            let answer = check_client_certificate_identity_filters_family(*family, Some(configured));
            assert_eq!(
                answer.as_ref().err().map(String::as_str),
                *expected,
                "case {case}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a filter's value holds the form the field it matches admits — printable ASCII for
    /// every field, and a scheme-shaped beginning for the URI field, which an `exact` match
    /// states a whole URI of.
    ///
    /// The rows span what the rule generalises over: each documented field, both match types,
    /// and the characters the clauses turn on — the space a subject carries, a character
    /// outside ASCII, the punctuation a scheme admits, one it does not, a leading digit, and
    /// the colon an exact URI match must hold.
    #[test]
    fn a_filter_value_holds_the_form_its_field_admits() {
        let rows: &[(&str, &str, &str, &str, bool)] = &[
            ("a subject common name", "subject-cn", "exact", "client.example.com", true),
            ("a subject unit holding a space", "subject-ou", "prefix", "payments team", true),
            ("a DNS name prefix", "san-dns", "prefix", "edge.", true),
            ("a value outside ASCII", "subject-cn", "exact", "clientÉ.example.com", false),
            ("a value holding a control character", "subject-cn", "exact", "client\u{7}", false),
            ("a whole URI", "san-uri", "exact", "spiffe://example.com/workload", true),
            ("a scheme prefix with no colon", "san-uri", "prefix", "spiffe", true),
            (
                "a scheme prefix holding the punctuation a scheme admits",
                "san-uri",
                "prefix",
                "sp+if-fe.1",
                true,
            ),
            ("an exact URI with no colon", "san-uri", "exact", "spiffe", false),
            ("a URI beginning with a digit", "san-uri", "exact", "1spiffe://example.com", false),
            (
                "a URI whose scheme holds an underscore",
                "san-uri",
                "exact",
                "sp_iffe://example.com",
                false,
            ),
            (
                "an underscore after the colon, which the clause does not reach",
                "san-uri",
                "exact",
                "spiffe://example.com/work_load",
                true,
            ),
        ];
        for (case, field, match_type, value, admitted) in rows {
            let answer =
                check_client_certificate_identity_filter_value(&filter(field, match_type, value));
            assert_eq!(
                answer.is_ok(),
                *admitted,
                "case {case}: expected admitted={admitted}, got {answer:?}"
            );
        }
    }
}
