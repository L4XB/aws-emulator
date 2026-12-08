// SPDX-License-Identifier: CC0-1.0

//! An image push to Amazon ECR starts the CodePipeline pipeline an EventBridge rule targets
//! when EVERY request of the chain is a verified SigV4 request.
//!
//! The rule under test: **a push that an ENABLED rule's `EventPattern` matches — including the
//! `detail.image-tag` list, which admits only the tags it names — is delivered to that rule's
//! CodePipeline target by starting ONE execution of that pipeline under the role the target
//! names, and that execution sources the pushed image (its source revision is the digest the
//! push stored); a push the pattern does not match, and a target role that does not allow
//! `codepipeline:StartPipelineExecution` on that pipeline, start nothing.**
//!
//! This suite differs from `ecr_push_triggers_its_pipeline` and
//! `ecr_push_starts_an_approval_gated_pipeline` in ONE dimension: the router here VERIFIES
//! every signature, so the publication Amazon ECR makes into EventBridge and the
//! `StartPipelineExecution` EventBridge makes into CodePipeline have to be accepted by an
//! authenticating front door as well, and the pipeline's own role is scoped to the grants a
//! client writes for it rather than left empty. Every other side of the chain is the same, so
//! an absence here is attributable to the authentication of the in-process calls.
//!
//! The rows differ along what the rule generalises over: the tag the push carries against the
//! tag list the rule filters on, a rule that filters on no tag at all, the `State` the rule is
//! in, and what the target role's documents allow. Every "nothing was started" row is paired with a push onto a
//! matching, permissioned sibling rule whose delivery IS observed on the same wiring, so an
//! absence is attributable to the row's configuration rather than to a delivery path that
//! carries nothing at all.
//!
//! Nothing here sleeps for an execution: it POLLS the reporting operations, exactly as a
//! client does.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// Keep this at or above `boot_serve.rs`'s stack: the same whole-router assembly runs here, and
/// that suite states the rule — building it on a cargo test thread's default stack overflows.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// CodePipeline's `X-Amz-Target` prefix, from that service's own model.
const CODEPIPELINE_TARGET_PREFIX: &str = "CodePipeline_20150709";

/// Amazon ECR's `X-Amz-Target` prefix, from that service's own model.
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// EventBridge's `X-Amz-Target` prefix, from that service's own model.
const EVENTS_TARGET_PREFIX: &str = "AWSEvents";

/// The action a delivery to a CodePipeline target performs, which is what the target's role
/// has to be allowed to do.
const START_EXECUTION_ACTION: &str = "codepipeline:StartPipelineExecution";

/// How long a wait for one execution to appear may take before the suite calls it stalled. A
/// GENEROUS ceiling, not an expectation.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How often a wait re-reads the reporting operation it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a "nothing was started" assertion watches the pipeline. Longer than the delivery
/// path takes, so an execution that was going to be started would have been.
const NOTHING_STARTED_WINDOW: Duration = Duration::from_millis(1_500);

/// The trust policy a pipeline role carries.
const PIPELINE_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
"Principal":{"Service":"codepipeline.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The trust policy the role an EventBridge target names carries: EventBridge invokes the
/// target AS that role, so the role has to let that service assume it.
const EVENTS_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
"Principal":{"Service":"events.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The key pair this process publishes once request authentication is on.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(
        &self,
        mut request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        let identity = Credentials::new(&self.key_id, &self.secret, None, None, "test").into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(REGION)
            .name(signing_name)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("the signing parameters are complete")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }
}

/// The whole emulator over one engine, with every request's signature verified.
struct Emulator {
    router: MultiServiceRouter,
    signer: Signer,
}

impl Emulator {
    fn new() -> Self {
        let engine = aws_emulator_router::new_engine();
        let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
        router.set_request_authentication(true);
        let published = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning authentication on publishes this process's keys");
        Self {
            router,
            signer: Signer {
                key_id: published.access_key_id.clone(),
                secret: published.secret_access_key.clone(),
            },
        }
    }

