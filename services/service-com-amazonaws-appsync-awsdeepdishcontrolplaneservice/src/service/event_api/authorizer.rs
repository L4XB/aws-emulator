// SPDX-License-Identifier: CC0-1.0

//! The `AWS_LAMBDA` authorization provider of an EVENT API: the decision a client's own
//! function takes about each call of this plane.
//!
//! An Event API sets its providers up in `EventConfig$authProviders`, each an `AuthProvider`
//! whose `AWS_LAMBDA` entry carries a `LambdaAuthorizerConfig` — "specifies how to authorize
//! AppSync API access when using the `AWS_LAMBDA` authorizer mode", whose `authorizerUri` is
//! "the Amazon Resource Name (ARN) of the Lambda function to be called for authorization"
//! (`smithy_query(query="shape", shape="AuthProvider,LambdaAuthorizerConfig")`). So for a call
//! whose authorization modes include that provider, the function is INVOKED and what it
//! returned decides the call:
//!
//! * `isAuthorized` — a call the authorizer did not authorize reaches nothing of the API and is
//!   answered this plane's unauthorized refusal;
//! * the context it published for the API's own code — what a channel namespace's handler then
//!   reads as `ctx.identity` ([`HANDLER_CONTEXT_MEMBER`]);
//! * `ttlOverride` — how long THIS decision may be reused, which the function states for
//!   itself over the configured `authorizerResultTtlInSeconds`
//!   ([`crate::state::lambda_authorizer_cache`]).
//!
//! Each CALL is decided on its own: a connection, a subscribe and a publish are three
//! invocations, and the event names which of them is being authorized
//! ([`operation_name`]), so a client's authorizer can admit one and refuse another. That
//! is also why a held decision is held per operation and not per API: reusing one call's
//! decision for another would make the per-operation decision unobservable.
//!
//! The EVENT mirrors the call: the token it presented, the fields it carried
//! ([`REQUEST_HEADERS_MEMBER`]) and a `requestContext` naming the API and account it was made
//! on, the operation being authorized, and — for the two calls that address one — the channel
//! namespace and the channel path it addresses.
//!
//! `identityValidationExpression` is "a regular expression for validation of tokens before the
//! Lambda function is called", so a token it does not match is refused HERE, with no invocation
//! made for it.
//!
//! # Whether AppSync may invoke the function at all
//!
//! AppSync invokes an authorizer as its OWN SERVICE PRINCIPAL ([`APPSYNC_SERVICE_PRINCIPAL`])
//! rather than as the caller — nothing of the caller's credentials reaches the invocation — so
//! what admits it is the function's own RESOURCE-BASED policy: the document AWS Lambda's
//! `AddPermission` writes and `GetPolicy` reports, evaluated for that principal on
//! [`lambda::INVOKE_FUNCTION_ACTION`] over the function. A function whose policy grants that
//! principal nothing — and one carrying no policy at all — is a function AppSync cannot
//! invoke, so NO DECISION is taken for the call and it is refused as a call whose authorizer
//! could not be asked ([`Decided::Undecided`]) rather than as one the authorizer judged.
//!
//! The policy is read from AWS Lambda itself ([`lambda::resource_policy`]), so a permission
//! added or removed there takes effect on the next call, and the decision is
//! [`::service_common::iam_authorization`], the tree's one evaluation of policy documents.

use ::std::time::Instant;

use ::serde_json::{json, Map as JsonMap, Value as Json};
use ::service_common::iam_authorization::{resource_decision, Decision, Request};

use super::{PlaneCall, PlaneContext, PresentedAuth};
use crate::ops::types::LambdaAuthorizerConfig;
use crate::service::graphql_api::lambda::{self, PolicyRead};

/// The `AuthProvider$authType` this module decides for.
pub const LAMBDA_AUTH_TYPE: &str = crate::service::graphql_api::authorizer::LAMBDA_AUTH_TYPE;

/// The member of the authorizer's answer that decides the call.
const IS_AUTHORIZED_MEMBER: &str = "isAuthorized";

/// The member it publishes the context of this caller under, and the member a channel
/// namespace's handler reads that context in (`ctx.identity`).
const HANDLER_CONTEXT_MEMBER: &str = "handlerContext";

