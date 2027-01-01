// SPDX-License-Identifier: CC0-1.0

//! The name a Lightsail DNS zone can be created under, in a module of its own.
//! Re-exported from [`super`], so every caller reaches it as `crate::state::…`
//! exactly like the rest of that module.
//!
//! A DNS zone is created for a domain the account has REGISTERED: the modelled
//! `CreateDomain` documentation calls it "the specified domain
//! (`example.com`)" and `CreateDomainRequest$domainName` "the domain name to
//! manage (`example.com`)" — a name registered directly beneath a public
//! suffix. A name further down that tree is a name INSIDE such a zone, which is
//! what the zone's own recordset entries address (`CreateDomainEntry`), so it
//! is not a second zone: the service refuses it rather than holding a zone no
//! registry delegates to the account.
//!
//! That is a rule rather than a list this crate maintains, and the Public
//! Suffix List is where the boundary is published; this service reads it
//! through the tree's one home for that list
//! ([`::service_common::public_suffix`]), so `com`, `co.uk`, `com.au` and every
//! ccTLD are suffixes names are registered under, while an ordinary name
//! beneath one is not. The SYNTAX
//! half of the rule — what a label may carry and how long a name may be — is
//! [`super::validate_domain_name`], shared with every other member of this
//! service that takes a DNS name.

use super::validate_domain_name;

/// Whether `domain_name` is a name this service can create a DNS zone under:
/// a syntactically valid domain name ([`validate_domain_name`]) that is
/// REGISTRABLE — exactly one label in front of the public suffix its names are
/// registered under.
///
/// The list answers the public suffix OF a name, falling back to its implicit
/// "any unknown single label" rule for a suffix it does not carry, so a name
/// under a test or example top-level label is read the same way as one under a
/// registry's. It is read through the tree's one home for that list
/// ([`::service_common::public_suffix`]), which is asked about the name however
/// it is cased (RFC 4343) and answers with the suffix measured off the end of
/// the name, so the labels in front of it are what this counts.
pub fn is_zone_domain_name(domain_name: &str) -> bool {
    if validate_domain_name(domain_name).is_err() {
        return false;
    }
    let lowercased = domain_name.to_ascii_lowercase();
    let Some(suffix) = ::service_common::public_suffix::suffix_of(&lowercased) else {
        return false;
    };
    let Some(start) = lowercased.len().checked_sub(suffix.len()) else {
        return false;
    };
    // The suffix has to be a tail of the name's LABELS, not of its characters:
    // `my-example.com` ends with `example.com` without being a name under it.
    if start == 0 || !lowercased.is_char_boundary(start) || lowercased.as_bytes()[start - 1] != b'.'
    {
        return false;
    }
    // One label in front of the suffix is a registered domain; two or more is a
    // name inside the zone that label names.
    lowercased[..start - 1].split('.').count() == 1
}

/// The sentence Lightsail refuses a `domainName` that is no zone name with:
/// fixed text, then the name the request carried, then the full stop that ends
/// the sentence.
///
/// The fixed text is AWS's own — including that closing period, which the
/// recorded refusal carries after the name — and the only variable part is the
/// name copied verbatim from the request: a caller repairs the request by
/// sending a registered domain name instead of the one it sent.
pub fn invalid_domain_name_message(domain_name: &str) -> String {
    format!(
        "Input error: The format of this domain name is invalid. Domain names must be a \
         series of labels separated by '.'. Domain Name: {domain_name}."
    )
}

#[cfg(test)]
mod tests {
    use super::is_zone_domain_name;

    /// RULE: a zone name is one label under a public suffix; a name deeper than
    /// that, or one that is no domain name at all, is not a zone name.
    #[test]
    fn a_zone_name_is_one_label_under_a_public_suffix() {
        // (case, name, whether a zone can be created under it). The rows differ
        // along what the rule generalises over: the number of labels, the number
        // of labels the public suffix itself has, the case of the letters, a
        // suffix the list does not carry, and the syntax faults the shared
        // checker refuses.
        let rows: &[(&str, &str, bool)] = &[
            ("a two-label name", "example.com", true),
            ("one label under a two-part suffix", "example.co.uk", true),
            ("a name under a suffix the list does not carry", "zone.example", true),
            ("digits and hyphens", "3rd-zone-7.net", true),
            ("mixed case", "Example.COM", true),
            ("a suffix ending the name without a label boundary", "my-example.com", true),
            ("a sub-domain of a registered name", "www.example.com", false),
            ("a deeper sub-domain", "cdn.assets.example.com", false),
            ("a sub-domain under a two-part suffix", "dns.zone.example.co.uk", false),
            ("a sub-domain under an unknown suffix", "zone.sub.example", false),
            ("the public suffix alone", "co.uk", false),
            ("one label only", "localhost", false),
            ("a trailing dot", "example.com.", false),
            ("an empty inner label", "example..com", false),
            ("an underscore", "my_zone.example", false),
            ("the empty name", "", false),
        ];

        for (case, name, want) in rows {
            assert_eq!(
                is_zone_domain_name(name),
                *want,
                "case {case}: expected is_zone_domain_name({name:?}) to be {want}, got {}",
                is_zone_domain_name(name)
            );
        }
    }
}
