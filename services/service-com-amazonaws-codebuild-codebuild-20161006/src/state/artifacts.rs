// SPDX-License-Identifier: CC0-1.0

//! Where a build's output artifacts go: the rules a [`ProjectArtifacts`] has to satisfy
//! before a build that would upload to it is started.
//!
//! `ProjectArtifacts$type` is the only member the model makes `@required`, and what the
//! rest of the shape MEANS depends on it: "If `type` is set to `S3`, this is the name of
//! the output bucket" (`ProjectArtifacts$location`), while for `CODEPIPELINE` and
//! `NO_ARTIFACTS` the member "is ignored if specified". So the consistency between the
//! type and the destination is the service's rule rather than a modelled constraint, and
//! it is stated once here for every operation that SETS a project's or a build's
//! artifacts.
//!
//! The two halves of the rule are asked at different points, and deliberately:
//!
//! * whether artifacts bound for a bucket NAME one is a question about the request alone
//!   ([`artifacts_location_violation`]), so it is asked wherever artifacts are set —
//!   when a project stores them, and when a start overrides them;
//! * whether that bucket EXISTS is a question for the service that owns buckets
//!   ([`artifacts_bucket_is_absent`]), and it is asked of the destination a START
//!   introduces. A project's own artifacts are not re-resolved at every start: the
//!   bucket a stored project names may be created at any time between the project's
//!   create and a build of it, so re-asking would refuse builds that are AWS's to
//!   accept, and nothing recorded shows CodeBuild resolving a project's stored
//!   destination again per build. The override is the destination the caller hands over
//!   at start time, which is the one that has not been seen before.
//!
//! Beside the rules, the destination a project stores is RESOLVED
//! ([`effective_artifacts`]): the members CodeBuild supplies rather than the client are
//! filled in when the project record is written, so every read reports the destination a
//! build of it would upload to.

use super::ProjectArtifacts;
use crate::ops::types::BuildArtifacts;

/// The `ArtifactsType` whose artifacts are uploaded to a bucket: "S3: The build project
/// stores build output in Amazon S3" (`ProjectArtifacts$type`). The other two values
/// name no destination of their own — `CODEPIPELINE` lets CodePipeline manage the
/// location, and `NO_ARTIFACTS` produces no output at all.
pub const ARTIFACTS_TYPE_S3: &str = "S3";

/// What CodeBuild states as the reason artifacts bound for a bucket name none, carried
/// by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error:
/// it names the member at fault and quotes nothing of the request, so every such refusal
/// reads the same and a client can key on it.
pub const ARTIFACTS_LOCATION_REQUIRED_MESSAGE: &str = "Invalid artifacts: location is required";

/// Why `artifacts` cannot be a build's output artifacts, as the message the modelled
/// `InvalidInputException` carries — or `None` when they can.
///
/// One rule: artifacts of the type that stores build output in a bucket have to say
/// WHICH bucket, because `location` is "the name of the output bucket" for that type and
/// there is no default. A location of nothing but whitespace names no bucket either, the
/// way [`super::inline_buildspec_violation`] reads an all-whitespace buildspec as
/// absent. For every other type the member is documented as ignored, so its absence
/// constrains nothing.
pub fn artifacts_location_violation(artifacts: &ProjectArtifacts) -> Option<&'static str> {
    (artifacts.r#type == ARTIFACTS_TYPE_S3 && artifacts_bucket_of(artifacts).is_none())
        .then_some(ARTIFACTS_LOCATION_REQUIRED_MESSAGE)
}

/// The bucket the artifacts `artifacts` describes are uploaded to, or `None` when they
/// name none — because they are of a type that uploads nothing, or because the location
/// is absent or blank.
///
/// `location` is "the name of the output bucket", and the rest of the object key comes
/// from the separate `path`, `namespaceType` and `name` members; a caller that
/// nevertheless writes a prefix into the location is naming the bucket before the first
/// `/`, so that is where the bucket name ends.
pub fn artifacts_bucket_of(artifacts: &ProjectArtifacts) -> Option<&str> {
    if artifacts.r#type != ARTIFACTS_TYPE_S3 {
        return None;
    }
    let location = artifacts.location.as_deref()?.trim();
    let bucket = location.split('/').next().unwrap_or_default();
    (!bucket.is_empty()).then_some(bucket)
}

