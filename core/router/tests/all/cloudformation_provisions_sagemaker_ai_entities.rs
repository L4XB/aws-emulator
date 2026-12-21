// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack provisions the Amazon SageMaker AI ENTITIES its template declares — the
//! experiment and the trial component of one, the three lineage entities, the algorithm, the model
//! package, the hub, the model card, the app image configuration, the Git code repository, the
//! feature group and the AI workload configuration — and deleting the stack deletes them again.
//!
//! The rule under test: **a resource type CloudFormation's registry publishes is accepted by
//! `CreateStack` and deployed by calling the owning service's own create once per declared
//! resource, so the identifier the stack publishes is one that service answers for** — never
//! refused at template validation as an unrecognised type, and never reported created while
//! nothing created it.
//!
//! Two crates have to agree for that to hold (CloudFormation makes the calls; SageMaker serves
//! them), so the suite lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: which type is declared, which of its
//! properties the declaration carries, whether the resource's identity is an ARN CloudFormation
//! computes from the name the template decided or one that service MINTS something into (an
//! artifact's opaque id, a model package's allocated version), and whether that service answers the
//! create with the resource already usable or brings it up afterwards (an algorithm, a hub, a
//! feature group and a model package each walk a status). Every expected value is computed here
//! from what the row declares, never read back out of the answer being checked.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_stack_resources::{outputs_of, xml_text};
use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::form_encode;

