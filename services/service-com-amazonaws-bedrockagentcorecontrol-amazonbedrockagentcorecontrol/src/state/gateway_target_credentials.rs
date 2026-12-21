// SPDX-License-Identifier: CC0-1.0

//! The credential provider configuration a gateway target carries: what a
//! request that defines none leaves the target with, and which target
//! configurations have to be given one at all.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for
//! these exactly as it does for the target record they are about.

use super::*;

/// The credential a gateway target reports when the CREATE configured none: the
/// gateway's own IAM role.
///
/// `credentialProviderConfigurations` is optional on `CreateGatewayTarget` and
/// `@required` with at least one entry on every response that reports a target,
/// so the stored target carries this one rather than an empty list the wire
/// cannot render.
pub fn effective_credential_provider_configurations(
    requested: Option<Vec<CredentialProviderConfiguration>>,
) -> Vec<CredentialProviderConfiguration> {
    match requested {
        Some(configured) if !configured.is_empty() => configured,
        _ => vec![CredentialProviderConfiguration {
            credential_provider_type: CREDENTIAL_PROVIDER_GATEWAY_IAM_ROLE.to_string(),
            credential_provider: None,
        }],
    }
}

/// What a request DEFINED for `credentialProviderConfigurations`: the list it
/// carried, or `None` for a request that defined none.
///
/// A list with no entry defines nothing — the member's own `@length` is exactly
/// one entry (`smithy_query shape=CredentialProviderConfigurations`), so an
/// empty one never reaches a handler, and reading it as "defined" would store a
/// list the wire cannot render.
pub fn defined_credential_provider_configurations(
    requested: Option<Vec<CredentialProviderConfiguration>>,
) -> Option<Vec<CredentialProviderConfiguration>> {
    requested.filter(|configured| !configured.is_empty())
}

/// `CredentialProviderType` for the CALLER's OWN IAM credentials — the one value
/// of that enum that names a credential belonging to whoever called the gateway
/// rather than one the gateway holds
/// (`shared_types::CREDENTIAL_PROVIDER_TYPE_VALUES`).
pub const CREDENTIAL_PROVIDER_CALLER_IAM_CREDENTIALS: &str = "CALLER_IAM_CREDENTIALS";

/// `CredentialProviderType` for a key the target's own API is called with
/// (`shared_types::CREDENTIAL_PROVIDER_TYPE_VALUES`).
pub const CREDENTIAL_PROVIDER_API_KEY: &str = "API_KEY";

/// The credential provider types an API GATEWAY REST STAGE target admits, in the
/// order the refusal below enumerates them.
///
/// RECORDED: a write of such a target states that it "only supports" these two,
/// and both are what a stage can be reached as — the gateway's own role, which is
/// what signs an invoke of a method authorized by IAM, and an API key, which is
/// what a method requiring one is called with.
const API_GATEWAY_TARGET_PROVIDERS: &[&str] = &[
    CREDENTIAL_PROVIDER_API_KEY,
    CREDENTIAL_PROVIDER_GATEWAY_IAM_ROLE,
];

/// The path through the request to the `credentialProviderType` of the
/// configuration at `index`, as the `fieldList` of a refusal names it: a caller
/// is told WHICH entry of its own list failed, not only that one did.
fn credential_provider_type_member(index: usize) -> String {
    format!("credentialProviderConfigurations[{index}].credentialProviderType")
}

/// Why a configuration naming the caller's own IAM credentials is refused, in the
/// `fieldList` entry the refusal carries for it.
const CALLER_CREDENTIALS_NOT_OUTBOUND: &str =
    "names a credential of the caller rather than one the gateway authenticates to the \
     target endpoint with";

/// Why a configuration naming a type the target's own shape does not admit is
/// refused, in the `fieldList` entry the refusal carries for it.
const NOT_ADMITTED_BY_THE_TARGET: &str =
    "names a credential provider type this target configuration does not support";

/// The whole sentence a refusal of the caller's own IAM credentials states, naming
/// the submitted value and nothing else of the request.
fn caller_credentials_message(submitted: &str) -> String {
    format!(
        "Target credential provider validation failed: {submitted} is not a supported \
         outbound credential provider type."
    )
}

/// The whole sentence a refusal of an API GATEWAY REST STAGE target states: the set
/// that target shape supports, enumerated as [`API_GATEWAY_TARGET_PROVIDERS`] lists
/// it. Entirely fixed text — nothing of the request is echoed, because what the
/// caller has to act on is the set it may choose from.
fn api_gateway_providers_message() -> String {
    format!(
        "API Gateway target only supports {} credential provider types",
        enumerated(API_GATEWAY_TARGET_PROVIDERS)
    )
}

