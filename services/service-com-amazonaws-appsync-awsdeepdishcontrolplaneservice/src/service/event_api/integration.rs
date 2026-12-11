// SPDX-License-Identifier: CC0-1.0

//! The INTEGRATION a channel namespace's handler configuration names, RUN: the data source
//! `ChannelNamespace$handlerConfigs` points one of the namespace's handlers at is CALLED on
//! every call of that handler's operation, and what it answers is what the operation does.
//!
//! `HandlerConfigs` is "the configuration for the `OnPublish` and `OnSubscribe` handlers",
//! each a `HandlerConfig` of a required `behavior` (`CODE` or `DIRECT`) and a required
//! `integration` naming "the unique name of the data source that has been configured on the
//! API" (`smithy_query(query="shape", shape="HandlerConfigs,HandlerConfig,Integration")`).
//! The data source named is the very resource `CreateDataSource` creates under that `Api`
//! (`crate::state::ComAmazonawsAppsyncAwsdeepdishcontrolplaneserviceState::data_sources_of`),
//! which is why the namespace's create and update refuse a name the API does not hold
//! (`crate::state::handler_configs_refusal`) — a configuration that stores a reference
//! nothing resolves could run nothing.
//!
//! So a publish to a namespace that configures its `onPublish` handler reaches that data
//! source, and the events it carries become what the data source's own service holds: there
//! is no second reading of a data source here, no request built from the data source's TEXT
//! and no answer synthesised. Each type is reached through the ONE hop this service already
//! makes for it — `crate::service::graphql_api::lambda`, `::dynamodb`, `::event_bridge`,
//! `::http_endpoint` and `::relational_database`, all made in process over the transport the
//! API was created with — because a data source is a resource of the API rather than of one
//! API family's plane ([`crate::service::graphql_api::PlaneContext::for_data_source_hops`]).
//!
//! # What the `behavior` decides: WHO forms the call
//!
//! * `CODE` — the namespace's own `codeHandlers` form it. The handler for an operation is
//!   then the PAIR of functions AppSync's own integrated handlers export, `request` and
//!   `response` of the handler object ([`REQUEST_FUNCTION`], [`RESPONSE_FUNCTION`]): the
//!   request function returns the data source's request object, the data source is called
//!   with exactly that object, and the response function is handed its answer as
//!   `ctx.result` and returns the events to publish. Both run in the APPSYNC_JS runtime this
//!   service already runs a resolver's `code` in (`crate::ops::evaluate_code::appsync_js`),
//!   so the handler reaches the same `util` library and the same request builders
//!   (`@aws-appsync/utils/dynamodb`) an AppSync handler is written with.
//! * `DIRECT` — AppSync forms it: the publish's own context document is handed to the data
//!   source as the call, and what the data source answers is the events to publish. For a
//!   data source that IS a function that is the direct invocation — the function is invoked
//!   with the publish document and returns the events — and no handler code runs at all.
//!
//! Either way the ANSWER is read as the events to publish, exactly as the answer of a
//! namespace's own code handler is ([`super::publish`]), so one reading decides what a
//! publish accepted, refused and delivered whether or not an integration was configured.
//!
//! # A call the data source REFUSED
//!
//! A refusal the called service ANSWERED is an answer the handler is handed, not the end of the
//! publish. Under `CODE` the response function runs whether the call was answered or refused —
//! it is the only place the namespace's own code can turn a data source's refusal into the
//! answer its clients read (a retry, a domain sentence, a batch split) — and which of the two
//! it was shows in what it reads: `ctx.result` for a call that answered, and `ctx.error` for one
//! that was refused, carrying the class the refusing service's errors are reported under and
//! that service's own sentence ([`CallRefusal`]), exactly as a resolver's response half reads
//! one. Whatever the half then returns for each event is what the publish reports for it. Only
//! where nothing of the namespace's code can read the refusal is the refusal itself what the
//! publish reports: a handler declaring no response function, `DIRECT`, where no code formed the
//! call either, and a refusal no call was made for at all ([`data_source_role::call_was_made`]),
//! which the handler has no answer to decide anything about.

use ::std::collections::BTreeMap;

use ::serde_json::Value as Json;

use super::handlers::HandlerRun;
use super::PlaneContext;
use crate::ops::evaluate_code::appsync_js::{self, Outcome};
use crate::ops::types::HandlerConfig;
use crate::service::graphql_api::execution::LAMBDA_INVOCATION_ERROR_TYPE;
use crate::service::graphql_api::{
    data_source_role, dynamodb, event_bridge, http_endpoint, lambda, relational_database,
};
use crate::state::DataSourceRecord;

