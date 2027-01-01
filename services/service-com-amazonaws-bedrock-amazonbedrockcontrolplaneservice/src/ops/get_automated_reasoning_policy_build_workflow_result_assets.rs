// SPDX-License-Identifier: CC0-1.0

//! @op GetAutomatedReasoningPolicyBuildWorkflowResultAssets
//!
//! Reports ONE result asset of the build workflow a `(policyArn, buildWorkflowId)` pair names
//! out of [`crate::state`]: the asset the request's `assetType` names, read off what that build
//! ran on and produced — the policy definition it was started with, the analysis of that
//! definition's own quality, the scenario set a scenario-generating build generated, each
//! source document it ran on, and the manifest that catalogues them. A pair naming no stored
//! workflow of this account, and a completed workflow that published no asset of the type
//! named, are refused with `ResourceNotFoundException`; a build whose status serves no asset at
//! all — one still working, and one that wound down cancelled or failed — is refused with
//! `ValidationException`, since the workflow exists and it is the request that must change.
//!
//! A REPORTING operation (`@readonly`): the only write it makes is materialising the status
//! moves of the build's progression the clock had already made due
//! ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::settle`]), each of which was
//! owed at its own instant even if nobody had called.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Retrieves the resulting assets from a completed Automated Reasoning policy build
//! workflow, including build logs, quality reports, and generated policy artifacts.
//!
//! ## Input
//!
//! * `assetId` (AutomatedReasoningPolicyBuildResultAssetId, len ..36, pattern
//!   ^[0-9a-fA-F\-]+$) — The unique identifier of the specific asset to retrieve when
//!   multiple assets of the same type exist. This is required when retrieving SOURCE_DOCUMENT
//!   assets, as multiple source documents may have been used in the workflow. The asset ID
//!   can be obtained from the asset manifest.
//! * `assetType` (AutomatedReasoningPolicyBuildResultAssetType, one of: ASSET_MANIFEST |
//!   BUILD_LOG | FIDELITY_REPORT | GENERATED_TEST_CASES | POLICY_DEFINITION |
//!   POLICY_SCENARIOS | QUALITY_REPORT | SOURCE_DOCUMENT) **required** — The type of asset to
//!   retrieve (e.g., BUILD_LOG, QUALITY_REPORT, POLICY_DEFINITION, GENERATED_TEST_CASES,
//!   POLICY_SCENARIOS, FIDELITY_REPORT, ASSET_MANIFEST, SOURCE_DOCUMENT).
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow whose result assets you want to retrieve.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy whose
//!   build workflow assets you want to retrieve.
//!
//! ## Output
//!
//! * `buildWorkflowAssets` (AutomatedReasoningPolicyBuildResultAssets) — The requested build
//!   workflow asset. This is a union type that returns only one of the available asset types
//!   (logs, reports, or generated artifacts) based on the specific asset type requested in
//!   the API call.
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#GetAutomatedReasoningPolicyBuildWorkflowResultAssets")]
#[derive(Debug)]
pub enum GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_automated_reasoning_policy_build_workflow_result_assets::GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError = crate::scaffolded::Scaffolded<GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled> for GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError {
    fn from(modeled: GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetAutomatedReasoningPolicyBuildWorkflowResultAssets` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetAutomatedReasoningPolicyBuildWorkflowResultAssets<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetAutomatedReasoningPolicyBuildWorkflowResultAssets<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetAutomatedReasoningPolicyBuildWorkflowResultAssets<Eng>
{
    type Input = GetAutomatedReasoningPolicyBuildWorkflowResultAssetsInput;
    type Output = GetAutomatedReasoningPolicyBuildWorkflowResultAssetsOutput;
    type Error = GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError;

    const NAME: &'static str = "GetAutomatedReasoningPolicyBuildWorkflowResultAssets";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_RESULT_ASSETS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_RESULT_ASSETS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some(
                            "automated reasoning policy state is not available on this engine"
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // The policy ARN is matched as the caller spelled it, exactly as a read of the policy
        // itself matches it, and the workflow is then looked up under that policy — so an id
        // minted under another policy names no workflow here.
        if store
            .automated_reasoning_policy(&input.policy_arn)
            .is_none()
        {
            return Err(not_found(
                crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND,
            ));
        }
        let Some(workflow) = store.automated_reasoning_policy_build_workflow(
            &input.policy_arn,
            &input.build_workflow_id,
            now,
        ) else {
            // This surface names BOTH halves of what it looked under, where an operation
            // addressed BY the workflow itself answers a sentence with no variable part.
            return Err(not_found(
                &crate::state::build_workflow_execution_not_found_message(
                    &input.policy_arn,
                    &input.build_workflow_id,
                ),
            ));
        };

        // A SOURCE_DOCUMENT read says WHICH document it is after: `assetId` "is required when
        // retrieving SOURCE_DOCUMENT assets, as multiple source documents may have been used in
        // the workflow", so a read of that asset type naming none is refused as the incomplete
        // request it is rather than answered with a document of this service's choosing.
        if input.asset_type == crate::state::BUILD_RESULT_ASSET_SOURCE_DOCUMENT
            && input.asset_id.is_none()
        {
            return Err(validation(
                crate::state::BUILD_RESULT_ASSET_ID_REQUIRED.to_string(),
            ));
        }

        // Whether this build's STATUS serves an asset at all, read as of `now`: the assets are
        // the ones a COMPLETED build produced, so a workflow the clock has not yet carried to
        // its completion — one still working, and one that wound down cancelled or failed —
        // has published nothing whatever asset type was asked for. The workflow record is
        // there, so this is the request asking for work that never ran rather than a resource
        // this account holds none of: the refusal is the modelled 400 naming the status that
        // refused it, exactly as a request to TEST a build that never built the policy is
        // refused on the same status.
        if workflow.status != crate::state::BUILD_WORKFLOW_STATUS_COMPLETED {
            return Err(validation(
                crate::state::build_result_asset_status_message(
                    workflow.status,
                    &input.asset_type,
                    &input.policy_arn,
                    &input.build_workflow_id,
                ),
            ));
        }

        // What this build HAS published: a completed build that produced nothing of the type
        // the request named holds no such asset, which each reading below answers for.
        let Some(assets) = published_asset(&input, workflow) else {
            return Err(not_found(
                crate::state::AUTOMATED_REASONING_POLICY_NO_BUILD_ASSETS,
            ));
        };

        Ok(GetAutomatedReasoningPolicyBuildWorkflowResultAssetsOutput {
            policy_arn: workflow.policy_arn.clone(),
            build_workflow_id: workflow.id.clone(),
            build_workflow_assets: Some(assets),
        })
    }
}

/// The asset `input` asks `workflow` for, or `None` where that build has published no asset of
/// that type.
///
/// Each asset is read off what the build RAN ON and what it PRODUCED, which is what makes the
/// assets of a completed build the assets a later read of that same workflow still answers with —
/// and which of them it published follows from the work its own `buildWorkflowType` names, since a
/// build that generates this policy's scenarios applies no correction to the policy and analyses
/// none of it:
///
/// * `POLICY_DEFINITION` is the definition the build ran on, published as a build publishes one
///   ([`crate::state::published_build_definition`]), so the definition an import was started
///   from is the definition its completed build reports;
/// * `BUILD_LOG` is the record of what a build of the POLICY did to that definition — one entry
///   per correction it processed
///   ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::published_build_log`]);
/// * `QUALITY_REPORT` is the analysis of the definition such a build produced
///   ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::analysed_definition`],
///   [`crate::state::definition_quality_report`]);
/// * `POLICY_SCENARIOS` is the scenario set a scenario-generating build generated out of it —
///   the very set `GetAutomatedReasoningPolicyNextScenario` walks one at a time
///   ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::generated_scenarios`]), so
///   the two reads of that set agree;
/// * `SOURCE_DOCUMENT` is whichever document the request's `assetId` names, with the SHA-256 of
///   its content ([`crate::state::AutomatedReasoningPolicyBuildDocumentRecord::published`]);
/// * `ASSET_MANIFEST` catalogues exactly the assets above that this workflow holds
///   ([`crate::state::build_result_asset_manifest`]).
///
/// The remaining asset types of `AutomatedReasoningPolicyBuildResultAssetType` — the generated
/// test cases and the fidelity report — are the products of work this emulator runs none of: the
/// test cases drawn from the natural-language processing of a document, and the coverage and
/// accuracy of a policy against the documents it was extracted from. No build of this emulator
/// produces one, so no workflow holds one and the manifest names none; reporting either of them
/// would be a reading of work nothing performed.
fn published_asset(
    input: &GetAutomatedReasoningPolicyBuildWorkflowResultAssetsInput,
    workflow: &crate::state::AutomatedReasoningPolicyBuildWorkflowRecord,
) -> Option<AutomatedReasoningPolicyBuildResultAssets> {
    match input.asset_type.as_str() {
        crate::state::BUILD_RESULT_ASSET_POLICY_DEFINITION => {
            let definition = workflow.built_definition()?;
            Some(AutomatedReasoningPolicyBuildResultAssets::policyDefinition(
                crate::state::published_build_definition(definition),
            ))
        }
        crate::state::BUILD_RESULT_ASSET_BUILD_LOG => Some(
            AutomatedReasoningPolicyBuildResultAssets::buildLog(workflow.published_build_log()?),
        ),
        crate::state::BUILD_RESULT_ASSET_QUALITY_REPORT => {
            let definition = workflow.analysed_definition()?;
            Some(AutomatedReasoningPolicyBuildResultAssets::qualityReport(
                crate::state::definition_quality_report(definition),
            ))
        }
        crate::state::BUILD_RESULT_ASSET_POLICY_SCENARIOS => {
            let scenarios = workflow.generated_scenarios();
            if scenarios.is_empty() {
                return None;
            }
            Some(AutomatedReasoningPolicyBuildResultAssets::policyScenarios(
                AutomatedReasoningPolicyScenarios {
                    policy_scenarios: scenarios.to_vec(),
                },
            ))
        }
        crate::state::BUILD_RESULT_ASSET_SOURCE_DOCUMENT => {
            if !workflow.has_result_assets() {
                return None;
            }
            let asset_id = input.asset_id.as_ref()?;
            let document = workflow
                .documents
                .iter()
                .find(|document| &document.asset_id == asset_id)?;
            Some(AutomatedReasoningPolicyBuildResultAssets::Document(
                document.published(),
            ))
        }
        crate::state::BUILD_RESULT_ASSET_MANIFEST => {
            if !workflow.has_result_assets() {
                return None;
            }
            Some(AutomatedReasoningPolicyBuildResultAssets::assetManifest(
                crate::state::build_result_asset_manifest(workflow),
            ))
        }
        _ => None,
    }
}

