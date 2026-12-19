// SPDX-License-Identifier: CC0-1.0

//! Whether the resources a bucket-policy statement targets are resources this service names
//! at all.
//!
//! A statement's `Resource` element names the resources its grant covers, and a resource is
//! named by its ARN: Amazon S3 publishes `arn:<partition>:s3:::<bucket>` for a general purpose
//! bucket, `arn:<partition>:s3:::<bucket>/<key>` for an object in one, and its own forms for
//! the resources addressed through an access point or an Outposts bucket. A value that is no
//! ARN of this service — a bare bucket name, a key, a resource of another service — names no
//! resource a bucket policy could grant on, so the statement grants nothing and S3 refuses the
//! document rather than storing it.
//!
//! The values are the ones the shared reading of that element reports
//! (`::service_common::iam_policy::resource_element_values`, which walks the same statements
//! the policy grammar does and covers `NotResource` too); what this module adds is the
//! service's own half of the question — the ARN has to be one of ITS resources
//! ([`policy_resource_fault`]), and, for a document being attached to one bucket, one of THAT
//! bucket's ([`policy_resource_outside_bucket`], the reading the put applies because only the
//! request knows which bucket it addressed). The element that covers every resource
//! (`::service_common::iam_policy::ANY_RESOURCE`) covers this service's among them, and an
//! action that applies to none of the resources beside it is
//! [`super::policy_action_fault`]'s.

#[allow(unused_imports)]
use super::*;

/// How S3 words the `MalformedPolicy` of a document whose `Resource` names no resource of
/// this service — fixed text stating the condition and nothing of the request.
pub const INVALID_RESOURCE_MESSAGE: &str = "Policy has invalid resource";

/// The first resource value `policy`'s statements name that is no resource of this service,
/// or `None` when every one of them is.
///
/// The values are read in the order the document writes them, so the one reported is the
/// first a reader of the document would reach, and it is reported as submitted. A text that
/// is no policy names no value, so it carries no fault here: what makes a document unusable
/// as a policy at all is [`super::is_valid_policy_document`]'s reading, taken before this
/// one.
#[must_use]
pub fn policy_resource_fault(policy: &str) -> Option<String> {
    ::service_common::iam_policy::resource_element_values(policy)
        .into_iter()
        .find(|value| !names_a_resource(value))
}

/// The precise directory ARN named by a session policy, pending comparison with the
/// stored bucket. This is a separate resource family from the general purpose forms
/// understood by [`policy_resource_fault`]. Every statement must make a positive
/// resource selection and every action must address directory sessions. No mixed
/// targets, complement selectors or inferred names are resolved here.
#[must_use]
pub fn directory_session_policy_target(policy: &str) -> Option<String> {
    use ::service_common::iam_policy::element_values;

    let document = ::serde_json::from_str::<::serde_json::Value>(policy).ok()?;
    let mut target: Option<String> = None;
    for statement in super::policy_statements(&document)? {
        let actions = element_values(statement.get("Action")?);
        if actions.is_empty()
            || actions
                .iter()
                .any(|a| !a.eq_ignore_ascii_case("s3express:CreateSession"))
            || statement.get("NotAction").is_some()
            || statement.get("NotResource").is_some()
        {
            return None;
        }
        let resources = element_values(statement.get("Resource")?);
        if resources.is_empty() {
            return None;
        }
        for resource in resources {
            let arn = ::service_common::arn::parse(&resource)?;
            if arn.vendor != DIRECTORY_BUCKET_ARN_SERVICE
                || target.as_ref().is_some_and(|first| first != &resource)
            {
                return None;
            }
            target = Some(resource);
        }
    }
    target
}

/// Whether `resource` names a resource of this service: the element covering every resource,
/// or an ARN whose vendor field is this service's (see the module docs).
#[must_use]
pub fn names_a_resource(resource: &str) -> bool {
    resource == ::service_common::iam_policy::ANY_RESOURCE
        || ::service_common::arn::parse(resource).is_some_and(|arn| arn.vendor == S3_VENDOR)
}