/// The two values `HandlerBehavior` carries
/// (`smithy_query(query="shape", shape="HandlerBehavior")`): whether the namespace's own code
/// forms the call the integration serves, or AppSync hands the data source the operation's
/// own document.
pub const CODE_BEHAVIOR: &str = "CODE";
pub const DIRECT_BEHAVIOR: &str = "DIRECT";

/// The two functions a handler with an integration is the PAIR of, by the names AppSync's own
/// integrated handlers export them under: `onPublish.request` returns the data source's
/// request object and `onPublish.response` reads its answer.
pub const REQUEST_FUNCTION: &str = "request";
pub const RESPONSE_FUNCTION: &str = "response";

/// The `DataSourceType` of a data source AppSync resolves against WITHOUT leaving itself:
/// `NONE` is "There is no data source" (`DataSource$type`), so the request's own `payload` is
/// the answer.
const LOCAL_DATA_SOURCE: &str = "NONE";

/// The `DataSourceType` of a data source that IS a function of AWS Lambda — "the data source
/// is an Lambda function" (`DataSource$type`) — which a call reaches by INVOKING it.
const LAMBDA_DATA_SOURCE: &str = "AWS_LAMBDA";

/// The `DataSourceType` of a data source whose resource is a DynamoDB TABLE.
const DYNAMODB_DATA_SOURCE: &str = "AMAZON_DYNAMODB";

/// The `DataSourceType` of a data source whose resource is an EVENT BUS.
const EVENT_BRIDGE_DATA_SOURCE: &str = "AMAZON_EVENTBRIDGE";

/// The `DataSourceType` of a data source that is an HTTP ENDPOINT.
const HTTP_DATA_SOURCE: &str = crate::state::HTTP_DATA_SOURCE_TYPE;

/// The `DataSourceType` of a data source whose resource is a relational DATABASE.
const RELATIONAL_DATABASE_DATA_SOURCE: &str = crate::state::RELATIONAL_DATABASE_TYPE;

/// The member a data source's request object carries the value the call is MADE WITH under,
/// which for a data source that is a function is the event it is invoked with: AppSync's
/// Lambda data-source request is `{"version", "operation", "payload"}` and the `payload` IS
/// that event.
const PAYLOAD_MEMBER: &str = "payload";

/// The `InvokeType` that does NOT wait for the function's answer: "Event" invocations are
/// made and not waited on, so what such a function returns decides nothing
/// (`smithy_query(query="shape", shape="InvokeType")`, `LambdaConfig$invokeType`).
const EVENT_INVOKE_TYPE: &str = "EVENT";

/// The member the response half of a handler reads the data source's answer off its context:
/// `ctx.result`, which is what a resolver's response function reads too.
const RESULT_MEMBER: &str = "result";

/// The member it reads what WENT WRONG with that call off: `ctx.error`, carrying the
/// `message` of the refusal and the `type` it is of, which is the one member a handler reads
/// to turn a data source's refusal into its own answer — the same member a resolver's
/// response half reads it off ([`crate::service::graphql_api::execution`]).
const ERROR_MEMBER: &str = "error";

/// What one of a namespace's handlers is configured to do, as the publish path resolved it
/// under the one pass of the store it makes.
///
/// The data source is COPIED OUT of the API's own records, so the call is made against the
/// configuration the data source carries at the instant the publish arrived, and a data
/// source the API no longer holds (deleted after the namespace was configured) is carried as
/// `None` rather than as a name to resolve later.
#[derive(Debug, Clone)]
pub struct Configured {
    /// `HandlerConfig$behavior`: `CODE` or `DIRECT`.
    pub behavior: String,
    /// `Integration$dataSourceName`, kept for the sentence a call that reached no data source
    /// states.
    pub data_source_name: String,
    /// The data source that name resolves to, or `None` when the API holds none under it.
    pub data_source: Option<DataSourceRecord>,
    /// `Integration$lambdaConfig.invokeType`, the invocation type a Lambda integration is
    /// made with, or `None` for one that names none.
    pub invoke_type: Option<String>,
}

impl Configured {
    /// The configuration `handler` states, resolved against the data sources `data_sources`
    /// the API holds.
    pub fn of(
        handler: &HandlerConfig,
        data_sources: &BTreeMap<String, DataSourceRecord>,
    ) -> Self {
        let name = handler.integration.data_source_name.clone();
        Self {
            behavior: handler.behavior.clone(),
            data_source: data_sources.get(&name).cloned(),
            data_source_name: name,
            invoke_type: handler
                .integration
                .lambda_config
                .as_ref()
                .and_then(|configured| configured.invoke_type.clone()),
        }
    }
}