/// The service principal AppSync invokes an authorizer as, which is the principal a function's
/// resource policy names to admit it ("the service principal of the AWS service",
/// `AddPermission$Principal`).
pub const APPSYNC_SERVICE_PRINCIPAL: &str = "appsync.amazonaws.com";

/// The global condition keys a grant to a service principal is narrowed by — "specify the ARN
/// of the associated resource as the `SourceArn`" (`AddPermission`) — whose values for an
/// authorizer invocation are the ARN of the API the call was made on and this account.
const SOURCE_ARN_KEY: &str = "aws:SourceArn";
/// See [`SOURCE_ARN_KEY`].
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// WHAT the call being authorized addresses, beside which call it is: a connection addresses
/// the API alone, while a subscribe and a publish address one channel of one of its channel
/// namespaces.
///
/// Each member is what the call itself carried, which is what the authorizer's event reports
/// about it ([`authorizer_event`]).
#[derive(Debug, Clone, Copy)]
pub struct Scoped<'a> {
    /// The channel namespace the call addresses, for the two calls that address one.
    pub namespace: Option<&'a str>,
    /// The channel path it addresses, normalised as this plane holds one.
    pub channel: Option<&'a str>,
}

impl Scoped<'_> {
    /// What a call addressing the API ALONE addresses: a connection names no channel.
    #[must_use]
    pub fn of_the_api() -> Self {
        Self {
            namespace: None,
            channel: None,
        }
    }
}

/// What this provider decided about one call.
#[derive(Debug, Clone)]
pub enum Decided {
    /// This provider does not decide this call: the API set up no Lambda authorizer for it, or
    /// the material presented is another provider's.
    NotApplicable,
    /// The authorizer admitted the call, publishing `identity` for the API's own handlers to
    /// read.
    Admitted { identity: Json },
    /// The authorizer DENIED it, so it reaches nothing of the API.
    Denied,
    /// NO decision was taken at all: AppSync could not invoke the function — its policy admits
    /// this service nothing, Lambda refused the invocation, nothing served it, or it answered
    /// nothing — so the call was never judged.
    Undecided,
}

/// Decide `auth` under the Lambda authorizer of the API `context` serves, for `call`.
///
/// A call is decided by this provider only where the API SET IT UP for that call — the
/// authorization modes `EventConfig` declares for connecting, publishing or subscribing, with
/// the channel namespace's own override where it carries one ([`super::authorized_modes`]) —
/// and only where the material presented is this provider's: an API KEY is the `API_KEY`
/// provider's material and a SIGNATURE is the `AWS_IAM` provider's, so neither is handed to an
/// authorizer, and a call presenting nothing at all is refused before this is reached.
pub async fn decided(
    context: &PlaneContext,
    call: PlaneCall,
    scope: &Scoped<'_>,
    auth: &PresentedAuth,
) -> Decided {
    // An API key names the `API_KEY` provider, which this service decides itself.
    if auth.api_key.is_some() {
        return Decided::NotApplicable;
    }
    let Some(token) = auth.authorization.as_deref() else {
        return Decided::NotApplicable;
    };
    // A signed call's credential is the `AWS_IAM` provider's material: no authorizer is handed
    // one, whatever else the API set up.
    if !crate::service::presented_material::provider_types_of(token).contains(&LAMBDA_AUTH_TYPE) {
        return Decided::NotApplicable;
    }
    let Some(configured) = authorizer_config(context, call, scope.namespace) else {
        return Decided::NotApplicable;
    };
    if configured.authorizer_uri.is_empty() {
        return Decided::NotApplicable;
    }
    // "A regular expression for validation of tokens before the Lambda function is called": a
    // token the expression does not match is refused with no invocation made for it.
    if let Some(expression) = configured
        .identity_validation_expression
        .as_deref()
        .filter(|expression| !expression.is_empty())
    {
        if !crate::service::graphql_api::authorizer::validated(expression, token) {
            ::tracing::info!(
                api_id = %context.api_id,
                "this API's identityValidationExpression does not match the token presented, \
                 so its Lambda authorizer was not invoked"
            );
            return Decided::Denied;
        }
    }
    let held_under = decision_key(call, token);
    let cached = context
        .state
        .lock()
        .lambda_authorizer_cache
        .cached(&context.api_id, &held_under, Instant::now());
    let answer = match cached {
        Some(answer) => answer,
        None => match invoked(context, call, scope, auth, &configured).await {
            Some(answer) => {
                // The window the decision may be reused for is the function's own where it
                // stated one, else the configuration's; a zero window caches nothing.
                let window = crate::service::graphql_api::authorizer::cacheable_window(
                    &answer,
                    configured.authorizer_result_ttl_in_seconds,
                );
                if !window.is_zero() {
                    context.state.lock().lambda_authorizer_cache.remember(
                        &context.api_id,
                        &held_under,
                        &answer,
                        window,
                        Instant::now(),
                    );
                }
                answer
            }
            None => return Decided::Undecided,
        },
    };
    if !answer
        .get(IS_AUTHORIZED_MEMBER)
        .and_then(Json::as_bool)
        .unwrap_or(false)
    {
        return Decided::Denied;
    }
    Decided::Admitted {
        identity: identity_of(&answer),
    }
}