/// The first resource value `policy`'s statements name that is a general purpose bucket or
/// object resource of a bucket OTHER than `bucket`, or `None` when every one of them reaches
/// the bucket the policy is being attached to.
///
/// A bucket policy governs the bucket it is attached to: "the resources that you want to allow
/// or deny access to … for bucket policies, the bucket or object in the bucket"
/// (`PutBucketPolicy`'s own documentation of the policy it takes), so a statement naming
/// another bucket's bucket or object ARN grants nothing on the bucket being configured and S3
/// refuses the document rather than storing it, under the same sentence a value that names no
/// resource of this service earns ([`INVALID_RESOURCE_MESSAGE`]).
///
/// WHICH values are judged: a general purpose bucket is `arn:<partition>:s3:::<bucket>` and an
/// object in one `arn:<partition>:s3:::<bucket>/<key>`, the two forms whose Region and account
/// fields are empty, so the first part of the resource names the bucket. Everything else is
/// admitted, because it is not a statement about one general purpose bucket: the element
/// covering every resource, a value that is no ARN of this service at all
/// ([`policy_resource_fault`] is what reports that one), and the ARN forms that address a
/// bucket through an access point or an Outposts bucket, which carry a Region and an account.
///
/// The bucket part is read as the PATTERN it is — "the wildcards `*` and `?`" reach a class of
/// names — so a value whose pattern matches the addressed bucket names that bucket's
/// resources: `arn:aws:s3:::*` and `arn:aws:s3:::reports*` both reach `reports`, and only a
/// pattern that cannot match it names another bucket's.
#[must_use]
pub fn policy_resource_outside_bucket(policy: &str, bucket: &str) -> Option<String> {
    ::service_common::iam_policy::resource_element_values(policy)
        .into_iter()
        .find(|value| !names_a_resource_of_bucket(value, bucket))
}

/// Whether `resource` names resources of the bucket `bucket` — or a resource this reading does
/// not place, which is admitted (see [`policy_resource_outside_bucket`]).
#[must_use]
pub fn names_a_resource_of_bucket(resource: &str, bucket: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(resource) else {
        return true;
    };
    if arn.vendor != S3_VENDOR || !arn.region.is_empty() || !arn.account.is_empty() {
        return true;
    }
    let named = arn.resource.split('/').next().unwrap_or(arn.resource);
    ::service_common::iam_authorization::wildcard_match(named, bucket, true)
}

/// The ARN vendor field of an Amazon S3 resource.
const S3_VENDOR: &str = "s3";

#[cfg(test)]
mod tests {
    use super::*;

    /// Which values name a resource of this service, over the forms a document writes.
    #[test]
    fn a_resource_is_named_by_an_arn_of_this_service() {
        let rows: &[(&str, bool)] = &[
            ("*", true),
            ("arn:aws:s3:::reports", true),
            ("arn:aws:s3:::reports/*", true),
            ("arn:aws:s3:::reports/quarter/1", true),
            ("arn:aws-us-gov:s3:::reports", true),
            ("arn:aws:s3:::*", true),
            // Another bucket's resources are still this service's: WHICH bucket a grant
            // covers is `policy_resource_outside_bucket`'s question, not this one's.
            ("arn:aws:s3:::another-bucket/*", true),
            ("arn:aws:s3:us-east-1:000000000000:accesspoint/reports", true),
            // A bare name, a key and another service's resource name no S3 resource.
            ("reports", false),
            ("reports/*", false),
            ("arn:aws:sqs:us-east-1:000000000000:reports", false),
            ("arn:aws:s3", false),
            ("", false),
        ];
        for (resource, named) in rows {
            assert_eq!(
                names_a_resource(resource),
                *named,
                "case {resource:?}: expected named={named}, got {}",
                names_a_resource(resource)
            );
        }
    }

