// SPDX-License-Identifier: CC0-1.0

//! @op CreateHarness
//!
//! Mints a harness and PERSISTS it in [`crate::state`]: the agent-loop configuration the
//! caller supplied, the AgentCore Runtime environment the service manages for it, and the
//! `CREATING` -> `READY` transition the clock owes it. Every later read of the harness
//! ([`crate::ops::get_harness`]) comes from that record.
//!
//! HAND-AUTHORED, not generated: the scaffold's op-stub generator declined this operation
//! ("shape missing from model: smithy.api#Unit", see `src/ops/SKIPPED_STUBS.md`), so it
//! was not in the service's `operations(..)` allow-list at all — and a route the model
//! binds but the service does not wire is not claimed by any service, which the router
//! answers `404 UnknownService` in its own envelope. Its shapes live in
//! `types/harness_types.rs`.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateHarness::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. Only the `handle` body is this file's.
//!
//! Every modelled input constraint — `harnessName`'s `@pattern`, `executionRoleArn`'s,
//! `clientToken`'s `@length` — is enforced by that walk BEFORE `handle` runs, and refused
//! with HTTP 400 `ValidationException`. Reaching `handle` means the input satisfies all of
//! them.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`] and read and write it through the guard it
//! hands back. `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata
//! only — the engine is NOT reached through `ctx`.
//!
//! ---
//!
//! # Modeled contract for `CreateHarness`
//!
//! From this service's Smithy model
//! (`smithy_query(query="operation",operation="CreateHarness",model_path="services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`).
//!
//! Operation to create a harness. `POST /harnesses`, success status 201.
//!
//! ## Input
//!
//! * `harnessName` (HarnessName, pattern ^[a-zA-Z][a-zA-Z0-9_]{0,39}$) **required** — The
//!   name of the harness.
//! * `executionRoleArn` (RoleArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$) **required** — The role the harness
//!   assumes when running.
//! * `clientToken` (ClientToken, len 33..256, @idempotencyToken) — ensures the request
//!   completes no more than one time.
//! * `environment` (HarnessEnvironmentProviderRequest) — the compute environment, including
//!   network and lifecycle settings.
//! * `environmentArtifact` (HarnessEnvironmentArtifact) — a custom container image.
//! * `environmentVariables` (EnvironmentVariablesMap, len 0..50, @sensitive)
//! * `authorizerConfiguration` (AuthorizerConfiguration)
//! * `model` (HarnessModelConfiguration) — the model provider the agent loop calls.
//! * `systemPrompt` (HarnessSystemPrompt), `tools` (HarnessTools), `skills` (HarnessSkills),
//!   `allowedTools` (HarnessAllowedTools), `hooks` (HarnessHooks, max 20, @uniqueItems)
//! * `memory` (HarnessMemoryConfiguration), `truncation` (HarnessTruncationConfiguration)
//! * `maxIterations`, `maxTokens`, `timeoutSeconds` (Integer)
//! * `tags` (TagsMap, len 0..50)
//!
//! ## Output
//!
//! * `harness` (Harness) **required** — the harness that was created.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — the request is denied per access permissions.
//! * `ConflictException` (HTTP 409) — the request conflicts with the resource's state.
//! * `InternalServerException` (HTTP 500) — an unexpected error during processing.
//! * `ServiceQuotaExceededException` (HTTP 402) — a service quota was exceeded.
//! * `ThrottlingException` (HTTP 429) — the number of requests exceeds the limit.
//! * `ValidationException` (HTTP 400) — the input fails to satisfy the service's
//!   constraints.

#[allow(unused_imports)]
use super::types::*;
// The harness shapes the scaffold's generator declined; see `crate::ops::types_local`.
#[allow(unused_imports)]
use super::types_local::harness_types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateHarnessError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json");

