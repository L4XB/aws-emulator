// SPDX-License-Identifier: CC0-1.0

//! The vocabulary this service refuses a request VALUE in.
//!
//! Every operation this module serves declares no error shape at all
//! (`smithy_query(query="operation", operation="CreateAccessPoint,
//! CreateAccessGrantsLocation,CreateStorageLensGroup,ListAccessPoints")`:
//! `errors` is empty on each), so the answer to a value S3 Control will not take
//! is recorded behaviour rather than a modelled shape — and it is stated in this
//! service's own S3-style `<Code>`/`<Message>` vocabulary, never in the request
//! boundary's validation vocabulary, which belongs to another protocol and
//! restates the member path and the submitted value back to the caller that sent
//! them.
//!
//! Three answers live here, each of them a CLASS of value rather than one
//! member's rule:
//!
//! * **A tag set past the limit** is [`TOO_MANY_TAGS_CODE`], whatever the
//!   operation and whichever stage found it, with the sentence naming the limit
//!   ([`too_many_tags_message`]) — the code a tag-management client prunes tags
//!   and retries on. The limit is the modelled `TagList` maximum (len 0..50,
//!   `smithy_query(query="shape", shape="TagList")`), passed in by the caller so
//!   the one sentence states whichever bound was reached. An operation whose own
//!   model DOES declare `TooManyTagsException` (`PutJobTagging` lists it) answers
//!   that modelled shape instead: a declared error shape is the contract, and
//!   this module is for the operations that have none.
//! * **A bucket that is not there** is [`crate::state::NO_SUCH_BUCKET_CODE`] at
//!   [`BUCKET_ABSENT_STATUS`] with [`BUCKET_ABSENT_MESSAGE`] beside the name the
//!   REQUEST named it by, in [`BUCKET_NAME_ELEMENT`]. A bucket a request names is
//!   RESOLVED rather than held to the shape of a name: a value outside
//!   `BucketName`'s modelled bounds is a name no bucket can carry, so it resolves
//!   to no bucket and earns this same answer rather than a report of the bound it
//!   broke.
//! * **A role no IAM role could be** is [`INVALID_IAM_ROLE_CODE`]
//!   ([`check_iam_role`]), with the role the request named beside the message in
//!   [`IAM_ROLE_ARN_MEMBER`]. The modelled `IAMRoleArn` pattern fixes the head of
//!   the ARN and says nothing about the resource it names, so the value is read
//!   through the tree's one ARN parse ([`::service_common::arn`]) and its
//!   resource is then held to IAM's OWN rules for a role's name and path: a value
//!   outside them names no role that could exist anywhere, which is what this
//!   refusal says.
//!   A role that merely has not been created is NOT refused — an execution role
//!   is routinely provisioned out of band, so that is evidence this emulator
//!   does not have (the same reading
//!   [`crate::state::batch_job_role`] states for a job's role).
//!
//! Every refusal here states the CLASS in fixed words; the only part taken from
//! the request is the identity a member beside the message carries, which is what
//! a client reads the offending resource out of instead of re-parsing the request
//! it sent.

/// The wire `<Code>` S3 Control refuses a tag set past the limit with, which a
/// client branches on before pruning tags and retrying.
pub const TOO_MANY_TAGS_CODE: &str = "TooManyTags";

/// The HTTP status of a [`TOO_MANY_TAGS_CODE`] refusal: the caller's request is
/// the thing to fix.
pub const TOO_MANY_TAGS_STATUS: u16 = 400;

/// The sentence of a [`TOO_MANY_TAGS_CODE`] refusal: fixed text around the
/// `limit` that was exceeded, and nothing taken from the request — not the
/// member, not the count it carried and not a tag.
pub fn too_many_tags_message(limit: usize) -> String {
    format!("The number of tags exceeds the limit of {limit} tags. Remove some tags and try again.")
}

