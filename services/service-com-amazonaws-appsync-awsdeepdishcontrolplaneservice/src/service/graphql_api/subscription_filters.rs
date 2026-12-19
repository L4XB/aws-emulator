// SPDX-License-Identifier: CC0-1.0

//! What a SUBSCRIPTION field's own resolver decides about the subscriptions on it: which
//! publications each subscriber receives, and which subscriptions a mutation ENDS.
//!
//! A subscription field may carry a resolver like any other field, and AppSync runs that
//! resolver's REQUEST half when a subscriber subscribes — before the subscription is
//! registered — so the handler decides the subscription itself rather than a value:
//!
//! * `extensions.setSubscriptionFilter(filter)` installs the filter the service then
//!   evaluates against every publication on the field, delivering only the publications it
//!   accepts ([`accepts`]);
//! * `extensions.setSubscriptionInvalidationFilter(filter)` installs the filter that says
//!   whether an INVALIDATION a mutation raises ends this subscription;
//! * a handler that refuses (`util.unauthorized`, `util.error`) refuses the subscribe, and
//!   so does code the runtime cannot read: a subscription that could not be decided is not
//!   registered unfiltered.
//!
//! `extensions.invalidateSubscriptions({subscriptionField, payload})` is stated by a
//! MUTATION's response half instead, and ends exactly those subscriptions of that field
//! whose invalidation filter accepts the payload: each is sent the `complete` frame a
//! subscription that is over carries, and is forgotten, so nothing more is delivered to it.
//! One request may raise only so many UNIQUE invalidations ([`Invalidations`]), and the call
//! that would raise one past that cap is refused rather than acted on.
//!
//! A filter is a `filterGroup`: a list of filter objects, each carrying `filters` of
//! `{fieldName, operator, value}`. A publication satisfies the group when it satisfies ANY
//! of its objects, and it satisfies an object when EVERY filter of that object holds — which
//! is how the AppSync developer guide's enhanced-subscription-filtering section states it.
//! `fieldName` addresses a member of the publication, nested members with `.` between the
//! names.

use ::serde_json::{Map as JsonMap, Value as Json};

use super::PlaneContext;
use crate::ops::evaluate_code::appsync_js::{
    self, ExtensionCall, Outcome, ARGUMENTS_MEMBER, ARGUMENTS_SHORT_MEMBER,
    INVALIDATE_SUBSCRIPTIONS, SET_SUBSCRIPTION_FILTER, SET_SUBSCRIPTION_INVALIDATION_FILTER,
};

/// The member a filter states its group of filter objects in.
const FILTER_GROUP_MEMBER: &str = "filterGroup";

/// The members one filter object and one filter carry.
const FILTERS_MEMBER: &str = "filters";
const FIELD_NAME_MEMBER: &str = "fieldName";
const OPERATOR_MEMBER: &str = "operator";
const VALUE_MEMBER: &str = "value";

/// The members an `invalidateSubscriptions` call states.
const SUBSCRIPTION_FIELD_MEMBER: &str = "subscriptionField";
const PAYLOAD_MEMBER: &str = "payload";

/// How many UNIQUE invalidations ONE request may raise between all of the fields it resolves:
/// "you can make up to five unique `invalidateSubscriptions()` calls per request" (the
/// AppSync developer guide's JavaScript `extensions` module), where a call is unique in the
/// subscription field it names TOGETHER WITH the payload it raises over that field.
pub const MAX_INVALIDATIONS_PER_REQUEST: usize = 5;

/// The sentence the call that would raise one past that cap is refused with: it names the cap
/// and nothing of the request, because the cap is the service's and not a value the request
/// carried.
pub fn too_many_invalidations_message() -> String {
    format!(
        "Only {MAX_INVALIDATIONS_PER_REQUEST} subscription invalidations are allowed per \
         request."
    )
}

/// One invalidation a mutation's response half raised: the subscription field it names, and
/// the payload every subscription of that field is judged by.
#[derive(Debug, Clone, PartialEq)]
pub struct Invalidation {
    /// The subscription field whose live subscriptions the invalidation is raised over.
    pub field: String,
    /// What those subscriptions' own invalidation filters are evaluated against.
    pub payload: Json,
}

