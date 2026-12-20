// SPDX-License-Identifier: CC0-1.0

//! What a `GeoMatchStatement` says about where one request came from: the labels it adds
//! to every request it inspects, and the country its criterion is evaluated against.
//!
//! `GeoMatchStatement` is "a rule statement that LABELS web requests by country and region
//! and that matches against web requests based on country code. A geo match rule labels
//! every request that it inspects regardless of whether it finds a match" — so the labels
//! are not a side effect of matching, they are the statement's first job, and the
//! documented way to write a geo policy is "configure your geo match rule with Count action
//! so that it only labels requests. Then, add one or more label match rules to run after
//! the geo match rule and configure them to match against the geographic labels".
//!
//! The label texts are the member's own: "if you use the web request origin, the label
//! formats are `awswaf:clientip:geo:region:<ISO country code>-<ISO region code>` and
//! `awswaf:clientip:geo:country:<ISO country code>`. If you use a forwarded IP address, the
//! label formats are `awswaf:forwardedip:geo:region:…` and
//! `awswaf:forwardedip:geo:country:…`" — a fixed namespace of WAF's own rather than the web
//! ACL's, which is what a `LabelMatchStatement` keyed on `awswaf:clientip:geo:country`
//! resolves against.
//!
//! WHERE the address is is the one thing this emulator cannot look up: it holds no
//! geolocation database, and inventing a country per address would make every rule written
//! on a specific country match by accident. What it does hold is where the WAF endpoint
//! deciding the request runs — a web ACL belongs to one Region, and every request this
//! emulator serves arrives at that Region's endpoint from this machine — so the location
//! reported for a request is the location of that Region ([`REGION_LOCATIONS`]), which is
//! published data rather than a guess. A Region whose location this emulator does not state
//! yields no location at all, and a statement with no location to report labels nothing and
//! matches nothing.

use super::*;

/// The namespace the labels of a statement reading the request ORIGIN carry.
const CLIENT_IP_GEO_NAMESPACE: &str = "awswaf:clientip:geo:";

/// The namespace the labels of a statement reading a FORWARDED address carry.
const FORWARDED_IP_GEO_NAMESPACE: &str = "awswaf:forwardedip:geo:";

/// The label naming the country: `<namespace>country:<ISO country code>`.
const COUNTRY_LABEL: &str = "country:";

/// The label naming the region: `<namespace>region:<ISO country code>-<ISO region code>`.
const REGION_LABEL: &str = "region:";

/// Where one request came from, as the ISO 3166 codes a geo match statement labels it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Location {
    /// The ISO 3166-1 alpha-2 country code (`CountryCode`'s own vocabulary).
    pub country: &'static str,
    /// The ISO 3166-2 subdivision code of the region within that country, without its
    /// country prefix; empty for a location whose country states no subdivision.
    pub region: &'static str,
}