/// [`TOO_MANY_TAGS_CODE`]: the request carries, or would leave the resource
/// carrying, more than `limit` tags.
pub fn too_many_tags<E>(limit: usize) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_failure(
        TOO_MANY_TAGS_CODE,
        TOO_MANY_TAGS_STATUS,
        too_many_tags_message(limit),
    )
}

/// The HTTP status of the refusal that says the bucket a request named is not
/// there: the resource the request addressed is missing, not malformed.
pub const BUCKET_ABSENT_STATUS: u16 = 404;

/// The message of that refusal: the fixed sentence the S3 family answers a
/// bucket that is not there with, naming no bucket — WHICH bucket was asked
/// about travels in [`BUCKET_NAME_ELEMENT`] beside it.
pub const BUCKET_ABSENT_MESSAGE: &str = "The specified bucket does not exist";

/// The `<Error>` member that refusal names the bucket the request named it by.
///
/// On the wire only: this service's model declares no error shape for the
/// operations that answer it, so the member exists in the recorded document
/// rather than in a shape.
pub const BUCKET_NAME_ELEMENT: &str = "BucketName";

/// The wire `<Code>` S3 Access Grants refuses a registration whose `IAMRoleArn`
/// names no role IAM could hold with.
pub const INVALID_IAM_ROLE_CODE: &str = "InvalidIamRole";

/// The HTTP status of an [`INVALID_IAM_ROLE_CODE`] refusal.
pub const INVALID_IAM_ROLE_STATUS: u16 = 400;

/// The message of an [`INVALID_IAM_ROLE_CODE`] refusal: fixed text, naming
/// neither the role nor the rule it broke.
pub const INVALID_IAM_ROLE_MESSAGE: &str = "The specified IAM Role is invalid";

/// IAM's own bounds on a role NAME (`com.amazonaws.iam#roleNameType`: len 1..64,
/// pattern `^[\w+=,.@-]+$`, read with
/// `smithy_query(query="shape", shape="roleNameType")` against the IAM model),
/// which is what says whether an ARN names a role IAM could have created.
pub const ROLE_NAME_LEN: ::std::ops::RangeInclusive<usize> = 1..=64;

/// The characters beside the alphanumerics IAM's role-name pattern admits
/// (`\w` contributes the underscore, the rest are listed in the class).
const ROLE_NAME_PUNCTUATION: &str = "_+=,.@-";

/// IAM's own bound on a role PATH (`com.amazonaws.iam#pathType`: len 1..512,
/// pattern `^(\u002F)|(\u002F[\u0021-\u007E]+\u002F)$`), counted with the
/// enclosing separators the path form carries.
const ROLE_PATH_CHARS_MAX: usize = 512;

/// The ARN vendor an IAM role's ARN carries, and the resource type it names —
/// the two the modelled `IAMRoleArn` pattern fixes
/// (`^arn:[^:]+:iam::\d{12}:role/`) and the two this reading holds the value to
/// through the crate's ONE ARN parse.
const IAM_VENDOR: &str = "iam";
const ROLE_RESOURCE_TYPE: &str = "role";

