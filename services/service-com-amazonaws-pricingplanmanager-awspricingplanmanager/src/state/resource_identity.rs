// SPDX-License-Identifier: CC0-1.0

//! WHICH resource an entry of a `resourceArns` member names, so two spellings of one
//! resource are one resource everywhere this service compares them.
//!
//! An ARN's resource field writes the resource type and the resource id with either
//! separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — and the workspace's one parse
//! reads the id out from under both ([`service_common::arn::resource_id_of_type`]). So the
//! two spellings carry the same six fields, the same resource type and the same id: they
//! name ONE resource. Everything in this crate that asks WHICH resource an entry names
//! already reads it that way — the syntax gate ([`super::resource_arn_syntax`]) and the
//! classification the eligibility gate places a resource by
//! ([`super::resource_eligibility`]) both go through that parse — so everything that asks
//! WHETHER two entries name the same resource has to agree, or the same value would be one
//! resource when the plan rules read it and two when a set rule compares it. A subscription
//! covering a resource under one spelling therefore covers it under the other: a second
//! subscription cannot be sold over it, a list naming it twice names it twice however each
//! entry is written, an association of a resource already covered is already covered, and a
//! disassociation naming it takes it off.
//!
//! [`identity`] is that one reading: the resource an entry names, written in a single
//! spelling, borrowed when the entry already is in it — so comparing two entries allocates
//! only for the spelling that has to be rewritten. A value that is no ARN at all names
//! whatever it says and is compared as the text it is; such an entry never reaches a stored
//! set anyway, since the syntax gate refuses it first.

use std::borrow::Cow;

/// The separator this reading writes between a resource type and a resource id: the one
/// the services whose resources a plan covers mint their ARNs with
/// (`arn:aws:cloudfront::<account>:distribution/<id>`, `arn:aws:route53:::hostedzone/<id>`,
/// `arn:aws:wafv2:<region>:<account>:<scope>/webacl/<name>/<id>`).
const CANONICAL_SEPARATOR: char = '/';

/// The resource the ARN `value` names, written in one spelling: `value` itself unless its
/// resource field separates the resource type from the id with a colon, in which case the
/// separator is written as [`CANONICAL_SEPARATOR`] instead.
///
/// Only the FIRST separator is rewritten, because only it stands between the type and the
/// id: everything after it belongs to the id and is left exactly as the caller wrote it (a
/// web ACL's `<scope>/webacl/<name>/<id>` keeps all three of its slashes, and a resource
/// field that carries a colon inside its id keeps it). A resource field with no separator
/// at all names a resource whose id IS the field, so there is nothing to rewrite.
pub fn identity(value: &str) -> Cow<'_, str> {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return Cow::Borrowed(value);
    };
    let Some((resource_type, id)) = arn.resource.split_once(':') else {
        return Cow::Borrowed(value);
    };
    // A slash ahead of that colon means the type is already written with this separator and
    // the colon is part of the id.
    if resource_type.contains(CANONICAL_SEPARATOR) {
        return Cow::Borrowed(value);
    }
    Cow::Owned(format!(
        "arn:{}:{}:{}:{}:{resource_type}{CANONICAL_SEPARATOR}{id}",
        arn.partition, arn.vendor, arn.region, arn.account
    ))
}