/// The answer the authorizer returned for this call, or `None` where NO decision was taken:
/// the function could not be invoked, nothing served the invocation, it did not answer in the
/// span a decision is given, or its handler raised rather than deciding.
async fn invoked(
    context: &PlaneContext,
    call: PlaneCall,
    scope: &Scoped<'_>,
    auth: &PresentedAuth,
    configured: &LambdaAuthorizerConfig,
) -> Option<Json> {
    let Some(target) = lambda::function_target(&configured.authorizer_uri) else {
        ::tracing::warn!(
            api_id = %context.api_id,
            "this API's authorizerUri names no Lambda function, so no authorization decision \
             was taken"
        );
        return None;
    };
    if !invocation_admitted(context, &target).await {
        ::tracing::info!(
            api_id = %context.api_id,
            function = %target.arn,
            "the resource policy of this API's Lambda authorizer admits AppSync nothing, so no \
             authorization decision was taken"
        );
        return None;
    }
    let event = authorizer_event(&context.api_id, call, scope, auth);
    let ran = match lambda::invoke_within(
        &context.calls.callback,
        &target,
        &event,
        lambda::AUTHORIZER_DEADLINE,
    )
    .await
    {
        Ok(ran) => ran,
        Err(unreached) => {
            ::tracing::warn!(
                api_id = %context.api_id,
                reason = %unreached.reason(),
                "this API's Lambda authorizer answered nothing, so the call was not decided"
            );
            return None;
        }
    };
    if ran.failed() {
        let (class, message) = ran.raised();
        ::tracing::info!(
            api_id = %context.api_id,
            %class,
            %message,
            "this API's Lambda authorizer raised, so the call was not decided"
        );
        return None;
    }
    Some(ran.value())
}