/// Whether `arn` names an IAM role — a role IAM could hold, whatever any
/// account's records happen to hold today.
///
/// The ARN's own grammar comes from [`::service_common::arn`], the tree's one
/// ARN parse: the value must be a well-formed six-field ARN whose vendor is IAM,
/// carrying no Region (an IAM ARN is partition-global) and a `role/…` resource.
/// What is read HERE is the part no shared reading states — IAM's own rules for
/// the resource that ARN names: the last separated segment is the role's NAME and
/// is held to IAM's [`ROLE_NAME_LEN`] and character class, and anything before it
/// is the role's PATH and is held to IAM's path form (printable, non-empty
/// segments, within [`ROLE_PATH_CHARS_MAX`]). A value outside those names no role
/// that could exist, in this account or in any other — which is a different claim
/// from a role that merely has not been created, and the only one this emulator
/// can make.
///
/// Read WITHOUT regard to which account the ARN names, which is why
/// [`::service_common::iam_role::role_name`] — "the role name an IAM role ARN
/// carries, when the ARN names a role of THIS account" — is not the reading used:
/// the member's modelled pattern admits any account's role, and the refusal this
/// answers is about a value naming no role at all rather than about whose role it
/// names. The path-and-name split is the same one that module states for a role
/// of this account.
pub fn names_an_iam_role(arn: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse_of(arn, IAM_VENDOR) else {
        return false;
    };
    if !parsed.region.is_empty() {
        return false;
    }
    let Some(resource) = ::service_common::arn::resource_id_of_type(arn, ROLE_RESOURCE_TYPE) else {
        return false;
    };
    let (path, name) = match resource.rsplit_once('/') {
        Some((path, name)) => (path, name),
        None => ("", resource),
    };
    let named = ROLE_NAME_LEN.contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ROLE_NAME_PUNCTUATION.contains(c));
    named && names_a_role_path(path)
}

/// Whether `path` — the segments an ARN carries between `role/` and the role's
/// name — is a path IAM could have given a role.
///
/// The empty path is the root one, which every role without a path carries. A
/// path that is there is counted in the form IAM states it, with the separator at
/// each end, and every segment of it must be non-empty printable ASCII.
fn names_a_role_path(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    path.chars().count() + 2 <= ROLE_PATH_CHARS_MAX
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|c| ('\u{21}'..='\u{7e}').contains(&c) && c != '/')
        })
}

/// The `<Error>` member an [`INVALID_IAM_ROLE_CODE`] refusal names the role the
/// request named it by.
///
/// On the wire only, for the same reason as [`BUCKET_NAME_ELEMENT`]: the
/// operations that answer it declare no error shape, so the member is part of
/// the recorded document rather than of a modelled shape. The message states the
/// CLASS in fixed words and this member states which role it is about, which is
/// what a client reads the offending identity out of instead of re-parsing the
/// request it sent.
static IAM_ROLE_ARN_MEMBER: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
    ::aws_smithy_schema::ShapeId::from_static(
        "com.amazonaws.s3control#ErrorDetails$IamRoleArn",
        "com.amazonaws.s3control",
        "IamRoleArn",
    ),
    ::aws_smithy_schema::ShapeType::String,
    "IamRoleArn",
    1,
)
.with_xml_name("IamRoleArn");

/// [`INVALID_IAM_ROLE_CODE`]: the request names a role in a value that names no
/// IAM role at all, with the role it named beside the message.
pub fn invalid_iam_role<E>(role_arn: &str) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_failure_naming(
        INVALID_IAM_ROLE_CODE,
        INVALID_IAM_ROLE_STATUS,
        INVALID_IAM_ROLE_MESSAGE,
        vec![crate::scaffolded::ErrorDetail::new(
            &IAM_ROLE_ARN_MEMBER,
            role_arn,
        )],
    )
}

/// `Ok(())` when `arn` names an IAM role ([`names_an_iam_role`]), and the
/// [`invalid_iam_role`] refusal when it does not.
///
/// Read BEFORE anything is resolved, read or written, so a request naming a role
/// that could not exist registers nothing and replaces nothing.
pub fn check_iam_role<E>(arn: &str) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    match names_an_iam_role(arn) {
        true => Ok(()),
        false => Err(invalid_iam_role(arn)),
    }
}

#[cfg(test)]
mod tests {
    //! The rules and the sentences themselves. The crate's integration suite
    //! drives each refusal end to end over HTTP.

    use super::*;

