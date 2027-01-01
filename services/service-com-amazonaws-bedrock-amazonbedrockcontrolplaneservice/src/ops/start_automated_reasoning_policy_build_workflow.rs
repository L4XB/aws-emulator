// SPDX-License-Identifier: CC0-1.0

//! @op StartAutomatedReasoningPolicyBuildWorkflow
//!
//! Starts a build workflow for a stored Automated Reasoning policy and PERSISTS it in
//! [`crate::state`]: the minted `buildWorkflowId`, the policy it builds, the workflow type
//! the request named, and the name, content type and description of the source document
//! that request carried. The workflow
//! the caller is told about is read back out of the stored record, so what this answers is
//! exactly what `GetAutomatedReasoningPolicyBuildWorkflow` finds.
//!
//! The `sourceContent` is what the build is RUN ON rather than state of its own: a workflow
//! this call accepts therefore holds the EMPTY annotation set, whatever content the start
//! carried, and the corrections
//! `GetAutomatedReasoningPolicyAnnotations` reports for it are the ones
//! `UpdateAutomatedReasoningPolicyAnnotations` has written to it since.
//!
//! A workflow starts `SCHEDULED` and the clock owes it the whole progression a build runs
//! through — `PREPROCESSING`, `BUILDING`, `TESTING` and then `COMPLETED`
//! ([`crate::state::AutomatedReasoningPolicyBuildWorkflowClock`]) — so a caller reading
//! straight after the start still sees the status the start accepted, and one polling the
//! workflow while it builds reads each processing status in turn.
//!
//! An ARN naming no policy of this account is refused with `ResourceNotFoundException`, an
//! ARN carrying the `:<version>` suffix the shared shape admits is refused with
//! `ValidationException` ahead of that lookup (a build runs on the policy's draft, so a
//! frozen version is not something it can be started on,
//! [`crate::state::policy_arn_carries_version_message`]), a
//! `sourceContent` that is not content the requested `buildWorkflowType` can be built from is
//! refused with `ValidationException` ([`source_builds_the_workflow`]), a REPAIR carrying an
//! annotation policy repair does not perform is refused with `ValidationException` naming that
//! annotation ([`unsupported_repair_annotation`],
//! [`crate::state::unsupported_repair_annotation_message`]), a policy already
//! RUNNING a build workflow is refused with `ResourceInUseException` — one build at a time
//! per policy ([`crate::state::build_workflow_in_progress_message`]) — a
//! policy already holding as many build workflows as it may is refused with
//! `ServiceQuotaExceededException`
//! ([`crate::state::MAX_BUILD_WORKFLOWS_PER_POLICY`],
//! [`crate::state::build_workflow_quota_message`]), and a
//! replay of the same `clientRequestToken` answers with the workflow that token already
//! started while that token carrying ANOTHER request is refused with `ConflictException`
//! ([`crate::state::build_workflow_request_digest`]).
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StartAutomatedReasoningPolicyBuildWorkflow`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Starts a new build workflow for an Automated Reasoning policy. This initiates the
//! process of analyzing source documents and generating policy rules, variables, and types.
//!
//! ## Input
//!
//! * `buildWorkflowType` (AutomatedReasoningPolicyBuildWorkflowType, one of:
//!   GENERATE_FIDELITY_REPORT | GENERATE_POLICY_SCENARIOS | IMPORT_POLICY | INGEST_CONTENT |
//!   ITERATIVELY_REFINE_POLICY | REFINE_POLICY | RESOLVE_POLICY_AMBIGUITIES) **required** —
//!   The type of build workflow to start (e.g., DOCUMENT_INGESTION for processing new
//!   documents, POLICY_REPAIR for fixing existing policies).
//! * `clientRequestToken` (IdempotencyToken, len 1..256, pattern
//!   ^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$, @idempotencyToken) — A unique,
//!   case-sensitive identifier to ensure that the operation completes no more than once. If
//!   this token matches a previous request, Amazon Bedrock ignores the request but doesn't
//!   return an error.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy for
//!   which to start the build workflow.
//! * `sourceContent` (AutomatedReasoningPolicyBuildWorkflowSource) **required** — The source
//!   content for the build workflow, such as documents to analyze or repair instructions for
//!   existing policies.
//!
//! ## Output
//!
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the newly started build workflow. Use this ID to track the
//!   workflow's progress and retrieve its results.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `ConflictException` (HTTP 400) — Error occurred because of a conflict while performing
//!   an operation.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceInUseException` (HTTP 400) — Thrown when attempting to delete or modify a
//!   resource that is currently being used by other resources or operations. For example,
//!   trying to delete an Automated Reasoning policy that is referenced by an active
//!   guardrail.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ServiceQuotaExceededException` (HTTP 400) — The number of requests exceeds the service
//!   quota. Resubmit your request later.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `StartAutomatedReasoningPolicyBuildWorkflowError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `StartAutomatedReasoningPolicyBuildWorkflowError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#StartAutomatedReasoningPolicyBuildWorkflow")]
#[derive(Debug)]
pub enum StartAutomatedReasoningPolicyBuildWorkflowErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceInUseException(ResourceInUseException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_automated_reasoning_policy_build_workflow::StartAutomatedReasoningPolicyBuildWorkflowError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type StartAutomatedReasoningPolicyBuildWorkflowError = crate::scaffolded::Scaffolded<StartAutomatedReasoningPolicyBuildWorkflowErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<StartAutomatedReasoningPolicyBuildWorkflowErrorModeled> for StartAutomatedReasoningPolicyBuildWorkflowError {
    fn from(modeled: StartAutomatedReasoningPolicyBuildWorkflowErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StartAutomatedReasoningPolicyBuildWorkflow` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct StartAutomatedReasoningPolicyBuildWorkflow<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartAutomatedReasoningPolicyBuildWorkflow<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartAutomatedReasoningPolicyBuildWorkflow<Eng>
{
    type Input = StartAutomatedReasoningPolicyBuildWorkflowInput;
    type Output = StartAutomatedReasoningPolicyBuildWorkflowOutput;
    type Error = StartAutomatedReasoningPolicyBuildWorkflowError;

    const NAME: &'static str = "StartAutomatedReasoningPolicyBuildWorkflow";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(server_error());
        };
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // A build runs on the policy's DRAFT, so the ARN this operation takes is the
        // policy's own: the `:<version>` suffix `AutomatedReasoningPolicyArn` also admits
        // names a frozen snapshot, which is not something a build can be started on. The
        // suffix is refused as the unsupported identifier it is, ahead of resolving the
        // policy, so a caller that sent one is told to drop it rather than told its policy
        // is missing.
        if crate::state::policy_arn_carries_version(&input.policy_arn) {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(crate::state::policy_arn_carries_version_message(
                            &input.policy_arn,
                        )),
                    },
                )
                .into(),
            );
        }

        // The ARN is matched as the caller spelled it, exactly as
        // `GetAutomatedReasoningPolicy` matches it, so an ARN of another region names no
        // policy to build.
        //
        // The sentence is the one this service words that error class with for a call that
        // acts on the POLICY ITSELF ([`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_WRITE`],
        // recorded for this start as it is for the update and the delete of the policy) —
        // not the one the calls that address a CHILD of the policy answer, which is a
        // different wording of the same class.
        if store.automated_reasoning_policy(&input.policy_arn).is_none() {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(
                            crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_WRITE
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        }

        // Every workflow of this policy is read as of `now`, so a workflow the clock has
        // already completed is terminal for the checks below.
        store.settle_automated_reasoning_policy_build_workflows(&input.policy_arn, now);

        // The policy DEFINITION this build would run on: the one the start's own
        // `sourceContent` carries where it carries one, and the policy's draft definition
        // otherwise. Read HERE, ahead of the validation below, because a build whose work is
        // defined over a policy's logic is one the definition has to be there for; it is also
        // what the accepted workflow is stored with, so what a build ran on is what it
        // published however that draft is written later.
        let definition = input.source_content.policy_definition.clone().or_else(|| {
            store
                .automated_reasoning_policy(&input.policy_arn)
                .and_then(|policy| policy.definition.clone())
        });

        // A policy definition document stating a format version this service does not publish
        // is no document it can read, so a start carrying one is refused before anything is
        // scheduled and in the words Amazon Bedrock words THAT refusal with
        // ([`crate::state::unrecognized_definition_version_message`]) rather than as content the
        // workflow type cannot be built from.
        if let Some(refusal) = crate::state::unrecognized_definition_version_message(
            input.source_content.policy_definition.as_ref(),
        ) {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(refusal),
                    },
                )
                .into(),
            );
        }

        // An annotation a REPAIR carries has to be a repair of the policy: one that is another
        // kind of build's work is refused naming the very annotation it came under, so a
        // caller sending several of them learns which one the service rejected
        // ([`unsupported_repair_annotation`]).
        if let Some(member) =
            unsupported_repair_annotation(&input.build_workflow_type, &input.source_content)
        {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ValidationException(
                    ValidationException {
                        message: Some(crate::state::unsupported_repair_annotation_message(member)),
                    },
                )
                .into(),
            );
        }

        // The source content a build is started from must be content the requested workflow
        // TYPE can be BUILT FROM, which is validated before anything is scheduled: a start the
        // build could not run is refused rather than answered with the id of a workflow that
        // can only be meaningless ([`source_builds_the_workflow`]).
        if !source_builds_the_workflow(
            &input.build_workflow_type,
            &input.source_content,
            definition.as_ref(),
        ) {
            return Err(invalid_content());
        }

        // `@idempotencyToken`: a replay answers with what the first request started — but
        // only a replay of the request the token was bound to. A token already bound to
        // OTHER content is a conflict: the token identifies one request, so a start that
        // asks for other work under it is told so rather than silently starting a second
        // build ([`crate::state::build_workflow_request_digest`]).
        let request_digest = crate::state::build_workflow_request_digest(
            &input.build_workflow_type,
            &input.source_content,
        );
        if let Some(accepted) = input
            .client_request_token
            .as_ref()
            .and_then(|token| {
                store
                    .automated_reasoning_policy_build_workflow_tokens
                    .get(&(input.policy_arn.clone(), token.clone()))
            })
            .cloned()
        {
            if accepted.request_digest != request_digest {
                return Err(
                    StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ConflictException(
                        ConflictException {
                            message: Some(
                                crate::state::BUILD_WORKFLOW_TOKEN_CONFLICT.to_string(),
                            ),
                        },
                    )
                    .into(),
                );
            }
            if let Some(existing) = store.automated_reasoning_policy_build_workflow(
                &input.policy_arn,
                &accepted.build_workflow_id,
                now,
            ) {
                return Ok(started_workflow(existing));
            }
        }

        // A policy builds ONE workflow at a time: while a build of this policy is still
        // working the policy is in use by it, so a FURTHER start is refused rather than
        // run beside it, and nothing is added to the policy. Read after the workflows
        // were settled above, so the question is answered as of this instant — a build
        // the clock has already carried to a terminal status (completed, failed, or
        // cancelled once a cancel has wound it down) holds the policy no longer and the
        // identical start is then accepted. A replay of a `clientRequestToken` already
        // bound to this very request is answered above and never reaches here: it is the
        // start that is already running, not a second one.
        if store
            .automated_reasoning_policy_build_workflows_of(&input.policy_arn)
            .any(crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::is_active)
        {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ResourceInUseException(
                    ResourceInUseException {
                        message: Some(crate::state::build_workflow_in_progress_message(
                            &input.policy_arn,
                        )),
                    },
                )
                .into(),
            );
        }

        // A policy already holding as many build workflows as it may is over the per-policy
        // quota, so a FURTHER start is refused rather than queued
        // ([`crate::state::MAX_BUILD_WORKFLOWS_PER_POLICY`]). What the cap counts is the
        // workflows the policy still HOLDS: deleting one is what frees the policy for the next
        // build, and a build that has run to a terminal status leaves its workflow behind to be
        // read. Enforcing it here is also what bounds this part of the store: without a
        // server-side cap a caller could grow it with nothing but fresh starts.
        let held = store
            .automated_reasoning_policy_build_workflows_of(&input.policy_arn)
            .count();
        if held >= crate::state::MAX_BUILD_WORKFLOWS_PER_POLICY {
            return Err(
                StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ServiceQuotaExceededException(
                    ServiceQuotaExceededException {
                        message: Some(crate::state::build_workflow_quota_message(held)),
                    },
                )
                .into(),
            );
        }

        let id = store.mint_build_workflow_id(now);
        // Each source document the start carried, held with the `assetId` the completed build
        // publishes it as a `SOURCE_DOCUMENT` result asset under — minted here, because the
        // documents a build ran on are fixed by the start as everything else it ran on is.
        let documents: Vec<crate::state::AutomatedReasoningPolicyBuildDocumentRecord> =
            source_documents(&input.source_content)
                .into_iter()
                .map(|document| crate::state::AutomatedReasoningPolicyBuildDocumentRecord {
                    asset_id: store.mint_build_result_asset_id(now),
                    name: document.document_name.clone(),
                    content_type: document.document_content_type.clone(),
                    description: document.document_description.clone(),
                    content: document.document.clone(),
                })
                .collect();
        // The scenario set this build will have produced when it completes, derived HERE from
        // the definition the build runs on. Only a scenario-generating build produces scenarios
        // at all ([`crate::state::generated_policy_scenarios`]); every other kind leaves the
        // workflow with the empty set, which is why a read of its next scenario finds none.
        let scenarios = if input.build_workflow_type
            == crate::state::BUILD_WORKFLOW_TYPE_GENERATE_POLICY_SCENARIOS
        {
            crate::state::generated_policy_scenarios(definition.as_ref())
        } else {
            Vec::new()
        };
        // The definition this build will have PRODUCED when it completes, composed HERE out of
        // what it runs on: the corrections a repair applies, on top of the definition the start
        // was given, together with the LOG of that work
        // ([`crate::state::built_policy_definition_and_log`]). Fixed by the START like
        // everything else a build is run on, so what a completed build publishes is what it was
        // started with built and a later write to the policy's draft leaves it as it was.
        let (definition, build_log) = crate::state::built_policy_definition_and_log(
            repair_annotations(&input.source_content),
            definition.as_ref(),
        );
        // The build runs after this call returns, so the workflow is reported as scheduled
        // now and the start arms every later transition at once: each status of the
        // progression is owed at an instant fixed HERE, on this start's own timeline, so the
        // status the workflow holds is the one the time since this call owes it — a polling
        // caller observes each processing status in turn, and one that waits and reads once
        // is answered with the status that elapsed time owes it.
        let clock = crate::state::AutomatedReasoningPolicyBuildWorkflowClock::armed_at(now);
        let record = crate::state::AutomatedReasoningPolicyBuildWorkflowRecord {
            policy_arn: input.policy_arn.clone(),
            id: id.clone(),
            workflow_type: input.build_workflow_type,
            // A workflow this call has just accepted has not been built yet, and the
            // clock owes it every status of its build.
            status: crate::state::BUILD_WORKFLOW_STATUS_SCHEDULED,
            preprocessing_due_at: Some(clock.preprocessing_at),
            building_due_at: Some(clock.building_at),
            testing_due_at: Some(clock.testing_at),
            completed_due_at: Some(clock.completed_at),
            // Nothing has asked for this workflow to stop, so it is owed no cancellation.
            cancelled_due_at: None,
            documents,
            definition,
            // A workflow nothing has annotated yet holds the EMPTY annotation set: the
            // corrections the `sourceContent` carries are what this build is RUN ON, not the
            // set a read of this workflow's annotations reports, which is what a write to
            // that set leaves behind. The instant the (empty) set was written goes with it.
            annotations: Vec::new(),
            annotations_updated_at: now,
            scenarios,
            build_log,
            created_at: now,
            updated_at: now,
        };

        if let Some(token) = input.client_request_token {
            store
                .automated_reasoning_policy_build_workflow_tokens
                .insert(
                    (input.policy_arn.clone(), token),
                    crate::state::AcceptedAutomatedReasoningPolicyBuildWorkflow {
                        build_workflow_id: id.clone(),
                        request_digest,
                    },
                );
        }
        store
            .automated_reasoning_policy_build_workflows
            .insert((input.policy_arn.clone(), id.clone()), record);

        // Read the response back out of the STORED record, so what the caller is told is
        // exactly what a later GetAutomatedReasoningPolicyBuildWorkflow will find. A
        // record that is not there is answered as a server error rather than by unwinding
        // this request.
        let Some(stored) =
            store.automated_reasoning_policy_build_workflow(&input.policy_arn, &id, now)
        else {
            return Err(server_error());
        };
        Ok(started_workflow(stored))
    }
}

/// Whether the `sourceContent` a start carried is content the requested `buildWorkflowType`
/// can be BUILT FROM, with `definition` the policy definition the build would run on — the
/// start's own where it carries one, and the policy's draft definition otherwise.
///
/// A build runs on what the request gives it, so a start is weighed against the KIND of build
/// it asks for before any work is scheduled, on two counts:
///
/// * the `workflowContent` form is the one that kind of workflow is built from, where the
///   model names one ([`content_matches_workflow_type`]);
/// * a build whose work is DEFINED OVER a policy's logic needs that logic to be there
///   ([`built_on_a_policy_definition`], [`declares_logic`]), and one built from the definition
///   the REQUEST carries needs the request to state one
///   ([`built_on_the_definition_the_request_carries`]).
///
/// The annotations a REPAIR carries are weighed on their own, because the one of them that is
/// another kind of build's work is named by the refusal it draws
/// ([`unsupported_repair_annotation`]).
///
/// A kind the model names no form for and whose work is defined over the policy ITSELF is
/// weighed by none of this: it is built from the policy, so no source is wrong for it.
fn source_builds_the_workflow(
    workflow_type: &str,
    source: &AutomatedReasoningPolicyBuildWorkflowSource,
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> bool {
    if !content_matches_workflow_type(workflow_type, source) {
        return false;
    }
    if built_on_a_policy_definition(workflow_type) && !declares_logic(definition) {
        return false;
    }
    !(built_on_the_definition_the_request_carries(workflow_type)
        && source.policy_definition.is_none())
}

/// Whether a build of type `workflow_type` is built from the policy definition the REQUEST
/// carries, so a start of one that states none has nothing to run on however the policy's own
/// draft is written.
///
/// Two kinds are: an IMPORT builds the policy FROM a definition document, which is the
/// `sourceContent$policyDefinition` "existing policy definition that serves as the starting
/// point for the build workflow"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowSource")`), and an
/// ITERATIVE REFINEMENT is a workflow that "uses generative AI to automatically make changes to
/// the policy based on test results and the optional feedback provided"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`) — the
/// definition it refines is part of what the start submits, beside the documents that guide it.
fn built_on_the_definition_the_request_carries(workflow_type: &str) -> bool {
    matches!(workflow_type, "IMPORT_POLICY" | "ITERATIVELY_REFINE_POLICY")
}

/// Whether a build of type `workflow_type` is work DEFINED OVER the policy's own logic, so a
/// start of one carries nothing to run without a policy definition that declares some.
///
/// A fidelity report is: it "can either analyze new documents or update an existing fidelity
/// report with a new policy definition"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyGenerateFidelityReportContent")`)
/// — a report ON a policy, which is the logic its documents are weighed against, so a policy
/// declaring none is nothing to report about. An ingestion EXTRACTS a definition from documents,
/// so it needs none; a build that is built FROM the definition the request carries is weighed by
/// [`built_on_the_definition_the_request_carries`] instead, which asks whether the request
/// states one rather than what it declares; and the kinds no recording of this service covers
/// are weighed on their content alone.
fn built_on_a_policy_definition(workflow_type: &str) -> bool {
    workflow_type == "GENERATE_FIDELITY_REPORT"
}

/// Whether `definition` is a policy definition a build could run ON: one DECLARING something —
/// a custom type, a variable or a rule.
///
/// A definition is "the formal logic rules, variables, and custom variable types that define an
/// Automated Reasoning policy"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), so one declaring
/// none of the three carries no logic at all: a document with nothing in it is not something a
/// report can be made about or a refinement can change, which is why a policy created without a
/// definition and one created with an empty definition are the same policy to a build that runs
/// on its logic.
fn declares_logic(definition: Option<&AutomatedReasoningPolicyDefinition>) -> bool {
    definition.is_some_and(|definition| {
        definition.types.iter().flatten().count()
            + definition.variables.iter().flatten().count()
            + definition.rules.iter().flatten().count()
            > 0
    })
}

/// The annotation member a REPAIR build carries that policy repair does not perform, named as
/// the model names that union member, and `None` for a start whose annotations are all repairs
/// — the first such member in the order the request states them, so a caller repairing one
/// annotation at a time is told about them in the order it sent them.
///
/// `policyRepairAssets` holds "the assets and instructions needed for a policy repair workflow,
/// including repair annotations and guidance", while `ingestContent` is "an operation to
/// process and incorporate new content into the policy, extracting additional rules and
/// concepts"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`) — the work of a
/// document INGESTION rather than of a repair. A repair carrying one is therefore carrying
/// another kind of build's content, exactly as a repair carrying another kind's
/// `workflowContent` form is — and because the offending content is ONE annotation out of a
/// list of up to ten, the refusal names it rather than the content as a whole. Every other
/// kind of build is weighed by none of this.
fn unsupported_repair_annotation(
    workflow_type: &str,
    source: &AutomatedReasoningPolicyBuildWorkflowSource,
) -> Option<&'static str> {
    if workflow_type != "REFINE_POLICY" {
        return None;
    }
    let AutomatedReasoningPolicyWorkflowTypeContent::policyRepairAssets(repair) =
        source.workflow_content.as_ref()?
    else {
        return None;
    };
    repair
        .annotations
        .iter()
        .map(annotation_member)
        .find(|member| !REPAIR_ANNOTATION_MEMBERS.contains(member))
}

/// The `AutomatedReasoningPolicyAnnotation` members policy repair PERFORMS: every annotation
/// the union carries but the content INGESTION, which is the work of a different build
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")` — each member's
/// documentation names the operation it is).
const REPAIR_ANNOTATION_MEMBERS: &[&str] = &[
    "addType",
    "updateType",
    "deleteType",
    "addVariable",
    "updateVariable",
    "deleteVariable",
    "addRule",
    "updateRule",
    "deleteRule",
    "addRuleFromNaturalLanguage",
    "updateFromRulesFeedback",
    "updateFromScenarioFeedback",
];

/// Which member of `AutomatedReasoningPolicyAnnotation` an annotation was stated under, named
/// as the model names it — the name a refusal about that annotation carries.
fn annotation_member(annotation: &AutomatedReasoningPolicyAnnotation) -> &'static str {
    match annotation {
        AutomatedReasoningPolicyAnnotation::addType(_) => "addType",
        AutomatedReasoningPolicyAnnotation::updateType(_) => "updateType",
        AutomatedReasoningPolicyAnnotation::deleteType(_) => "deleteType",
        AutomatedReasoningPolicyAnnotation::addVariable(_) => "addVariable",
        AutomatedReasoningPolicyAnnotation::updateVariable(_) => "updateVariable",
        AutomatedReasoningPolicyAnnotation::deleteVariable(_) => "deleteVariable",
        AutomatedReasoningPolicyAnnotation::addRule(_) => "addRule",
        AutomatedReasoningPolicyAnnotation::updateRule(_) => "updateRule",
        AutomatedReasoningPolicyAnnotation::deleteRule(_) => "deleteRule",
        AutomatedReasoningPolicyAnnotation::addRuleFromNaturalLanguage(_) => {
            "addRuleFromNaturalLanguage"
        }
        AutomatedReasoningPolicyAnnotation::updateFromRulesFeedback(_) => {
            "updateFromRulesFeedback"
        }
        AutomatedReasoningPolicyAnnotation::updateFromScenarioFeedback(_) => {
            "updateFromScenarioFeedback"
        }
        AutomatedReasoningPolicyAnnotation::ingestContent(_) => "ingestContent",
    }
}