/// Run the `onPublish` handler CONFIGURATION `configured` over the publish `handler_context`
/// describes, and answer what it came to as the events to publish.
///
/// The answer is a [`HandlerRun`], the same reading a namespace's own code handler is
/// answered through, so the publish path interprets one outcome whether the events were
/// decided by code alone, by code around a data source, or by the data source itself.
///
/// A data source that was CALLED and REFUSED the call is not the end of the handler: the
/// refusal is handed to the handler's own `ctx.error` — the class the refusal is of and the
/// sentence the called service worded it with — and the RESPONSE half still runs over it,
/// so whatever that half returns is what the publish reports for each event. It is the one
/// place an application turns such a refusal into its own answer, and it is the same reading
/// a resolver's step takes of its own data source
/// ([`crate::service::graphql_api::data_source_role::call_was_made`] tells the two apart):
/// only a refusal NO call was made for — a request object the data source cannot act on, an
/// integration naming a resource nothing resolves — fails the publish, because there is no
/// answer for a handler to decide anything about.
pub async fn on_publish(
    context: &PlaneContext,
    configured: &Configured,
    code_handlers: Option<&str>,
    handler_context: &Json,
) -> HandlerRun {
    // A data source the API no longer holds is not a call that can be made: the namespace
    // names an integration whose resource is gone, and the events it was given are reported
    // as the ones it could not accept rather than published as though it had run.
    let Some(source) = configured.data_source.as_ref() else {
        return HandlerRun::Failed(no_data_source_message(&configured.data_source_name));
    };
    if configured.behavior == DIRECT_BEHAVIOR {
        // AppSync forms the call itself: the publish's own document IS what the data source
        // is called with, and what it answers is the events to publish. There is no handler
        // code in this behavior, so there is no response half for a refusal to reach.
        return match called(context, configured, source, handler_context).await {
            Ok(answered) => HandlerRun::Returned(answered),
            Err(refused) => HandlerRun::Failed(refused.message),
        };
    }
    // `CODE`: the namespace's own code forms the call. A namespace carrying no code at all
    // declares no handler to form one with, so the publish is served the way a namespace with
    // no handler serves it.
    let Some(code) = code_handlers else {
        return HandlerRun::NotDeclared;
    };
    let requested = match evaluated(code, REQUEST_FUNCTION, handler_context).await {
        Mapped::Returned(returned) => returned,
        // The request half ENDED the handler — `runtime.earlyReturn`, or a handler that is a
        // plain function rather than the pair an integration is served by: the data source is
        // not called and what was returned is the events to publish.
        Mapped::Ended(returned) => return HandlerRun::Returned(returned),
        Mapped::NotDeclared => return HandlerRun::NotDeclared,
        Mapped::Refused => return HandlerRun::Refused,
        Mapped::Failed(reason) => return HandlerRun::Failed(reason),
    };
    let answered = match called(context, configured, source, &requested).await {
        Ok(answered) => Answered::Result(answered),
        // A call the data source's own service answered with a REFUSAL is what the handler's
        // response half decides; one no call was made for is not.
        Err(refused) if refused.made => Answered::Refused(refused),
        Err(refused) => return HandlerRun::Failed(refused.message),
    };
    // The response half is handed the call's answer as its own `ctx.result` and what went
    // wrong with it as its own `ctx.error`, which are the two members a response function
    // reads a call's outcome off.
    let mut response_context = handler_context.clone();
    if let Some(members) = response_context.as_object_mut() {
        members.insert(RESULT_MEMBER.to_string(), answered.result());
        members.insert(ERROR_MEMBER.to_string(), answered.reported());
    }
    match evaluated(code, RESPONSE_FUNCTION, &response_context).await {
        Mapped::Returned(returned) | Mapped::Ended(returned) => HandlerRun::Returned(returned),
        // A handler whose request half ran and whose response half is not declared published
        // what the call answered: there is nothing else left to read it with — and nothing to
        // read a refusal with either, so a refused call is what the publish failed on.
        Mapped::NotDeclared => match answered {
            Answered::Result(result) => HandlerRun::Returned(result),
            Answered::Refused(refused) => HandlerRun::Failed(refused.message),
        },
        Mapped::Refused => HandlerRun::Refused,
        Mapped::Failed(reason) => HandlerRun::Failed(reason),
    }
}

/// What ONE data-source call came to: the result it answered, or the refusal it answered
/// instead.
enum Answered {
    /// The data source answered this result.
    Result(Json),
    /// The data source was called and REFUSED the call.
    Refused(CallRefusal),
}