/// The invalidations ONE request has raised, as the cap counts them: the DISTINCT
/// `(subscriptionField, payload)` entries its runs stated, in the order they were stated, and
/// never more than the cap allows ([`MAX_INVALIDATIONS_PER_REQUEST`]).
///
/// Held by the execution of ONE request and by nothing wider, so the cap is reached by that
/// request's own calls alone and the request after it starts from an empty set.
#[derive(Debug, Clone, Default)]
pub struct Invalidations {
    /// The distinct invalidations taken so far, which is what is raised over the plane once
    /// the operation has been executed ([`invalidated`]).
    raised: Vec<Invalidation>,
    /// How many of the request's `extensions.*` calls have already been read, so each call is
    /// counted against the cap exactly once however often the record is read.
    read: usize,
}

impl Invalidations {
    /// Take onto this request's set every invalidation stated by the `extensions.*` calls of
    /// `calls` that have not been read yet, and answer whether one of them fell PAST the cap.
    ///
    /// A call naming an entry the set already holds raises no new invalidation — the cap
    /// counts UNIQUE calls — so stating one twice costs nothing. The call that would make the
    /// entry past the cap is refused, and neither it nor the calls made after it raise
    /// anything: the handler that made it does not run on.
    pub fn take(&mut self, calls: &[ExtensionCall]) -> bool {
        let fresh = calls.get(self.read..).unwrap_or_default();
        self.read = calls.len();
        for call in fresh
            .iter()
            .filter(|call| call.name == INVALIDATE_SUBSCRIPTIONS)
        {
            let Some(raised) = invalidation(call) else {
                continue;
            };
            if self.raised.contains(&raised) {
                continue;
            }
            if self.raised.len() >= MAX_INVALIDATIONS_PER_REQUEST {
                return true;
            }
            self.raised.push(raised);
        }
        false
    }

    /// The invalidations this request raised, in the order it raised them.
    pub fn raised(&self) -> &[Invalidation] {
        &self.raised
    }
}

/// The invalidation one `extensions.invalidateSubscriptions({subscriptionField, payload})`
/// call states, or `None` for a call that names no subscription field — which names no
/// subscriptions to end at all. A call stating no payload raises `null`, which is what a
/// subscription's own invalidation filter is then judged over.
fn invalidation(call: &ExtensionCall) -> Option<Invalidation> {
    let stated = call.argument();
    let field = stated
        .get(SUBSCRIPTION_FIELD_MEMBER)
        .and_then(Json::as_str)?;
    Some(Invalidation {
        field: field.to_string(),
        payload: stated.get(PAYLOAD_MEMBER).cloned().unwrap_or(Json::Null),
    })
}

/// What a subscribe-time handler installed on the subscription it decided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    /// The filter every publication on the field is judged by before it is delivered to this
    /// subscription, as the handler stated its `filterGroup`.
    pub filter: Option<Json>,
    /// The filter an invalidation's payload is judged by before it ends this subscription.
    pub invalidation_filter: Option<Json>,
}

/// Why a subscribe-time handler refused the subscribe: the `errorType` the refusal carries
/// and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Whether the handler refused the SUBSCRIBER rather than the request — which
    /// `util.unauthorized` does — so the endpoint states it as an unauthorized subscription.
    pub unauthorized: bool,
    /// What the refusal says, as the handler worded it.
    pub message: String,
}