/// The operation's MODELED errors. `#[operation_error]` accepts only variants the
/// model declares for this operation.
#[smithy_macros::operation_error("com.amazonaws.bedrockagentcorecontrol#CreateHarness")]
#[derive(Debug)]
pub enum CreateHarnessErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_harness::CreateHarnessError`).
pub type CreateHarnessError = crate::scaffolded::Scaffolded<CreateHarnessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<CreateHarnessErrorModeled> for CreateHarnessError {
    fn from(modeled: CreateHarnessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateHarness` operation.
pub struct CreateHarness<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateHarness<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateHarness<Eng>
{
    type Input = CreateHarnessInput;
    type Output = CreateHarnessOutput;
    type Error = CreateHarnessError;

    const NAME: &'static str = "CreateHarness";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types_local::harness_types::CREATE_HARNESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types_local::harness_types::CREATE_HARNESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 201u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // One harness holds one hook per name: the name is what a decision this harness's
        // hooks apply is reported under, so a list that repeats one is refused — before
        // anything is resolved or minted — rather than persisted with the hook behind a
        // reported decision left undecidable.
        if let Some(repeated) = input
            .hooks
            .as_deref()
            .and_then(crate::state::repeated_harness_hook_name)
        {
            return Err(CreateHarnessErrorModeled::ValidationException(
                crate::state::harness_hook_name_repeated(repeated),
            )
            .into());
        }
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateHarnessErrorModeled::InternalServerException(InternalServerException {
                message: Some("the harness store is unavailable".to_string()),
            })
        })?;
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        // A replayed request carrying the same `clientToken` answers with the harness that
        // token first produced, rather than minting a second one, and nothing is resolved
        // for it again. Decided under its own guard, which is DROPPED before the
        // cross-service call below: a lock is not held across an await.
        let replayed = {
            let store = state.lock();
            store
                .replayed_harness_result(Self::NAME, input.client_token.as_deref())
                .and_then(|harness_id| {
                    store.harnesses.get(&harness_id).map(|record| CreateHarnessOutput {
                        harness: record.harness(now),
                    })
                })
        };
        if let Some(output) = replayed {
            return Ok(output);
        }

        // The harness, and the AgentCore Runtime the service provisions for it, RUN AS the
        // execution role the caller hands over, and handing a role to a service is the IAM
        // action `iam:PassRole` on that role: a caller whose own documents do not allow the pass
        // may not create the harness at all, so the grant is decided before anything is
        // resolved or written (`crate::service::dependent_grants`).
        if let Some(refused) = crate::service::dependent_grants::pass_role_denied(
            &*self.engine,
            ctx,
            &input.execution_role_arn,
        ) {
            return Err(CreateHarnessErrorModeled::AccessDeniedException(refused).into());
        }

        // A harness AUTHENTICATES its inbound callers against the identity provider its
        // `authorizerConfiguration` names, so the provider's discovery document is resolved
        // before anything is written: a `discoveryUrl` whose provider publishes no document
        // there names nothing that could validate an inbound token, so the request is the
        // operation's modelled validation error and no harness is stored. The resolution opens
        // NO socket and makes no outbound connection: the document is asked for over the
        // emulator's own in-process transport, only at an address this emulator itself
        // answers, and bounded by the span one in-process call is given
        // (`crate::state::unfetchable_in_process_discovery_document`).
        if let Some(refusal) = crate::state::unfetchable_in_process_discovery_document(
            ctx,
            crate::state::AUTHORIZER_CONFIGURATION_MEMBER,
            input.authorizer_configuration.as_ref(),
        )
        .await
        {
            return Err(CreateHarnessErrorModeled::ValidationException(refusal).into());
        }

        let mut store = state.lock();

        // Read again under the guard that WRITES: the guard above was dropped for the call
        // in between, so two requests carrying one token could both have got past it, and
        // only this read is serialized with the insert.
        if let Some(harness_id) = store.replayed_harness_result(Self::NAME, input.client_token.as_deref())
        {
            if let Some(record) = store.harnesses.get(&harness_id) {
                return Ok(CreateHarnessOutput {
                    harness: record.harness(now),
                });
            }
        }

        // One harness per name, so a repeated name is a conflict, not a second harness that
        // later reads cannot tell apart. The refusal is the harness family's own fixed
        // sentence and quotes neither the name the request carried nor the harness already
        // holding it (`crate::state::harness_name_conflict`).
        if store.harness_names.contains_key(&input.harness_name) {
            return Err(CreateHarnessErrorModeled::ConflictException(
                crate::state::harness_name_conflict(),
            )
            .into());
        }

        // The store this request would grow is bounded, so a caller looping on create meets
        // the modelled quota instead of this process's memory limit.
        if store.harnesses.len() >= crate::state::MAX_HARNESSES {
            return Err(CreateHarnessErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: Some(format!(
                        "this account already holds the maximum of {} harnesses",
                        crate::state::MAX_HARNESSES
                    )),
                },
            )
            .into());
        }

        // A harness RUNS ON an AgentCore Runtime the service provisions for it, so this
        // create needs room in the runtime store as well. Checked before anything at all is
        // written, so a create refused for it leaves neither a memory nor a runtime behind.
        if store.agent_runtimes.len() >= crate::state::MAX_AGENT_RUNTIMES {
            return Err(CreateHarnessErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: Some(format!(
                        "this account already holds the maximum of {} agent runtimes",
                        crate::state::MAX_AGENT_RUNTIMES
                    )),
                },
            )
            .into());
        }

        let harness_id = store.mint_harness_id(&input.harness_name, now);
        let harness_arn = crate::state::harness_arn(&region, &harness_id);
        // The AgentCore Runtime this harness will RUN ON, named 1:1 with the harness: the
        // environment the harness reports for it, and the id that runtime is registered
        // under below. Resolved before anything is written, so a harness is never half
        // created: an id this account somehow already holds a runtime under would leave the
        // harness advertising a runtime that is not its own, which is this service failing
        // rather than a request to refuse.
        let environment = crate::state::harness_runtime_environment(
            &region,
            &harness_id,
            &input.harness_name,
            input.environment,
        );
        if store
            .agent_runtimes
            .contains_key(&environment.agent_runtime_id)
        {
            return Err(CreateHarnessErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(format!(
                        "the agent runtime {} this harness would run on is already held by \
                         another resource",
                        environment.agent_runtime_id
                    )),
                },
            )
            .into());
        }
        // The memory the harness runs with: the caller's configuration, or the managed one
        // the service applies to a harness that names none. A managed configuration is
        // BACKED here — the service creates the memory resource it says it manages — so the
        // ARN the harness reports is one `GetMemory` resolves, and `DeleteHarness` has
        // something real to delete or disassociate.
        let requested_memory = crate::state::effective_harness_memory(input.memory);
        let managed = crate::state::requested_managed_memory(&requested_memory).cloned();
        let (managed_memory_id, memory) = match managed {
            Some(requested) => {
                // The memory store this would grow is bounded, so a caller looping on create
                // meets the modelled quota instead of this process's memory limit.
                let Some((memory_id, configuration)) = store.create_harness_managed_memory(
                    &region,
                    &harness_arn,
                    &input.harness_name,
                    &requested,
                    now,
                ) else {
                    return Err(CreateHarnessErrorModeled::ServiceQuotaExceededException(
                        ServiceQuotaExceededException {
                            message: Some(crate::state::memory_quota_met()),
                        },
                    )
                    .into());
                };
                (
                    Some(memory_id),
                    HarnessMemoryConfiguration::managedMemoryConfiguration(configuration),
                )
            }
            None => (None, requested_memory),
        };
        let mut record = crate::state::HarnessRecord {
            harness_arn,
            harness_name: input.harness_name.clone(),
            created_at: now,
            updated_at: now,
            version: crate::state::FIRST_HARNESS_VERSION,
            // A new harness is created, not ready: the transition to READY is owed by the
            // clock, not by this call. `HarnessStatus` declares the same members
            // `AgentRuntimeStatus` does, so the two resources share these constants.
            transient_status: crate::state::STATUS_CREATING.to_string(),
            settled_status: crate::state::STATUS_READY.to_string(),
            settles_at: now + crate::state::HARNESS_SETTLE_DELAY,
            execution_role_arn: input.execution_role_arn,
            // Optional on the request and `@required` on the resource: a harness created
            // without a model is stored with the one the service RESOLVES for it — a
            // Bedrock model configuration naming a model the published Bedrock catalog
            // really offers in this Region — rather than with a configuration naming no
            // provider at all. A model the request DID configure is completed with the
            // defaults the service applies inside it.
            model: Some(crate::state::created_model_configuration(
                input.model,
                &region,
            )),
            // Each of these is `@required` on the response and optional on the request, so
            // a harness configured without them reports the empty list the caller asked
            // for rather than omitting a member the wire requires — except
            // `systemPrompt` and `allowedTools`, for which the service applies a default of
            // its own.
            system_prompt: crate::state::effective_system_prompt(input.system_prompt),
            tools: input.tools.unwrap_or_default(),
            skills: input.skills.unwrap_or_default(),
            allowed_tools: crate::state::effective_allowed_tools(input.allowed_tools),
            truncation: crate::state::effective_truncation_configuration(input.truncation),
            environment,
            environment_artifact: input.environment_artifact,
            environment_variables: crate::state::sorted_map(input.environment_variables),
            authorizer_configuration: input.authorizer_configuration,
            memory: Some(memory),
            managed_memory_id: managed_memory_id.clone(),
            hooks: input.hooks.unwrap_or_default(),
            max_iterations: crate::state::effective_max_iterations(input.max_iterations),
            max_tokens: input.max_tokens,
            timeout_seconds: crate::state::effective_timeout_seconds(input.timeout_seconds),
            tags: crate::state::sorted_map(input.tags),
            harness_id: harness_id.clone(),
            // A harness is created with no endpoints: only
            // `CreateHarnessEndpoint` adds one.
            endpoints: ::std::collections::BTreeMap::new(),
            // Filled by the publish below, which is what makes the version this
            // create publishes readable at its own number once a later update has
            // moved the harness on.
            versions: ::std::collections::BTreeMap::new(),
        };
        // This create PUBLISHES the harness's first version, so the configuration
        // it just stored is kept as that version.
        record.publish_version();
        // The runtime the harness ADVERTISES is backed here: the service provisions the
        // AgentCore Runtime the harness runs on under exactly the id, name and ARN the
        // harness's own environment reports, so a client that follows that reference
        // resolves the runtime rather than a 404
        // (`crate::state::create_harness_managed_runtime`). It settles when the harness
        // does — the harness is ready only once the runtime it runs on is. Both ways it can
        // decline — the runtime ceiling and an id already taken — were settled above under
        // this same guard, so a refusal here is this service failing rather than anything
        // the request asked for.
        if !store.create_harness_managed_runtime(&region, &record, now) {
            return Err(CreateHarnessErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(format!(
                        "the agent runtime {} this harness runs on could not be registered",
                        record.environment.agent_runtime_id
                    )),
                },
            )
            .into());
        }
        let output = CreateHarnessOutput {
            harness: record.harness(now),
        };

        store
            .harness_names
            .insert(input.harness_name, harness_id.clone());
        store.remember_harness_client_token(Self::NAME, input.client_token, &harness_id);
        store.harnesses.insert(harness_id, record);
        // The memory container now exists, so the AgentCore DATA plane — which writes the
        // events and records INSIDE it and creates no container of its own — can resolve
        // the id this call minted. Taken AFTER this service's own store, the one lock order
        // every reader of the inventory keeps.
        drop(store);
        if let Some(memory_id) = managed_memory_id {
            if let Some(inventory) = crate::state::resource_inventory(&*self.engine) {
                inventory.lock().register_memory(&memory_id);
            }
        }

        Ok(output)
    }
}