/// The repair annotations a start's `sourceContent` carries, in the order it states them, and
/// NO annotation for a start carrying another form of content.
///
/// `policyRepairAssets$annotations` are "specific annotations or modifications to apply during
/// the policy repair process"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowRepairContent")`), so
/// they are what the build APPLIES to the definition it emits
/// ([`crate::state::built_policy_definition`]) — read off the content the same way the documents
/// it runs on are ([`source_documents`]).
fn repair_annotations(
    source: &AutomatedReasoningPolicyBuildWorkflowSource,
) -> &[AutomatedReasoningPolicyAnnotation] {
    match source.workflow_content.as_ref() {
        Some(AutomatedReasoningPolicyWorkflowTypeContent::policyRepairAssets(repair)) => {
            &repair.annotations
        }
        _ => &[],
    }
}

/// Whether the `workflowContent` form the `sourceContent` carries is the form the requested
/// `buildWorkflowType` is built from.
///
/// Four forms of `AutomatedReasoningPolicyWorkflowTypeContent` are each documented as the
/// content of ONE kind of build workflow — `documents` is "the list of documents to be
/// processed in a document ingestion workflow", `policyRepairAssets` "the assets and
/// instructions needed for a policy repair workflow", `generateFidelityReportContent` "the
/// content configuration for generating a fidelity report workflow" and
/// `iterativeRefinementContent` "content configuration to start an iterative policy
/// refinement workflow"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`) — so
/// a build of one of those kinds must carry exactly its own form: another kind's content, or
/// none at all, is content this build could not run on. A type the model names no form for
/// is built from the policy itself, so no form of content is wrong for it and this decides
/// nothing.
///
/// The `policyDefinition` beside it is NOT one of those forms: it is "an existing policy
/// definition that serves as the starting point for the build workflow"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowSource")`),
/// which any kind of build may start from, so it is weighed by neither side of this rule.
fn content_matches_workflow_type(
    workflow_type: &str,
    source: &AutomatedReasoningPolicyBuildWorkflowSource,
) -> bool {
    match workflow_content_form(workflow_type) {
        None => true,
        Some(required) => {
            source.workflow_content.as_ref().map(content_form) == Some(required)
        }
    }
}