/// A set of values as a sentence enumerates it: comma-separated, with the last
/// joined by `and`.
fn enumerated(values: &[&str]) -> String {
    match values.split_last() {
        Some((last, &[])) => (*last).to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// The credential provider types a target configuration admits, for a shape whose
/// set this service knows, and `None` for one whose set it does not.
///
/// The set belongs to the target SHAPE: what a target can authenticate to its
/// endpoint with is decided by what that endpoint is. Only the API Gateway REST
/// stage target's set is known here — it is the one this service has a recorded
/// refusal enumerating — so every other shape is judged by the rule that holds for
/// all of them ([`outbound_credential_provider_refusal`]) and by nothing invented
/// for it.
fn admitted_credential_provider_types(
    configuration: &TargetConfiguration,
) -> Option<&'static [&'static str]> {
    match configuration {
        TargetConfiguration::Mcp(McpTargetConfiguration::apiGateway(_)) => {
            Some(API_GATEWAY_TARGET_PROVIDERS)
        }
        _ => None,
    }
}

/// The modelled validation error for a write that would give a gateway target a
/// credential provider it cannot authenticate to its endpoint with, and `None` for
/// every list it can.
///
/// A target's `credentialProviderConfigurations` "specify how the gateway
/// authenticates with the target endpoint"
/// (`smithy_query shape=CreateGatewayTargetRequest member=credentialProviderConfigurations`),
/// which is the OUTBOUND direction — the call the gateway itself makes — while the
/// credential a caller presents to the gateway is what the gateway's own
/// `authorizerType` reads. Two rules follow from that, both decided from the
/// submitted request alone:
///
/// * a target shape whose admitted set this service knows
///   ([`admitted_credential_provider_types`]) refuses every type outside it, in the
///   sentence that enumerates the set ([`api_gateway_providers_message`]): what a
///   target can present is decided by what its endpoint is;
/// * every target shape refuses the CALLER's own IAM credentials: the gateway holds
///   no credential of whoever called it, so a target configured to present one
///   would be invoked under a credential mode nothing grants. RECORDED, such a
///   create is refused where the configuration is submitted rather than stored, so
///   a caller never holds such a target at all.
///
/// The entries are walked IN ORDER and the first that fails is the refusal's
/// subject, so one request's refusal states one subject whatever a caller submits.
/// The judgement reads the submitted list and no stored state, which is why every
/// write of a target's credential configuration — the create and the update —
/// reaches it here rather than deciding it twice.
pub fn outbound_credential_provider_refusal(
    configuration: &TargetConfiguration,
    configurations: &[CredentialProviderConfiguration],
) -> Option<ValidationException> {
    let admitted = admitted_credential_provider_types(configuration);
    let (index, message, why) = configurations.iter().enumerate().find_map(
        |(index, configured)| {
            let configured_type = configured.credential_provider_type.as_str();
            if admitted.is_some_and(|admitted| !admitted.contains(&configured_type)) {
                return Some((
                    index,
                    api_gateway_providers_message(),
                    NOT_ADMITTED_BY_THE_TARGET,
                ));
            }
            (configured_type == CREDENTIAL_PROVIDER_CALLER_IAM_CREDENTIALS).then(|| {
                (
                    index,
                    caller_credentials_message(configured_type),
                    CALLER_CREDENTIALS_NOT_OUTBOUND,
                )
            })
        },
    )?;
    Some(ValidationException {
        message,
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: credential_provider_type_member(index),
            message: why.to_string(),
        }]),
    })
}

/// Whether a target configuration has to be given a credential provider
/// configuration of its own, so a request that defines none for it is refused
/// ([`member_not_defined`]) rather than left to carry the target's stored one
/// forward.
///
/// An MCP target is one the GATEWAY ITSELF calls: it invokes the API the
/// configuration describes — an OpenAPI schema, a Smithy model, a Lambda
/// function, an MCP server, an API Gateway stage, a connector — so it has to be
/// told what to authenticate to that API as, and this service's recorded
/// refusals show exactly that request turned down with the member's own
/// sentence.
///
/// The other two configuration shapes authenticate nothing of their own: an
/// HTTP target "forwards requests directly to an external HTTP endpoint" or
/// routes them to an AgentCore Runtime of this account, and an inference target
/// "routes requests to a large language model (LLM) provider" through the
/// connector or provider its own configuration names
/// (`smithy_query shape=HttpTargetConfiguration,InferenceTargetConfiguration`),
/// so a request that defines no credential provider for one of those is served
/// and the target keeps the configuration it already carries.
pub fn credential_provider_configurations_must_be_defined(
    configuration: &TargetConfiguration,
) -> bool {
    matches!(configuration, TargetConfiguration::Mcp(_))
}
