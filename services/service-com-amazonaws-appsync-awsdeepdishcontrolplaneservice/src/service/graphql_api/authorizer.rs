// SPDX-License-Identifier: CC0-1.0

//! The `AWS_LAMBDA` authorization mode of a GraphQL API: the decision taken BEFORE any field
//! of a request resolves.
//!
//! "A `LambdaAuthorizerConfig` specifies how to authorize AppSync API access when using the
//! `AWS_LAMBDA` authorizer mode" — so for an API that configured one, the function
//! `authorizerUri` names is invoked with the token the request presented, and what it RETURNED
//! decides the request:
//!
//! * `isAuthorized` — a call the authorizer did not authorize reaches no resolver at all, and
//!   is answered the refusal of this mode;
//! * `deniedFields` — the fields the authorizer withheld from this caller, each named either
//!   by the API's own `…/types/<typeName>/fields/<fieldName>` ARN or by the short
//!   `<TypeName>.<fieldName>`; they resolve to nothing and are reported as fields the caller
//!   may not access, and every other field the call selects resolves;
//! * `resolverContext` — what the authorizer published about the caller, which is what a
//!   resolver of this API reads as `$context.identity.resolverContext`;
//! * `ttlOverride` — how long THIS decision may be reused, which the function states for
//!   itself: "The Lambda function can override this by returning a `ttlOverride` key in its
//!   response" (`LambdaAuthorizerConfig$authorizerResultTtlInSeconds`). The configured value
//!   is the default, and "the default is 0 seconds, which disables caching", so a decision is
//!   reused only while a positive window of it is live
//!   ([`crate::state::lambda_authorizer_cache`]).
//!
//! `identityValidationExpression` is "a regular expression for validation of tokens before the
//! Lambda function is called", so a token it does not match is refused HERE: no invocation is
//! made for it at all.
//!
//! WHICH calls this mode decides at all is the material presented, because an API may set up
//! more than one mode and the modes that read the request's `authorization` field all read the
//! SAME field: a value another mode of the API has already PLACED — a signature, which is the
//! `AWS_IAM` mode's ([`decided_by_signature`]), or a token a token mode verified against the
//! issuer it names and admitted the call on ([`super::token_decision`]) — is that mode's
//! material and never this mode's input, so no invocation is made for it.
//!
//! The invocation is the ONE in-process hop this plane makes to AWS Lambda
//! ([`super::lambda`]), so the decision is the one the function itself returned.

use ::std::time::{Duration, Instant};

use ::serde_json::{json, Map as JsonMap, Value as Json};

use super::lambda;
use super::PlaneContext;
use crate::ops::types::LambdaAuthorizerConfig;

/// The authorization MODE this module decides for: `AWS_LAMBDA` of `AuthenticationType`.
pub const LAMBDA_AUTH_TYPE: &str = "AWS_LAMBDA";

/// The members the authorizer's answer carries.
const IS_AUTHORIZED_MEMBER: &str = "isAuthorized";
const RESOLVER_CONTEXT_MEMBER: &str = "resolverContext";
const DENIED_FIELDS_MEMBER: &str = "deniedFields";
const TTL_OVERRIDE_MEMBER: &str = "ttlOverride";

/// The member a resolver reads what the authorizer published under
/// (`$context.identity.resolverContext`).
const IDENTITY_RESOLVER_CONTEXT: &str = "resolverContext";

/// The segments the ARN form of a denied field names the type and the field by:
/// "arn:aws:appsync:<region>:<account>:apis/<apiId>/types/<TypeName>/fields/<FieldName>".
const TYPES_SEGMENT: &str = "types";
const FIELDS_SEGMENT: &str = "fields";