/// The form of `workflowContent` a build workflow of type `workflow_type` is built from, as
/// the member documentation [`content_matches_workflow_type`] cites names the workflow kind
/// of each one; `None` for a type the model names no form for, which is built from the
/// policy itself rather than from content the request carries.
fn workflow_content_form(workflow_type: &str) -> Option<&'static str> {
    match workflow_type {
        "INGEST_CONTENT" => Some("documents"),
        "REFINE_POLICY" => Some("policyRepairAssets"),
        "GENERATE_FIDELITY_REPORT" => Some("generateFidelityReportContent"),
        "ITERATIVELY_REFINE_POLICY" => Some("iterativeRefinementContent"),
        _ => None,
    }
}

/// Which form of `workflowContent` a request carried, named as the model names that member.
fn content_form(content: &AutomatedReasoningPolicyWorkflowTypeContent) -> &'static str {
    match content {
        AutomatedReasoningPolicyWorkflowTypeContent::Documents(_) => "documents",
        AutomatedReasoningPolicyWorkflowTypeContent::policyRepairAssets(_) => "policyRepairAssets",
        AutomatedReasoningPolicyWorkflowTypeContent::generateFidelityReportContent(_) => {
            "generateFidelityReportContent"
        }
        AutomatedReasoningPolicyWorkflowTypeContent::iterativeRefinementContent(_) => {
            "iterativeRefinementContent"
        }
    }
}