/// Run the subscribe-time half of `field`'s resolver, if the API holds one defined by
/// APPSYNC_JS code, and answer what it installed on the subscription.
///
/// `Ok(Installed::default())` is a field whose resolver installs nothing — including a field
/// that carries no resolver at all, and one defined by mapping templates, which state no
/// `extensions` call. `Err` is a handler that refused the subscribe, which is what keeps an
/// undecided subscription out of the registry.
///
/// The resolver's definition is copied out of the store under a lock of its own, and the code
/// runs with no lock held: a subscriber's own handler cannot hold up the requests of every
/// other connection to this service.
pub async fn subscribe_time(
    context: &PlaneContext,
    root_type: &str,
    field: &str,
    arguments: &JsonMap<String, Json>,
    auth_mode: Option<&str>,
) -> Result<Installed, Refused> {
    let code = {
        let store = context.state.lock();
        store
            .graphql_apis
            .get(&context.api_id)
            .and_then(|api| api.resolver(root_type, field))
            .and_then(|resolver| resolver.code.clone())
    };
    let Some(code) = code.filter(|code| !code.trim().is_empty()) else {
        return Ok(Installed::default());
    };
    let context_document = subscribe_context(root_type, field, arguments);
    // No call site is read for this run: what a subscribe-time half DECIDED is what it
    // installed, and the lines it logs are reported to no caller.
    let evaluation = appsync_js::evaluate(
        code,
        REQUEST_FUNCTION.to_string(),
        context_document,
        Vec::new(),
        // A half SERVING a subscription answers this plane rather than a modelled output
        // member, so it is held to what a definition of this service may hold, and it is told
        // the mode this `start` was admitted under — which it reads as `util.authType()`
        // ([`super::field_auth::authorization_name_for`]).
        appsync_js::Told::admitted(
            appsync_js::MAX_FIELD_ANSWER_BYTES,
            super::field_auth::authorization_name_for(auth_mode),
        ),
        // This plane makes no read of the code of its own, so the read the engine's source
        // comes from is made there.
        None,
    )
    .await;
    match evaluation.outcome {
        // The value a subscribe-time request half returns configures nothing this plane
        // calls: what it DECIDED is what it installed.
        Outcome::Returned(_) | Outcome::ReturnedEarly { .. } => {
            Ok(installed(&evaluation.extensions))
        }
        Outcome::Raised {
            message,
            refused_the_field,
            ..
        } => Err(Refused {
            unauthorized: refused_the_field,
            message,
        }),
        Outcome::Stopped(message) => Err(Refused {
            unauthorized: false,
            message,
        }),
        Outcome::Faults(faults) => Err(Refused {
            unauthorized: false,
            message: faults
                .first()
                .map(|fault| fault.value.clone())
                .unwrap_or_else(|| NO_DEFINITION.to_string()),
        }),
    }
}

/// The name of the resolver half that runs when a subscriber subscribes.
const REQUEST_FUNCTION: &str = "request";

/// What a resolver whose code the runtime could not read at all is refused with.
const NO_DEFINITION: &str = "This subscription's resolver defines no request function.";

/// The `ctx` a subscribe-time handler is run over: the arguments the subscription states
/// (under both names an APPSYNC_JS context carries them), and the field being subscribed to.
///
/// The members are the ones a resolver's own context carries
/// (`crate::service::graphql_api::execution`), so one handler reads the same `ctx` whether it
/// runs for a subscribe or for a field being resolved. Nothing is resolved yet, so `source`,
/// `result` and `prev.result` carry nothing.
fn subscribe_context(root_type: &str, field: &str, arguments: &JsonMap<String, Json>) -> Json {
    let arguments = Json::Object(arguments.clone());
    ::serde_json::json!({
        ARGUMENTS_MEMBER: arguments,
        ARGUMENTS_SHORT_MEMBER: arguments,
        "source": Json::Null,
        "identity": Json::Null,
        "request": {"headers": {}},
        "info": {
            "fieldName": field,
            "parentTypeName": root_type,
        },
        "stash": {},
        "result": Json::Null,
        "prev": {"result": Json::Null},
        "error": Json::Null,
    })
}

/// The filters a run's `extensions` calls installed: the LAST call of each kind, because a
/// handler calling one twice states the filter it ends with.
fn installed(calls: &[ExtensionCall]) -> Installed {
    let group_of = |name: &str| {
        calls
            .iter()
            .rfind(|call| call.name == name)
            .map(|call| filter_group(&call.argument()))
    };
    Installed {
        filter: group_of(SET_SUBSCRIPTION_FILTER),
        invalidation_filter: group_of(SET_SUBSCRIPTION_INVALIDATION_FILTER),
    }
}

/// The group of filter objects a stated filter carries: the `filterGroup` member of the
/// object a handler passed, or the value itself where it passed the group as a list.
fn filter_group(stated: &Json) -> Json {
    match stated.get(FILTER_GROUP_MEMBER) {
        Some(group) => group.clone(),
        None => stated.clone(),
    }
}

/// Whether `filter` accepts `published`: a subscription with no filter receives every
/// publication on its field, and one with a filter receives a publication that satisfies ANY
/// of the filter objects of its group.
///
/// A group with no filter object at all accepts nothing: a handler that installed an empty
/// group asked for a subscription nothing satisfies, which is not the same as asking for no
/// filter.
pub fn accepts(filter: Option<&Json>, published: &Json) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    let Some(group) = filter.as_array() else {
        return false;
    };
    group.iter().any(|object| object_holds(object, published))
}