impl Answered {
    /// The response half's own `ctx.result`: the value the call answered, and the value a
    /// refusal reports BESIDE its sentence — the row an unresolved condition reports as the
    /// server holds it, the per-entry reasons a cancelled transaction carries — for one that
    /// reports any. `null` for a refusal that reports none: a call that failed produced no
    /// value.
    fn result(&self) -> Json {
        match self {
            Self::Result(result) => result.clone(),
            Self::Refused(refused) => refused
                .result
                .as_deref()
                .cloned()
                .unwrap_or(Json::Null),
        }
    }

    /// The response half's own `ctx.error`: the `message` of what went wrong and the `type` it
    /// is of, which is what a handler reads to decide the events itself. `null` for a call
    /// that answered, which went wrong in no way.
    fn reported(&self) -> Json {
        match self {
            Self::Result(_) => Json::Null,
            Self::Refused(refused) => ::serde_json::json!({
                "message": refused.message,
                "type": refused.error_type.clone(),
            }),
        }
    }
}

/// Why one data-source call did not answer a result.
struct CallRefusal {
    /// The sentence the call did not answer with, as the service that refused it worded it.
    message: String,
    /// The class the refusal is of, which is what `ctx.error.type` carries, or `None` for a
    /// refusal no class was stated for.
    error_type: Option<String>,
    /// What the refusal reports BESIDE its sentence, or `None` for one reporting nothing of
    /// its own.
    ///
    /// BOXED: a refusal travels as the `Err` of every reading of a call, so what it costs to
    /// carry one is paid by every one of those results.
    result: Option<Box<Json>>,
    /// Whether the data source was CALLED at all: a call that was made and refused is one the
    /// handler's response half decides, and a refusal no call was made for is not
    /// ([`on_publish`]).
    made: bool,
}

impl CallRefusal {
    /// A refusal of the call the data source's own service ANSWERED, or that the permissions
    /// the call was weighed against produced: whether it is one a call was made for follows
    /// the class it is of, under the ONE reading every calling data source of this service
    /// shares ([`data_source_role::call_was_made`]).
    fn answered(message: String, error_type: String, result: Option<Box<Json>>) -> Self {
        Self {
            message,
            made: data_source_role::call_was_made(&error_type),
            error_type: Some(error_type),
            result,
        }
    }

    /// A refusal a call WAS made for, whose class the refusing service stated (the error a
    /// function's own handler raised) or did not (a function this endpoint could not reach).
    fn invoked(message: String, error_type: Option<String>) -> Self {
        Self {
            message,
            error_type,
            result: None,
            made: true,
        }
    }

    /// A call that was never MADE: the integration names a resource nothing resolves, or a
    /// type this integration does not call, so no service answered anything about it.
    fn unmade(message: String) -> Self {
        Self {
            message,
            error_type: None,
            result: None,
            made: false,
        }
    }
}

/// What running ONE half of a handler came to.
enum Mapped {
    /// It returned, and this is the document it returned.
    Returned(Json),
    /// It ended the handler with the document it was handed, so no half after it runs.
    Ended(Json),
    /// The code declares no such half.
    NotDeclared,
    /// It reached `util.unauthorized`, which REFUSES the call.
    Refused,
    /// It did not return. The text is what the run came to.
    Failed(String),
}

/// Run `half` of the `onPublish` handler `code` declares over `context`.
///
/// The module the engine is given is the namespace's code plus [`HANDLER_EXPORTS`], the two
/// re-exports that bind the handler's own halves to the names the APPSYNC_JS runtime
/// evaluates ("the code defines the request and response functions"): the handler's code is
/// RUN as written — nothing of it is read, rewritten or interpreted here — and the re-exports
/// say which of its halves ran.
async fn evaluated(code: &str, half: &str, context: &Json) -> Mapped {
    let module = format!("{code}\n{HANDLER_EXPORTS}");
    let evaluation = appsync_js::evaluate(
        module,
        half.to_string(),
        context.clone(),
        Vec::new(),
        // A handler SERVING a channel answers this plane rather than a modelled output
        // member, so it is held to what a definition of this service may hold.
        appsync_js::MAX_FIELD_ANSWER_BYTES,
    )
    .await;
    match evaluation.outcome {
        Outcome::Returned(text) => read_half(&text),
        // A half that ended the step through `runtime.earlyReturn` ends the handler: the
        // value that call was handed is the handler's answer.
        Outcome::ReturnedEarly { result, .. } => match ::serde_json::from_str(&result) {
            Ok(returned) => Mapped::Ended(returned),
            Err(error) => Mapped::Failed(unreadable_answer_message(&error.to_string())),
        },
        Outcome::Raised {
            message,
            refused_the_field,
            ..
        } => match refused_the_field {
            true => Mapped::Refused,
            false => Mapped::Failed(message),
        },
        Outcome::Stopped(reason) => Mapped::Failed(reason),
        // The module the engine was given does not compile or exports no half to run, which
        // for the module above means the namespace's own code does not.
        Outcome::Faults(faults) => Mapped::Failed(
            faults
                .into_iter()
                .map(|fault| fault.value)
                .collect::<Vec<String>>()
                .join("; "),
        ),
    }
}