/// What this mode decided about one request.
#[derive(Debug, Clone)]
pub enum Decided {
    /// The mode does not decide this request: the API configured no Lambda authorizer, or the
    /// call presented material of another provider this API also configured.
    NotApplicable,
    /// The call reaches no field of the API, and nothing of it was run.
    Refused,
    /// The authorizer was still RUNNING when the span AWS gives a decision closed
    /// ([`lambda::AUTHORIZER_DEADLINE`]): it was cut off, so the call reaches no field of the
    /// API either — under the sentence that span states rather than the one a decided call
    /// earns.
    TimedOut,
    /// The authorizer itself FAILED: its handler raised rather than deciding the call, so no
    /// decision was taken at all and nothing of the request was run.
    ///
    /// Told apart from a call the authorizer DENIED, because the two are different answers: a
    /// denial is a decision this mode took, and a handler that raised left the request
    /// undecided — a fault of the authorizer rather than of the caller.
    ///
    /// Carries the SENTENCE the failed invocation reported ([`lambda::Ran::raised`]), which is
    /// the only diagnostic there is about a broken authorizer: the answer states it rather
    /// than a sentence of this service's own.
    Failed { message: String },
    /// The call is served, under what the authorizer published about it.
    Admitted {
        /// What a resolver reads as `$context.identity` for this caller.
        identity: Json,
        /// The `(typeName, fieldName)` pairs the authorizer withheld from it.
        denied: Vec<(String, String)>,
    },
}

/// What a caller is ANSWERED when this mode did not admit the call: the status, the class and
/// the sentence of that answer.
///
/// One reading of how each decision is worded, so the endpoint that answers the call states
/// what the decision was rather than deciding again ([`Decided::refusal`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub error_type: &'static str,
    pub message: String,
}

impl Decided {
    /// The answer this decision is REFUSED with, or `None` for a decision that refuses nothing
    /// — a call this mode does not decide, and one it admitted.
    ///
    /// Each of the three refusals is a different answer, because each is a different thing to
    /// have happened: a call the authorizer DENIED earns the one sentence every unauthorized
    /// call on this plane earns; one whose authorizer was still running when its span closed
    /// earns the sentence that names the lapse ([`TIMED_OUT_MESSAGE`]), which is what tells a
    /// hung authorizer from a deliberate denial; and one whose authorizer RAISED is the
    /// authorizer's own failure, answered under the class that names it and carrying the
    /// sentence the invocation reported.
    #[must_use]
    pub fn refusal(&self) -> Option<Refusal> {
        let unauthorized = |message: &str| Refusal {
            status: UNAUTHORIZED_STATUS,
            error_type: crate::service::event_api::UNAUTHORIZED_ERROR_TYPE,
            message: message.to_string(),
        };
        match self {
            Self::NotApplicable | Self::Admitted { .. } => None,
            Self::Refused => Some(unauthorized(crate::service::event_api::UNAUTHORIZED_MESSAGE)),
            Self::TimedOut => Some(unauthorized(TIMED_OUT_MESSAGE)),
            Self::Failed { message } => Some(Refusal {
                status: AUTHORIZER_FAILURE_STATUS,
                error_type: AUTHORIZER_FAILURE_ERROR_TYPE,
                message: message.clone(),
            }),
        }
    }
}

/// The status a call this mode did not authorize is answered with: the request reached no field
/// of the API, so it is refused rather than served.
pub const UNAUTHORIZED_STATUS: u16 = 401;

/// The sentence a call whose authorizer was still RUNNING when its span closed is refused with:
/// AppSync stops waiting for a Lambda authorizer after that span and states the lapse, which is
/// a different answer from the denial a decided call earns — the one names a latency fault, the
/// other an intended deny.
pub const TIMED_OUT_MESSAGE: &str =
    "You are not authorized to make this call because the lambda invocation timed out.";

/// The status and the class a call whose authorizer RAISED is answered with: the authorizer did
/// not decide the call, so the failure is this side of the exchange's rather than the caller's —
/// which is what tells it apart from the call that was judged and refused.
pub const AUTHORIZER_FAILURE_STATUS: u16 = 500;
/// See [`AUTHORIZER_FAILURE_STATUS`].
pub const AUTHORIZER_FAILURE_ERROR_TYPE: &str = "AuthorizerFailureException";