/// Whether every filter of one filter object holds for `published`. An object stating no
/// filter holds for nothing, for the reason an empty group accepts nothing.
fn object_holds(object: &Json, published: &Json) -> bool {
    let filters = object
        .get(FILTERS_MEMBER)
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    !filters.is_empty()
        && filters
            .iter()
            .all(|filter| filter_holds(filter, published))
}

/// Whether ONE filter holds: the member of the publication its `fieldName` addresses,
/// compared with its `value` under its `operator`.
fn filter_holds(filter: &Json, published: &Json) -> bool {
    let Some(field_name) = filter.get(FIELD_NAME_MEMBER).and_then(Json::as_str) else {
        return false;
    };
    let Some(operator) = filter.get(OPERATOR_MEMBER).and_then(Json::as_str) else {
        return false;
    };
    let wanted = filter.get(VALUE_MEMBER).unwrap_or(&Json::Null);
    let held = member(published, field_name);
    holds(operator, held, wanted)
}

/// The member `path` addresses of `published`: a member of the publication, nested members
/// with `.` between the names. `None` where the publication carries no such member, which no
/// comparing operator holds for.
fn member<'a>(published: &'a Json, path: &str) -> Option<&'a Json> {
    let mut value = published;
    for name in path.split('.') {
        value = value.get(name)?;
    }
    Some(value)
}

/// Whether `held` satisfies `wanted` under `operator`, by the operator table the AppSync
/// developer guide's enhanced-subscription-filtering section publishes:
/// `eq`, `ne`, `le`, `lt`, `ge`, `gt`, `contains`, `notContains`, `beginsWith`, `in`,
/// `notIn`, `between` and `containsAny`.
///
/// An operator the guide does not publish holds for nothing: a filter this service cannot
/// evaluate is not one it may ignore, because ignoring it would deliver what the subscriber
/// asked not to receive. A publication carrying no such member satisfies no operator either,
/// with the two NEGATED operators the exception they are: a member that is not there holds
/// neither the value nor the element the filter names.
fn holds(operator: &str, held: Option<&Json>, wanted: &Json) -> bool {
    let Some(held) = held else {
        return matches!(operator, "ne" | "notContains" | "notIn");
    };
    match operator {
        "eq" => held == wanted,
        "ne" => held != wanted,
        "le" | "lte" => ordered(held, wanted).is_some_and(|order| order.is_le()),
        "lt" => ordered(held, wanted).is_some_and(|order| order.is_lt()),
        "ge" | "gte" => ordered(held, wanted).is_some_and(|order| order.is_ge()),
        "gt" => ordered(held, wanted).is_some_and(|order| order.is_gt()),
        "contains" => contains(held, wanted),
        "notContains" => !contains(held, wanted),
        "beginsWith" => match (held.as_str(), wanted.as_str()) {
            (Some(held), Some(prefix)) => held.starts_with(prefix),
            _ => false,
        },
        "in" => within(held, wanted),
        "notIn" => !within(held, wanted),
        "between" => match wanted.as_array().map(Vec::as_slice) {
            Some([low, high]) => {
                ordered(held, low).is_some_and(|order| order.is_ge())
                    && ordered(held, high).is_some_and(|order| order.is_le())
            }
            _ => false,
        },
        "containsAny" => match (held.as_array(), wanted.as_array()) {
            (Some(held), Some(wanted)) => wanted.iter().any(|element| held.contains(element)),
            _ => false,
        },
        _ => false,
    }
}

/// How `held` orders against `wanted`, for the four comparing operators: two numbers compare
/// as numbers and two strings as text. Values of two different kinds do not compare at all,
/// so no ordering operator holds for them.
fn ordered(held: &Json, wanted: &Json) -> Option<::std::cmp::Ordering> {
    match (held, wanted) {
        (Json::Number(held), Json::Number(wanted)) => held
            .as_f64()
            .zip(wanted.as_f64())
            .and_then(|(held, wanted)| held.partial_cmp(&wanted)),
        (Json::String(held), Json::String(wanted)) => Some(held.cmp(wanted)),
        _ => None,
    }
}