/// What one half answered: the ENVELOPE [`HANDLER_EXPORTS`] wraps it in, which says which of
/// the handler's halves ran.
fn read_half(text: &str) -> Mapped {
    let Ok(envelope) = ::serde_json::from_str::<Json>(text) else {
        return Mapped::Failed(unreadable_answer_message(text));
    };
    let form = envelope.get(FORM_MEMBER).and_then(Json::as_str);
    let value = || envelope.get(VALUE_MEMBER).cloned().unwrap_or(Json::Null);
    match form {
        Some(PAIR_FORM) => Mapped::Returned(value()),
        // The handler is a plain function rather than the pair an integration is served by,
        // so what it returned is the events to publish and nothing formed a call for the data
        // source ([`on_publish`] reads this as the handler having ended).
        Some(PLAIN_FORM) => Mapped::Ended(value()),
        Some(NO_HANDLER_FORM) | None => Mapped::NotDeclared,
        Some(_other) => Mapped::NotDeclared,
    }
}

/// The two re-exports the module one half runs in carries, beside the namespace's own code.
///
/// They bind the handler's own halves to the names the runtime evaluates and say which form
/// the handler takes — the `request`/`response` PAIR an integrated handler is, the plain
/// function a namespace with no integration writes, or no handler for this operation at all —
/// so one run both selects the half and reports the form. `typeof` is what asks: a module
/// that declares no `onPublish` at all is read as declaring no handler rather than failing on
/// an undefined name.
const HANDLER_EXPORTS: &str = r#"
const __appsyncHandler = function () {
    try {
        return typeof onPublish === "undefined" ? undefined : onPublish;
    } catch (unused) {
        return undefined;
    }
};
const __appsyncHalf = function (which, ctx) {
    const handler = __appsyncHandler();
    if (handler !== undefined && handler !== null && typeof handler[which] === "function") {
        return {form: "pair", value: handler[which](ctx)};
    }
    if (typeof handler === "function") {
        return {form: "plain", value: handler(ctx)};
    }
    return {form: "none"};
};
export const request = function (ctx) { return __appsyncHalf("request", ctx); };
export const response = function (ctx) { return __appsyncHalf("response", ctx); };
"#;

/// The members that envelope carries.
const FORM_MEMBER: &str = "form";
const VALUE_MEMBER: &str = "value";
/// The forms it reports: the handler is the pair of halves, it is a plain function, or the
/// code declares no handler for this operation.
const PAIR_FORM: &str = "pair";
const PLAIN_FORM: &str = "plain";
const NO_HANDLER_FORM: &str = "none";

