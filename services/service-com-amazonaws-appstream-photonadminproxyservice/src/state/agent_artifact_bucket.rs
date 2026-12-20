// SPDX-License-Identifier: CC0-1.0

//! THE PROBE: asking Amazon S3 whether the bucket a stack's agent access configuration
//! stores its artifacts in is one this service can actually reach.
//!
//! `AgentAccessConfig.S3BucketArn` does not describe a bucket — it REFERENCES one, "the
//! Amazon Resource Name (ARN) of the Amazon S3 bucket where agent screenshots and Replay
//! Session artifacts are stored. Required when ScreenshotsUploadEnabled or
//! ReplaySessionEnabled is true"
//! (`smithy_query(query="shape", shape="AgentAccessConfig")`). That bucket belongs to
//! Amazon S3 and so does the policy on it, so whether the account holds such a bucket and
//! whether its policy lets this service LIST it are Amazon S3's answers, not this store's:
//! asked here over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) through the tree's one
//! construction of that client (`service_common::s3_client`), so this crate names no other
//! service's crate and nothing leaves the process.
//!
//! The reference is resolved wherever a write TURNS THE UPLOAD ON — `CreateStack` and the
//! `UpdateStack` whose merged configuration has it on — because that is the moment the
//! configuration starts promising that artifacts land somewhere. A bucket the account does
//! not hold, and one whose policy does not allow this service the listing, are the same
//! refusal ([`crate::state::INVALID_PARAMETER_VALUE_CODE`], HTTP 400) and the same sentence,
//! answered BEFORE any record is written, so a write this refuses leaves nothing readable.
//!
//! What the policy has to say is read by the tree's ONE evaluation of a policy document
//! against `(action, resource, principal, context)`
//! (`service_common::iam_authorization`), so a grant written here is judged exactly as the
//! object store itself judges one: a statement allowing this service's principal the listing
//! on the bucket, whose conditions hold for the account the artifacts are stored for.
//!
//! Nothing is refused where Amazon S3 could not be asked at all — an emulator assembled with
//! no object store beside this service, or any other failure to reach it: "the account holds
//! no such bucket" and "the owner of buckets could not be asked" are two different answers,
//! and only the first refuses a stack.

use ::service_common::iam_authorization::{resource_decision, Decision, Request};

use crate::ops::types::AgentAccessConfig;

use super::WireRefusal;

/// The service principal WorkSpaces Applications uploads a session's artifacts as — the
/// identity a bucket policy has to grant for those uploads to reach the bucket, and the one
/// this service's own documentation of such a bucket names.
const AGENT_ARTIFACT_SERVICE_PRINCIPAL: &str = "appstream.amazonaws.com";

/// The Amazon S3 action the probe asks about: listing the bucket, which is what the service
/// does to the bucket before it accepts it as the place artifacts go.
const LIST_BUCKET_ACTION: &str = "s3:ListBucket";

/// The condition key a grant to a SERVICE principal is written against — the account the
/// service is acting for, which is the confused-deputy guard such a grant carries and the one
/// the documented bucket policy for this feature conditions on.
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// The error code Amazon S3 answers a read of the policy of a bucket that carries none with:
/// the bucket is there and no document is, so nothing grants the listing.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The error code Amazon S3 answers for a name it holds no bucket under: the account does not
/// own such a bucket, which is the other half of the one refusal below.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";

/// The sentence this service refuses an artifact bucket it cannot reach with. The fixed text
/// is everything but the quoted bucket name, which is the name the request's
/// `AgentAccessConfig.S3BucketArn` carries — one sentence for both halves of the condition,
/// because that is what AWS states for either.
pub fn agent_artifact_bucket_message(bucket: &str) -> String {
    format!(
        "Your AWS account does not own the S3 bucket '{bucket}' or the WorkSpaces \
         Applications service does not have s3:ListBucket permission to access this bucket. \
         For more details, please refer \
         https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html"
    )
}