/// Whether `held` contains `wanted`: a substring of a string, or an element of a list.
fn contains(held: &Json, wanted: &Json) -> bool {
    match (held, wanted) {
        (Json::String(held), Json::String(wanted)) => held.contains(wanted.as_str()),
        (Json::Array(held), wanted) => held.contains(wanted),
        _ => false,
    }
}

/// Whether `held` is one of the values the filter listed.
fn within(held: &Json, wanted: &Json) -> bool {
    wanted
        .as_array()
        .is_some_and(|listed| listed.contains(held))
}

/// End every subscription the invalidations an executed operation RAISED name: those of the
/// field each one names whose own invalidation filter accepts that invalidation's payload.
///
/// `raised` is the request's own set of distinct invalidations ([`Invalidations`]), so what is
/// raised here is what the request was allowed to raise and never more than the cap
/// ([`MAX_INVALIDATIONS_PER_REQUEST`]).
///
/// A subscription that installed NO invalidation filter is left alone: invalidation reaches
/// the subscriptions whose subscribe-time handler said which payloads end them. Each
/// invalidated subscription is forgotten BEFORE its `complete` frame is queued, so no
/// publication of the same operation can still be delivered to a subscription this call
/// ended, and the frame is written through the queue its connection's own task owns — the
/// same path a delivery takes (`super::subscriptions`).
pub async fn invalidated(context: &PlaneContext, raised: &[Invalidation]) {
    let mut ended = false;
    for one in raised {
        let payload = &one.payload;
        let subscriptions = context
            .state
            .lock()
            .graphql_data_plane
            .deliveries(&context.api_id, &one.field);
        for (subscription_id, frames, subscription) in subscriptions {
            // A subscription with no invalidation filter is not invalidated, so the absence
            // of one is not read as a filter that accepts everything.
            let invalidated = subscription
                .invalidation_filter
                .as_ref()
                .is_some_and(|filter| accepts(Some(filter), payload));
            if !invalidated {
                continue;
            }
            context
                .state
                .lock()
                .graphql_data_plane
                .end_subscription(&context.api_id, &subscription_id);
            ended = true;
            if frames
                .try_send(super::realtime::complete_frame(&subscription_id))
                .is_err()
            {
                ::tracing::warn!(
                    api_id = %context.api_id,
                    %subscription_id,
                    "a subscriber is not reading its socket; an invalidation was not written to it"
                );
            }
            ::tokio::task::yield_now().await;
        }
    }
    // An invalidation that ended subscriptions changed what the subscription GAUGE reads, so
    // the API reports the reading it now holds rather than waiting for the next sample
    // ([`super::metrics`]). It is not an unsubscribe: no subscriber asked for it, so nothing
    // of `UnsubscribeSuccess` is counted for one.
    if ended {
        context.metrics.sampled(context.connection_counts());
    }
}

#[cfg(test)]
mod tests {
    //! The pure rules this module owns: the operator table, how a group of filter objects
    //! composes, and the cap on how many UNIQUE invalidations one request may raise. The
    //! subscribe-time run and the invalidation are pinned end to end over a real socket in
    //! `tests/all/graphql_api_subscription_filtering.rs`, and the cap's answer to a client in
    //! `tests/all/graphql_api_subscription_rules.rs`.

    use super::*;
    use ::serde_json::json;

    /// A filter group of ONE object carrying one filter.
    fn one(field_name: &str, operator: &str, value: Json) -> Json {
        json!([{"filters": [
            {"fieldName": field_name, "operator": operator, "value": value},
        ]}])
    }