/// The region every request here is signed for, and so the region the stack's resources and their
/// ARNs belong to.
const REGION: &str = "us-west-2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a stack is given to reach a terminal status, and how often it is asked. A generous
/// wall-clock deadline whose only job is that the wait TERMINATES: the spans the two services
/// choose take the time they take, and the wait below is on the CONDITION it is about.
const SETTLED_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLED_DEADLINE`].
const SETTLED_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a stack operation ENDS in, which is what every wait here waits for.
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
];

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes the
/// request. The signature is never checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one SageMaker operation over its awsJson1_1 wire.
async fn sagemaker(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("api.sagemaker.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("SageMaker.{operation}"))
        .header("authorization", authorization("sagemaker"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Create a stack from `template` and answer its id, failing the case with the response body when
/// the create is refused.
async fn create_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    xml_text(&body, "StackId").unwrap_or_else(|| panic!("case {case:?}: no <StackId> in {body}"))
}

/// The stack `stack_name` names once its operation has ENDED, as the `DescribeStacks` body.
///
/// Every poll settles the stack clock first, so the wait is on the stack reaching a terminal
/// status rather than on the wall clock; the deadline only makes the wait terminate.
async fn settled_stack(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack_name: &str,
) -> String {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        settle_the_stacks(router, engine, case).await;
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if TERMINAL_STATUSES.contains(&reported.as_str()) {
            return body;
        }
        last = body;
        tokio::time::sleep(SETTLED_POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the stack never reached a terminal status; last answer {last}")
}

/// The ARN a SageMaker resource of `segment` and `name` carries in this emulator, as the modelled
/// ARN patterns of that service spell them.
fn entity_arn(segment: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT_ID}:{segment}/{name}")
}

/// The name that service reports for the resource one row declares: the row's own name, except for
/// a model package registered IN a group — a VERSION of a group is reported under the GROUP's name,
/// with the version it was allocated inside its ARN.
fn reported_name(row: &Row) -> &'static str {
    if row.resource_type == "AWS::SageMaker::ModelPackage" {
        return SHARED_MODEL_GROUP;
    }
    row.name
}

/// Every reason the stack's own events carry, for the report a failed case makes: what a stack that
/// did not reach the status the rule says it must is reported to have failed on.
async fn reported_reasons(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with body {body}"
    );
    crate::cloudformation_provisions_stack_resources::xml_texts(&body, "ResourceStatusReason")
        .join(" | ")
}

/// A model package group every row that registers a model package VERSION needs: the group a
/// version is registered in has to exist before the registration, exactly as it does for a client's
/// own `CreateModelPackage`.
const SHARED_MODEL_GROUP: &str = "sagemaker-entities-group";

/// Which identifier the type's `Ref` returns, which is also what addresses the resource in that
/// service's own read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Published {
    /// The resource's own name, the primary identifier that type's schema states.
    Name,
    /// The ARN built from the name the template decided.
    Arn,
    /// The ARN that service minted something into — an opaque id, an allocated version.
    MintedArn,
}

/// One row of the table: the type a template declares, the properties it declares for it, and what
/// the rule says the stack must then have created in SageMaker.
struct Row {
    case: &'static str,
    /// The `AWS::SageMaker::<Resource>` type the template declares.
    resource_type: &'static str,
    /// The resource's name, which every row states rather than leaving to CloudFormation.
    name: &'static str,
    /// The resource segment the ARN of one carries.
    arn_segment: &'static str,
    /// The properties the template declares, built from the row's own name.
    properties: fn(&str) -> Value,
    /// The attribute carrying the resource's own name, which the type publishes beside the ARN its
    /// `Ref` returns.
    name_attribute: &'static str,
    /// The read of that service this suite confirms the resource with, and the member it addresses
    /// the resource by.
    describe: &'static str,
    /// The member the read is addressed by, and which identifier the type's `Ref` returns.
    address_member: &'static str,
    identity: Published,
    /// The member the read answers the resource's ARN in.
    arn_member: &'static str,
}

/// The rows: one per type this emulator provisions in that control plane.
const ROWS: &[Row] = &[
    Row {
        case: "an experiment",
        resource_type: "AWS::SageMaker::Experiment",
        name: "entities-experiment",
        arn_segment: "experiment",
        properties: |name| {
            json!({
                "ExperimentName": name,
                "DisplayName": "EntitiesExperiment",
                "Description": "the experiment a stack declared"
            })
        },
        name_attribute: "ExperimentName",
        describe: "DescribeExperiment",
        address_member: "ExperimentName",
        identity: Published::Arn,
        arn_member: "ExperimentArn",
    },
    Row {
        case: "a trial component",
        resource_type: "AWS::SageMaker::TrialComponent",
        name: "entities-trial-component",
        arn_segment: "experiment-trial-component",
        properties: |name| {
            json!({ "TrialComponentName": name, "DisplayName": "EntitiesComponent" })
        },
        name_attribute: "TrialComponentName",
        describe: "DescribeTrialComponent",
        address_member: "TrialComponentName",
        identity: Published::Arn,
        arn_member: "TrialComponentArn",
    },
    Row {
        case: "a lineage action",
        resource_type: "AWS::SageMaker::Action",
        name: "entities-action",
        arn_segment: "action",
        properties: |name| {
            json!({
                "ActionName": name,
                "ActionType": "ModelDeployment",
                "Source": { "SourceUri": "s3://entities-bucket/action" }
            })
        },
        name_attribute: "ActionName",
        describe: "DescribeAction",
        address_member: "ActionName",
        identity: Published::Arn,
        arn_member: "ActionArn",
    },
    Row {
        case: "a lineage artifact, whose ARN that service mints an opaque id into",
        resource_type: "AWS::SageMaker::Artifact",
        name: "entities-artifact",
        arn_segment: "artifact",
        properties: |name| {
            json!({
                "ArtifactName": name,
                "ArtifactType": "Model",
                "Source": { "SourceUri": "s3://entities-bucket/model.tar.gz" }
            })
        },
        name_attribute: "ArtifactName",
        describe: "DescribeArtifact",
        address_member: "ArtifactArn",
        identity: Published::MintedArn,
        arn_member: "ArtifactArn",
    },
    Row {
        case: "a lineage context",
        resource_type: "AWS::SageMaker::Context",
        name: "entities-context",
        arn_segment: "context",
        properties: |name| {
            json!({
                "ContextName": name,
                "ContextType": "Experiment",
                "Source": { "SourceUri": "s3://entities-bucket/context" }
            })
        },
        name_attribute: "ContextName",
        describe: "DescribeContext",
        address_member: "ContextName",
        identity: Published::Arn,
        arn_member: "ContextArn",
    },
    Row {
        case: "an algorithm, which that service brings up after the create",
        resource_type: "AWS::SageMaker::Algorithm",
        name: "entities-algorithm",
        arn_segment: "algorithm",
        properties: |name| {
            json!({
                "AlgorithmName": name,
                "AlgorithmDescription": "the algorithm a stack declared",
                "TrainingSpecification": {
                    "TrainingImage": "000000000000.dkr.ecr.us-west-2.amazonaws.com/trainer:1",
                    "SupportedTrainingInstanceTypes": ["ml.m5.large"],
                    "TrainingChannels": [{
                        "Name": "training",
                        "SupportedContentTypes": ["text/csv"],
                        "SupportedInputModes": ["File"]
                    }]
                }
            })
        },
        name_attribute: "AlgorithmName",
        describe: "DescribeAlgorithm",
        address_member: "AlgorithmName",
        identity: Published::Arn,
        arn_member: "AlgorithmArn",
    },
    Row {
        case: "a hub, which that service brings up after the create",
        resource_type: "AWS::SageMaker::Hub",
        name: "entities-hub",
        arn_segment: "hub",
        properties: |name| {
            json!({ "HubName": name, "HubDescription": "the hub a stack declared" })
        },
        name_attribute: "HubName",
        describe: "DescribeHub",
        address_member: "HubName",
        identity: Published::Arn,
        arn_member: "HubArn",
    },
    Row {
        case: "a model card, whose content a template may declare as a document",
        resource_type: "AWS::SageMaker::ModelCard",
        name: "entities-model-card",
        arn_segment: "model-card",
        properties: |name| {
            json!({
                "ModelCardName": name,
                "ModelCardStatus": "Draft",
                "Content": { "model_overview": { "model_name": name } }
            })
        },
        name_attribute: "ModelCardName",
        describe: "DescribeModelCard",
        address_member: "ModelCardName",
        identity: Published::Arn,
        arn_member: "ModelCardArn",
    },
    Row {
        case: "an app image configuration",
        resource_type: "AWS::SageMaker::AppImageConfig",
        name: "entities-app-image-config",
        arn_segment: "app-image-config",
        properties: |name| json!({ "AppImageConfigName": name }),
        name_attribute: "AppImageConfigName",
        describe: "DescribeAppImageConfig",
        address_member: "AppImageConfigName",
        identity: Published::Arn,
        arn_member: "AppImageConfigArn",
    },
    Row {
        case: "a Git code repository",
        resource_type: "AWS::SageMaker::CodeRepository",
        name: "entities-code-repository",
        arn_segment: "code-repository",
        properties: |name| {
            json!({
                "CodeRepositoryName": name,
                "GitConfig": { "RepositoryUrl": "https://example.com/entities/notebooks" }
            })
        },
        name_attribute: "CodeRepositoryName",
        describe: "DescribeCodeRepository",
        address_member: "CodeRepositoryName",
        identity: Published::Arn,
        arn_member: "CodeRepositoryArn",
    },
    Row {
        case: "a model package registered in a group, whose version that service allocates",
        resource_type: "AWS::SageMaker::ModelPackage",
        name: "entities-model-package",
        arn_segment: "model-package",
        properties: |_| {
            json!({
                "ModelPackageGroupName": SHARED_MODEL_GROUP,
                "ModelPackageDescription": "the package a stack declared",
                "InferenceSpecification": {
                    "Containers": [{
                        "Image": "000000000000.dkr.ecr.us-west-2.amazonaws.com/inference:1"
                    }],
                    "SupportedContentTypes": ["text/csv"],
                    "SupportedResponseMIMETypes": ["text/csv"]
                }
            })
        },
        name_attribute: "ModelPackageName",
        describe: "DescribeModelPackage",
        address_member: "ModelPackageName",
        identity: Published::MintedArn,
        arn_member: "ModelPackageArn",
    },
    Row {
        case: "a feature group, which that service brings up after the create",
        resource_type: "AWS::SageMaker::FeatureGroup",
        name: "entities_feature_group",
        arn_segment: "feature-group",
        properties: |name| {
            json!({
                "FeatureGroupName": name,
                "RecordIdentifierFeatureName": "record_id",
                "EventTimeFeatureName": "event_time",
                "FeatureDefinitions": [
                    { "FeatureName": "record_id", "FeatureType": "String" },
                    { "FeatureName": "event_time", "FeatureType": "String" }
                ],
                "OnlineStoreConfig": { "EnableOnlineStore": "true" }
            })
        },
        name_attribute: "FeatureGroupName",
        describe: "DescribeFeatureGroup",
        address_member: "FeatureGroupName",
        identity: Published::Name,
        arn_member: "FeatureGroupArn",
    },
    Row {
        case: "an AI workload configuration",
        resource_type: "AWS::SageMaker::AIWorkloadConfig",
        name: "entities-ai-workload-config",
        arn_segment: "ai-workload-config",
        properties: |name| json!({ "AIWorkloadConfigName": name }),
        name_attribute: "AIWorkloadConfigName",
        describe: "DescribeAIWorkloadConfig",
        address_member: "AIWorkloadConfigName",
        identity: Published::Arn,
        arn_member: "AIWorkloadConfigArn",
    },
];

/// The template one row declares: the resource itself, and the outputs that publish the identity
/// its `Ref` returns beside the attribute carrying its own name.
fn template_of(row: &Row) -> String {
    json!({
        "Resources": {
            "Entity": {
                "Type": row.resource_type,
                "Properties": (row.properties)(row.name)
            }
        },
        "Outputs": {
            "Identity": { "Value": { "Ref": "Entity" } },
            "Name": { "Value": { "Fn::GetAtt": ["Entity", row.name_attribute] } },
            "Arn": { "Value": { "Fn::GetAtt": ["Entity", row.arn_member] } },
            "Created": { "Value": { "Fn::GetAtt": ["Entity", "CreationTime"] } }
        }
    })
    .to_string()
}

/// RULE: every one of these types is accepted by `CreateStack` and deployed by SageMaker's own
/// create, so the identifier the stack publishes reads the resource back — and the stack's deletion
/// takes it away again.
#[tokio::test]
async fn a_stack_provisions_each_sagemaker_ai_entity() {
    let (router, engine) = build_router();

    // The group a model package VERSION is registered in exists before the stacks below, as it
    // does for a client's own registration.
    let (status, group) = sagemaker(
        &router,
        "CreateModelPackageGroup",
        &json!({ "ModelPackageGroupName": SHARED_MODEL_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the model package group to be created, got {status} with body {group}"
    );

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_name = format!("sagemaker-entities-{index}");
        let stack_id = create_stack(&router, case, &stack_name, &template_of(row)).await;

        let body = settled_stack(&router, &engine, case, &stack_name).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete, got {} reported {:?}",
            xml_text(&body, "StackStatus").unwrap_or_default(),
            reported_reasons(&router, case, &stack_name).await
        );
        let outputs = outputs_of(&body);
        let identity = outputs
            .get("Identity")
            .unwrap_or_else(|| panic!("case {case:?}: no Identity output in {body}"))
            .clone();
        let published_arn = outputs
            .get("Arn")
            .unwrap_or_else(|| panic!("case {case:?}: no Arn output in {body}"))
            .clone();
        // ...and an attribute only that service can report resolves to what it reports, as the
        // ISO-8601 instant CloudFormation publishes one as, rather than being left as an output
        // with a key and no value.
        let created = outputs
            .get("Created")
            .unwrap_or_else(|| panic!("case {case:?}: no Created output in {body}"))
            .clone();
        assert!(
            created.contains('T') && created.ends_with('Z'),
            "case {case:?}: expected the creation instant that service reports as an ISO-8601 \
             instant, got {created:?}"
        );
        assert_eq!(
            outputs.get("Name").map(String::as_str),
            Some(reported_name(row)),
            "case {case:?}: expected the resource's own name beside its identity, got {outputs:?}"
        );
        match row.identity {
            // A resource whose ARN that service mints something into carries the ARN it answered,
            // which is under that resource kind's own segment.
            Published::MintedArn => {
                let prefix = entity_arn(row.arn_segment, "");
                assert_eq!(
                    identity, published_arn,
                    "case {case:?}: expected the identity to be the resource's ARN, got \
                     {identity:?} beside {published_arn:?}"
                );
                assert!(
                    identity.starts_with(&prefix),
                    "case {case:?}: expected an ARN under {prefix:?}, got {identity:?}"
                );
            }
            // One whose ARN is built from the name the template decided carries that ARN.
            Published::Arn => {
                assert_eq!(
                    identity,
                    entity_arn(row.arn_segment, row.name),
                    "case {case:?}: expected the ARN of the declared name, got {identity:?}"
                );
                assert_eq!(
                    identity, published_arn,
                    "case {case:?}: expected the published ARN beside it, got {published_arn:?}"
                );
            }
            // And the one whose schema states its own name as its primary identifier carries that
            // name, with the ARN beside it.
            Published::Name => {
                assert_eq!(
                    identity, row.name,
                    "case {case:?}: expected the declared name as the identity, got {identity:?}"
                );
                assert_eq!(
                    published_arn,
                    entity_arn(row.arn_segment, row.name),
                    "case {case:?}: expected the ARN of that name beside it, got {published_arn:?}"
                );
            }
        }

        // The resource the template declared exists in SageMaker, under the identifier the stack
        // publishes, exactly as that service's own create would have made it.
        let addressed = if row.identity == Published::MintedArn {
            identity.clone()
        } else {
            row.name.to_string()
        };
        let (status, described) = sagemaker(
            &router,
            row.describe,
            &json!({ row.address_member: addressed }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {} for {addressed:?}, got {status} with body \
             {described}",
            row.describe
        );
        assert_eq!(
            described[row.arn_member].as_str(),
            Some(published_arn.as_str()),
            "case {case:?}: expected that service to report the ARN the stack published, got \
             {described}"
        );

        // Deleting the stack deletes the resource it created in that service.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", &stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
        );
        let body = settled_stack(&router, &engine, case, &stack_id).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the stack's deletion to complete, got {body}"
        );
        let (status, gone) = sagemaker(
            &router,
            row.describe,
            &json!({ row.address_member: addressed }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the resource to be gone after the stack's deletion, got \
             {status} with body {gone}"
        );
    }
}

/// RULE: a declaration one of these resources cannot be created from is never passed off as
/// created — the resource FAILS and the stack rolls back, whether what refuses it is the type's
/// own schema (a status outside the enum it states) or the owning service itself (an event-time
/// feature that is not among the feature definitions).
#[tokio::test]
async fn a_declaration_that_cannot_be_created_fails_the_resource() {
    let (router, engine) = build_router();

    let rows = [
        (
            "a model card status outside the enum its schema states",
            json!({
                "Resources": { "Card": {
                    "Type": "AWS::SageMaker::ModelCard",
                    "Properties": {
                        "ModelCardName": "refused-model-card",
                        "ModelCardStatus": "Published",
                        "Content": { "model_overview": { "model_name": "refused" } }
                    }
                }}
            }),
            "DescribeModelCard",
            json!({ "ModelCardName": "refused-model-card" }),
        ),
        (
            "an event-time feature that is not among the feature definitions",
            json!({
                "Resources": { "Group": {
                    "Type": "AWS::SageMaker::FeatureGroup",
                    "Properties": {
                        "FeatureGroupName": "refused_feature_group",
                        "RecordIdentifierFeatureName": "record_id",
                        "EventTimeFeatureName": "absent_feature",
                        "FeatureDefinitions": [
                            { "FeatureName": "record_id", "FeatureType": "String" }
                        ]
                    }
                }}
            }),
            "DescribeFeatureGroup",
            json!({ "FeatureGroupName": "refused_feature_group" }),
        ),
    ];

    for (index, (case, template, describe, addressed)) in rows.into_iter().enumerate() {
        let stack_name = format!("sagemaker-entities-refused-{index}");
        create_stack(&router, case, &stack_name, &template.to_string()).await;
        let body = settled_stack(&router, &engine, case, &stack_name).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the stack to roll back, got {body}"
        );
        let (status, gone) = sagemaker(&router, describe, &addressed).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected nothing to have been created in SageMaker, got {status} \
             with body {gone}"
        );
    }
}
