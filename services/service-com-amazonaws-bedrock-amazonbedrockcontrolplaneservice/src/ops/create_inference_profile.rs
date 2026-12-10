// SPDX-License-Identifier: CC0-1.0

//! @op CreateInferenceProfile
//!
//! Mints an APPLICATION inference profile and PERSISTS it in [`crate::state`]: the
//! `application-inference-profile/<id>` ARN for the signing region, the request's name,
//! description and tags, the foundation models the request's `modelSource` names, the
//! `ACTIVE` status and the creation instant. The ARN and the status the caller is told are
//! read back out of the stored record, so they are what `GetInferenceProfile` answers for.
//!
//! The profile's `models` is derived from `modelSource.copyFrom`, the only member that
//! union carries: the source is the ARN of a foundation model or of a system-defined
//! inference profile, and the profile routes to the same models that source does — the one
//! foundation model a `foundation-model` source names, and the WHOLE set a system-defined
//! cross-region profile fans its requests out to ([`routed_models`]).
//!
//! A source outside the member's own modelled form names no model at all, and is refused
//! with the modelled `ValidationException` before anything is minted
//! ([`refused_model_source`]): `copyFrom` is a member of a UNION, whose member schema
//! carries its name and type without the `@length` and `@pattern` its target shape
//! declares, so the boundary walk cannot hold a value submitted there to them and this
//! handler does. A source whose FORM the model admits but that names no model this service
//! holds is a missing resource instead — the modelled `ResourceNotFoundException` (404,
//! [`MODEL_SOURCE_NOT_FOUND`]) — because a profile tracks the metrics and costs of a model
//! and there would be none to track.
//!
//! A replay of the same `clientRequestToken` answers with the profile that token already
//! minted (`@idempotencyToken`). A name is NOT unique: unlike `promptRouterName`, the
//! model documents `inferenceProfileName` as "a name for the inference profile" with no
//! uniqueness clause, so a second create of one profile name mints a second profile.
//!
//! A created profile is also an identifier the INFERENCE plane invokes through — `Converse`
//! and `InvokeModel` take a profile's ARN as their `modelId` — so the model this profile
//! routes to is published into that plane's own registry before the caller is told the
//! profile exists ([`crate::state::publish_inference_profile_to_inference`]).
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateInferenceProfile`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Creates an application inference profile to track metrics and costs when invoking a
//! model. To create an application inference profile for a foundation model in one region,
//! specify the ARN of the model in that region. To create an application inference profile
//! for a foundation model across multiple regions, specify the ARN of the system-defined
//! inference profile that contains the regions that you want to route requests to. For more
//! information, see Increase throughput and resilience with cross-region inference in
//! Amazon Bedrock. in the Amazon Bedrock User Guide.
//!
//! ## Input
//!
//! * `clientRequestToken` (IdempotencyToken, len 1..256, pattern
//!   ^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$, @idempotencyToken) — A unique,
//!   case-sensitive identifier to ensure that the API request completes no more than one
//!   time. If this token matches a previous request, Amazon Bedrock ignores the request, but
//!   does not return an error. For more information, see Ensuring idempotency.
//! * `description` (InferenceProfileDescription, len 1..200, pattern ^([0-9a-zA-Z:.][
//!   _-]?)+$) — A description for the inference profile.
//! * `inferenceProfileName` (InferenceProfileName, len 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$)
//!   **required** — A name for the inference profile.
//! * `modelSource` (InferenceProfileModelSource) **required** — The foundation model or
//!   system-defined inference profile that the inference profile will track metrics and costs
//!   for.
//! * `tags` (TagList, len 0..200) — An array of objects, each of which contains a tag and its
//!   value. For more information, see Tagging resources in the Amazon Bedrock User Guide.
//!
//! ## Output
//!
//! * `inferenceProfileArn` (InferenceProfileArn, len 1..2048, pattern
//!   ^arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:(|[0-9a-z-]{0,20}):(|[0-9]{12}):(inference-profile|application-inference-prof
//!   …) **required** — The ARN of the inference profile that you created.
//! * `status` (InferenceProfileStatus, one of: ACTIVE) — The status of the inference profile.
//!   ACTIVE means that the inference profile is ready to be used.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `ConflictException` (HTTP 400) — Error occurred because of a conflict while performing
//!   an operation.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ServiceQuotaExceededException` (HTTP 400) — The number of requests exceeds the service
//!   quota. Resubmit your request later.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `TooManyTagsException` (HTTP 400) — The request contains more tags than can be
//!   associated with a resource (50 tags per resource). The maximum number of tags includes
//!   both existing tags and those included in your current request.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