/// Make the call `requested` asks for against `source` and answer what that data source's own
/// service answered, or the sentence it did not answer with.
///
/// ONE hop per type, each the hop this service already makes for that type, so a channel
/// namespace's integration and a resolver bound to the same data source reach the same
/// resource the same way and under the same permissions — the data source's own service role
/// included ("the system assumes this role when accessing the data source").
async fn called(
    context: &PlaneContext,
    configured: &Configured,
    source: &DataSourceRecord,
    requested: &Json,
) -> Result<Json, CallRefusal> {
    let calls = &context.calls;
    match source.r#type.as_str() {
        // "There is no data source": the request's own payload is its answer.
        LOCAL_DATA_SOURCE => Ok(payload_of(requested)),
        LAMBDA_DATA_SOURCE => invoked(context, configured, source, requested).await,
        DYNAMODB_DATA_SOURCE => {
            let dynamodb_config = source.dynamodb_config.as_ref();
            let delta_sync = dynamodb_config.and_then(|config| config.delta_sync_config.as_ref());
            dynamodb::answered(
                calls,
                &dynamodb::Configured {
                    name: &source.name,
                    table_name: dynamodb_config.map(|config| config.table_name.as_str()),
                    table_region: dynamodb_config.map(|config| config.aws_region.as_str()),
                    use_caller_credentials: dynamodb_config
                        .is_some_and(|config| config.use_caller_credentials),
                    service_role_arn: source.service_role_arn.as_deref(),
                    versioned: dynamodb_config.is_some_and(|config| config.versioned),
                    base_table_ttl: delta_sync.map_or(0, |delta| delta.base_table_ttl),
                    delta_sync_table: delta_sync
                        .and_then(|delta| delta.delta_sync_table_name.as_deref()),
                    delta_sync_table_ttl: delta_sync
                        .map_or(0, |delta| delta.delta_sync_table_ttl),
                },
                // A channel namespace's handler configures no conflict detection — a
                // `SyncConfig` belongs to a resolver — so the writes this call makes are
                // applied as they stand, and the three parts of a field's context a LAMBDA
                // conflict handler's event would carry are not a publish's to state.
                &dynamodb::versioned::Syncing {
                    detection: None,
                    handler: None,
                    handler_arn: None,
                    arguments: &Json::Null,
                    info: &Json::Null,
                    identity: &Json::Null,
                },
                // A publish presents the material the API's own authorization modes admit it
                // by rather than AWS credentials of a caller to act as, so a data source
                // configured for caller credentials has no principal here and refuses the
                // call itself.
                None,
                requested,
            )
            .await
            .map_err(|refused| {
                CallRefusal::answered(refused.message, refused.error_type, refused.data)
            })
        }
        EVENT_BRIDGE_DATA_SOURCE => event_bridge::published(
            calls,
            &event_bridge::Configured {
                name: &source.name,
                event_bus_arn: source
                    .event_bridge_config
                    .as_ref()
                    .map(|config| config.event_bus_arn.as_str()),
                service_role_arn: source.service_role_arn.as_deref(),
            },
            requested,
        )
        .await
        .map_err(|refused| CallRefusal::answered(refused.message, refused.error_type, None)),
        HTTP_DATA_SOURCE => {
            let http_config = source.http_config.as_ref();
            let authorization = http_config.and_then(|config| config.authorization_config.as_ref());
            let iam = authorization.and_then(|configured| configured.aws_iam_config.as_ref());
            http_endpoint::answered(
                calls,
                &http_endpoint::Configured {
                    name: &source.name,
                    endpoint: http_config.and_then(|config| config.endpoint.as_deref()),
                    authorization_type: authorization
                        .map(|configured| configured.authorization_type.as_str()),
                    signing_region: iam.and_then(|configured| configured.signing_region.as_deref()),
                    signing_service_name: iam
                        .and_then(|configured| configured.signing_service_name.as_deref()),
                    service_role_arn: source.service_role_arn.as_deref(),
                },
                requested,
            )
            .await
            .map_err(|refused| {
                CallRefusal::answered(refused.message, refused.error_type, None)
            })
        }
        RELATIONAL_DATABASE_DATA_SOURCE => {
            let relational = source.relational_database_config.as_ref();
            let endpoint = relational.and_then(|config| config.rds_http_endpoint_config.as_ref());
            relational_database::answered(
                calls,
                &relational_database::Configured {
                    name: &source.name,
                    source_type: relational
                        .and_then(|config| config.relational_database_source_type.as_deref()),
                    cluster_arn: endpoint
                        .and_then(|configured| configured.db_cluster_identifier.as_deref()),
                    secret_arn: endpoint
                        .and_then(|configured| configured.aws_secret_store_arn.as_deref()),
                    database_name: endpoint
                        .and_then(|configured| configured.database_name.as_deref()),
                    aws_region: endpoint.and_then(|configured| configured.aws_region.as_deref()),
                    service_role_arn: source.service_role_arn.as_deref(),
                },
                requested,
            )
            .await
            .map_err(|refused| {
                CallRefusal::answered(refused.message, refused.error_type, None)
            })
        }
        other => Err(CallRefusal::unmade(not_called_message(
            other,
            &source.name,
        ))),
    }
}