/// Whether `left` and `right` name the same resource.
///
/// The one comparison every set rule of this service makes: the duplicate gate on a
/// request's own list, the exclusivity scan across stored subscriptions, the resources an
/// association would add and the ones a disassociation takes off.
pub fn names_the_same_resource(left: &str, right: &str) -> bool {
    identity(left) == identity(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: two entries name the same resource exactly when they carry the same six ARN
    /// fields, the same resource type and the same id — whichever separator each writes
    /// between the type and the id.
    ///
    /// The rows differ along the vendor and resource type (a CloudFront distribution and
    /// KeyValueStore, a Route 53 hosted zone, a WAF web ACL, a service whose id form this
    /// crate fixes nothing about), the separator each side writes, the partition, the
    /// account, the id itself, and whether either side is an ARN at all.
    #[test]
    fn two_spellings_of_one_resource_name_the_same_resource() {
        // (case, the one entry, the other, whether they name the same resource)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the identical distribution ARN",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                true,
            ),
            (
                "a distribution written with either separator",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                true,
            ),
            (
                "a hosted zone written with either separator",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                true,
            ),
            (
                "a KeyValueStore written with either separator",
                "arn:aws:cloudfront::000000000000:key-value-store/kvs-1",
                "arn:aws:cloudfront::000000000000:key-value-store:kvs-1",
                true,
            ),
            (
                "a resource of a service whose id form this crate fixes nothing about",
                "arn:aws:s3:::example-bucket",
                "arn:aws:s3:::example-bucket",
                true,
            ),
            (
                "two hosted zones of one vendor",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone:Z2D633PJN98FT9",
                false,
            ),
            (
                "the same id under two resource types",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:key-value-store:E1EXAMPLE",
                false,
            ),
            (
                "the same resource in another partition",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws-cn:route53:::hostedzone:Z1D633PJN98FT9",
                false,
            ),
            (
                "the same distribution id under another account",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::111111111111:distribution:E1EXAMPLE",
                false,
            ),
            (
                "a web ACL, whose segments are not the type separator",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                true,
            ),
            (
                "two web ACLs that differ in their id",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 66666666-7777-8888-9999-000000000000",
                false,
            ),
            (
                "two web ACLs of different namespaces",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:regional/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                false,
            ),
            (
                "the same text that is no ARN at all",
                "distribution/E1EXAMPLE",
                "distribution/E1EXAMPLE",
                true,
            ),
            (
                "two spellings of something that is no ARN at all",
                "distribution/E1EXAMPLE",
                "distribution:E1EXAMPLE",
                false,
            ),
            ("two empty entries", "", "", true),
        ];

        for (case, left, right, expected) in rows {
            let actual = names_the_same_resource(left, right);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the same resource == {expected}, got {actual} for \
                 {left:?} against {right:?}"
            );
            assert_eq!(
                names_the_same_resource(right, left),
                *expected,
                "case {case:?}: the comparison must not depend on the order of its sides, \
                 got {:?} against {:?}",
                identity(right),
                identity(left)
            );
        }
    }

    /// RULE: the id the workspace parse reads out of an entry is the id its identity
    /// carries, and an entry already written with the one separator is borrowed rather than
    /// rewritten.
    #[test]
    fn an_identity_keeps_the_id_the_workspace_parse_reads() {
        // (case, the entry, its resource type, the id under it, whether it is rewritten)
        let rows: &[(&str, &str, &str, &str, bool)] = &[
            (
                "a distribution in the minted spelling",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "distribution",
                "E1EXAMPLE",
                false,
            ),
            (
                "a distribution in the colon spelling",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                "distribution",
                "E1EXAMPLE",
                true,
            ),
            (
                "a hosted zone in the colon spelling",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                "hostedzone",
                "Z1D633PJN98FT9",
                true,
            ),
            (
                "an id that itself carries a colon",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9:extra",
                "hostedzone",
                "Z1D633PJN98FT9:extra",
                true,
            ),
        ];

        for (case, entry, resource_type, id, rewritten) in rows {
            let actual = identity(entry);
            assert_eq!(
                matches!(actual, Cow::Owned(_)),
                *rewritten,
                "case {case:?}: expected rewritten == {rewritten}, got {actual:?}"
            );
            let read = ::service_common::arn::resource_id_of_type(&actual, resource_type);
            assert_eq!(
                read,
                Some(*id),
                "case {case:?}: expected the id {id:?} under {resource_type:?}, got {read:?} \
                 from {actual:?}"
            );
            assert_eq!(
                identity(&actual),
                actual,
                "case {case:?}: an identity is its own identity, got {:?}",
                identity(&actual)
            );
        }
    }
}