/// Whether the function `target` lets AppSync invoke it on behalf of the API `context` serves.
///
/// `true` where the function's own policy admits this service's principal the invoke action on
/// it — and where NOTHING could be established about that policy at all, which withholds
/// nothing: no AWS Lambda mounted to ask is not evidence of a missing grant, and the
/// invocation then answers for itself.
async fn invocation_admitted(context: &PlaneContext, target: &lambda::FunctionTarget) -> bool {
    let document = match lambda::resource_policy(&context.calls.callback, target).await {
        PolicyRead::Answered(document) => document,
        PolicyRead::Unanswered => return true,
    };
    let api_arn = context
        .state
        .lock()
        .event_apis
        .get(&context.api_id)
        .map(|api| api.api_arn.clone())
        .unwrap_or_default();
    // The keys the invocation would carry are stated, so a grant narrowed to one API admits
    // that API's calls and no other's.
    let principals = [APPSYNC_SERVICE_PRINCIPAL.to_string()];
    let context_keys = [
        (SOURCE_ARN_KEY.to_string(), api_arn),
        (
            SOURCE_ACCOUNT_KEY.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
    ];
    let request = Request::new(lambda::INVOKE_FUNCTION_ACTION, &target.arn, &principals)
        .with_context(&context_keys)
        .with_published_keys(&[SOURCE_ARN_KEY, SOURCE_ACCOUNT_KEY]);
    resource_decision(&document, &request) == Decision::Allowed
}

/// The Lambda authorizer in force on `call` of the API `context` serves, or `None` where that
/// call's authorization modes do not include this provider or the API configured none.
///
/// The provider has to apply to THIS call — the modes `EventConfig` declares for it, with the
/// namespace's own override where it carries one — and "an AppSync API can have only one Lambda
/// authorizer configured at a time" (`LambdaAuthorizerConfig`), so the `AWS_LAMBDA` entry of
/// `authProviders` carrying one IS that authorizer.
fn authorizer_config(
    context: &PlaneContext,
    call: PlaneCall,
    namespace: Option<&str>,
) -> Option<LambdaAuthorizerConfig> {
    let store = context.state.lock();
    let api = store.event_apis.get(&context.api_id)?;
    let namespace_record = namespace.and_then(|name| api.channel_namespaces.get(name));
    let modes = super::authorized_modes(
        &api.event_config,
        call,
        namespace_record.map(|record| match call {
            PlaneCall::Publish => record.publish_auth_modes.as_slice(),
            _ => record.subscribe_auth_modes.as_slice(),
        }),
    );
    if !modes.iter().any(|mode| mode.auth_type == LAMBDA_AUTH_TYPE) {
        return None;
    }
    api.event_config
        .auth_providers
        .iter()
        .filter(|provider| provider.auth_type == LAMBDA_AUTH_TYPE)
        .find_map(|provider| provider.lambda_authorizer_config.clone())
}

/// The key one decision is held under while it may be reused: the OPERATION it was taken for
/// and the token it was taken about.
///
/// The operation is part of it because this provider decides each call of the plane on its
/// own: a decision taken for a connection is not the decision of a publish presenting the same
/// token. Nothing of the token is retained by the store that holds it — the whole key is
/// digested there ([`crate::state::lambda_authorizer_cache`]).
fn decision_key(call: PlaneCall, token: &str) -> String {
    format!("{}\u{1f}{token}", operation_name(call))
}

/// The event the authorizer is invoked with: the token the call presented, and what the call
/// itself was.
///
/// Every member mirrors the call: which operation is being authorized, the API and account it
/// was made on, and the channel and the channel namespace it addresses where it addresses one.
/// The FIELDS the
/// call carried travel with it ([`REQUEST_HEADERS_MEMBER`]), which is what an authorizer keying
/// its decision or the context it publishes off a request field reads them from.
fn authorizer_event(
    api_id: &str,
    call: PlaneCall,
    scope: &Scoped<'_>,
    auth: &PresentedAuth,
) -> Json {
    let mut request_context = JsonMap::new();
    request_context.insert("apiId".to_string(), json!(api_id));
    request_context.insert(
        "accountId".to_string(),
        json!(::engine::emulator_account_id()),
    );
    request_context.insert(
        "requestId".to_string(),
        json!(::uuid::Uuid::new_v4().to_string()),
    );
    request_context.insert("operation".to_string(), json!(operation_name(call)));
    if let Some(namespace) = scope.namespace {
        request_context.insert("channelNamespaceName".to_string(), json!(namespace));
    }
    if let Some(channel) = scope.channel {
        request_context.insert("channel".to_string(), json!(channel));
    }
    json!({
        "authorizationToken": auth.authorization.as_deref().unwrap_or_default(),
        "requestContext": Json::Object(request_context),
        REQUEST_HEADERS_MEMBER: Json::Object(auth.fields.clone()),
    })
}

/// The member the event carries the call's own fields under.
const REQUEST_HEADERS_MEMBER: &str = "requestHeaders";

/// The name the event calls `call` by, which is what an authorizer deciding one operation
/// differently from another reads.
#[must_use]
pub fn operation_name(call: PlaneCall) -> &'static str {
    match call {
        PlaneCall::Connect => CONNECT_OPERATION,
        PlaneCall::Publish => PUBLISH_OPERATION,
        PlaneCall::Subscribe => SUBSCRIBE_OPERATION,
    }
}

/// See [`operation_name`].
const CONNECT_OPERATION: &str = "EVENT_CONNECT";
/// See [`operation_name`].
const PUBLISH_OPERATION: &str = "EVENT_PUBLISH";
/// See [`operation_name`].
const SUBSCRIBE_OPERATION: &str = "EVENT_SUBSCRIBE";