    /// Drive one signed request and answer its status and body.
    async fn send(
        &self,
        signing_name: &str,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, Vec<u8>) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let built = builder.body(body).expect("a well-formed request");
        let (parts, payload) = self.signer.sign(built, signing_name).into_parts();
        let response = self
            .router
            .dispatch(http::Request::from_parts(parts, Bytes::from(payload)))
            .await;
        (
            response.status().as_u16(),
            response.into_body().to_vec(),
        )
    }

    /// One `X-Amz-Target` RPC call that has to answer 200, and its parsed body.
    async fn rpc(
        &self,
        case: &str,
        signing_name: &str,
        prefix: &str,
        operation: &str,
        body: &Value,
    ) -> Value {
        let (status, payload) = self
            .send(
                signing_name,
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{prefix}.{operation}")),
                ],
                serde_json::to_vec(body).expect("the request body serializes"),
            )
            .await;
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or_else(|_| {
                json!({ "unparsed": String::from_utf8_lossy(&payload).into_owned() })
            })
        };
        assert_eq!(
            status, 200,
            "case {case:?}: {signing_name} {operation} must answer 200, got {status} with \
             {parsed}"
        );
        parsed
    }

    /// One CodePipeline operation that has to succeed.
    async fn cp(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.rpc(case, "codepipeline", CODEPIPELINE_TARGET_PREFIX, operation, body)
            .await
    }

    /// One Amazon ECR operation that has to succeed.
    async fn ecr(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.rpc(case, "ecr", ECR_TARGET_PREFIX, operation, body)
            .await
    }

    /// One EventBridge operation that has to succeed.
    async fn events(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.rpc(case, "events", EVENTS_TARGET_PREFIX, operation, body)
            .await
    }

    /// One IAM action (awsQuery, API version 2010-05-08), which has to answer 200.
    async fn iam(&self, case: &str, action: &str, members: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, payload) = self
            .send(
                "iam",
                "POST",
                "/",
                &[("content-type", "application/x-www-form-urlencoded")],
                body.into_bytes(),
            )
            .await;
        let text = String::from_utf8_lossy(&payload).into_owned();
        assert_eq!(
            status, 200,
            "case {case:?}: iam {action} must answer 200, got {status} with {text}"
        );
        text
    }

    /// Create a role carrying `trust`, and answer its ARN.
    async fn role(&self, case: &str, name: &str, trust: &str) -> String {
        let body = self
            .iam(
                case,
                "CreateRole",
                &[("RoleName", name), ("AssumeRolePolicyDocument", trust)],
            )
            .await;
        element(&body, "Arn")
    }

    /// Attach an inline policy to `role` allowing `action` on `resource`.
    async fn allow(&self, case: &str, role: &str, action: &Value, resource: &Value) {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": action, "Resource": resource}],
        })
        .to_string();
        self.iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "granted"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
    }

    /// Create a VERSIONED bucket for the pipeline's artifact store, the way a client sets one
    /// up for a pipeline.
    async fn bucket(&self, case: &str, name: &str) {
        // Outside `us-east-1` a bucket is created with its Region named in the request, which
        // is what the Region-specific endpoint requires.
        let configuration = format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        );
        let (status, payload) = self
            .send(
                "s3",
                "PUT",
                &format!("/{name}"),
                &[("content-type", "application/xml")],
                configuration.into_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: CreateBucket {name} must answer 200, got {status} with {:?}",
            String::from_utf8_lossy(&payload)
        );
        let (status, payload) = self
            .send(
                "s3",
                "PUT",
                &format!("/{name}?versioning"),
                &[("content-type", "application/xml")],
                b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>"
                    .to_vec(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: PutBucketVersioning {name} must answer 200, got {status} with {:?}",
            String::from_utf8_lossy(&payload)
        );
    }

    /// Create one Amazon ECR repository.
    async fn repository(&self, case: &str, name: &str) {
        self.ecr(case, "CreateRepository", &json!({"repositoryName": name}))
            .await;
    }

    /// Register one blob in `repository` through the sequence a registry client uses, and
    /// answer the digest the registry stored it under.
    async fn blob(&self, case: &str, repository: &str, bytes: &[u8]) -> String {
        let opened = self
            .ecr(
                case,
                "InitiateLayerUpload",
                &json!({"repositoryName": repository}),
            )
            .await;
        let upload_id = opened["uploadId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the upload must report an id, got {opened}"))
            .to_string();
        let last = i64::try_from(bytes.len()).expect("a test blob fits in an i64") - 1;
        self.ecr(
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": &upload_id,
                "partFirstByte": 0,
                "partLastByte": last,
                "layerPartBlob": aws_smithy_types::base64::encode(bytes),
            }),
        )
        .await;
        let digest = content_digest(bytes);
        let completed = self
            .ecr(
                case,
                "CompleteLayerUpload",
                &json!({
                    "repositoryName": repository,
                    "uploadId": &upload_id,
                    "layerDigests": [&digest],
                }),
            )
            .await;
        assert_eq!(
            completed["layerDigest"].as_str(),
            Some(digest.as_str()),
            "case {case:?}: the completed upload must register the blob under the digest of its \
             own bytes ({digest}), got {completed}"
        );
        digest
    }

    /// Push one image into `repository` under `tag` the way a registry client does: both blobs
    /// the manifest references go up through the layer-upload sequence, and `PutImage` then
    /// stores the manifest. Answers the digest the registry stored the manifest under.
    async fn push(&self, case: &str, repository: &str, marker: &str, tag: &str) -> String {
        let layer = format!("layer bytes of {marker}").into_bytes();
        let config = format!("{{\"marker\":\"{marker}\"}}").into_bytes();
        let layer_digest = self.blob(case, repository, &layer).await;
        let config_digest = self.blob(case, repository, &config).await;
        let manifest = json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
            "config": {
                "mediaType": "application/vnd.docker.container.image.v1+json",
                "size": config.len(),
                "digest": config_digest,
            },
            "layers": [{
                "mediaType": "application/vnd.docker.image.rootfs.diff.tar.gzip",
                "size": layer.len(),
                "digest": layer_digest,
            }],
        })
        .to_string();
        let pushed = self
            .ecr(
                case,
                "PutImage",
                &json!({
                    "repositoryName": repository,
                    "imageManifest": manifest,
                    "imageTag": tag,
                }),
            )
            .await;
        pushed["image"]["imageId"]["imageDigest"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the push must report a digest, got {pushed}"))
            .to_string()
    }

    /// The ids of every execution of `pipeline`, as `ListPipelineExecutions` reports them.
    async fn execution_ids(&self, case: &str, pipeline: &str) -> BTreeSet<String> {
        let answer = self
            .cp(
                case,
                "ListPipelineExecutions",
                &json!({"pipelineName": pipeline}),
            )
            .await;
        answer["pipelineExecutionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|summary| summary["pipelineExecutionId"].as_str().map(str::to_string))
            .collect()
    }

    /// Wait until an execution of `pipeline` appears outside `baseline`, and answer its id.
    async fn started_execution(
        &self,
        case: &str,
        pipeline: &str,
        baseline: &BTreeSet<String>,
    ) -> String {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            let ids = self.execution_ids(case, pipeline).await;
            if let Some(id) = ids.difference(baseline).next() {
                return id.clone();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: no execution of {pipeline} appeared outside the baseline \
                 {baseline:?} within {SETTLE_TIMEOUT:?}; last observed {ids:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The revision the execution `id` recorded for the image its Amazon ECR source action
    /// resolved, as `GetPipelineExecution` reports it
    /// (`PipelineExecution$artifactRevisions`), once it carries one.
    async fn artifact_revision(&self, case: &str, pipeline: &str, id: &str) -> String {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            let answer = self
                .cp(
                    case,
                    "GetPipelineExecution",
                    &json!({"pipelineName": pipeline, "pipelineExecutionId": id}),
                )
                .await;
            let revision = answer["pipelineExecution"]["artifactRevisions"]
                .as_array()
                .and_then(|revisions| revisions.first())
                .and_then(|revision| revision["revisionId"].as_str())
                .map(str::to_string);
            if let Some(revision) = revision {
                return revision;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the execution {id} reported no artifact revision within \
                 {SETTLE_TIMEOUT:?}; last observed {answer}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Watch `pipeline` for the whole absence window and fail the moment an execution appears
    /// beyond `baseline`.
    async fn nothing_started(
        &self,
        case: &str,
        pipeline: &str,
        baseline: &BTreeSet<String>,
        what: &str,
    ) {
        let deadline = Instant::now() + NOTHING_STARTED_WINDOW;
        loop {
            let ids = self.execution_ids(case, pipeline).await;
            assert_eq!(
                &ids, baseline,
                "case {case:?}: {what} must start no execution of {pipeline}, got {ids:?} \
                 against the baseline {baseline:?}"
            );
            if Instant::now() >= deadline {
                return;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Create a pipeline whose Source action sources `repository` at `tag` and whose second
    /// stage is a MANUAL APPROVAL — the shape a client puts in front of a release, and the one
    /// that leaves an execution parked `InProgress` until somebody answers it.
    async fn pipeline(
        &self,
        case: &str,
        name: &str,
        role: &str,
        bucket: &str,
        repository: &str,
        tag: &str,
    ) {
        let declaration = json!({
            "name": name,
            "roleArn": role,
            "artifactStore": {"type": "S3", "location": bucket},
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": "Image",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "ECR",
                            "version": "1",
                        },
                        "configuration": {"RepositoryName": repository, "ImageTag": tag},
                        "outputArtifacts": [{"name": "SourceArtifact"}],
                        "runOrder": 1,
                    }],
                },
                {
                    "name": "Approve",
                    "actions": [{
                        "name": "Release",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                        "runOrder": 1,
                    }],
                },
            ],
        });
        self.cp(case, "CreatePipeline", &json!({"pipeline": declaration}))
            .await;
    }

    /// Put a rule in `state` matching a push to `repository` — of the tags `tags` names,
    /// where the row filters on any — with `pipeline_arn` as its target under `role_arn`.
    #[allow(clippy::too_many_arguments)]
    async fn pipeline_rule(
        &self,
        case: &str,
        rule: &str,
        repository: &str,
        tags: &[&str],
        state: &str,
        pipeline_arn: &str,
        role_arn: &str,
    ) {
        let mut detail = json!({
            "action-type": ["PUSH"],
            "repository-name": [repository],
            "result": ["SUCCESS"],
        });
        if !tags.is_empty() {
            detail["image-tag"] = json!(tags);
        }
        let pattern = json!({
            "source": ["aws.ecr"],
            "detail-type": ["ECR Image Action"],
            "detail": detail,
        })
        .to_string();
        self.events(
            case,
            "PutRule",
            &json!({"Name": rule, "EventPattern": pattern, "State": state}),
        )
        .await;
        let targeted = self
            .events(
                case,
                "PutTargets",
                &json!({
                    "Rule": rule,
                    "Targets": [{"Id": "1", "Arn": pipeline_arn, "RoleArn": role_arn}],
                }),
            )
            .await;
        assert_eq!(
            targeted["FailedEntryCount"].as_i64(),
            Some(0),
            "case {case:?}: the pipeline target must be accepted, got {targeted}"
        );
    }
}

/// The content digest of `content`: the `sha256:<hex>` form a registry addresses a blob by,
/// computed here independently of the services under test.
fn content_digest(content: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("sha256:{}", hex::encode(Sha256::digest(content)))
}

/// The account every ARN this emulator mints carries, read off an ARN it minted rather than
/// written here — the way a client reads it before building the ARN its target names.
fn account_of(arn: &str) -> String {
    arn.split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("the minted ARN {arn} carries an account"))
        .to_string()
}

/// One row of the table: what the rule filters on, what the target role allows, and whether a
/// push therefore starts an execution of the target pipeline.
#[derive(Debug)]
struct Row {
    /// The row's name, which every assertion of it names.
    case: &'static str,
    /// The repository this row pushes to, and the one its rule filters on.
    repository: &'static str,
    /// The rule this row's target hangs off, and the role that target names.
    rule: &'static str,
    role: &'static str,
    /// The tags the rule's `detail.image-tag` filter names; empty is a rule that filters on no
    /// tag at all.
    filtered: &'static [&'static str],
    /// The `State` the rule is put in: only an ENABLED rule's targets are delivered to.
    state: &'static str,
    /// The tag the push this row makes carries.
    pushed: &'static str,
    /// The action the role's inline document allows, on the target pipeline.
    action: &'static str,
    /// Whether a push of `pushed` under this row's configuration starts an execution.
    starts: bool,
}

/// The rows this table walks: the tag the push carries against the rule's filter, a rule that
/// filters on no tag, a rule that is not enabled, and a role that allows another action.
const ROWS: &[Row] = &[
    Row {
        case: "a tag the filter names",
        repository: "filtered-repo",
        rule: "on-filtered-push",
        role: "eb-role-filtered",
        filtered: &["prod-release"],
        state: "ENABLED",
        pushed: "prod-release",
        action: START_EXECUTION_ACTION,
        starts: true,
    },
    Row {
        case: "a tag the filter does not name",
        repository: "filtered-repo",
        rule: "on-filtered-push",
        role: "eb-role-filtered",
        filtered: &["prod-release"],
        state: "ENABLED",
        pushed: "dev-build",
        action: START_EXECUTION_ACTION,
        starts: false,
    },
    Row {
        case: "one of several tags the filter names",
        repository: "multi-repo",
        rule: "on-multi-push",
        role: "eb-role-multi",
        filtered: &["prod-release", "canary"],
        state: "ENABLED",
        pushed: "canary",
        action: START_EXECUTION_ACTION,
        starts: true,
    },
    Row {
        case: "a rule that filters on no tag",
        repository: "untagged-rule-repo",
        rule: "on-any-push",
        role: "eb-role-any",
        filtered: &[],
        state: "ENABLED",
        pushed: "whatever",
        action: START_EXECUTION_ACTION,
        starts: true,
    },
    Row {
        case: "a role allowing only an unrelated action",
        repository: "unpermissioned-repo",
        rule: "on-unpermissioned-push",
        role: "eb-role-unpermissioned",
        filtered: &[],
        state: "ENABLED",
        pushed: "prod-release",
        action: "sqs:GetQueueAttributes",
        starts: false,
    },
    Row {
        case: "a rule that is not enabled",
        repository: "disabled-rule-repo",
        rule: "on-disabled-push",
        role: "eb-role-disabled",
        filtered: &[],
        state: "DISABLED",
        pushed: "prod-release",
        action: START_EXECUTION_ACTION,
        starts: false,
    },
];

/// Run `body` on a thread with the stack the whole-router assembly needs, with a runtime of its
/// own: a push delivers its event through in-process calls into other services of this same
/// router, and an action's work runs there too, so the runtime carries several workers.
fn on_a_sized_thread<Body>(body: impl FnOnce() -> Body + Send + 'static)
where
    Body: std::future::Future<Output = ()>,
{
    let handle = std::thread::Builder::new()
        .stack_size(BOOT_STACK_SIZE)
        .spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
                .expect("a multi-thread runtime")
                .block_on(body());
        })
        .expect("the sized thread starts");
    handle.join().expect("the suite's thread does not panic");
}