/// The `ArtifactNamespace` a build's output is named under when its artifacts name none.
///
/// AWS documents the default on the member itself (`ProjectArtifacts$namespaceType`): "NONE:
/// Do not include the build ID. This is the default if `namespaceType` is not specified."
pub const DEFAULT_ARTIFACT_NAMESPACE: &str = "NONE";

/// The `ArtifactPackaging` a build's output is packaged as when its artifacts name none.
///
/// AWS documents the default on the member itself (`ProjectArtifacts$packaging`): "NONE:
/// CodeBuild creates in the output bucket a folder that contains the build output. This is
/// the default if `packaging` is not specified."
pub const DEFAULT_ARTIFACT_PACKAGING: &str = "NONE";

/// Whether an unconfigured `ProjectArtifacts$encryptionDisabled` flag is on.
///
/// The member is the opt-out "Set to true if you do not want your output artifacts
/// encrypted", so a destination that does not set it has its output encrypted.
pub const DEFAULT_ENCRYPTION_DISABLED: bool = false;

/// The `ArtifactsType` whose output location CodePipeline manages rather than CodeBuild:
/// "CODEPIPELINE: The build project has build output generated through CodePipeline"
/// (`ProjectArtifacts$type`), so the destination's own `location`, `path` and `namespaceType`
/// "are ignored if specified, because CodePipeline manages its build output names instead".
pub const ARTIFACTS_TYPE_CODEPIPELINE: &str = "CODEPIPELINE";

/// The `ArtifactsType` that produces no build output at all: "NO_ARTIFACTS: The build
/// project does not produce any build output" (`ProjectArtifacts$type`).
pub const ARTIFACTS_TYPE_NO_ARTIFACTS: &str = "NO_ARTIFACTS";

/// `artifacts` as the SERVICE resolves them for the project named `project_name`: every
/// member CodeBuild supplies rather than the client, stated with the value the
/// destination is actually configured with.
///
/// WHICH members those are is decided by the destination's TYPE, because the type is what
/// decides which of them the destination has a value for at all. The model states it per
/// member: for a destination that produces no build output "this value is ignored if
/// specified, because no build output is produced", and for one whose output location
/// another service manages the name, path and namespace "are ignored if specified, because
/// CodePipeline manages its build output names instead". So:
///
/// * a destination that produces NO output ([`ARTIFACTS_TYPE_NO_ARTIFACTS`]) has no value for
///   any of them, and a read reports nothing but the type it was created with;
/// * a destination whose output goes to a BUCKET ([`ARTIFACTS_TYPE_S3`]) has a value for all
///   of them, because the object key CodeBuild composes is built out of them
///   ([`super::destination_of`]): the output artifact is named after the project itself when
///   the request names no name — "the pattern that CodeBuild uses to name and store the
///   output artifact", which nothing in the shape makes `@required`, and the project's own
///   name is the only name the service has for it — and `namespaceType`, `packaging` and
///   `encryptionDisabled` resolve to the values their own documentation states for a
///   destination that leaves them unset ([`DEFAULT_ARTIFACT_NAMESPACE`],
///   [`DEFAULT_ARTIFACT_PACKAGING`], [`DEFAULT_ENCRYPTION_DISABLED`]);
/// * a destination CODEPIPELINE manages ([`ARTIFACTS_TYPE_CODEPIPELINE`]) composes no key of
///   its own, so it has no NAMESPACE — the member that exists only to put the build's id in
///   that key — while the name CodeBuild derives, the packaging and the encryption flag are
///   resolved as for any other destination.
///
/// A SECONDARY entry is left as the request wrote it: each one is a destination of its
/// own, told apart by its `artifactIdentifier` rather than by the project's name, so the
/// project's name is not the name of any of them and nothing states what the service
/// resolves for one.
pub fn effective_artifacts(
    mut artifacts: ProjectArtifacts,
    project_name: &str,
) -> ProjectArtifacts {
    if artifacts.r#type == ARTIFACTS_TYPE_NO_ARTIFACTS {
        return artifacts;
    }
    artifacts.name = Some(
        artifacts
            .name
            .unwrap_or_else(|| project_name.to_string()),
    );
    if artifacts.r#type != ARTIFACTS_TYPE_CODEPIPELINE {
        artifacts.namespace_type = Some(
            artifacts
                .namespace_type
                .unwrap_or_else(|| DEFAULT_ARTIFACT_NAMESPACE.to_string()),
        );
    }
    artifacts.packaging = Some(
        artifacts
            .packaging
            .unwrap_or_else(|| DEFAULT_ARTIFACT_PACKAGING.to_string()),
    );
    artifacts.encryption_disabled =
        Some(artifacts.encryption_disabled.unwrap_or(DEFAULT_ENCRYPTION_DISABLED));
    artifacts
}