use smithy_server_runtime::{Violation, ViolationKind};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateInferenceProfileError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateInferenceProfileError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#CreateInferenceProfile")]
#[derive(Debug)]
pub enum CreateInferenceProfileErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    TooManyTagsException(TooManyTagsException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_inference_profile::CreateInferenceProfileError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateInferenceProfileError = crate::scaffolded::Scaffolded<CreateInferenceProfileErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateInferenceProfileErrorModeled> for CreateInferenceProfileError {
    fn from(modeled: CreateInferenceProfileErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateInferenceProfile` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateInferenceProfile<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateInferenceProfile<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateInferenceProfile<Eng>
{
    type Input = CreateInferenceProfileInput;
    type Output = CreateInferenceProfileOutput;
    type Error = CreateInferenceProfileError;

    const NAME: &'static str = "CreateInferenceProfile";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_INFERENCE_PROFILE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_INFERENCE_PROFILE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 201u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(CreateInferenceProfileErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(
                        "inference profile state is not available on this engine".to_string(),
                    ),
                },
            )
            .into());
        };
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        // The model source's OWN modelled form, held to here because the boundary walk
        // cannot reach it: a value outside `copyFrom`'s `@length` or `@pattern` names no
        // model for the profile to route to, so the create is refused — in the clause the
        // walk would have refused it with — and nothing is minted or published.
        if let Some(message) = refused_model_source(&input.model_source) {
            return Err(CreateInferenceProfileErrorModeled::ValidationException(
                ValidationException {
                    message: Some(message),
                },
            )
            .into());
        }

        let tag_count = input.tags.as_ref().map_or(0, Vec::len);
        if tag_count > crate::state::MAX_TAGS_PER_RESOURCE {
            return Err(CreateInferenceProfileErrorModeled::TooManyTagsException(
                TooManyTagsException {
                    message: Some(crate::state::too_many_tags_message()),
                    resource_name: None,
                },
            )
            .into());
        }

        let mut store = state.lock();

        // `@idempotencyToken`: a replay answers with what the first request minted.
        if let Some(minted) = input
            .client_request_token
            .as_ref()
            .and_then(|token| {
                store
                    .inference_profile_create_tokens
                    .get(&(region.clone(), token.clone()))
            })
            .cloned()
        {
            if let Some(existing) = store.inference_profiles.get(&minted) {
                return Ok(CreateInferenceProfileOutput {
                    inference_profile_arn: existing.arn.clone(),
                    status: Some(existing.status.to_string()),
                });
            }
        }

        // The account's inference profile quota. Enforcing it here is also what bounds
        // this part of the store: without a server-side cap a caller could grow it with
        // nothing but fresh creates.
        if store.inference_profiles.len() >= crate::state::MAX_INFERENCE_PROFILES_PER_ACCOUNT {
            return Err(
                CreateInferenceProfileErrorModeled::ServiceQuotaExceededException(
                    ServiceQuotaExceededException {
                        message: Some(format!(
                            "this account already holds the maximum of {} inference profiles; \
                             delete one or request a quota increase",
                            crate::state::MAX_INFERENCE_PROFILES_PER_ACCOUNT
                        )),
                    },
                )
                .into(),
            );
        }

        // The models the profile routes to, which is also the question WHETHER its source
        // names anything at all: a `copyFrom` naming no model this service holds is a missing
        // resource rather than a bad request, so the create is refused 404 and nothing is
        // minted, published or left behind ([`routed_models`]).
        let Some(models) = routed_models(&input.model_source, &region) else {
            return Err(
                CreateInferenceProfileErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(MODEL_SOURCE_NOT_FOUND.to_string()),
                    },
                )
                .into(),
            );
        };
        let id = store.mint_inference_profile_id(now);
        let arn = crate::state::application_inference_profile_arn(&region, &id);
        let InferenceProfileModelSource::copyFrom(source_arn) = &input.model_source;
        let record = crate::state::InferenceProfileRecord {
            arn: arn.clone(),
            id,
            name: input.inference_profile_name,
            description: input.description,
            region: region.clone(),
            models,
            source_arn: source_arn.clone(),
            tags: input.tags.unwrap_or_default(),
            status: crate::state::INFERENCE_PROFILE_ACTIVE,
            profile_type: crate::state::INFERENCE_PROFILE_TYPE_APPLICATION,
            created_at: now,
            updated_at: now,
        };

        if let Some(token) = input.client_request_token {
            store
                .inference_profile_create_tokens
                .insert((region, token), arn.clone());
        }
        store.inference_profiles.insert(arn.clone(), record);

        // Read the response back out of the STORED record, so what the caller is told is
        // exactly what a later GetInferenceProfile will find.
        let Some(stored) = store.inference_profiles.get(&arn) else {
            return Err(CreateInferenceProfileErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some("the inference profile could not be stored".to_string()),
                },
            )
            .into());
        };
        let answered = CreateInferenceProfileOutput {
            inference_profile_arn: stored.arn.clone(),
            status: Some(stored.status.to_string()),
        };
        // A profile that exists on this plane is a `modelId` the inference plane invokes
        // through, so the model it routes to is published there before the caller is told
        // the profile was created — with this service's store released, so two services'
        // stores are never locked at once.
        let published = stored.clone();
        drop(store);
        crate::state::publish_inference_profile_to_inference(&*self.engine, &published);
        Ok(answered)
    }
}

/// The foundation models a profile created from `source` routes to, or `None` when that
/// source names no model this service holds.
///
/// `InferenceProfileModelSource` carries one member, `copyFrom`, "the ARN of the model or
/// system-defined inference profile that is the source for the inference profile"
/// (`smithy_query(query="shape",shape="InferenceProfileModelSource")`), and its pattern
/// admits a `foundation-model/<id>` or an `inference-profile/<id>` ARN. A profile created
/// from a source routes to the MODELS THAT SOURCE ROUTES TO, which is one list per form of
/// source:
///
/// * a `foundation-model/<modelId>` source names one model in one region, so the profile
///   reports that one model — as a `FoundationModelArn`
///   (`…:bedrock:<region>::foundation-model/<modelId>`,
///   [`crate::state::foundation_model_arn`]) rather than the submitted spelling, whose
///   region and account fields the source's own pattern admits empty; the region is the one
///   the source ARN carries, falling back to the region the request addresses when the
///   source carries none;
/// * an `inference-profile/<id>` source names a system-defined cross-region profile, which
///   fans a request out to every region of its geography that holds a copy of its model and
///   reports one model per region it routes to — so a profile copied from it reports that
///   SAME set, read off that profile's own report
///   ([`crate::state::published_inference_profile`], which is what `GetInferenceProfile`
///   answers a published profile from), not merely the copy in one region of it. The two
///   therefore cannot disagree about where the profile's traffic can go.
///
/// `None` is the source naming NOTHING: an `inference-profile` ARN no profile this service
/// publishes answers to, and a `foundation-model` ARN whose id this service does not
/// recognise at all ([`names_a_model`]). It is what the create reports as a missing
/// resource, because a profile tracks the metrics and costs of a model, and there is no
/// model to track.
fn routed_models(
    source: &InferenceProfileModelSource,
    region: &str,
) -> Option<Vec<InferenceProfileModel>> {
    let InferenceProfileModelSource::copyFrom(source_arn) = source;
    let parsed = ::service_common::arn::parse_of(source_arn, crate::state::ARN_NAMESPACE)?;
    let source_region = if parsed.region.is_empty() {
        region
    } else {
        parsed.region
    };
    let (resource_type, id) = parsed.resource.split_once('/')?;
    if resource_type == SYSTEM_DEFINED_PROFILE_RESOURCE_TYPE {
        let published = crate::state::published_inference_profile(id, source_region)?;
        // `InferenceProfileModels` is `@length(min: 1, …)`, so an empty set is no list a
        // profile could report; a published profile reports one model per region it routes
        // to, so it carries at least one.
        return (!published.models.is_empty()).then_some(published.models);
    }
    names_a_model(id).then(|| {
        vec![InferenceProfileModel {
            model_arn: Some(crate::state::foundation_model_arn(source_region, id)),
        }]
    })
}

/// Whether `model_id` names a base model this service RECOGNISES: one it offers
/// ([`crate::state::published_row`]) or one it offers no longer
/// ([`crate::state::is_past_end_of_life`]).
///
/// The same three-answer reading the catalogue gives a base model id
/// (`crate::state::FoundationModelCatalog::resolve_base_model`): an id naming a model that
/// is offered under nothing still NAMES a model, and only an id naming none at all is a
/// missing resource. Which is why a profile may be created over a model past its end of
/// life — the published routing resources over such a model outlive its offering — while an
/// id no record of this service answers to has nothing for the profile to track.
///
/// A `:`-qualified spelling of a recognised id names a variant of that same model, so it is
/// read at a `:` boundary down to the id its unqualified prefix names — the same reading the
/// catalogue gives a base model id written into a resource ARN — and one model id is never
/// read as the prefix of another.
fn names_a_model(model_id: &str) -> bool {
    let mut candidate = model_id;
    loop {
        if crate::state::published_row(candidate).is_some()
            || crate::state::is_past_end_of_life(candidate)
        {
            return true;
        }
        let Some((base, _)) = candidate.rsplit_once(':') else {
            return false;
        };
        candidate = base;
    }
}

/// What this service answers for a `modelSource.copyFrom` that names no model it holds.
///
/// RECORDED behaviour: Amazon Bedrock refuses such a create with the modelled
/// `ResourceNotFoundException` (HTTP 404) and this sentence, which interpolates no part of
/// the request — neither the source ARN nor the model id inside it.
const MODEL_SOURCE_NOT_FOUND: &str = "Model not found.";

/// What this service answers for a `modelSource` whose `copyFrom` is outside the form the
/// model declares for it, or `None` for one the model admits.
///
/// `copyFrom` targets `InferenceProfileModelSourceArn`
/// (`smithy_query(query="shape",shape="InferenceProfileModelSource")`), whose `@length` and
/// `@pattern` are stated below. Those constraints are the MODEL's, and they are applied
/// here because the framework's boundary walk cannot reach them: a UNION member's schema
/// carries that member's name and type without its target shape's constraint traits, so a
/// value submitted inside a union travels past the walk whatever it holds. The refusal is
/// therefore the one that walk would have produced — the same clause, at the same member
/// path, in the same envelope every constraint refusal of this service is stated in
/// ([`crate::service::validation::envelope`]) — rather than a second wording for one class
/// of failure.
///
/// The bound is reported ahead of the expression, as the walk reports the two for a leaf
/// it does reach, and the clause's value is the echo every clause of this service is held
/// to while the checks themselves are made against the value the caller sent. The
/// expression is a MODEL CONSTANT, never built from a request, and the value is held to it
/// by the one shared reading of a modelled `@pattern`
/// (`service_common::unapplied_patterns`), so one request buys one bounded match.
fn refused_model_source(source: &InferenceProfileModelSource) -> Option<String> {
    let InferenceProfileModelSource::copyFrom(submitted) = source;
    let path = ::aws_smithy_schema_server::constraints::path::join(&[
        ::aws_smithy_schema_server::constraints::path::member(MODEL_SOURCE_MEMBER),
        ::aws_smithy_schema_server::constraints::path::member(COPY_FROM_MEMBER),
    ]);
    let echo = ::service_common::validation::quoted_echo(submitted).into_owned();
    let mut violations: Vec<Violation> = Vec::new();
    // A `@length` on a string member bounds its CHARACTER count, which is what the walk
    // measures a string leaf by.
    let length = i64::try_from(submitted.chars().count()).unwrap_or(i64::MAX);
    if length < MODEL_SOURCE_ARN_MIN_LENGTH {
        violations.push(Violation {
            path: path.clone(),
            kind: ViolationKind::MinLength(MODEL_SOURCE_ARN_MIN_LENGTH),
            value: Some(echo.clone()),
            sensitive: false,
        });
    } else if length > MODEL_SOURCE_ARN_MAX_LENGTH {
        violations.push(Violation {
            path: path.clone(),
            kind: ViolationKind::MaxLength(MODEL_SOURCE_ARN_MAX_LENGTH),
            value: Some(echo.clone()),
            sensitive: false,
        });
    }
    if !::service_common::unapplied_patterns::modelled_pattern_admits(
        MODEL_SOURCE_ARN_PATTERN,
        submitted,
    ) {
        violations.push(Violation {
            path,
            kind: ViolationKind::Pattern(MODEL_SOURCE_ARN_PATTERN.to_string()),
            value: Some(echo),
            sensitive: false,
        });
    }
    crate::service::validation::envelope(&violations, &::std::collections::HashMap::new())
}

/// The member the model source is submitted in, and the member of that union the source ARN
/// is carried in: the two steps of the path a clause about the source states it at
/// (`modelSource.copyFrom`).
const MODEL_SOURCE_MEMBER: &str = "modelSource";
const COPY_FROM_MEMBER: &str = "copyFrom";

/// The form `InferenceProfileModelSourceArn` admits: the `@length` bounds and the
/// expression the model declares for it
/// (`smithy_query(query="shape",shape="InferenceProfileModelSourceArn")`).
const MODEL_SOURCE_ARN_MIN_LENGTH: i64 = 1;
const MODEL_SOURCE_ARN_MAX_LENGTH: i64 = 2048;
const MODEL_SOURCE_ARN_PATTERN: &str = "^arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:(|[0-9a-z-]{0,20}):(|[0-9]{12}):(inference-profile|foundation-model)/[a-zA-Z0-9-:.]+$";

/// The ARN resource type a system-defined inference profile carries, as `copyFrom`'s
/// pattern spells it beside `foundation-model`
/// (`smithy_query(query="shape",shape="InferenceProfileModelSource")`) — the one the state
/// module states for every surface that reads it.
const SYSTEM_DEFINED_PROFILE_RESOURCE_TYPE: &str = crate::state::INFERENCE_PROFILE_RESOURCE_TYPE;