/// What one request carries that the authorizer's event reports about it.
#[derive(Debug, Clone)]
pub struct Presented<'a> {
    /// The material the request presented in its own `authorization` field, which is where
    /// AppSync reads an authorizer's input from.
    pub token: &'a str,
    /// The id this endpoint answered the request under.
    pub request_id: &'a str,
    /// The GraphQL document the request carried.
    pub query: &'a str,
    /// The operation of it the request named, where it named one.
    pub operation_name: Option<&'a str>,
    /// The variables that document is parameterised by.
    pub variables: &'a JsonMap<String, Json>,
    /// The fields the viewer's own request carried, under the lowercase name HTTP gives each
    /// one — the same reading of them a resolver of this API makes (`ctx.request.headers`).
    pub headers: &'a JsonMap<String, Json>,
}

/// Decide `presented` under the `AWS_LAMBDA` mode of the API `context` serves.
///
/// A request is decided by this mode only where the API CONFIGURED it — as its
/// `authenticationType` or as one of its `additionalAuthenticationProviders`, which is the one
/// reading of that question this service has ([`super::configures`]) — and only where the
/// material presented is this mode's. A SIGNATURE is the `AWS_IAM` mode's material, so a signed
/// call is left to that mode wherever the API configured it; an API that did not configure it
/// set up no mode that decides a signature, so what such a call presented is this mode's input
/// like any other. A call presenting nothing in that field is decided by whichever mode reads
/// the material it did present.
///
/// `placed_by_another_mode` says whether a TOKEN mode of this API has already placed the value
/// presented — verified it as a token of the issuer that mode names and admitted the call on it
/// ([`super::token_decision`]). The modes that decide a call by a token read one and the same
/// field of the request, so such a value is that mode's material: it is not handed to this
/// API's authorizer, exactly as a signature is not, and the call is decided by the one mode
/// whose material it presented.
pub async fn decided(
    context: &PlaneContext,
    presented: &Presented<'_>,
    placed_by_another_mode: bool,
) -> Decided {
    if placed_by_another_mode {
        return Decided::NotApplicable;
    }
    let Some(configured) = authorizer_config(context) else {
        return Decided::NotApplicable;
    };
    if presented.token.is_empty() || decided_by_signature(context, presented.token) {
        return Decided::NotApplicable;
    }
    let uri = configured.authorizer_uri.as_str();
    if uri.is_empty() {
        return Decided::NotApplicable;
    }
    // "A regular expression for validation of tokens before the Lambda function is called": a
    // token the expression does not match is refused with no invocation made for it.
    if let Some(expression) = configured
        .identity_validation_expression
        .as_deref()
        .filter(|expression| !expression.is_empty())
    {
        if !validated(expression, presented.token) {
            ::tracing::info!(
                api_id = %context.api_id,
                "this API's identityValidationExpression does not match the token presented, \
                 so its Lambda authorizer was not invoked"
            );
            return Decided::Refused;
        }
    }
    // A decision already taken for this token, while the window it was taken for is live.
    let cached = context
        .state
        .lock()
        .lambda_authorizer_cache
        .cached(&context.api_id, presented.token, Instant::now());
    let answer = match cached {
        Some(answer) => answer,
        None => {
            let Some(target) = lambda::function_target(uri) else {
                ::tracing::warn!(
                    api_id = %context.api_id,
                    "this API's authorizerUri names no Lambda function, so no authorization \
                     decision was taken"
                );
                return Decided::Refused;
            };
            let event = authorizer_event(&context.api_id, presented);
            // The decision is given the span AWS gives it ([`lambda::AUTHORIZER_DEADLINE`]): a
            // function still running then is cut off and the request it was invoked for is
            // refused, exactly as one that answered nothing else is.
            let ran = match lambda::invoke_within(
                &context.callback,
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
                        "this API's Lambda authorizer answered nothing, so the call reaches no \
                         field of it"
                    );
                    // A function still running when its span closed was CUT OFF, which is the
                    // one way of answering nothing AWS words for itself.
                    return match unreached {
                        lambda::Unreached::TimedOut(_) => Decided::TimedOut,
                        lambda::Unreached::NoLambda | lambda::Unreached::Refused(_) => {
                            Decided::Refused
                        }
                    };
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
                // The authorizer did not decide the call: it FAILED. Told apart from the
                // denial it would have been had the function answered, because a caller
                // cannot tell a request it may not make from an authorizer that is broken
                // unless the two are answered differently — and carrying the function's own
                // sentence, which is the only diagnostic there is about which authorizer
                // broke and why.
                return Decided::Failed { message };
            }
            let answer = ran.value();
            // The window the decision may be reused for is the function's own where it stated
            // one, else the configuration's; a zero window caches nothing.
            let window = cacheable_window(&answer, configured.authorizer_result_ttl_in_seconds);
            if !window.is_zero() {
                context.state.lock().lambda_authorizer_cache.remember(
                    &context.api_id,
                    presented.token,
                    &answer,
                    window,
                    Instant::now(),
                );
            }
            answer
        }
    };
    if !answer
        .get(IS_AUTHORIZED_MEMBER)
        .and_then(Json::as_bool)
        .unwrap_or(false)
    {
        return Decided::Refused;
    }
    Decided::Admitted {
        identity: identity_of(&answer),
        denied: denied_fields(&answer),
    }
}