/// What a channel namespace's handler reads as `ctx.identity` for a call this provider
/// admitted: what the authorizer published about the caller, under the member a handler reads
/// it in.
///
/// An answer that published nothing publishes an empty context rather than no member, so a
/// handler reading it finds the object it reads off whatever the function returned.
fn identity_of(answer: &Json) -> Json {
    let published = answer
        .get(HANDLER_CONTEXT_MEMBER)
        .cloned()
        .unwrap_or_else(|| Json::Object(JsonMap::new()));
    json!({ HANDLER_CONTEXT_MEMBER: published })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the event names WHICH call of the plane is being authorized, and reports what that
    /// call addresses — the API alone for a connection, and the channel with its namespace for
    /// the two calls that address one.
    #[test]
    fn the_authorizer_event_names_the_call_it_decides() {
        const API_ID: &str = "abcdefghijklmnopqrstuvwxyz";
        // The rows differ along the call being authorized, which is what decides both the
        // operation the event names and what of the call it reports.
        let rows: &[(&str, PlaneCall, Scoped<'_>, &str, bool)] = &[
            (
                "a connection, which addresses the API alone",
                PlaneCall::Connect,
                Scoped::of_the_api(),
                "EVENT_CONNECT",
                false,
            ),
            (
                "a subscribe on a channel",
                PlaneCall::Subscribe,
                Scoped {
                    namespace: Some("default"),
                    channel: Some("/default/feed"),
                },
                "EVENT_SUBSCRIBE",
                true,
            ),
            (
                "a publish to a channel",
                PlaneCall::Publish,
                Scoped {
                    namespace: Some("default"),
                    channel: Some("/default/feed"),
                },
                "EVENT_PUBLISH",
                true,
            ),
        ];
        for (case, call, scope, operation, addresses_a_channel) in rows {
            let auth = PresentedAuth {
                api_key: None,
                authorization: Some("a-token".to_string()),
                presents_session_token: false,
                fields: [(
                    "authorization".to_string(),
                    Json::String("a-token".to_string()),
                )]
                .into_iter()
                .collect(),
            };
            let event = authorizer_event(API_ID, *call, scope, &auth);
            let request_context = event.get("requestContext").cloned().unwrap_or(Json::Null);
            assert_eq!(
                event.get("authorizationToken").and_then(Json::as_str),
                Some("a-token"),
                "case {case:?}: expected the presented token, got {event}"
            );
            assert_eq!(
                event
                    .get(REQUEST_HEADERS_MEMBER)
                    .and_then(|fields| fields.get("authorization"))
                    .and_then(Json::as_str),
                Some("a-token"),
                "case {case:?}: expected the fields the call carried, got {event}"
            );
            assert_eq!(
                request_context.get("operation").and_then(Json::as_str),
                Some(*operation),
                "case {case:?}: expected the operation {operation:?}, got {request_context}"
            );
            assert_eq!(
                request_context.get("apiId").and_then(Json::as_str),
                Some(API_ID),
                "case {case:?}: expected the API's own id, got {request_context}"
            );
            assert_eq!(
                request_context.get("channel").is_some(),
                *addresses_a_channel,
                "case {case:?}: expected a channel to be reported={addresses_a_channel}, got \
                 {request_context}"
            );
            assert_eq!(
                request_context.get("channelNamespaceName").is_some(),
                *addresses_a_channel,
                "case {case:?}: expected a namespace to be reported={addresses_a_channel}, got \
                 {request_context}"
            );
        }
    }

    /// RULE: a decision is held per OPERATION as well as per token, so one call's decision is
    /// never reused for another call presenting the same token.
    #[test]
    fn a_held_decision_names_the_operation_it_was_taken_for() {
        let calls = [
            PlaneCall::Connect,
            PlaneCall::Publish,
            PlaneCall::Subscribe,
        ];
        for (index, call) in calls.iter().enumerate() {
            for other in calls.iter().skip(index.saturating_add(1)) {
                let (one, two) = (decision_key(*call, "tok"), decision_key(*other, "tok"));
                assert_ne!(
                    one, two,
                    "case {call:?} against {other:?}: expected two keys, got {one:?} for both"
                );
            }
        }
    }

    /// RULE: only a resource policy that grants THIS service's principal the invoke action on
    /// the function lets AppSync invoke an authorizer.
    #[test]
    fn only_a_policy_naming_appsync_admits_the_invocation() {
        const FUNCTION: &str = "arn:aws:lambda:us-east-1:000000000000:function:gate";
        const API_ARN: &str = "arn:aws:appsync:us-east-1:000000000000:apis/abcdefghij";
        /// One statement of a function's resource policy, as `AddPermission` writes it.
        fn policy(principal: &str, action: &str, source_arn: Option<&str>) -> String {
            let condition = source_arn.map_or_else(String::new, |arn| {
                format!(",\"Condition\":{{\"ArnLike\":{{\"aws:SourceArn\":\"{arn}\"}}}}")
            });
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Sid\":\"appsync\",\"Effect\":\
                 \"Allow\",\"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\
                 \"{action}\",\"Resource\":\"{FUNCTION}\"{condition}}}]}}"
            )
        }
        // The rows differ along what the policy grants: this service unnarrowed, this service
        // narrowed to this very API and to another, another service, another action, and no
        // policy at all.
        let rows: &[(&str, String, bool)] = &[
            (
                "a grant to AppSync, unnarrowed",
                policy(
                    APPSYNC_SERVICE_PRINCIPAL,
                    lambda::INVOKE_FUNCTION_ACTION,
                    None,
                ),
                true,
            ),
            (
                "a grant narrowed to this very API",
                policy(
                    APPSYNC_SERVICE_PRINCIPAL,
                    lambda::INVOKE_FUNCTION_ACTION,
                    Some(API_ARN),
                ),
                true,
            ),
            (
                "a grant narrowed to another API",
                policy(
                    APPSYNC_SERVICE_PRINCIPAL,
                    lambda::INVOKE_FUNCTION_ACTION,
                    Some("arn:aws:appsync:us-east-1:000000000000:apis/zyxwvutsrq"),
                ),
                false,
            ),
            (
                "a grant to another service principal",
                policy(
                    "apigateway.amazonaws.com",
                    lambda::INVOKE_FUNCTION_ACTION,
                    None,
                ),
                false,
            ),
            (
                "a grant of another action",
                policy(APPSYNC_SERVICE_PRINCIPAL, "lambda:GetFunction", None),
                false,
            ),
            ("no policy at all", String::new(), false),
        ];
        let principals = [APPSYNC_SERVICE_PRINCIPAL.to_string()];
        let context_keys = [
            (SOURCE_ARN_KEY.to_string(), API_ARN.to_string()),
            (
                SOURCE_ACCOUNT_KEY.to_string(),
                ::engine::emulator_account_id().to_string(),
            ),
        ];
        for (case, document, admitted) in rows {
            let request = Request::new(lambda::INVOKE_FUNCTION_ACTION, FUNCTION, &principals)
                .with_context(&context_keys)
                .with_published_keys(&[SOURCE_ARN_KEY, SOURCE_ACCOUNT_KEY]);
            let decided = resource_decision(document, &request) == Decision::Allowed;
            assert_eq!(
                decided, *admitted,
                "case {case:?}: expected admitted={admitted}, got {decided} for {document}"
            );
        }
    }

    /// RULE: what the authorizer published reaches the API's handlers as their own context,
    /// whatever shape it published it in — and an answer publishing nothing publishes an empty
    /// context rather than none.
    #[test]
    fn the_published_context_is_what_a_handler_reads() {
        let rows: &[(&str, Json, Json)] = &[
            (
                "a context of named values",
                json!({"isAuthorized": true, "handlerContext": {"tenant": "acme"}}),
                json!({"handlerContext": {"tenant": "acme"}}),
            ),
            (
                "a context carrying values of several kinds",
                json!({"handlerContext": {"n": 1, "on": true, "deep": {"a": "b"}}}),
                json!({"handlerContext": {"n": 1, "on": true, "deep": {"a": "b"}}}),
            ),
            (
                "an answer publishing no context at all",
                json!({"isAuthorized": true}),
                json!({"handlerContext": {}}),
            ),
        ];
        for (case, answer, expected) in rows {
            let identity = identity_of(answer);
            assert_eq!(
                identity, *expected,
                "case {case:?}: expected {expected}, got {identity}"
            );
        }
    }
}
