// SPDX-License-Identifier: CC0-1.0

//! How a listing refuses a KEY it does not define: a `Filters[].Name` outside the
//! vocabulary it selects on, and a `SortBy` outside the elements it orders by.
//!
//! Both faults travel as the `InvalidParameterException` every listing models, and
//! that one shape covers a dozen distinct faults at one HTTP status, so the
//! bracketed service error code inside the message is what tells them apart. The
//! code is the LISTING's: the recorded refusals show two listings handed the same
//! unknown filter key answering under two codes, so the code a refusal carries is
//! chosen by the operation that raises it and only the sentence is shared.

use super::*;

/// The service error code `ListResolverDnssecConfigs` reports a `Filters[].Name`
/// outside its vocabulary under.
///
/// Carried for the same reason as [`RSLVR_CODE_INVALID_FILTER_KEY`], which is the
/// code the OTHER listings' recorded refusals of an unknown filter key carry: the
/// status (400) and the exception shape say only that a parameter was bad, so the
/// code says which listing read which parameter.
pub const RSLVR_CODE_DNSSEC_CONFIG_FILTER_KEY: &str = "RSLVR-01809";

/// The service error code a listing reports a `SortBy` outside the elements it
/// orders by under.
///
/// Carried for the same reason as [`RSLVR_CODE_DNSSEC_CONFIG_FILTER_KEY`], and it
/// is the code the recorded refusal of the query-logging listings carries for
/// this fault.
pub const RSLVR_CODE_INVALID_SORT_KEY: &str = "RSLVR-01016";

/// The `InvalidParameterException` a listing answers for a `SortBy` outside the
/// elements it orders by.
///
/// The body is ENTIRELY fixed text behind the service error code for the fault:
/// the element the request asked to sort by is NOT echoed, unlike the filter key
/// an unknown `Filters[].Name` is refused with ([`invalid_filter_name`]) — so two
/// listings handed two different unknown sort keys answer the one body, and no
/// unvalidated request value is reflected back. The parameter at fault is named
/// in the sentence, so no `FieldName` is added beside it, as for
/// [`invalid_domain_or_delegation_record`].
pub fn invalid_sort_key() -> InvalidParameterException {
    InvalidParameterException {
        message: rslvr_message(
            RSLVR_CODE_INVALID_SORT_KEY,
            "The value of the sort key is invalid",
        ),
        field_name: None,
    }
}

/// Whether a listing defines a `Filters[].Name` vocabulary at ALL.
///
/// `Filter$Name`'s doc publishes the valid values per action — "the valid values
/// for `Name` depend on the action that you're including the filter in,
/// ListResolverEndpoints, ListResolverRules, ListResolverRuleAssociations,
/// ListResolverQueryLogConfigs, or ListResolverQueryLogConfigAssociations" — and
/// `ListResolverDnssecConfigs` is not among those actions, even though
/// `Filter`'s own doc counts it among the listings that take the member. So that
/// listing selects on no member: every key is outside its vocabulary and is
/// refused exactly as an unknown key of any other listing is
/// ([`traced_invalid_filter_name`]), rather than being read as a filter it does
/// not define and answering a page that does not answer the query.
///
/// Stated as a predicate over the operation so the one reading of that doc is
/// written once, beside the per-listing codes the refusals carry.
pub fn listing_defines_no_filter_key(operation: &str) -> bool {
    operation == "ListResolverDnssecConfigs"
}

/// [`invalid_filter_name`] closed with the trace clause of the request.
///
/// The refusals of the configurations-for-DNSSEC slice carry that clause — as
/// the recorded bodies of its operations show, and as the rest of this service's
/// per-VPC configuration refusals already report ([`resolver_access_denied`],
/// [`firewall_vpc_not_found`]) — so the listing over those configurations closes
/// its own refusals with it too, and the trace id in it is this REQUEST's
/// ([`request_trace_root`]) rather than anything the caller asked about.
pub fn traced_invalid_filter_name(
    code: &str,
    name: &str,
    trace_root: &str,
) -> InvalidParameterException {
    let stated = invalid_filter_name(code, name);
    InvalidParameterException {
        message: traced_message(stated.message, trace_root),
        ..stated
    }
}