/// Whether `token` is material the `AWS_IAM` mode of this API decides instead: a SigV4
/// signature, on an API that configured that mode.
///
/// The two modes read different fields of the same request, so which of them decides a call is
/// what the call PRESENTED — and a signature is decided by the caller's own IAM policies
/// ([`super::caller`]) rather than by an authorizer. An API that did not configure `AWS_IAM`
/// set up no mode that reads a signature at all, so nothing of such a call is left to one.
fn decided_by_signature(context: &PlaneContext, token: &str) -> bool {
    token.starts_with(SIGV4_SCHEME)
        && context
            .state
            .lock()
            .graphql_apis
            .get(&context.api_id)
            .is_some_and(|api| super::configures(api, super::caller::IAM_AUTH_TYPE))
}

/// The scheme a SigV4-signed request presents its material under.
const SIGV4_SCHEME: &str = "AWS4-HMAC-SHA256";

/// The Lambda authorizer configuration in force on the API `context` serves, or `None` for an
/// API that configured none.
///
/// The mode has to be SET UP at all — as the API's `authenticationType` or as one of its
/// `additionalAuthenticationProviders`, which is the one reading of that question this service
/// has ([`super::configures`]) — and "an AppSync API can have only one Lambda authorizer
/// configured at a time" (`LambdaAuthorizerConfig`), so whichever of the two places carries one
/// IS that authorizer: the provider's own where it carries one, and the API's own otherwise.
fn authorizer_config(context: &PlaneContext) -> Option<LambdaAuthorizerConfig> {
    let store = context.state.lock();
    let api = store.graphql_apis.get(&context.api_id)?;
    if !super::configures(api, LAMBDA_AUTH_TYPE) {
        return None;
    }
    api.additional_authentication_providers
        .iter()
        .filter(|provider| provider.authentication_type.as_deref() == Some(LAMBDA_AUTH_TYPE))
        .find_map(|provider| provider.lambda_authorizer_config.clone())
        .or_else(|| api.lambda_authorizer_config.clone())
}