/// The source documents a start's `sourceContent` carries, in the order it states them:
/// whichever document list its `workflowContent` names.
///
/// `AutomatedReasoningPolicyWorkflowTypeContent` carries documents under three of its four
/// members — `documents` (`@length(1, 1)`), the fidelity report content's own `documents` and
/// the iterative refinement content's `documents` — while `policyRepairAssets` carries
/// annotations instead, so a repair names no document
/// (`smithy_query(query="closure",operation="StartAutomatedReasoningPolicyBuildWorkflow")`).
fn source_documents(
    source: &AutomatedReasoningPolicyBuildWorkflowSource,
) -> Vec<&AutomatedReasoningPolicyBuildWorkflowDocument> {
    let Some(content) = source.workflow_content.as_ref() else {
        return Vec::new();
    };
    match content {
        AutomatedReasoningPolicyWorkflowTypeContent::Documents(documents)
        | AutomatedReasoningPolicyWorkflowTypeContent::generateFidelityReportContent(
            AutomatedReasoningPolicyGenerateFidelityReportContent::Documents(documents),
        ) => documents.iter().collect(),
        AutomatedReasoningPolicyWorkflowTypeContent::iterativeRefinementContent(content) => {
            content.documents.iter().collect()
        }
        AutomatedReasoningPolicyWorkflowTypeContent::policyRepairAssets(_) => Vec::new(),
    }
}