    /// The document reading reports the first such value, over the forms the element and the
    /// statements are written in.
    #[test]
    fn the_first_value_naming_no_resource_is_reported() {
        let rows: &[(&str, Option<&str>)] = &[
            (
                r#"{"Statement":[{"Sid":"Read","Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*"}]}"#,
                None,
            ),
            (
                r#"{"Statement":[{"Sid":"Read","Effect":"Allow","Action":"s3:GetObject","Resource":["arn:aws:s3:::reports/*","reports/private"]}]}"#,
                Some("reports/private"),
            ),
            // The statement written as the object itself, and the complement element.
            (
                r#"{"Statement":{"Effect":"Allow","Action":"s3:GetObject","Resource":"reports/*"}}"#,
                Some("reports/*"),
            ),
            (
                r#"{"Statement":[{"Effect":"Deny","Action":"s3:GetObject","NotResource":"arn:aws:sqs:us-east-1:000000000000:q"}]}"#,
                Some("arn:aws:sqs:us-east-1:000000000000:q"),
            ),
            // A statement naming no resource has none to be wrong about.
            (
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject"}]}"#,
                None,
            ),
        ];
        for (document, expected) in rows {
            let reported = policy_resource_fault(document);
            assert_eq!(
                reported.as_deref(),
                *expected,
                "case {document:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a value names resources of the bucket the policy is attached to when it is that
    /// bucket's own bucket or object ARN, or a form this reading does not place; a general
    /// purpose ARN of another bucket names none of them.
    #[test]
    fn a_resource_of_the_addressed_bucket_is_named_by_its_own_arn() {
        // Rows differ along what the rule generalises over: the resource form (bucket, object,
        // key with slashes), the bucket named, the wildcard forms a pattern takes, and the ARN
        // shapes that address a bucket through something else.
        let rows: &[(&str, bool)] = &[
            ("arn:aws:s3:::reports", true),
            ("arn:aws:s3:::reports/*", true),
            ("arn:aws:s3:::reports/quarter/1", true),
            ("arn:aws-us-gov:s3:::reports/*", true),
            ("arn:aws:s3:::*", true),
            ("arn:aws:s3:::rep*/*", true),
            ("arn:aws:s3:::report?", true),
            // Another bucket, including one whose name only looks like a prefix of this one.
            ("arn:aws:s3:::another-bucket", false),
            ("arn:aws:s3:::another-bucket/*", false),
            ("arn:aws:s3:::reports-archive/*", false),
            ("arn:aws:s3:::report", false),
            ("arn:aws:s3:::rep?/*", false),
            // Not this reading's question: a value that is no ARN at all (which
            // `policy_resource_fault` reports), another service's resource, and the ARN forms
            // that carry a Region and an account because they address a bucket through an
            // access point or an Outposts bucket.
            ("*", true),
            ("reports", true),
            ("arn:aws:sqs:us-east-1:000000000000:reports", true),
            ("arn:aws:s3:us-east-1:000000000000:accesspoint/other", true),
        ];
        for (resource, named) in rows {
            assert_eq!(
                names_a_resource_of_bucket(resource, "reports"),
                *named,
                "case {resource:?}: expected named={named}, got {}",
                names_a_resource_of_bucket(resource, "reports")
            );
        }
    }

    /// RULE: the document reading reports the first value naming another bucket's resources,
    /// over the forms the element and the statements are written in.
    #[test]
    fn the_first_resource_outside_the_addressed_bucket_is_reported() {
        let rows: &[(&str, Option<&str>)] = &[
            (
                r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":["arn:aws:s3:::reports","arn:aws:s3:::reports/*"]}]}"#,
                None,
            ),
            (
                r#"{"Statement":[{"Effect":"Deny","Principal":"*","Action":"s3:GetObject","Resource":["arn:aws:s3:::reports/*","arn:aws:s3:::other/*"]}]}"#,
                Some("arn:aws:s3:::other/*"),
            ),
            // The statement written as the object itself, and the complement element.
            (
                r#"{"Statement":{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::other"}}"#,
                Some("arn:aws:s3:::other"),
            ),
            (
                r#"{"Statement":[{"Effect":"Deny","Principal":"*","Action":"s3:GetObject","NotResource":"arn:aws:s3:::other/*"}]}"#,
                Some("arn:aws:s3:::other/*"),
            ),
            // A statement naming no resource has none to be wrong about.
            (
                r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject"}]}"#,
                None,
            ),
        ];
        for (document, expected) in rows {
            let reported = policy_resource_outside_bucket(document, "reports");
            assert_eq!(
                reported.as_deref(),
                *expected,
                "case {document:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