/// The event the authorizer is invoked with: the token the request presented, and what the
/// request itself was.
///
/// The event MIRRORS the request: every member is what this request carried — the document it
/// asked for, the operation of it it named (none where it named none), the variables it sent,
/// exactly as it sent them, and the FIELDS it carried, which is what an authorizer keying its
/// decision or the context it publishes off a request header reads them from.
fn authorizer_event(api_id: &str, presented: &Presented<'_>) -> Json {
    let mut request_context = JsonMap::new();
    request_context.insert("apiId".to_string(), json!(api_id));
    request_context.insert(
        "accountId".to_string(),
        json!(::engine::emulator_account_id()),
    );
    request_context.insert("requestId".to_string(), json!(presented.request_id));
    request_context.insert("queryString".to_string(), json!(presented.query));
    request_context.insert(
        "operationName".to_string(),
        presented
            .operation_name
            .map_or(Json::Null, |named| json!(named)),
    );
    request_context.insert(
        "variables".to_string(),
        Json::Object(presented.variables.clone()),
    );
    json!({
        "authorizationToken": presented.token,
        "requestContext": Json::Object(request_context),
        REQUEST_HEADERS_MEMBER: Json::Object(presented.headers.clone()),
    })
}

/// The member the event carries the viewer request's own fields under.
const REQUEST_HEADERS_MEMBER: &str = "requestHeaders";

/// Whether `token` satisfies the API's `identityValidationExpression`.
///
/// The expression validates the token, so it has to describe the WHOLE of it rather than some
/// part of it: a token is admitted only where the expression matches it end to end, which is
/// the one reading of a caller-supplied expression this crate makes
/// ([`super::mapping_template::utilities::whole_match`], where the anchoring and the compiled
/// budget are explained). An expression past that budget — or one that is not a pattern at all
/// — yields no verdict, and admits no token.
pub(crate) fn validated(expression: &str, token: &str) -> bool {
    super::mapping_template::utilities::whole_match(expression, token).unwrap_or(false)
}

/// How long the decision `answer` may be REUSED: the window the function stated for itself
/// (`ttlOverride`) where it stated one, else the window the API configured
/// (`authorizerResultTtlInSeconds`). "The default is 0 seconds, which disables caching", so a
/// negative or absent value is no window at all.
pub(crate) fn cacheable_window(answer: &Json, configured: i32) -> Duration {
    let seconds = answer
        .get(TTL_OVERRIDE_MEMBER)
        .and_then(Json::as_i64)
        .unwrap_or(i64::from(configured));
    Duration::from_secs(u64::try_from(seconds.max(0)).unwrap_or(0))
}

/// What a resolver reads as `$context.identity` for a call this mode admitted: what the
/// authorizer published about the caller, under the member a resolver reads it in.
///
/// `resolverContext` is published as a map of named STRING values — what a resolver reads by
/// name, and what a template or a function then renders — so an entry the authorizer answered no
/// string under publishes NO VALUE: it is left out rather than carried as a value of another kind
/// for a resolver to read. A member whose value is absent is the case that matters: the function
/// derived it from something its event did not carry, and what it published for that name is
/// nothing.
fn identity_of(answer: &Json) -> Json {
    let published = match answer.get(RESOLVER_CONTEXT_MEMBER).and_then(Json::as_object) {
        Some(entries) => Json::Object(
            entries
                .iter()
                .filter(|(_, value)| value.is_string())
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        ),
        // An answer publishing no map at all publishes what it published: a function that
        // answered something else under that member is not read as a map it is not.
        None => answer
            .get(RESOLVER_CONTEXT_MEMBER)
            .cloned()
            .unwrap_or_else(|| Json::Object(JsonMap::new())),
    };
    json!({ IDENTITY_RESOLVER_CONTEXT: published })
}

/// The `(typeName, fieldName)` pairs `answer` withheld from the caller.
///
/// Each entry is either the API's own field ARN or the short `<TypeName>.<fieldName>`, and both
/// name one field of one type, so both are read the same way: the ARN by the `types`/`fields`
/// segments it names them in, the short form by the dot between them. An entry that names
/// neither withholds nothing.
fn denied_fields(answer: &Json) -> Vec<(String, String)> {
    answer
        .get(DENIED_FIELDS_MEMBER)
        .and_then(Json::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Json::as_str)
                .filter_map(denied_field)
                .collect()
        })
        .unwrap_or_default()
}