/// INVOKE the function `source` names with the event `requested` carries and answer what it
/// returned.
///
/// The invocation is made as a SESSION of the data source's own service role, through the ONE
/// Lambda hop this service makes ([`lambda`]), so a role whose trust policy withholds the
/// assume from this service — or whose documents do not admit the invocation — invokes
/// nothing, exactly as it does for a resolver bound to the same data source.
///
/// An `EVENT` invocation is not waited on, so what the function returns decides nothing: the
/// events the handler was given are what the publish then carries.
async fn invoked(
    context: &PlaneContext,
    configured: &Configured,
    source: &DataSourceRecord,
    requested: &Json,
) -> Result<Json, CallRefusal> {
    let calls = &context.calls;
    let Some(function_arn) = source
        .lambda_config
        .as_ref()
        .map(|config| config.lambda_function_arn.clone())
    else {
        return Err(CallRefusal::unmade(
            crate::state::missing_data_source_config_message(LAMBDA_CONFIG_MEMBER),
        ));
    };
    let Some(target) = lambda::function_target(&function_arn) else {
        return Err(CallRefusal::unmade(not_a_function_message(&function_arn)));
    };
    if let Some(role_arn) = source
        .service_role_arn
        .as_deref()
        .map(str::trim)
        .filter(|role_arn| !role_arn.is_empty())
    {
        if let Some(refused) = data_source_role::unassumable(calls, role_arn).await {
            return Err(CallRefusal::invoked(
                refused,
                Some(data_source_role::UNAUTHORIZED_ERROR_TYPE.to_string()),
            ));
        }
    }
    if let Some(refused) =
        lambda::role_refusal(&calls.engine, source.service_role_arn.as_deref(), &target.arn)
    {
        return Err(CallRefusal::invoked(
            refused,
            Some(LAMBDA_INVOCATION_ERROR_TYPE.to_string()),
        ));
    }
    let event = event_of(requested);
    let ran = lambda::invoke(&calls.callback, &target, &event)
        .await
        .map_err(|unreached| CallRefusal::invoked(unreached.reason(), None))?;
    if waits_for_the_answer(configured.invoke_type.as_deref()) {
        if ran.failed() {
            // The function WAS the call, so the error its own handler raised is what the
            // call came to: the class the runtime named for it and its own sentence.
            let (class, message) = ran.raised();
            return Err(CallRefusal::invoked(message, Some(class)));
        }
        return Ok(ran.value());
    }
    // An invocation nothing waits on decides nothing, so the call answers what the function
    // was HANDED: the events of the publish document a `DIRECT` integration hands over, and
    // the payload of a request object otherwise.
    Ok(requested
        .get(EVENTS_MEMBER)
        .cloned()
        .unwrap_or_else(|| payload_of(requested)))
}

/// Whether the function's ANSWER decides the call: it does for every invocation type but the
/// one AppSync does not wait on ([`EVENT_INVOKE_TYPE`]), and for a handler that names none —
/// the model documents no default, and an integration that named nothing is invoked the way
/// every other call of a function is made, waiting for what it returns.
fn waits_for_the_answer(invoke_type: Option<&str>) -> bool {
    invoke_type != Some(EVENT_INVOKE_TYPE)
}

/// The event one invocation is made with: the `payload` of a request object a handler's
/// request half returned, and the whole document for a `DIRECT` integration — where there is
/// no request object, because the publish's own context IS what the function is handed.
fn event_of(requested: &Json) -> Json {
    match requested.get(PAYLOAD_MEMBER) {
        Some(payload) => payload.clone(),
        None => requested.clone(),
    }
}

/// The `payload` a request object carries, or `Json::Null` for one carrying none.
fn payload_of(requested: &Json) -> Json {
    requested.get(PAYLOAD_MEMBER).cloned().unwrap_or(Json::Null)
}

/// The member the publish's context carries the events under, which is what an invocation
/// nothing waits on publishes.
const EVENTS_MEMBER: &str = "events";

/// The member a data source that IS a function is configured through, which is what a data
/// source carrying none is reported as missing.
const LAMBDA_CONFIG_MEMBER: &str = "lambdaConfig";

/// The sentence a publish states when the integration its namespace names resolves to no data
/// source of the API: the configuration points at a resource the API no longer holds, so
/// nothing was called.
fn no_data_source_message(name: &str) -> String {
    format!(
        "The channel namespace's handler integration names the data source {name}, which this \
         API no longer holds, so no integration was called."
    )
}

/// The sentence a half states when the engine's answer is not a document at all: what it
/// answered, so a diagnosis names it rather than only the class of the failure.
fn unreadable_answer_message(answered: &str) -> String {
    format!("the handler's answer could not be read: {answered}")
}

/// The sentence a call states when the data source names no function at all.
fn not_a_function_message(named: &str) -> String {
    format!("The data source's lambdaFunctionArn names no Lambda function: {named}")
}