/// The `PipelineExecutionStatus` values an execution never leaves.
const TERMINAL: [&str; 5] = [
    "Succeeded",
    "Failed",
    "Stopped",
    "Superseded",
    "Cancelled",
];

/// RULE: the execution a pipeline auto-starts reaches a TERMINAL status on its own when the
/// image its Amazon ECR source action names is not in the repository yet — the state a
/// client's baseline snapshot is taken against — and the refusal the registry answered the
/// resolution with is what the execution reports as the reason.
///
/// Pinned here beside the delivery because the two are read together: a client that watches a
/// pipeline for the execution a push starts first has to be able to tell the auto-started one
/// apart, which it can only do once that one has stopped moving.
#[test]
fn the_auto_started_execution_settles_when_no_image_is_pushed_yet() {
    on_a_sized_thread(settling_baseline);
}

/// The body of [`the_auto_started_execution_settles_when_no_image_is_pushed_yet`], driven on the
/// sized thread's own runtime.
async fn settling_baseline() {
    let emulator = Emulator::new();
    let case = "no image pushed yet";
    let pipeline = "unpushed-source";
    let bucket = "unpushed-source-artifacts";

    emulator.bucket(case, bucket).await;
    let pipeline_role = emulator
        .role(case, "unpushed-pipeline-role", PIPELINE_TRUST)
        .await;
    emulator.repository(case, "unpushed-repo").await;
    emulator
        .pipeline(
            case,
            pipeline,
            &pipeline_role,
            bucket,
            "unpushed-repo",
            "prod-release",
        )
        .await;

    let deadline = Instant::now() + SETTLE_TIMEOUT;
    let settled = loop {
        let answer = emulator
            .cp(
                case,
                "ListPipelineExecutions",
                &json!({"pipelineName": pipeline}),
            )
            .await;
        let summaries = answer["pipelineExecutionSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let resting = !summaries.is_empty()
            && summaries.iter().all(|summary| {
                TERMINAL.contains(&summary["status"].as_str().unwrap_or_default())
            });
        if resting {
            break summaries;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the auto-started execution of {pipeline} did not settle within \
             {SETTLE_TIMEOUT:?}; last observed {summaries:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let status = settled[0]["status"].as_str().unwrap_or_default();
    assert_eq!(
        status, "Failed",
        "case {case:?}: an execution whose source image does not exist must end Failed, got \
         {status:?} in {:?}",
        settled[0]
    );
    let summary = settled[0]["statusSummary"].as_str().unwrap_or_default();
    assert!(
        summary.contains("prod-release") && summary.contains("unpushed-repo"),
        "case {case:?}: the failed execution must report the image it could not resolve, got \
         {summary:?}"
    );
}

/// RULE: on a router that verifies every signature, a push an ENABLED rule's `EventPattern`
/// matches starts ONE execution of the CodePipeline pipeline the rule targets under the role
/// the target names, and that execution sources the pushed image; a push the pattern's
/// `image-tag` list does not admit, and a target role that does not allow
/// `codepipeline:StartPipelineExecution`, start nothing.
#[test]
fn a_matched_push_starts_its_pipeline_with_every_signature_verified() {
    on_a_sized_thread(signed_trigger_table);
}

/// The body of [`a_matched_push_starts_its_pipeline_with_every_signature_verified`], driven on
/// the sized thread's own runtime.
async fn signed_trigger_table() {
    let emulator = Emulator::new();
    let setup = "the signed trigger table";
    let pipeline = "signed-trigger";
    let bucket = "signed-trigger-artifacts";

    emulator.bucket(setup, bucket).await;
    let pipeline_role = emulator
        .role(setup, "signed-pipeline-role", PIPELINE_TRUST)
        .await;
    let account = account_of(&pipeline_role);
    let arn = format!("arn:aws:codepipeline:{REGION}:{account}:{pipeline}");
    // The grants a client writes for a pipeline whose source is an image: the artifact store
    // it reads and writes, and the registry read its source action makes.
    emulator
        .allow(
            setup,
            "signed-pipeline-role",
            &json!(["s3:PutObject", "s3:GetObject", "s3:GetObjectVersion", "ecr:DescribeImages"]),
            &json!([format!("arn:aws:s3:::{bucket}/*"), "*"]),
        )
        .await;

    // The pipeline sources the repository of the row that drives the artifact-revision
    // assertion, and parks on a manual approval after it — so it is holding work from its
    // first, auto-started execution on.
    emulator.repository(setup, "filtered-repo").await;
    emulator
        .pipeline(
            setup,
            pipeline,
            &pipeline_role,
            bucket,
            "filtered-repo",
            "prod-release",
        )
        .await;

    // The control wiring every "nothing started" row proves the path alive with: its own
    // repository, a rule that filters on no tag and a role that IS allowed the invocation.
    emulator.repository(setup, "control-repo").await;
    let control_role = emulator
        .role(setup, "eb-role-control", EVENTS_TRUST)
        .await;
    emulator
        .allow(
            setup,
            "eb-role-control",
            &json!(START_EXECUTION_ACTION),
            &json!(&arn),
        )
        .await;
    emulator
        .pipeline_rule(
            setup,
            "on-control-push",
            "control-repo",
            &[],
            "ENABLED",
            &arn,
            &control_role,
        )
        .await;

    let mut wired = BTreeSet::new();
    let mut made = BTreeSet::from(["filtered-repo", "control-repo"]);
    for row in ROWS {
        let case = row.case;
        if made.insert(row.repository) {
            emulator.repository(case, row.repository).await;
        }
        if wired.insert(row.rule) {
            let role_arn = emulator.role(case, row.role, EVENTS_TRUST).await;
            emulator
                .allow(case, row.role, &json!(row.action), &json!(&arn))
                .await;
            emulator
                .pipeline_rule(
                    case,
                    row.rule,
                    row.repository,
                    row.filtered,
                    row.state,
                    &arn,
                    &role_arn,
                )
                .await;
        }

        let baseline = emulator.execution_ids(case, pipeline).await;
        let digest = emulator
            .push(case, row.repository, case, row.pushed)
            .await;
        if row.starts {
            let started = emulator.started_execution(case, pipeline, &baseline).await;
            assert!(
                !baseline.contains(&started),
                "case {case:?}: the delivery must start an execution outside the baseline \
                 {baseline:?}, got {started}"
            );
            // The execution the delivery started runs the image the push stored, where the
            // pipeline's own source action names the repository and tag that push carried.
            if row.repository == "filtered-repo" {
                let revision = emulator.artifact_revision(case, pipeline, &started).await;
                assert_eq!(
                    revision, digest,
                    "case {case:?}: the started execution must source the pushed image \
                     {digest}, got {revision}"
                );
            }
        } else {
            emulator
                .nothing_started(
                    case,
                    pipeline,
                    &baseline,
                    &format!(
                        "a push tagged {:?} under a {} rule filtering {:?} with a role allowing \
                         {}",
                        row.pushed, row.state, row.filtered, row.action
                    ),
                )
                .await;
            // The same push onto the control rule does start one: the absence above is this
            // row's configuration and not a dead delivery path.
            let before_control = emulator.execution_ids(case, pipeline).await;
            emulator.push(case, "control-repo", case, row.pushed).await;
            let started = emulator
                .started_execution(case, pipeline, &before_control)
                .await;
            assert!(
                !before_control.contains(&started),
                "case {case:?}: the permissioned control rule must still start an execution \
                 outside {before_control:?}, got {started}"
            );
        }
    }
}