/// What this operation answers for a stored workflow, so the start and its idempotent
/// replay report ONE record the same way.
fn started_workflow(
    record: &crate::state::AutomatedReasoningPolicyBuildWorkflowRecord,
) -> StartAutomatedReasoningPolicyBuildWorkflowOutput {
    StartAutomatedReasoningPolicyBuildWorkflowOutput {
        policy_arn: record.policy_arn.clone(),
        build_workflow_id: record.id.clone(),
    }
}

/// The modelled 400 `ValidationException` this operation answers for a `sourceContent` that
/// is not content the requested `buildWorkflowType` can be built from
/// ([`source_builds_the_workflow`]), worded as Amazon Bedrock words that validation
/// ([`crate::state::BUILD_WORKFLOW_INVALID_CONTENT`]).
fn invalid_content() -> StartAutomatedReasoningPolicyBuildWorkflowError {
    StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::ValidationException(
        ValidationException {
            message: Some(crate::state::BUILD_WORKFLOW_INVALID_CONTENT.to_string()),
        },
    )
    .into()
}

/// The modelled 500 this operation answers when the engine carries no store for this
/// service — never a fresh engine, which would drop the workflow on return.
fn server_error() -> StartAutomatedReasoningPolicyBuildWorkflowError {
    StartAutomatedReasoningPolicyBuildWorkflowErrorModeled::InternalServerException(
        InternalServerException {
            message: Some(
                "automated reasoning policy state is not available on this engine".to_string(),
            ),
        },
    )
    .into()
}