/// The bucket ARN an agent access configuration stores artifacts in, when it stores any.
///
/// `None` for a configuration that uploads nothing — neither screenshots nor Replay Session
/// artifacts — since the member is only "required when ScreenshotsUploadEnabled or
/// ReplaySessionEnabled is true", and a configuration that names a bucket while uploading
/// nothing points at a bucket nothing is written to. `None` as well for one that names no
/// bucket at all: there is no reference to resolve.
pub fn agent_artifact_bucket_arn(config: &AgentAccessConfig) -> Option<&str> {
    let uploads_artifacts = config.screenshots_upload_enabled == Some(true)
        || config.replay_session_enabled == Some(true);
    uploads_artifacts.then_some(config.s3_bucket_arn.as_deref()?)
}

/// The bucket NAME an `arn:aws:s3:::<bucket>` ARN names — the value Amazon S3's own
/// operations address a bucket by, and the one AWS's sentence quotes.
///
/// A bucket ARN carries no Region, account or path (`S3BucketArn`'s own `@pattern`), so the
/// name is everything after the last colon. `None` for a value that names no bucket that way,
/// which the boundary walk has already refused on the member's pattern.
pub fn agent_artifact_bucket_name(arn: &str) -> Option<&str> {
    let name = arn.split(':').next_back()?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// Why the artifact bucket `config` names may not be written onto a stack — the account holds
/// no such bucket, or its policy does not allow this service to list it — or `None` when the
/// configuration stores no artifacts, names no bucket, or names one the service can reach.
///
/// Called by a write BEFORE it takes this service's store, so no guard is held across the
/// hop. ONE hop: the policy in force on the bucket is read once and the grant is decided from
/// it here.
pub async fn agent_artifact_bucket_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    config: Option<&AgentAccessConfig>,
) -> Option<WireRefusal> {
    let arn = agent_artifact_bucket_arn(config?)?;
    let bucket = agent_artifact_bucket_name(arn)?;
    match artifact_bucket_listing(ctx, region, bucket, arn).await {
        // A grant Amazon S3 reports, and a question it did not answer at all, each leave the
        // write to go ahead: only what the object store SAID refuses one.
        BucketListing::Granted | BucketListing::Unanswered => None,
        BucketListing::Withheld => Some(WireRefusal::invalid_parameter_value(
            agent_artifact_bucket_message(bucket),
        )),
    }
}

/// What Amazon S3 established about this service listing the artifact bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BucketListing {
    /// The policy in force on the bucket allows this service the listing.
    Granted,
    /// Amazon S3 answered that nothing allows it: the account holds no such bucket, the
    /// bucket carries no policy at all, or the policy it carries does not grant the listing.
    Withheld,
    /// Amazon S3 established nothing — there is no object store to ask, or the read failed.
    Unanswered,
}

/// Read the policy in force on `bucket` from Amazon S3 and decide the listing from it.
async fn artifact_bucket_listing(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    bucket_arn: &str,
) -> BucketListing {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    match client.get_bucket_policy().bucket(bucket).send().await {
        Ok(answer) => match answer.policy.as_deref() {
            Some(document) if bucket_policy_grants_artifact_listing(document, bucket_arn) => {
                BucketListing::Granted
            }
            // A bucket whose document says nothing about this service's listing, and one
            // Amazon S3 reports carrying no document at all, grant it alike: nothing.
            _ => BucketListing::Withheld,
        },
        Err(error) => {
            use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
            match error.code() {
                Some(NO_SUCH_BUCKET_POLICY_CODE | NO_SUCH_BUCKET_CODE) => BucketListing::Withheld,
                _ => {
                    // At `warn`: a stack whose artifact bucket was never resolved against the
                    // owner of buckets is worth seeing, and this IS why. The caller's own
                    // value is rendered in its escaped `Debug` form, so a name carrying a
                    // newline cannot forge a log line.
                    ::tracing::warn!(
                        bucket = ?bucket,
                        %region,
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the artifact bucket a stack's agent access configuration names could \
                         not be resolved against Amazon S3"
                    );
                    BucketListing::Unanswered
                }
            }
        }
    }
}