    #[test]
    fn the_tag_limit_sentence_names_the_limit_and_nothing_of_the_request() {
        // One row per bound a tag set of this service is held to: the modelled
        // `TagList` maximum, the bound a resource's merged set is held to, and
        // the edges of the template.
        for limit in [0usize, 1, 50, 100] {
            let message = too_many_tags_message(limit);
            assert_eq!(
                message,
                format!(
                    "The number of tags exceeds the limit of {limit} tags. Remove some tags \
                     and try again."
                ),
                "case limit {limit}: unexpected sentence {message:?}"
            );
            assert!(
                message.contains(&limit.to_string()),
                "case limit {limit}: expected the limit in the sentence, got {message:?}"
            );
        }
    }

    #[test]
    fn an_arn_names_an_iam_role_exactly_when_iams_own_rules_admit_its_resource() {
        let longest_name = "r".repeat(*ROLE_NAME_LEN.end());
        let overlong_name = "r".repeat(ROLE_NAME_LEN.end() + 1);
        // One row per thing the rule reads: the role's name at both of IAM's
        // bounds and one past each, the characters its class admits and ones it
        // does not, a role under a path, the partition and account fields the
        // modelled pattern leaves open, and the ARN's own grammar — another
        // vendor, a Region field no IAM ARN carries, another resource type, and
        // a value that is no ARN at all.
        let cases: [(&str, String, bool); 17] = [
            (
                "a plain role name",
                "arn:aws:iam::123456789012:role/s3-access-grants-location".to_string(),
                true,
            ),
            (
                "a one-character role name, the shortest IAM admits",
                "arn:aws:iam::123456789012:role/r".to_string(),
                true,
            ),
            (
                "a role name at IAM's longest",
                format!("arn:aws:iam::123456789012:role/{longest_name}"),
                true,
            ),
            (
                "a role name one character past IAM's longest",
                format!("arn:aws:iam::123456789012:role/{overlong_name}"),
                false,
            ),
            (
                "a role name far past IAM's longest",
                format!("arn:aws:iam::123456789012:role/{}", "r".repeat(2017)),
                false,
            ),
            (
                "every other character IAM's class admits",
                "arn:aws:iam::123456789012:role/role_+=,.@-9".to_string(),
                true,
            ),
            (
                "a character outside IAM's class",
                "arn:aws:iam::123456789012:role/reader&writer".to_string(),
                false,
            ),
            (
                "a role under a path",
                "arn:aws:iam::123456789012:role/service-role/finance-location".to_string(),
                true,
            ),
            (
                "a role under a nested path",
                "arn:aws:iam::123456789012:role/team/data/reports-reader".to_string(),
                true,
            ),
            (
                "a path with an empty segment",
                "arn:aws:iam::123456789012:role/team//reports-reader".to_string(),
                false,
            ),
            (
                "no role name at all",
                "arn:aws:iam::123456789012:role/".to_string(),
                false,
            ),
            (
                "another partition and another account",
                "arn:aws-us-gov:iam::210987654321:role/quarterly".to_string(),
                true,
            ),
            (
                "an ARN naming another resource",
                "arn:aws:iam::123456789012:user/analyst".to_string(),
                false,
            ),
            (
                "a value that is not an ARN at all",
                "iam::123456789012:role/analyst".to_string(),
                false,
            ),
            (
                "an ARN of another vendor carrying a role resource",
                "arn:aws:sts::123456789012:role/analyst".to_string(),
                false,
            ),
            (
                "an IAM ARN carrying a Region, which no IAM ARN does",
                "arn:aws:iam:us-west-2:123456789012:role/analyst".to_string(),
                false,
            ),
            (
                "a role ARN naming no account, which names no OTHER account",
                "arn:aws:iam:::role/analyst".to_string(),
                true,
            ),
        ];
        for (case, arn, expected) in cases {
            let named = names_an_iam_role(&arn);
            assert_eq!(
                named, expected,
                "case {case:?}: expected names_an_iam_role({arn:?})={expected}, got {named}"
            );
            let checked = check_iam_role::<()>(&arn).is_ok();
            assert_eq!(
                checked, expected,
                "case {case:?}: expected the check of that ARN to be ok={expected}, got {checked}"
            );
        }
    }
}