/// The `(typeName, fieldName)` one entry of `deniedFields` names, or `None` for one that names
/// no field.
fn denied_field(entry: &str) -> Option<(String, String)> {
    let segments: Vec<&str> = entry.split('/').collect();
    if let Some(at) = segments
        .iter()
        .position(|segment| *segment == TYPES_SEGMENT)
    {
        let type_name = segments.get(at.saturating_add(1))?;
        let keyword = segments.get(at.saturating_add(2))?;
        let field_name = segments.get(at.saturating_add(3))?;
        if *keyword == FIELDS_SEGMENT && !type_name.is_empty() && !field_name.is_empty() {
            return Some((type_name.to_string(), field_name.to_string()));
        }
        return None;
    }
    let (type_name, field_name) = entry.split_once('.')?;
    (!type_name.is_empty() && !field_name.is_empty())
        .then(|| (type_name.to_string(), field_name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the event the authorizer is invoked with MIRRORS the request — the token it
    /// presented, what it asked for, and the fields it carried under `requestHeaders`.
    #[test]
    fn the_authorizer_event_mirrors_every_request_it_is_invoked_for() {
        /// One row: what a failing assertion calls it, and the request the event is built for.
        struct Row {
            case: &'static str,
            token: &'static str,
            operation_name: Option<&'static str>,
            query: &'static str,
            variables: Json,
            headers: Json,
        }
        /// The members of a JSON object, as a row states them.
        fn members(value: &Json) -> JsonMap<String, Json> {
            value.as_object().cloned().unwrap_or_default()
        }
        // The rows differ along what the rule generalises over: the fields the request carried
        // (none, one custom field, several of them beside the ones every client sends), the
        // operation it named, and the variables it sent.
        let rows: &[Row] = &[
            Row {
                case: "a request carrying no field at all",
                token: "tok-none",
                operation_name: None,
                query: "{ ping }",
                variables: json!({}),
                headers: json!({}),
            },
            Row {
                case: "a request carrying one custom field",
                token: "tok-one",
                operation_name: Some("First"),
                query: "query First($label: String) { echo(label: $label) }",
                variables: json!({"label": "first"}),
                headers: json!({"x-mirror-marker": "one"}),
            },
            Row {
                case: "a request carrying several fields",
                token: "tok-many",
                operation_name: Some("Second"),
                query: "query Second { ping }",
                variables: json!({}),
                headers: json!({
                    "authorization": "tok-many",
                    "content-type": "application/json",
                    "x-mirror-marker": "many",
                    "x-tenant": "t-7",
                }),
            },
            Row {
                case: "another value of the same field, with no operation named",
                token: "tok-other",
                operation_name: None,
                query: "{ ping }",
                variables: json!({"unused": 1}),
                headers: json!({"x-mirror-marker": "other"}),
            },
        ];
        for row in rows {
            let case = row.case;
            let variables = members(&row.variables);
            let headers = members(&row.headers);
            let event = authorizer_event(
                "anapiid",
                &Presented {
                    token: row.token,
                    request_id: "a-request-id",
                    query: row.query,
                    operation_name: row.operation_name,
                    variables: &variables,
                    headers: &headers,
                },
            );
            assert_eq!(
                event.get("authorizationToken"),
                Some(&json!(row.token)),
                "case {case:?}: expected the token the request presented, got {event}"
            );
            assert_eq!(
                event.get(REQUEST_HEADERS_MEMBER),
                Some(&row.headers),
                "case {case:?}: expected the request's own fields under \
                 {REQUEST_HEADERS_MEMBER}, got {event}"
            );
            let context = event
                .get("requestContext")
                .cloned()
                .unwrap_or(Json::Null);
            let reported = (
                context.get("apiId").cloned(),
                context.get("queryString").cloned(),
                context.get("operationName").cloned(),
                context.get("variables").cloned(),
            );
            let expected = (
                Some(json!("anapiid")),
                Some(json!(row.query)),
                Some(row.operation_name.map_or(Json::Null, |named| json!(named))),
                Some(row.variables.clone()),
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the request context {expected:?}, got {event}"
            );
        }
    }

    /// RULE: each decision this mode did not admit is answered its own way — the plain denial
    /// for a call the authorizer refused, the sentence naming the lapse for one it was still
    /// deciding when its span closed, and the authorizer's OWN sentence under the failure class
    /// for one whose handler raised.
    #[test]
    fn every_decision_this_mode_did_not_admit_is_answered_its_own_way() {
        /// One row: what a failing assertion calls it, the decision taken, and the
        /// `(status, errorType, message)` it is answered with — `None` for one that refuses
        /// nothing.
        type Row = (
            &'static str,
            Decided,
            Option<(u16, &'static str, &'static str)>,
        );
        let rows: [Row; 6] = [
            ("a call this mode does not decide", Decided::NotApplicable, None),
            (
                "a call the authorizer admitted",
                Decided::Admitted {
                    identity: json!({}),
                    denied: Vec::new(),
                },
                None,
            ),
            (
                "a call the authorizer denied",
                Decided::Refused,
                Some((
                    401,
                    "UnauthorizedException",
                    "You are not authorized to make this call.",
                )),
            ),
            (
                "an authorizer still running when its span closed",
                Decided::TimedOut,
                Some((
                    401,
                    "UnauthorizedException",
                    "You are not authorized to make this call because the lambda invocation \
                     timed out.",
                )),
            ),
            (
                "an authorizer whose handler raised",
                Decided::Failed {
                    message: "the authorizer raised".to_string(),
                },
                Some((500, "AuthorizerFailureException", "the authorizer raised")),
            ),
            (
                "another authorizer failure, stating its own sentence",
                Decided::Failed {
                    message: "no such table".to_string(),
                },
                Some((500, "AuthorizerFailureException", "no such table")),
            ),
        ];
        for (case, decided, expected) in rows {
            let actual = decided
                .refusal()
                .map(|refusal| (refusal.status, refusal.error_type, refusal.message));
            let expected = expected.map(|(status, error_type, message)| {
                (status, error_type, message.to_string())
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A token is admitted only where the expression describes the WHOLE of it, and an
    /// expression this crate cannot compile admits none.
    #[test]
    fn a_token_is_validated_against_the_whole_expression() {
        // The rows differ along the FORM of the expression: anchored and unanchored, a
        // character class, an alternation, one that matches only part of the token, and one
        // that is not a pattern at all.
        let cases: [(&str, &str, &str, bool); 8] = [
            ("an anchored expression the token matches", "^custom-.*$", "custom-token", true),
            ("the same expression and another token", "^custom-.*$", "other-token", false),
            ("an unanchored expression the token matches whole", "custom-.*", "custom-token", true),
            (
                "an unanchored expression matching only part of the token",
                "custom-",
                "prefix-custom-token",
                false,
            ),
            ("a character class", "[a-z0-9-]{4,32}", "abc-123", true),
            ("a character class the token leaves", "[a-z0-9-]{4,32}", "ABC", false),
            ("an alternation", "allow|permit", "permit", true),
            ("an expression that is not a pattern", "custom-[", "custom-token", false),
        ];
        for (case, expression, token, expected) in cases {
            let actual = validated(expression, token);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// Both spellings `deniedFields` documents name one field of one type, and anything else
    /// names none.
    #[test]
    fn every_spelling_of_a_denied_field_names_its_type_and_field() {
        /// One row: what a failing assertion calls it, the entry read, and the
        /// `(typeName, fieldName)` it names.
        type Entry = (&'static str, &'static str, Option<(&'static str, &'static str)>);

        let cases: [Entry; 6] = [
            (
                "the fully qualified field ARN",
                "arn:aws:appsync:us-east-1:000000000000:apis/anapiid/types/Query/fields/secret",
                Some(("Query", "secret")),
            ),
            (
                "the short TypeName.fieldName form",
                "Query.secret",
                Some(("Query", "secret")),
            ),
            (
                "a mutation's field in the short form",
                "Mutation.addNote",
                Some(("Mutation", "addNote")),
            ),
            (
                "an ARN that names a type and no field",
                "arn:aws:appsync:us-east-1:000000000000:apis/anapiid/types/Query",
                None,
            ),
            ("an entry naming no field at all", "Query", None),
            ("an empty entry", "", None),
        ];
        for (case, entry, expected) in cases {
            let actual = denied_field(entry);
            let expected = expected.map(|(type_name, field_name)| {
                (type_name.to_string(), field_name.to_string())
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: what a resolver reads under `$context.identity.resolverContext` is what the
    /// authorizer published as a map of named STRING values, so an entry it answered no string
    /// under publishes nothing for that name.
    #[test]
    fn only_the_string_values_the_authorizer_published_are_read_by_a_resolver() {
        /// One row: what a failing assertion calls it, the answer read, and the map a resolver
        /// then reads.
        type Row = (&'static str, Json, Json);

        // The rows span what an answer carries under that member: every entry a string, an
        // entry the function answered nothing under, entries of other kinds, no such member at
        // all, and a member that is no map.
        let cases: [Row; 5] = [
            (
                "every entry a string",
                json!({"resolverContext": {"sub": "u-1", "tier": "gold"}}),
                json!({"sub": "u-1", "tier": "gold"}),
            ),
            (
                "an entry the function answered nothing under",
                json!({"resolverContext": {"sub": "u-1", "marker": Json::Null}}),
                json!({"sub": "u-1"}),
            ),
            (
                "entries of other kinds",
                json!({"resolverContext": {"sub": "u-1", "count": 2, "nested": {"a": "b"}}}),
                json!({"sub": "u-1"}),
            ),
            ("an answer publishing no such member", json!({}), json!({})),
            (
                "a member that is no map at all",
                json!({"resolverContext": "u-1"}),
                json!("u-1"),
            ),
        ];
        for (case, answer, expected) in cases {
            let identity = identity_of(&answer);
            let read = identity
                .get(IDENTITY_RESOLVER_CONTEXT)
                .cloned()
                .unwrap_or(Json::Null);
            assert_eq!(
                read, expected,
                "case {case:?}: expected the resolver to read {expected}, got {read}"
            );
        }
    }

    /// The window a decision may be reused for is the function's own where it stated one, and
    /// the configuration's where it did not; neither can be negative.
    #[test]
    fn the_reuse_window_is_the_functions_own_where_it_stated_one() {
        let cases: [(&str, Json, i32, u64); 7] = [
            ("no override and no configured window", json!({}), 0, 0),
            ("no override, a configured window", json!({}), 300, 300),
            (
                "an override on an API that configured no window",
                json!({"ttlOverride": 300}),
                0,
                300,
            ),
            (
                "an override that disables caching",
                json!({"ttlOverride": 0}),
                300,
                0,
            ),
            (
                "an override shorter than the configured window",
                json!({"ttlOverride": 30}),
                300,
                30,
            ),
            (
                "an override longer than the configured window",
                json!({"ttlOverride": 3600}),
                300,
                3600,
            ),
            (
                "an override that is not a window",
                json!({"ttlOverride": -1}),
                300,
                0,
            ),
        ];
        for (case, answer, configured, expected) in cases {
            let actual = cacheable_window(&answer, configured).as_secs();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected} seconds, got {actual}"
            );
        }
    }
}