/// The modelled 404 this operation answers for a policy, a build workflow or a build ASSET this
/// account holds none of — an asset is addressed by the policy AND the workflow, so either half
/// missing is "the resource was not found", as is a workflow that has published no asset of the
/// type the request named. The wording is the service's own for each of them
/// ([`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND`],
/// [`crate::state::build_workflow_execution_not_found_message`],
/// [`crate::state::AUTOMATED_REASONING_POLICY_NO_BUILD_ASSETS`]), so a request addressing one is
/// refused with the same sentence wherever it came from.
fn not_found(message: &str) -> GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError {
    GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException {
            message: Some(message.to_string()),
        },
    )
    .into()
}

/// The modelled 400 `ValidationException` this operation refuses a request with that every
/// modelled constraint admits but this operation does not serve: a `SOURCE_DOCUMENT` read that
/// named no `assetId` ([`crate::state::BUILD_RESULT_ASSET_ID_REQUIRED`]), and an asset of a
/// build whose status published none ([`crate::state::build_result_asset_status_message`]).
///
/// The MODELLED shape rather than the scaffold channel's synthetic one, since this operation
/// declares `ValidationException` itself.
fn validation(message: String) -> GetAutomatedReasoningPolicyBuildWorkflowResultAssetsError {
    GetAutomatedReasoningPolicyBuildWorkflowResultAssetsErrorModeled::ValidationException(
        ValidationException {
            message: Some(message),
        },
    )
    .into()
}