/// What CodeBuild states as the reason the bucket a build's artifacts name does not
/// exist, carried by the modelled `InvalidInputException`.
///
/// The fixed text is the sentence around the bucket; the bucket itself is the name the
/// REQUEST gave, which is the one thing a caller needs to fix the request.
pub fn artifacts_bucket_not_found_message(bucket: &str) -> String {
    format!("Bucket {bucket} does not exist")
}

/// Whether S3 reports that `bucket` does not exist.
///
/// A build uploads its output artifacts to the bucket its artifacts name, so a build
/// started against a bucket that does not exist could never upload anything: the
/// destination is resolved against the service that OWNS buckets before the build is
/// minted. S3 is reached the way the framework documents a handler reaching another
/// emulated service ([`smithy_server_runtime::OperationContext::callback`]): an AWS SDK
/// client over the in-process callback's HTTP client and credentials provider, exactly
/// as this crate resolves a service role against IAM. The question is put with
/// `HeadBucket`, the operation S3 documents for it ("You can use this operation to
/// determine if a bucket exists"), so this crate names no other service crate and
/// signing, addressing and the typed `NotFound` all come from the SDK.
///
/// `false` means the build may start. That INCLUDES every answer that is not S3
/// reporting the bucket absent — a router with no S3 mounted, or any other failure to
/// ask: nothing is then known about the bucket, and a refusal has to be grounded in what
/// S3 answered rather than assumed.
pub async fn artifacts_bucket_is_absent(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> bool {
    let config = ::aws_sdk_s3::Config::builder()
        .behavior_version(::aws_sdk_s3::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_s3::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://s3.{region}.amazonaws.com"))
        // The emulator serves one endpoint for every service, so the bucket travels in
        // the path rather than in a per-bucket host the router could not resolve.
        .force_path_style(true)
        // The transport is in-process: there is nothing to retry, time out or watch for
        // a stalled stream, and each of those would need a sleep implementation this
        // client is not given. The same goes for caching the identity: the credentials
        // are handed over directly.
        .retry_config(::aws_sdk_s3::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_s3::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_s3::config::StalledStreamProtectionConfig::disabled())
        .build();
    let answer = ::aws_sdk_s3::Client::from_conf(config)
        .head_bucket()
        .bucket(bucket)
        .send()
        .await;
    match answer {
        // S3 holds the bucket.
        Ok(_) => false,
        // S3 says this account holds no such bucket: the refusal is grounded.
        Err(error) if bucket_reported_absent(&error) => true,
        // Any other answer is this emulator failing to ask, not S3 reporting a missing
        // bucket, so it refuses nothing — and it is worth a warning, because a
        // deployment with no S3 to ask is one where this gate does not run.
        Err(error) => {
            ::tracing::warn!(
                %bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the build's artifacts bucket could not be resolved against S3"
            );
            false
        }
    }
}

/// Whether an S3 `HeadBucket` failure is S3 reporting that the bucket does not exist
/// (`NotFound`, the only error that operation models), as opposed to the call not
/// reaching S3 at all.
fn bucket_reported_absent(
    error: &::aws_sdk_s3::error::SdkError<
        ::aws_sdk_s3::operation::head_bucket::HeadBucketError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> bool {
    error
        .as_service_error()
        .is_some_and(::aws_sdk_s3::operation::head_bucket::HeadBucketError::is_not_found)
}

/// A started run's view of its output artifacts: the destination the run `run_id` RUNS
/// WITH, with the checksums left absent because nothing has been uploaded yet.
///
/// A run always STATES the destination it carries, the way it states its cache, source and
/// environment ([`super::effective_cache`] and its siblings), and it states the WHOLE
/// descriptor — every member of the destination that was resolved for it, so a client that
/// handed over an `artifactsOverride` can confirm from the answer that the override took
/// effect:
///
/// * `type` is the destination's type in the token form the service puts on the wire
///   ([`super::wire_artifacts_type`]);
/// * `location` is where the run's output GOES — the S3 ARN of the object or folder the
///   destination's own members compose ([`super::destination_of`], the one reading of that
///   composition, which is also what the upload reports once it has run) — and the empty
///   string for a destination that resolves none, so a client reading `artifacts` to decide
///   whether a run produces output can tell a destination that holds nothing from an answer
///   that said nothing;
/// * `name`, `path`, `namespaceType` and `packaging` are the naming members of the
///   destination the run resolved, the last two in the token form a record reports them in
///   ([`wire_artifact_token`]);
/// * `encryptionDisabled` is stated with the value the destination is configured with
///   ([`DEFAULT_ENCRYPTION_DISABLED`]), the opt-out flag's documented default.
///
/// Shared by `StartBuild` and `StartBuildBatch` (and so by every read of the records they
/// persist), which project the same `ProjectArtifacts` onto the `BuildArtifacts` their
/// records carry.
#[must_use]
pub fn build_artifacts_of(artifacts: ProjectArtifacts, run_id: &str) -> BuildArtifacts {
    BuildArtifacts {
        r#type: Some(super::wire_artifacts_type(&artifacts.r#type)),
        location: Some(
            super::destination_of(&artifacts, run_id)
                .map(|destination| destination.location())
                .unwrap_or_default(),
        ),
        sha256sum: None,
        md5sum: None,
        override_artifact_name: artifacts.override_artifact_name,
        encryption_disabled: Some(
            artifacts
                .encryption_disabled
                .unwrap_or(DEFAULT_ENCRYPTION_DISABLED),
        ),
        artifact_identifier: artifacts.artifact_identifier,
        bucket_owner_access: artifacts.bucket_owner_access,
        name: artifacts.name,
        path: artifacts.path,
        namespace_type: artifacts.namespace_type.as_deref().map(wire_artifact_token),
        packaging: artifacts.packaging.as_deref().map(wire_artifact_token),
    }
}

/// A configured `ArtifactNamespace` or `ArtifactPackaging` in the token form CodeBuild puts
/// on the wire for an artifact it REPORTS: the modelled value in lower camel case
/// (`BUILD_ID` -> `buildId`, `ZIP` -> `zip`).
///
/// Recorded behaviour, the sibling of [`super::wire_artifacts_type`]: a build record states
/// the naming members of its destination in this form, while the value the destination is
/// CONFIGURED with (`ProjectArtifacts$namespaceType`, `$packaging`) is the modelled,
/// upper-case one. Derived from the configured value rather than written out, so a value
/// this service has not seen before reports in the same form.
#[must_use]
pub fn wire_artifact_token(configured: &str) -> String {
    let mut token = String::with_capacity(configured.len());
    for (index, word) in configured.split('_').filter(|word| !word.is_empty()).enumerate() {
        let lowered = word.to_ascii_lowercase();
        if index == 0 {
            token.push_str(&lowered);
            continue;
        }
        let mut characters = lowered.chars();
        if let Some(first) = characters.next() {
            token.extend(first.to_uppercase());
            token.push_str(characters.as_str());
        }
    }
    token
}

/// The artifacts destination each build of a batch build carries: the primary destination
/// and the secondary ones, as the batch resolved them.
///
/// Held as the CONFIGURED destinations rather than as the descriptors a record reports,
/// because each build of the batch reports its own ([`build_artifacts_of`] composes the
/// location from the run's id, and a group's build has its own).
#[derive(Debug, Clone, Default)]
pub struct GroupArtifacts {
    /// The build's primary output artifacts.
    pub primary: Option<ProjectArtifacts>,
    /// The build's secondary output artifacts.
    pub secondary: Option<Vec<ProjectArtifacts>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which artifact members a stored destination states is decided by its TYPE —
    /// a destination that produces no output states none of them, one whose output location
    /// CodePipeline manages states every one but the namespace, and one bound for a bucket
    /// states all of them.
    ///
    /// The rows span the published `ArtifactsType` catalogue
    /// (`smithy_query(query="shape",shape="ArtifactsType")`: CODEPIPELINE | S3 |
    /// NO_ARTIFACTS), each with the members the request leaves unset and with one it carries,
    /// so the resolution is told apart from what the request already stated.
    #[test]
    fn the_resolved_artifact_members_are_the_ones_the_destination_type_has() {
        let bare = |r#type: &str| ProjectArtifacts {
            r#type: r#type.to_string(),
            location: None,
            path: None,
            namespace_type: None,
            name: None,
            packaging: None,
            override_artifact_name: None,
            encryption_disabled: None,
            artifact_identifier: None,
            bucket_owner_access: None,
        };
        // (case, the configured destination, the name, namespace, packaging and encryption
        // flag the stored record must state)
        type Row = (
            &'static str,
            ProjectArtifacts,
            Option<&'static str>,
            Option<&'static str>,
            Option<&'static str>,
            Option<bool>,
        );
        let rows: Vec<Row> = vec![
            (
                "a destination that produces no build output",
                bare(ARTIFACTS_TYPE_NO_ARTIFACTS),
                None,
                None,
                None,
                None,
            ),
            (
                "a destination CodePipeline manages",
                bare(ARTIFACTS_TYPE_CODEPIPELINE),
                Some("a-project"),
                None,
                Some(DEFAULT_ARTIFACT_PACKAGING),
                Some(DEFAULT_ENCRYPTION_DISABLED),
            ),
            (
                "a destination bound for a bucket",
                ProjectArtifacts {
                    location: Some("out-bucket".to_string()),
                    ..bare(ARTIFACTS_TYPE_S3)
                },
                Some("a-project"),
                Some(DEFAULT_ARTIFACT_NAMESPACE),
                Some(DEFAULT_ARTIFACT_PACKAGING),
                Some(DEFAULT_ENCRYPTION_DISABLED),
            ),
            (
                "a bucket destination that states its own naming members",
                ProjectArtifacts {
                    location: Some("out-bucket".to_string()),
                    name: Some("bundle.zip".to_string()),
                    namespace_type: Some("BUILD_ID".to_string()),
                    packaging: Some("ZIP".to_string()),
                    encryption_disabled: Some(true),
                    ..bare(ARTIFACTS_TYPE_S3)
                },
                Some("bundle.zip"),
                Some("BUILD_ID"),
                Some("ZIP"),
                Some(true),
            ),
            (
                // A member stated on a destination that produces no output stays as stated:
                // nothing is resolved for it, and nothing it carried is dropped either.
                "a destination that produces no output but states a name",
                ProjectArtifacts {
                    name: Some("stated.zip".to_string()),
                    ..bare(ARTIFACTS_TYPE_NO_ARTIFACTS)
                },
                Some("stated.zip"),
                None,
                None,
                None,
            ),
        ];
        for (case, configured, name, namespace, packaging, encryption_disabled) in rows {
            let resolved = effective_artifacts(configured, "a-project");
            assert_eq!(
                resolved.name.as_deref(),
                name,
                "case {case:?}: expected the artifact name {name:?}, got {:?}",
                resolved.name
            );
            assert_eq!(
                resolved.namespace_type.as_deref(),
                namespace,
                "case {case:?}: expected the namespace {namespace:?}, got {:?}",
                resolved.namespace_type
            );
            assert_eq!(
                resolved.packaging.as_deref(),
                packaging,
                "case {case:?}: expected the packaging {packaging:?}, got {:?}",
                resolved.packaging
            );
            assert_eq!(
                resolved.encryption_disabled,
                encryption_disabled,
                "case {case:?}: expected the encryption flag {encryption_disabled:?}, got {:?}",
                resolved.encryption_disabled
            );
        }
    }

    /// RULE: the naming members of a reported artifact are the configured value in lower
    /// camel case.
    ///
    /// The rows span the published value sets the members target —
    /// `smithy_query(query="shape",shape="ArtifactNamespace,ArtifactPackaging")`: NONE |
    /// BUILD_ID and NONE | ZIP — plus a value outside them, so the token is derived rather
    /// than written out.
    #[test]
    fn a_reported_artifact_states_its_naming_members_in_the_wire_token_form() {
        // (the configured value, the token a record reports it as)
        let rows: Vec<(&str, &str)> = vec![
            ("NONE", "none"),
            ("BUILD_ID", "buildId"),
            ("ZIP", "zip"),
            ("A_LATER_VALUE", "aLaterValue"),
        ];
        for (configured, expected) in rows {
            let token = wire_artifact_token(configured);
            assert_eq!(
                token, expected,
                "case {configured:?}: expected the token {expected:?}, got {token:?}"
            );
        }
    }

    /// RULE: a run states the whole descriptor of the destination it runs with — the
    /// location its output goes to, the naming members, and the encryption flag.
    ///
    /// The rows differ along what the rule generalises over: the destination type, whether
    /// the build id is part of the location, whether a path is configured, and whether the
    /// destination opts out of encryption.
    #[test]
    fn a_run_states_the_destination_it_runs_with() {
        let destination = |r#type: &str,
                           location: Option<&str>,
                           path: Option<&str>,
                           namespace: Option<&str>| ProjectArtifacts {
            r#type: r#type.to_string(),
            location: location.map(str::to_string),
            path: path.map(str::to_string),
            namespace_type: namespace.map(str::to_string),
            name: Some("bundle.zip".to_string()),
            packaging: Some("ZIP".to_string()),
            override_artifact_name: None,
            encryption_disabled: None,
            artifact_identifier: None,
            bucket_owner_access: None,
        };
        // (case, the configured destination, the location the run reports)
        let rows: Vec<(&str, ProjectArtifacts, &str)> = vec![
            (
                "a bucket destination naming a path and the build",
                destination("S3", Some("out-bucket"), Some("MyArtifacts"), Some("BUILD_ID")),
                "arn:aws:s3:::out-bucket/MyArtifacts/2222/bundle.zip",
            ),
            (
                "the same destination without the build in its location",
                destination("S3", Some("out-bucket"), Some("MyArtifacts"), Some("NONE")),
                "arn:aws:s3:::out-bucket/MyArtifacts/bundle.zip",
            ),
            (
                "a bucket destination naming no path",
                destination("S3", Some("out-bucket"), None, None),
                "arn:aws:s3:::out-bucket/bundle.zip",
            ),
            (
                "a destination that produces no output",
                destination("NO_ARTIFACTS", None, None, None),
                "",
            ),
        ];
        for (case, configured, expected_location) in rows {
            let reported = build_artifacts_of(configured.clone(), "a-project:2222");
            assert_eq!(
                reported.location.as_deref(),
                Some(expected_location),
                "case {case:?}: expected the location {expected_location:?}, got {:?}",
                reported.location
            );
            assert_eq!(
                reported.name, configured.name,
                "case {case:?}: expected the artifact name {:?}, got {:?}",
                configured.name, reported.name
            );
            assert_eq!(
                reported.path, configured.path,
                "case {case:?}: expected the path {:?}, got {:?}",
                configured.path, reported.path
            );
            assert_eq!(
                reported.packaging.as_deref(),
                Some("zip"),
                "case {case:?}: expected the packaging token \"zip\", got {:?}",
                reported.packaging
            );
            assert_eq!(
                reported.namespace_type,
                configured
                    .namespace_type
                    .as_deref()
                    .map(wire_artifact_token),
                "case {case:?}: expected the namespace token for {:?}, got {:?}",
                configured.namespace_type,
                reported.namespace_type
            );
            assert_eq!(
                reported.encryption_disabled,
                Some(DEFAULT_ENCRYPTION_DISABLED),
                "case {case:?}: expected the resolved encryption flag, got {:?}",
                reported.encryption_disabled
            );
        }
    }
}