/// The sentence a call states for a data source of a type this integration cannot call: the
/// type and the data source, so the caller can see which configuration answered nothing.
fn not_called_message(data_source_type: &str, name: &str) -> String {
    format!(
        "A channel namespace's handler integration does not call the {data_source_type} data \
         source {name}."
    )
}

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    #[test]
    fn a_refusal_the_call_came_to_is_the_response_halfs_own_error() {
        // The rows span the classes a data source's refusal carries: the one every calling
        // data source states for a request object it cannot act on (no call was made), the
        // class a called service's own answer is reported under, and the class a denied
        // permission is. Source: `data_source_role::REQUEST_FAULT_ERROR_TYPE` and
        // `data_source_role::UNAUTHORIZED_ERROR_TYPE`.
        let cases: [(&str, &str, bool); 4] = [
            (
                "a request object the data source cannot act on",
                data_source_role::REQUEST_FAULT_ERROR_TYPE,
                false,
            ),
            (
                "an error the called service models for the operation",
                "DynamoDB:ConditionalCheckFailedException",
                true,
            ),
            (
                "an answer the called service's model declares no error for",
                "DynamoDB:DynamoDbException",
                true,
            ),
            (
                "a call the data source's permissions did not admit",
                data_source_role::UNAUTHORIZED_ERROR_TYPE,
                true,
            ),
        ];
        for (case, error_type, expected) in cases {
            let refusal = CallRefusal::answered("refused".to_string(), error_type.to_string(), None);
            assert_eq!(
                refusal.made, expected,
                "case {case:?}: expected the call to have been made to be {expected}, got {}",
                refusal.made
            );
            let reported = Answered::Refused(refusal).reported();
            assert_eq!(
                reported,
                json!({"message": "refused", "type": error_type}),
                "case {case:?}: expected the sentence and the class as `ctx.error`, got \
                 {reported:?}"
            );
        }
    }

    #[test]
    fn a_call_that_answered_leaves_the_response_half_no_error() {
        // The rows span what a call can answer: a document, and the empty answer a call that
        // wrote something reports.
        for (case, answered) in [
            ("a call that answered a document", json!({"data": {"id": "1"}})),
            ("a call that answered nothing of its own", Json::Null),
        ] {
            let outcome = Answered::Result(answered.clone());
            assert_eq!(
                (outcome.result(), outcome.reported()),
                (answered.clone(), Json::Null),
                "case {case:?}: expected the answer as `ctx.result` and no `ctx.error`, got \
                 {:?} and {:?}",
                outcome.result(),
                outcome.reported()
            );
        }
    }

    #[test]
    fn only_an_event_invocation_leaves_the_functions_answer_unread() {
        // The rows span the values `InvokeType` carries and the integration that names
        // none. Source: `smithy_query(query="shape", shape="InvokeType")`.
        let cases: [(&str, Option<&str>, bool); 4] = [
            ("an integration naming no invocation type", None, true),
            ("a request-response invocation", Some("REQUEST_RESPONSE"), true),
            ("an event invocation", Some(EVENT_INVOKE_TYPE), false),
            ("a value that names no invocation type", Some("Event"), true),
        ];
        for (case, invoke_type, expected) in cases {
            let actual = waits_for_the_answer(invoke_type);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected waiting to be {expected}, got {actual}"
            );
        }
    }

    #[test]
    fn the_event_an_invocation_is_made_with_is_the_requests_own_payload() {
        // The rows span what the invocation is made from: the request object a handler's
        // request half returned, and the publish document a DIRECT integration hands over.
        let requested = json!({"operation": "Invoke", "payload": {"events": [1]}});
        let direct = json!({"events": [{"id": "1"}], "info": {"operation": "PUBLISH"}});
        let cases: [(&str, &Json, Json); 2] = [
            (
                "a request object carrying a payload",
                &requested,
                json!({"events": [1]}),
            ),
            ("a publish document with no payload", &direct, direct.clone()),
        ];
        for (case, document, expected) in cases {
            let actual = event_of(document);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the event {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn the_envelope_says_which_half_of_the_handler_ran() {
        // The rows span the forms a namespace's code takes: the pair an integrated handler
        // is, the plain function a namespace with no integration writes, a code module
        // declaring no handler for the operation, and an answer the engine did not render.
        let cases: [(&str, &str, &str); 4] = [
            ("the pair's own half", r#"{"form":"pair","value":[1]}"#, "returned"),
            ("a plain handler", r#"{"form":"plain","value":[2]}"#, "ended"),
            ("no handler at all", r#"{"form":"none"}"#, "not declared"),
            ("an answer that is no document", "not json", "failed"),
        ];
        for (case, text, expected) in cases {
            let actual = match read_half(text) {
                Mapped::Returned(_) => "returned",
                Mapped::Ended(_) => "ended",
                Mapped::NotDeclared => "not declared",
                Mapped::Refused => "refused",
                Mapped::Failed(_) => "failed",
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