/// Whether the bucket policy `document` allows this service's principal to list the bucket
/// `bucket_arn` names.
///
/// The decision is the tree's own evaluation of a resource-based document
/// (`service_common::iam_authorization::resource_decision`), asked for the action on the
/// BUCKET itself — which is the resource `s3:ListBucket` is taken on — as the principal the
/// uploads are made by, carrying the account those uploads are made for. A document that
/// grants some other action, names some other principal, covers some other resource or
/// conditions the grant on something this call does not carry states no grant of THIS
/// listing, and is withheld.
pub fn bucket_policy_grants_artifact_listing(document: &str, bucket_arn: &str) -> bool {
    let principals = [AGENT_ARTIFACT_SERVICE_PRINCIPAL.to_string()];
    let context = [(
        SOURCE_ACCOUNT_KEY.to_string(),
        ::emulator_server::emulator_account_id().to_string(),
    )];
    let request =
        Request::new(LIST_BUCKET_ACTION, bucket_arn, &principals).with_context(&context);
    resource_decision(document, &request) == Decision::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bucket every row below is written over, and its ARN.
    const BUCKET: &str = "agent-artifacts";

    fn bucket_arn() -> String {
        format!("arn:aws:s3:::{BUCKET}")
    }

    /// One statement, as a bucket policy document holding it alone.
    fn policy(statement: ::serde_json::Value) -> String {
        ::serde_json::json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
    }

    /// The grant AWS's own documentation of this bucket writes: the listing, to this
    /// service's principal, on the bucket, for the account the artifacts are stored for.
    fn documented_grant() -> ::serde_json::Value {
        ::serde_json::json!({
            "Effect": "Allow",
            "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
            "Action": LIST_BUCKET_ACTION,
            "Resource": bucket_arn(),
            "Condition": {
                "StringEquals": {
                    SOURCE_ACCOUNT_KEY: ::emulator_server::emulator_account_id(),
                },
            },
        })
    }

    /// RULE: only a document that ALLOWS this service's principal `s3:ListBucket` on the
    /// bucket itself, under conditions this call satisfies, grants the listing.
    ///
    /// The rows differ along what the rule generalises over: the effect, the principal kind
    /// and value, how the action is spelled (named, wildcarded, folded into a namespace
    /// wildcard, listed beside others), which resource the statement covers (the bucket, its
    /// objects, everything) and which condition it carries.
    #[test]
    fn only_a_grant_of_the_listing_to_this_service_is_a_grant() {
        let elsewhere = "123456789012";
        let rows: Vec<(&str, String, bool)> = vec![
            ("the grant AWS documents", policy(documented_grant()), true),
            (
                "the listing granted with no condition at all",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": [LIST_BUCKET_ACTION, "s3:GetObject", "s3:PutObject"],
                    "Resource": [bucket_arn(), format!("{}/*", bucket_arn())],
                })),
                true,
            ),
            (
                "every Amazon S3 action granted by wildcard",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": "s3:*",
                    "Resource": "*",
                })),
                true,
            ),
            (
                "a statement naming no Resource, which covers the bucket it is attached to",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": LIST_BUCKET_ACTION,
                })),
                true,
            ),
            (
                "the listing granted to everyone",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": bucket_arn(),
                })),
                true,
            ),
            (
                "the listing denied beside the documented grant",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        documented_grant(),
                        {
                            "Effect": "Deny",
                            "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                            "Action": LIST_BUCKET_ACTION,
                            "Resource": bucket_arn(),
                        },
                    ],
                })
                .to_string(),
                false,
            ),
            (
                "a grant of the object actions only",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": ["s3:GetObject", "s3:PutObject"],
                    "Resource": format!("{}/*", bucket_arn()),
                })),
                false,
            ),
            (
                "the listing granted over the objects rather than the bucket",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": format!("{}/*", bucket_arn()),
                })),
                false,
            ),
            (
                "the listing granted over another bucket",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": "arn:aws:s3:::other-artifacts",
                })),
                false,
            ),
            (
                "the listing granted to another service",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": "config.amazonaws.com" },
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": bucket_arn(),
                })),
                false,
            ),
            (
                "the listing granted to an account rather than to the service",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": {
                        "AWS": format!(
                            "arn:aws:iam::{}:root",
                            ::emulator_server::emulator_account_id()
                        ),
                    },
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": bucket_arn(),
                })),
                false,
            ),
            (
                "the grant conditioned on another account",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": AGENT_ARTIFACT_SERVICE_PRINCIPAL },
                    "Action": LIST_BUCKET_ACTION,
                    "Resource": bucket_arn(),
                    "Condition": { "StringEquals": { SOURCE_ACCOUNT_KEY: elsewhere } },
                })),
                false,
            ),
            (
                "a document holding no statement at all",
                ::serde_json::json!({ "Version": "2012-10-17", "Statement": [] }).to_string(),
                false,
            ),
            ("a body that is no policy document", "not a policy".to_string(), false),
        ];

        for (case, document, expected) in rows {
            let actual = bucket_policy_grants_artifact_listing(&document, &bucket_arn());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the listing to be granted = {expected}, got {actual} \
                 for {document}"
            );
        }
    }

    /// RULE: the reference is resolved only where the configuration UPLOADS something, and
    /// the bucket the probe addresses is the one the ARN names.
    #[test]
    fn the_bucket_resolved_is_the_one_the_uploading_configuration_names() {
        // (case, screenshots on, Replay Session on, the ARN the configuration carries, the
        // bucket ARN that is resolved)
        type UploadRow = (
            &'static str,
            Option<bool>,
            Option<bool>,
            Option<&'static str>,
            Option<&'static str>,
        );
        let rows: [UploadRow; 7] = [
            (
                "screenshot uploads on",
                Some(true),
                None,
                Some("arn:aws:s3:::agent-artifacts"),
                Some("arn:aws:s3:::agent-artifacts"),
            ),
            (
                "Replay Session on",
                None,
                Some(true),
                Some("arn:aws:s3:::replay.artifacts-2026"),
                Some("arn:aws:s3:::replay.artifacts-2026"),
            ),
            (
                "both on",
                Some(true),
                Some(true),
                Some("arn:aws:s3:::abc"),
                Some("arn:aws:s3:::abc"),
            ),
            (
                "a bucket of another partition",
                Some(true),
                None,
                Some("arn:aws-us-gov:s3:::gov-artifacts"),
                Some("arn:aws-us-gov:s3:::gov-artifacts"),
            ),
            (
                "both off, with a bucket named",
                Some(false),
                Some(false),
                Some("arn:aws:s3:::agent-artifacts"),
                None,
            ),
            ("neither stated at all", None, None, Some("arn:aws:s3:::agent-artifacts"), None),
            ("uploads on, no bucket named", Some(true), None, None, None),
        ];

        for (case, screenshots, replay, arn, expected) in rows {
            let config = AgentAccessConfig {
                s3_bucket_arn: arn.map(str::to_string),
                screenshots_upload_enabled: screenshots,
                replay_session_enabled: replay,
                screen_resolution: "W_1280xH_720".to_string(),
                screen_image_format: "JPEG".to_string(),
                ..AgentAccessConfig::default()
            };
            let actual = agent_artifact_bucket_arn(&config);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the resolved bucket ARN {expected:?}, got {actual:?}"
            );
        }

        // (case, the ARN, the bucket name Amazon S3 is addressed by)
        let names: [(&str, &str, Option<&str>); 5] = [
            ("a bucket ARN", "arn:aws:s3:::agent-artifacts", Some("agent-artifacts")),
            ("a name carrying dots", "arn:aws:s3:::replay.artifacts", Some("replay.artifacts")),
            ("another partition", "arn:aws-cn:s3:::artifacts-cn", Some("artifacts-cn")),
            ("an ARN naming no bucket", "arn:aws:s3:::", None),
            ("an object ARN rather than a bucket's", "arn:aws:s3:::bucket/key", None),
        ];
        for (case, arn, expected) in names {
            let actual = agent_artifact_bucket_name(arn);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the bucket name {expected:?}, got {actual:?}"
            );
        }
    }
}