/// Where each AWS Region is, as the ISO 3166 codes of its published location.
///
/// Source: the location AWS publishes for each Region of its global infrastructure (the
/// city or area named beside the Region code), rendered as the ISO 3166-1 alpha-2 code of
/// its country and the ISO 3166-2 subdivision code of that location. A subdivision is
/// stated only where the country has one for the published location; a country whose
/// published location sits in no subdivision states none, and the region label is then not
/// composed at all.
const REGION_LOCATIONS: &[(&str, Location)] = &[
    // US East (N. Virginia), US East (Ohio), US West (N. California), US West (Oregon).
    ("us-east-1", Location { country: "US", region: "VA" }),
    ("us-east-2", Location { country: "US", region: "OH" }),
    ("us-west-1", Location { country: "US", region: "CA" }),
    ("us-west-2", Location { country: "US", region: "OR" }),
    // Canada (Central) is in Montréal, Québec; Canada West (Calgary) in Alberta.
    ("ca-central-1", Location { country: "CA", region: "QC" }),
    ("ca-west-1", Location { country: "CA", region: "AB" }),
    // South America (São Paulo), Mexico (Central) in Mexico City.
    ("sa-east-1", Location { country: "BR", region: "SP" }),
    ("mx-central-1", Location { country: "MX", region: "CMX" }),
    // Europe (Ireland) in Dublin, (London), (Paris), (Frankfurt), (Stockholm), (Milan),
    // (Zurich), (Spain) in Aragón.
    ("eu-west-1", Location { country: "IE", region: "D" }),
    ("eu-west-2", Location { country: "GB", region: "LND" }),
    ("eu-west-3", Location { country: "FR", region: "IDF" }),
    ("eu-central-1", Location { country: "DE", region: "HE" }),
    ("eu-central-2", Location { country: "CH", region: "ZH" }),
    ("eu-north-1", Location { country: "SE", region: "AB" }),
    ("eu-south-1", Location { country: "IT", region: "MI" }),
    ("eu-south-2", Location { country: "ES", region: "AR" }),
    // Africa (Cape Town) in the Western Cape, Israel (Tel Aviv), Middle East (UAE) in
    // Dubai, Middle East (Bahrain), whose country states no subdivision here.
    ("af-south-1", Location { country: "ZA", region: "WC" }),
    ("il-central-1", Location { country: "IL", region: "TA" }),
    ("me-central-1", Location { country: "AE", region: "DU" }),
    ("me-south-1", Location { country: "BH", region: "" }),
    // Asia Pacific: Tokyo, Osaka, Seoul, Mumbai, Hyderabad, Singapore, Sydney,
    // Melbourne, Jakarta, Hong Kong. Singapore and Hong Kong state no subdivision.
    ("ap-northeast-1", Location { country: "JP", region: "13" }),
    ("ap-northeast-3", Location { country: "JP", region: "27" }),
    ("ap-northeast-2", Location { country: "KR", region: "11" }),
    ("ap-south-1", Location { country: "IN", region: "MH" }),
    ("ap-south-2", Location { country: "IN", region: "TG" }),
    ("ap-southeast-1", Location { country: "SG", region: "" }),
    ("ap-southeast-2", Location { country: "AU", region: "NSW" }),
    ("ap-southeast-4", Location { country: "AU", region: "VIC" }),
    ("ap-southeast-3", Location { country: "ID", region: "JK" }),
    ("ap-east-1", Location { country: "HK", region: "" }),
];

/// Where the Region `region` is, or `None` for a Region this emulator states no location
/// for.
pub(super) fn location_of_region(region: &str) -> Option<Location> {
    REGION_LOCATIONS
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(region))
        .map(|(_, location)| *location)
}

/// Where the request `geo` reads an address of came from, or `None` when the statement has
/// no address to read or this emulator states no location for the deciding Region.
pub(super) fn located(
    request: &InspectedRequest,
    region: &str,
    geo: &GeoMatchStatement,
) -> Option<Location> {
    judged_address(request, geo)?;
    location_of_region(region)
}

/// The address `geo` judges the request by: the one the request's origin reports, or the
/// forwarded address its `ForwardedIPConfig` names — "the configuration for inspecting IP
/// addresses in an HTTP header that you specify, instead of using the IP address that's
/// reported by the web request origin".
///
/// `None` when a configured header carries no valid address at all, which is the case the
/// configuration's own `FallbackBehavior` decides ([`fallback_matches`]).
fn judged_address(request: &InspectedRequest, geo: &GeoMatchStatement) -> Option<String> {
    let Some(config) = geo.forwarded_ip_config.as_ref() else {
        return Some(request.client_ip.clone());
    };
    forwarded_addresses(request, &config.header_name)
        .into_iter()
        .next()
}

/// Whether a geo match statement whose configured header carries no valid address matches:
/// `FallbackBehavior` is "the match status to assign to the web request if the request
/// doesn't have a valid IP address in the specified position".
pub(super) fn fallback_matches(geo: &GeoMatchStatement) -> bool {
    geo.forwarded_ip_config
        .as_ref()
        .is_some_and(|config| config.fallback_behavior == "MATCH")
}

/// The labels `geo` adds to the request it inspects, whether or not it matches, fully
/// qualified under WAF's own geographic namespace.
///
/// Empty for a statement with no address to read a location for, which is the one case it
/// labels nothing: the labels state where the request came from, and nothing here states a
/// location it could not read.
pub(super) fn labels_of(
    request: &InspectedRequest,
    region: &str,
    geo: &GeoMatchStatement,
) -> Vec<String> {
    let Some(location) = located(request, region, geo) else {
        return Vec::new();
    };
    let namespace = if geo.forwarded_ip_config.is_some() {
        FORWARDED_IP_GEO_NAMESPACE
    } else {
        CLIENT_IP_GEO_NAMESPACE
    };
    let mut labels = vec![format!(
        "{namespace}{COUNTRY_LABEL}{}",
        location.country
    )];
    if !location.region.is_empty() {
        labels.push(format!(
            "{namespace}{REGION_LABEL}{}-{}",
            location.country, location.region
        ));
    }
    labels
}