    /// RULE: every operator the guide publishes decides a filter from the publication's own
    /// member and the filter's value, and an operator it does not publish holds for nothing.
    #[test]
    fn the_operator_table_decides_one_filter() {
        // One row per published operator, each tested on a value it holds for and one it
        // does not, plus the kinds it cannot compare and an operator off the table.
        let rows: &[(&str, &str, Json, Json, bool)] = &[
            ("eq on an equal string", "eq", json!("alpha"), json!("alpha"), true),
            ("eq on a different string", "eq", json!("alpha"), json!("beta"), false),
            ("eq on an equal number", "eq", json!(3), json!(3), true),
            ("ne on a different string", "ne", json!("alpha"), json!("beta"), true),
            ("ne on an equal string", "ne", json!("alpha"), json!("alpha"), false),
            ("lt below the value", "lt", json!(2), json!(3), true),
            ("lt at the value", "lt", json!(3), json!(3), false),
            ("le at the value", "le", json!(3), json!(3), true),
            ("gt above the value", "gt", json!(4), json!(3), true),
            ("gt at the value", "gt", json!(3), json!(3), false),
            ("ge at the value", "ge", json!(3), json!(3), true),
            ("lt across kinds", "lt", json!("3"), json!(3), false),
            ("contains a substring", "contains", json!("alphabet"), json!("pha"), true),
            ("contains a substring it lacks", "contains", json!("alphabet"), json!("zip"), false),
            ("contains a list element", "contains", json!(["a", "b"]), json!("b"), true),
            ("notContains a substring it lacks", "notContains", json!("alphabet"), json!("zip"), true),
            ("notContains a substring it has", "notContains", json!("alphabet"), json!("pha"), false),
            ("beginsWith the prefix", "beginsWith", json!("alpha"), json!("alp"), true),
            ("beginsWith another prefix", "beginsWith", json!("alpha"), json!("bet"), false),
            ("in the listed values", "in", json!("b"), json!(["a", "b"]), true),
            ("in values it is not among", "in", json!("c"), json!(["a", "b"]), false),
            ("notIn values it is not among", "notIn", json!("c"), json!(["a", "b"]), true),
            ("notIn the listed values", "notIn", json!("b"), json!(["a", "b"]), false),
            ("between the two bounds", "between", json!(5), json!([1, 10]), true),
            ("between, at the lower bound", "between", json!(1), json!([1, 10]), true),
            ("between, at the upper bound", "between", json!(10), json!([1, 10]), true),
            ("between, past the upper bound", "between", json!(11), json!([1, 10]), false),
            ("containsAny one shared element", "containsAny", json!(["a", "b"]), json!(["b", "c"]), true),
            ("containsAny no shared element", "containsAny", json!(["a", "b"]), json!(["c"]), false),
            ("an operator off the table", "matches", json!("alpha"), json!("alpha"), false),
        ];
        for (case, operator, held, wanted, expected) in rows {
            let filter = one("channel", operator, wanted.clone());
            let published = json!({"channel": held.clone()});
            let actual = accepts(Some(&filter), &published);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual} for {published} under {filter}"
            );
        }
    }

    /// RULE: a publication satisfies a group when it satisfies ANY of its objects, and an
    /// object when EVERY filter of it holds; no filter at all accepts everything, and an
    /// empty group accepts nothing.
    #[test]
    fn a_group_composes_its_objects_and_their_filters() {
        let two_filters = json!([{"filters": [
            {"fieldName": "channel", "operator": "eq", "value": "alpha"},
            {"fieldName": "level", "operator": "gt", "value": 2},
        ]}]);
        let two_objects = json!([
            {"filters": [{"fieldName": "channel", "operator": "eq", "value": "alpha"}]},
            {"filters": [{"fieldName": "channel", "operator": "eq", "value": "beta"}]},
        ]);
        let nested = json!([{"filters": [
            {"fieldName": "post.channel", "operator": "eq", "value": "alpha"},
        ]}]);
        // The rows differ along how many objects the group has, how many filters an object
        // has, whether the member is nested, and whether a filter is installed at all.
        let rows: &[(&str, Option<Json>, Json, bool)] = &[
            ("no filter at all", None, json!({"channel": "beta"}), true),
            ("an empty group", Some(json!([])), json!({"channel": "alpha"}), false),
            (
                "both filters of one object hold",
                Some(two_filters.clone()),
                json!({"channel": "alpha", "level": 3}),
                true,
            ),
            (
                "one filter of the object fails",
                Some(two_filters.clone()),
                json!({"channel": "alpha", "level": 1}),
                false,
            ),
            (
                "a member the publication lacks",
                Some(two_filters),
                json!({"channel": "alpha"}),
                false,
            ),
            (
                "the first of two objects holds",
                Some(two_objects.clone()),
                json!({"channel": "alpha"}),
                true,
            ),
            (
                "the second of two objects holds",
                Some(two_objects.clone()),
                json!({"channel": "beta"}),
                true,
            ),
            (
                "neither object holds",
                Some(two_objects),
                json!({"channel": "gamma"}),
                false,
            ),
            (
                "a nested member the filter addresses",
                Some(nested.clone()),
                json!({"post": {"channel": "alpha"}}),
                true,
            ),
            (
                "a nested member with another value",
                Some(nested),
                json!({"post": {"channel": "beta"}}),
                false,
            ),
        ];
        for (case, filter, published, expected) in rows {
            let actual = accepts(filter.as_ref(), published);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual} for {published}"
            );
        }
    }

    /// RULE: a handler's stated filter is read from its `filterGroup`, and the LAST call of
    /// each kind is the one installed.
    #[test]
    fn the_last_stated_filter_of_each_kind_is_installed() {
        let calls = vec![
            ExtensionCall {
                name: SET_SUBSCRIPTION_FILTER.to_string(),
                argument: json!({"filterGroup": [{"filters": [
                    {"fieldName": "channel", "operator": "eq", "value": "first"},
                ]}]})
                .to_string(),
            },
            ExtensionCall {
                name: SET_SUBSCRIPTION_FILTER.to_string(),
                argument: json!({"filterGroup": [{"filters": [
                    {"fieldName": "channel", "operator": "eq", "value": "last"},
                ]}]})
                .to_string(),
            },
            ExtensionCall {
                name: SET_SUBSCRIPTION_INVALIDATION_FILTER.to_string(),
                argument: json!({"filterGroup": [{"filters": [
                    {"fieldName": "group", "operator": "eq", "value": "A"},
                ]}]})
                .to_string(),
            },
        ];
        let installed = installed(&calls);
        assert!(
            accepts(installed.filter.as_ref(), &json!({"channel": "last"})),
            "case the last stated filter: expected the publication of the last call to be \
             accepted, got {:?}",
            installed.filter
        );
        assert!(
            !accepts(installed.filter.as_ref(), &json!({"channel": "first"})),
            "case the superseded filter: expected the first call's publication to be \
             rejected, got {:?}",
            installed.filter
        );
        assert!(
            accepts(installed.invalidation_filter.as_ref(), &json!({"group": "A"}))
                && !accepts(installed.invalidation_filter.as_ref(), &json!({"group": "B"})),
            "case the invalidation filter: expected only group A to be accepted, got {:?}",
            installed.invalidation_filter
        );
    }

    /// One `invalidateSubscriptions` call over `field` carrying `payload`.
    fn invalidates(field: &str, payload: Json) -> ExtensionCall {
        ExtensionCall {
            name: INVALIDATE_SUBSCRIPTIONS.to_string(),
            argument: json!({"subscriptionField": field, "payload": payload}).to_string(),
        }
    }

    /// `count` calls over one subscription field, each carrying a payload of its own.
    fn over_slots(count: usize) -> Vec<ExtensionCall> {
        (0..count)
            .map(|slot| invalidates("onRevoke", json!({"slot": slot})))
            .collect()
    }

    /// RULE: one request raises up to [`MAX_INVALIDATIONS_PER_REQUEST`] UNIQUE invalidations
    /// — unique in the subscription field together with the payload — and the call that would
    /// raise one past that is refused, while a call repeating an entry the set already holds
    /// raises nothing new and is not refused.
    #[test]
    fn a_request_raises_up_to_the_cap_of_unique_invalidations() {
        /// One row: the calls one request's runs stated, whether a call fell past the cap, and
        /// how many invalidations the request raised.
        struct Row {
            case: &'static str,
            calls: Vec<ExtensionCall>,
            past: bool,
            raised: usize,
        }
        let cap = MAX_INVALIDATIONS_PER_REQUEST;
        // The rows differ along HOW MANY calls were stated (none, below the cap, at it, one
        // past it, far past it), along WHAT makes two calls distinct (the payload, the
        // subscription field), and along the calls that count for nothing: a repeat of an
        // entry already held, a call of another `extensions` function, and one naming no
        // subscription field at all.
        let rows = vec![
            Row {
                case: "no call at all",
                calls: Vec::new(),
                past: false,
                raised: 0,
            },
            Row {
                case: "one below the cap",
                calls: over_slots(cap - 1),
                past: false,
                raised: cap - 1,
            },
            Row {
                case: "at the cap",
                calls: over_slots(cap),
                past: false,
                raised: cap,
            },
            Row {
                case: "one past the cap",
                calls: over_slots(cap + 1),
                past: true,
                raised: cap,
            },
            Row {
                case: "far past the cap",
                calls: over_slots(cap + 4),
                past: true,
                raised: cap,
            },
            Row {
                case: "one payload over one field more than the cap",
                calls: (0..=cap)
                    .map(|which| invalidates(&format!("onRevoke{which}"), json!({"slot": 0})))
                    .collect(),
                past: true,
                raised: cap,
            },
            Row {
                case: "the same call stated far more often than the cap",
                calls: (0..=cap + 2)
                    .map(|_| invalidates("onRevoke", json!({"slot": 0})))
                    .collect(),
                past: false,
                raised: 1,
            },
            Row {
                case: "the cap's own payloads, each stated twice",
                calls: over_slots(cap)
                    .into_iter()
                    .chain(over_slots(cap))
                    .collect(),
                past: false,
                raised: cap,
            },
            Row {
                case: "the cap's calls with the other extensions between them",
                calls: over_slots(cap)
                    .into_iter()
                    .flat_map(|call| {
                        [
                            ExtensionCall {
                                name: SET_SUBSCRIPTION_FILTER.to_string(),
                                argument: json!({"filterGroup": []}).to_string(),
                            },
                            call,
                        ]
                    })
                    .collect(),
                past: false,
                raised: cap,
            },
            Row {
                case: "a call naming no subscription field",
                calls: vec![ExtensionCall {
                    name: INVALIDATE_SUBSCRIPTIONS.to_string(),
                    argument: json!({"payload": {"slot": 0}}).to_string(),
                }],
                past: false,
                raised: 0,
            },
        ];
        for row in rows {
            let mut invalidations = Invalidations::default();
            let past = invalidations.take(&row.calls);
            assert_eq!(
                past, row.past,
                "case {:?}: expected past the cap to be {}, got {past}",
                row.case, row.past
            );
            let raised = invalidations.raised().len();
            assert_eq!(
                raised, row.raised,
                "case {:?}: expected {} invalidations raised, got {raised} ({:?})",
                row.case,
                row.raised,
                invalidations.raised()
            );
        }
    }

    /// RULE: the set is the whole REQUEST's — the calls of each field it resolves are counted
    /// against the one cap, each call once however often the record is read — and a call past
    /// the cap raises nothing while a repeat of an entry already held is still not past it.
    #[test]
    fn the_cap_is_counted_over_the_whole_request() {
        let mut record: Vec<ExtensionCall> = Vec::new();
        let mut invalidations = Invalidations::default();
        // The first field raises three of them.
        record.extend(over_slots(3));
        let past = invalidations.take(&record);
        assert!(
            !past,
            "case three invalidations: expected the cap not to be reached, got {past}"
        );
        // Reading the same record again counts nothing twice.
        let past = invalidations.take(&record);
        assert_eq!(
            (past, invalidations.raised().len()),
            (false, 3),
            "case the record read again: expected the three already taken and no refusal, got \
             {:?}",
            invalidations.raised()
        );
        // A second field raises two more, which brings the request to the cap.
        record.push(invalidates("onRevoke", json!({"slot": 100})));
        record.push(invalidates("onOther", json!({"slot": 0})));
        let past = invalidations.take(&record);
        assert_eq!(
            (past, invalidations.raised().len()),
            (false, MAX_INVALIDATIONS_PER_REQUEST),
            "case at the cap: expected the cap reached and no refusal, got {:?}",
            invalidations.raised()
        );
        // A third field raising a further unique one falls past it, and raises nothing.
        record.push(invalidates("onRevoke", json!({"slot": 101})));
        let past = invalidations.take(&record);
        assert_eq!(
            (past, invalidations.raised().len()),
            (true, MAX_INVALIDATIONS_PER_REQUEST),
            "case one past the cap: expected the refusal and nothing more raised, got {:?}",
            invalidations.raised()
        );
        // And a field repeating an entry the set already holds is not past the cap.
        record.push(invalidates("onRevoke", json!({"slot": 0})));
        let past = invalidations.take(&record);
        assert!(
            !past,
            "case a repeated invalidation: expected no refusal, got {past}"
        );
    }

    /// RULE: the refusal states the cap and nothing of the request.
    #[test]
    fn the_refusal_states_the_cap() {
        let message = too_many_invalidations_message();
        assert_eq!(
            message, "Only 5 subscription invalidations are allowed per request.",
            "case the refusal's wording: expected AppSync's own sentence, got {message:?}"
        );
    }
}
