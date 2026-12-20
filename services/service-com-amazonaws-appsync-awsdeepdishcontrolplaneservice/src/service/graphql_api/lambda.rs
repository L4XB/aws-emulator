// SPDX-License-Identifier: CC0-1.0

//! The ONE in-process hop a GraphQL API's data plane makes to AWS Lambda: how the function an
//! `AWS_LAMBDA` data source, or an `AWS_LAMBDA` authorization mode, names is RUN, and how what
//! came back is told from the call never reaching a function at all.
//!
//! Two of an API's steps are one synchronous invocation of a function this emulator holds:
//!
//! * a resolver (or one function of a pipeline) bound to a data source whose type is
//!   `AWS_LAMBDA` — "the data source is an Lambda function" (`DataSource$type`) — whose
//!   `lambdaConfig` carries "the Amazon Resource Name (ARN) for the Lambda function"
//!   (`LambdaDataSourceConfig$lambdaFunctionArn`);
//! * the authorizer of an API whose authorization mode is `AWS_LAMBDA`, whose
//!   `lambdaAuthorizerConfig` carries "the Amazon Resource Name (ARN) of the Lambda function to
//!   be called for authorization" (`LambdaAuthorizerConfig$authorizerUri`).
//!
//! The invocation is made THROUGH THE EMULATOR this service runs within, over the in-process
//! transport the data plane was handed when the API was created
//! (`PlaneContext::callback`): nothing is invented and no connection is opened, so what a
//! field resolves to is what the function itself returned for the event it was given.
//!
//! Three outcomes are told apart, because a field reports each differently:
//!
//! * the function RAN — its payload, plus the `FunctionError` Lambda reports for a handler
//!   that raised ("X-Amz-Function-Error … indicates whether an error occurred while executing
//!   the Lambda function"), which is what says the payload is an error document rather than a
//!   result;
//! * the function could not be invoked — Lambda itself refused the invocation (no such
//!   function, a function that cannot be invoked yet);
//! * the call reached NO Lambda at all, because this emulator mounts none
//!   ([`::service_common::in_process_refusal`]).
//!
//! WHO the invocation is made as is not the API's caller: AppSync invokes a data source's
//! function under the data source's own service role — "the system assumes this role when
//! accessing the data source" (`DataSource$serviceRoleArn`) — so what admits the invocation is
//! what IAM holds in force on THAT role ([`role_refusal`]), read from IAM itself so a policy
//! written there takes effect on the next request.

use ::std::time::Duration;

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use ::serde_json::Value as Json;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::EmbeddedEmulator;

/// The `aws.api#service$arnNamespace` a function ARN carries, which is what a value naming a
/// function is matched against.
const LAMBDA_ARN_VENDOR: &str = "lambda";

/// A function ARN carries no `/`, so a wrapper's own path segments end it.
const ARN_PATH_SEPARATOR: char = '/';

/// The IAM action an invocation of a function performs, which is not the operation's own name:
/// `Invoke` "requires permission for the `lambda:InvokeFunction` action".
pub const INVOKE_FUNCTION_ACTION: &str = "lambda:InvokeFunction";

/// The session name AppSync assumes a data source's service role under, which is what the
/// principal of an invocation IS: "the system assumes this role when accessing the data source"
/// (`DataSource$serviceRoleArn`), so what a refusal of that invocation blames is the SESSION of
/// that role rather than the role itself.
const ASSUMED_SESSION_NAME: &str = "APPSYNC_ASSUME_ROLE";

/// How long one invocation of a data source's or an authorizer's function is given to answer.
///
/// An emulator resource guard, not an AWS quota: the request that is waiting on it is served on
/// one of this endpoint's own connections, so a function that never answers may not hold that
/// connection for the whole request deadline. Generous on purpose — what a case asserts is what
/// the function returned, never how fast the host ran it.
pub const INVOCATION_DEADLINE: Duration = Duration::from_secs(30);

/// How long an API's Lambda AUTHORIZER is given to answer, which is a span AWS states rather
/// than a guard of this emulator's: AppSync cuts an authorization decision off after ten
/// seconds and refuses the request it was taken for, so a function still running then decides
/// nothing.
pub const AUTHORIZER_DEADLINE: Duration = Duration::from_secs(10);

/// The members Lambda's own error document carries for a handler that RAISED: "the error type"
/// the runtime reports — which for an unhandled exception is the exception's class name — and
/// the exception's own text.
const ERROR_TYPE_MEMBER: &str = "errorType";
const ERROR_MESSAGE_MEMBER: &str = "errorMessage";

/// The function one hop addresses: the ARN to invoke, and the Region whose Lambda endpoint the
/// call is made to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTarget {
    /// The function ARN, qualified exactly as the API's record names it — a version or alias
    /// suffix included, since `Invoke` resolves the qualifier the ARN carries.
    pub arn: String,
    /// The Region of that ARN, which is the endpoint the invocation is addressed to.
    pub region: String,
}

/// The function `value` names, or `None` when it names none.
///
/// Both spellings an AppSync record carries resolve, because both reach this hop: a data
/// source's `lambdaFunctionArn` IS the function ARN, and an authorizer's `authorizerUri` is "a
/// standard Lambda ARN, a version ARN (`.../v3`), or an alias ARN". The ARN is found by its OWN
/// fields rather than by stripping a wrapper — the first `arn:` whose service field is `lambda`
/// — so a value that embeds one in a path resolves the same function.
///
/// The Region is read through [`::service_common::arn::region_of`], the tree's one owner of
/// that rule, which reports the field only when it is a Region LABEL: the value ends up in the
/// authority of the endpoint the invocation is addressed to, so a field carrying anything else
/// names no endpoint and the value addresses nothing.
#[must_use]
pub fn function_target(value: &str) -> Option<FunctionTarget> {
    let candidate = value
        .match_indices("arn:")
        .map(|(start, _)| &value[start..])
        .find_map(|rest| {
            let arn = rest.split(ARN_PATH_SEPARATOR).next()?;
            (::service_common::arn::vendor(arn) == Some(LAMBDA_ARN_VENDOR)).then_some(arn)
        })?;
    let region = ::service_common::arn::region_of(candidate, LAMBDA_ARN_VENDOR)?;
    Some(FunctionTarget {
        arn: candidate.to_string(),
        region: region.to_string(),
    })
}

/// What the function RETURNED: the payload bytes, and the error signal Lambda sets for a
/// handler that raised rather than returned.
#[derive(Debug, Clone)]
pub struct Ran {
    /// The function's own response bytes — `Invoke`'s `Payload`, which for a handler that
    /// raised is Lambda's error document.
    pub payload: Vec<u8>,
    /// `FunctionError`: "If present, indicates that an error occurred during function
    /// execution. Details about the error are included in the response payload."
    pub function_error: Option<String>,
}

impl Ran {
    /// Whether the run ENDED IN AN ERROR the handler did not handle, which is what makes its
    /// payload an error document rather than a value.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.function_error
            .as_deref()
            .is_some_and(|signal| !signal.trim().is_empty())
    }

    /// The function's answer as a value, or `Json::Null` for a payload that is not a JSON
    /// document at all — a handler that returned nothing returns nothing.
    #[must_use]
    pub fn value(&self) -> Json {
        ::serde_json::from_slice(&self.payload).unwrap_or(Json::Null)
    }

    /// The CLASS and the SENTENCE of the error a failed run reported, as Lambda's own error
    /// document states them: `errorType`, which for an unhandled exception is the raised
    /// exception's class name, and `errorMessage`, which is the exception's text.
    ///
    /// A payload carrying neither is reported under the signal Lambda set for the run, which is
    /// the only thing then known about it.
    #[must_use]
    pub fn raised(&self) -> (String, String) {
        let document = self.value();
        let member = |name: &str| {
            document
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_string)
                .filter(|text| !text.is_empty())
        };
        let class = member(ERROR_TYPE_MEMBER).unwrap_or_else(|| {
            self.function_error
                .clone()
                .unwrap_or_else(|| UNHANDLED_ERROR_TYPE.to_string())
        });
        let message = member(ERROR_MESSAGE_MEMBER).unwrap_or_else(|| class.clone());
        (class, message)
    }
}

/// The `errorType` a run that reported no class of its own is reported under: Lambda's own
/// signal for a handler that raised and named nothing.
const UNHANDLED_ERROR_TYPE: &str = "Unhandled";

/// Why no function answer exists.
#[derive(Debug, Clone)]
pub enum Unreached {
    /// Lambda ANSWERED, refusing the invocation (no such function, a function that cannot be
    /// invoked yet, an invocation it cannot perform). The reason is Lambda's own, rendered as
    /// the exception the SDK layer that made the call raises for that answer
    /// ([`refused_sentence`]).
    Refused(String),
    /// Nothing in this emulator serves Lambda, so the invocation reached no function.
    NoLambda,
    /// The function was invoked and had not answered when the deadline elapsed.
    TimedOut(Duration),
}

impl Unreached {
    /// One sentence about the invocation that produced no answer, which is what the field it
    /// was made for reports as the reason it did not resolve.
    #[must_use]
    pub fn reason(&self) -> String {
        match self {
            Self::Refused(detail) => detail.clone(),
            Self::NoLambda => NO_LAMBDA.to_string(),
            Self::TimedOut(after) => format!(
                "The function did not answer within {} seconds.",
                after.as_secs()
            ),
        }
    }
}

/// The sentence an invocation that reached no AWS Lambda at all states: this emulator mounts
/// none, so there is no function answer to resolve the field from.
const NO_LAMBDA: &str = "No AWS Lambda is mounted in this emulator, so the data source's \
                         function was not invoked.";

/// Run `target` with `event` as its event document and answer what it returned.
///
/// The invocation is SYNCHRONOUS — "RequestResponse (default) – Invoke the function
/// synchronously. Keep the connection open until the function returns a response or times out"
/// — because the field's value IS the function's answer, so there is nothing to resolve until
/// the run ends. It is given [`INVOCATION_DEADLINE`]; a caller whose own hop is bounded by a
/// span AWS states for it invokes within that span instead ([`invoke_within`]).
pub async fn invoke(
    callback: &EmbeddedEmulator,
    target: &FunctionTarget,
    event: &Json,
) -> Result<Ran, Unreached> {
    invoke_within(callback, target, event, INVOCATION_DEADLINE).await
}

/// [`invoke`] under `deadline`: the span this hop waits for the function's answer before the
/// run is one that did not answer in time ([`Unreached::TimedOut`]).
///
/// `deadline` bounds the WAIT and not the run. The invocation is `RequestResponse`, so Lambda
/// runs the function to its own completion under the function's own `Timeout` whatever the
/// caller does with the answer — a caller that stops waiting stops READING the answer, it does
/// not take the run away. So what the run does while nobody is waiting for it any more — the
/// lines it logs, the calls its handler makes, the records it writes — is there afterwards,
/// exactly as it is for a caller that invoked the function itself, while this hop reports the
/// span closing on it ([`Unreached::TimedOut`]).
///
/// That is why the call is made on a task of its own: dropping the handle of a spawned task does
/// not stop the task, while awaiting the call under a deadline here would drop the CALL when the
/// span closed and leave the run half-performed. The task holds nothing of this request and no
/// lock of this service, and what it may consume is bounded by the component that OWNS the run —
/// Lambda admits the invocation against its own envelope and ends it at the function's `Timeout`
/// — so a hop that stops waiting leaves no work growing behind it.
pub async fn invoke_within(
    callback: &EmbeddedEmulator,
    target: &FunctionTarget,
    event: &Json,
    deadline: Duration,
) -> Result<Ran, Unreached> {
    let payload = ::serde_json::to_vec(event).unwrap_or_default();
    let call = client(callback, &target.region)
        .invoke()
        .function_name(&target.arn)
        .payload(::aws_smithy_types::Blob::new(payload))
        .send();
    let running = ::tokio::spawn(call);
    let answered = match ::tokio::time::timeout(deadline, running).await {
        Ok(Ok(answered)) => answered,
        // The invocation did not come back at all, so there is no answer to tell a refusal from
        // a run: nothing resolves from it either way, which is what the span closing on it
        // already reports.
        Ok(Err(_)) | Err(_) => return Err(Unreached::TimedOut(deadline)),
    };
    let output = match answered {
        Ok(output) => output,
        Err(error) => {
            // The bridge keeps the refused call's BODY, which is where the front door's own
            // refusal can be told from a refusal Lambda itself answered.
            let raw = error
                .raw_response()
                .and_then(|response| response.body().bytes())
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            if ::service_common::in_process_refusal::is_transport_refusal(&raw) {
                return Err(Unreached::NoLambda);
            }
            // WHICH class the SDK raised for the answer: a code the called service's own model
            // DECLARES for this operation is raised as that error's own class, and anything
            // else Lambda answered as the service's base exception ([`raised_class`]).
            let class = raised_class(error.code()).to_string();
            let reason = error
                .message()
                .map(str::to_string)
                .unwrap_or_else(|| error.code().unwrap_or(BASE_EXCEPTION).to_string());
            // The answer the refusal is relayed FROM, where Lambda answered one at all: the
            // status it answered with and the identifier it reported for that call, both read
            // off the answer rather than stated here.
            let answered = error.raw_response().map(|response| Answered {
                status: response.status().as_u16(),
                request_id: ::service_common::relayed_refusal::answered_request_id(
                    response.headers(),
                ),
            });
            return Err(Unreached::Refused(refused_sentence(
                &class,
                &reason,
                answered.as_ref(),
            )));
        }
    };
    Ok(Ran {
        payload: output
            .payload
            .map(::aws_smithy_types::Blob::into_inner)
            .unwrap_or_default(),
        function_error: output.function_error,
    })
}

/// What reading the RESOURCE-BASED policy in force on a function established.
///
/// Told apart because only the middle case withholds anything: a document AWS Lambda answered
/// (the empty one for a function carrying no policy) is what the grant is decided on, while
/// nothing answering at all establishes nothing — no AWS Lambda is mounted to ask, or the call
/// could not be dispatched — and refusing on evidence this emulator does not have would deny
/// what AWS permits.
#[derive(Debug, Clone)]
pub enum PolicyRead {
    /// The document AWS Lambda reported for the function, empty where it holds none.
    Answered(String),
    /// Nothing answered, so nothing about the function's policy is established.
    Unanswered,
}

/// The resource-based policy in force on `target`: the document `AddPermission` and
/// `PutResourcePolicy` wrote and `GetPolicy` reports ("Returns the resource-based IAM policy
/// for a function, version, or alias").
///
/// Read FROM AWS LAMBDA ITSELF over the same in-process transport the invocation is made with
/// ([`client`]) rather than held a second time here, so a permission added or removed there
/// takes effect on the next call. A pure READ: nothing a later caller sees is changed.
pub async fn resource_policy(callback: &EmbeddedEmulator, target: &FunctionTarget) -> PolicyRead {
    match client(callback, &target.region)
        .get_policy()
        .function_name(&target.arn)
        .send()
        .await
    {
        Ok(reported) => PolicyRead::Answered(reported.policy.unwrap_or_default()),
        // "The resource specified in the request does not exist": the function holds no
        // policy, which IS an answer about the grant.
        Err(error)
            if error.as_service_error().is_some_and(
                ::aws_sdk_lambda::operation::get_policy::GetPolicyError::is_resource_not_found_exception,
            ) =>
        {
            PolicyRead::Answered(String::new())
        }
        Err(error) => {
            ::tracing::warn!(
                function = %target.arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "nothing answered about the resource policy of a Lambda function this API \
                 names; its grant is left unread"
            );
            PolicyRead::Unanswered
        }
    }
}

/// The ANSWER a relayed refusal came back on, as far as it says who answered: the HTTP status
/// Lambda answered the invocation with, and the identifier it reported for that call.
///
/// Both are read off that answer rather than stated by this service, so the status and the id a
/// relayed message names the call by are the ones of the call that was actually made.
#[derive(Debug, Clone)]
struct Answered {
    status: u16,
    request_id: String,
}

/// The sentence a refusal LAMBDA ITSELF answered is reported with: the RENDERING of the
/// exception the SDK layer that made the call raises for that answer, which is what the field
/// the invocation was made for reports verbatim.
///
/// That rendering is the exception's own: the fully qualified name of its class — the package
/// the called service's exception classes live in ([`EXCEPTION_PACKAGE`]) and `class` — then
/// the sentence Lambda itself worded, then the envelope naming the relayed call: which service
/// answered, with what status, under which request id and after how many attempts
/// ([`::service_common::relayed_refusal`], this workspace's one rendering of that envelope). So
/// a client parses the class, the service and the status back out of a relayed message exactly
/// as it does out of the one AWS states, and nothing of the refusal is re-worded here.
///
/// A refusal no answer came back on is reported as its sentence alone: there is no relayed call
/// to name, so no envelope is invented for one.
fn refused_sentence(class: &str, reason: &str, answered: Option<&Answered>) -> String {
    let Some(answered) = answered else {
        return reason.to_string();
    };
    format!(
        "{EXCEPTION_PACKAGE}{class}: {reason}{}",
        ::service_common::relayed_refusal::relay_envelope_of(
            ::service_common::relayed_refusal::RelayedCall::once(RELAYED_SERVICE, answered.status),
            &answered.request_id,
        )
    )
}

/// The package the exception classes of the called service's own SDK live in, which is what the
/// fully qualified class a relayed refusal names opens with.
const EXCEPTION_PACKAGE: &str = "software.amazon.awssdk.services.lambda.model.";

/// The class the SDK raises for an answer carrying `code`.
///
/// Which class that is follows the called service's own MODEL: an error the operation this hop
/// makes DECLARES is raised as that error's own class ([`MODELLED_ERRORS`]), and anything else
/// Lambda answers — an authorization refusal, a request it could not read, a fault of its
/// frontend — as the service's BASE exception, a client having no modelled class to raise for
/// it. The same reading the sibling data source takes of what the service it calls answered
/// (`super::dynamodb`), so one relayed refusal is classified one way whichever service answered
/// it.
fn raised_class(code: Option<&str>) -> &str {
    code.filter(|code| MODELLED_ERRORS.contains(code))
        .unwrap_or(BASE_EXCEPTION)
}

/// The errors AWS Lambda DECLARES for the one operation this hop makes.
///
/// Source: the `errors` of `Invoke` in that service's model
/// (`smithy_query(query="operation",operation="Invoke",
/// model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")`).
const MODELLED_ERRORS: &[&str] = &[
    "CodeArtifactUserDeletedException",
    "CodeArtifactUserFailedException",
    "CodeArtifactUserPendingException",
    "DurableExecutionAlreadyStartedException",
    "EC2AccessDeniedException",
    "EC2ThrottledException",
    "EC2UnexpectedException",
    "EFSIOException",
    "EFSMountConnectivityException",
    "EFSMountFailureException",
    "EFSMountTimeoutException",
    "ENILimitReachedException",
    "ENINotReadyException",
    "InvalidParameterValueException",
    "InvalidRequestContentException",
    "InvalidRuntimeException",
    "InvalidSecurityGroupIDException",
    "InvalidSubnetIDException",
    "InvalidZipFileException",
    "KMSAccessDeniedException",
    "KMSDisabledException",
    "KMSInvalidStateException",
    "KMSNotFoundException",
    "ModeNotSupportedException",
    "NoPublishedVersionException",
    "RecursiveInvocationException",
    "RequestTooLargeException",
    "ResourceConflictException",
    "ResourceNotFoundException",
    "ResourceNotReadyException",
    "RuntimeAliasDeletedException",
    "RuntimeVersionDeletedException",
    "S3FilesMountConnectivityException",
    "S3FilesMountFailureException",
    "S3FilesMountTimeoutException",
    "SerializedRequestEntityTooLargeException",
    "ServiceException",
    "ServiceQuotaExceededException",
    "SnapStartException",
    "SnapStartNotReadyException",
    "SnapStartRegenerationFailureException",
    "SnapStartTimeoutException",
    "SubnetIPAddressLimitReachedException",
    "TooManyRequestsException",
    "UnsupportedMediaTypeException",
];

/// The class the SDK raises for an answer the called service's model declares no error for:
/// that service's own base exception, there being no modelled class to raise for it.
const BASE_EXCEPTION: &str = "LambdaException";

/// The called service's name, as the SDK layer that relayed the call reports it in the envelope
/// of a failed one — neither its endpoint prefix nor the casing of its `sdkId`.
const RELAYED_SERVICE: &str = "Lambda";

/// Why the role `role_arn` may NOT invoke `function_arn`, or `None` when nothing withholds the
/// invocation from it.
///
/// AppSync invokes a data source's function under the data source's own service role, so the
/// decision is the IDENTITY-based one taken on that role: the documents IAM holds in force on
/// it, judged on [`INVOKE_FUNCTION_ACTION`] over the function, through
/// [`::service_common::iam_authorization`] — the tree's one evaluation of policy documents, so
/// a policy written about a function here is read exactly as a policy about any other call is.
/// A permissions boundary CAPS what those documents grant, as it does everywhere in IAM.
///
/// Whether AppSync may take that role ON at all is the RESOURCE-based half of the same
/// decision, weighed before this one by the caller
/// ([`super::data_source_role::unassumable`]), since a role whose trust policy withholds the
/// assume vends no session to judge these documents on.
///
/// `None` also when nothing about the role could be SHOWN, which withholds nothing: a data
/// source naming no service role, an emulator with no IAM mounted, a role this account's IAM
/// does not hold (it may belong to another account) and a role holding an attachment whose
/// document this emulator does not carry are not evidence of a missing grant — the invocation
/// is then what decides the field.
#[must_use]
pub fn role_refusal(
    engine: &::engine::InMemoryEngine,
    role_arn: Option<&str>,
    function_arn: &str,
) -> Option<String> {
    let role_arn = role_arn.filter(|arn| !arn.is_empty())?;
    let iam_state = iam_store::service_state(engine)?;
    let store = iam_state.lock();
    // A value this account's IAM holds no role under says nothing about what that role may do.
    store.roles.values().find(|role| role.arn == role_arn)?;
    let policies = store.principal_policies(role_arn)?;
    if !policies.uncarried.is_empty() {
        return None;
    }
    let principals = [role_arn.to_string()];
    let request = iam::Request::new(INVOKE_FUNCTION_ACTION, function_arn, &principals);
    let said = iam::identity_decision(&policies.documents, &request);
    // WHO the invocation is made as: the session of that role, which is the principal a refusal
    // of it names.
    let principal = session_principal(role_arn);
    if said == Decision::Denied {
        return Some(invocation_refusal(&iam::not_authorized_by_identity_policy(
            &principal,
            INVOKE_FUNCTION_ACTION,
            function_arn,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        )));
    }
    if said != Decision::Allowed {
        return Some(invocation_refusal(&iam::not_authorized_by_identity_policy(
            &principal,
            INVOKE_FUNCTION_ACTION,
            function_arn,
            &iam::no_identity_policy_allows(INVOKE_FUNCTION_ACTION),
        )));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant": a grant the boundary does not also allow is not a permission.
    let boundary = store.permissions_boundary_document(role_arn)?;
    (iam::identity_decision(::std::slice::from_ref(&boundary), &request) != Decision::Allowed)
        .then(|| {
            invocation_refusal(&iam::not_authorized_by_identity_policy(
                &principal,
                INVOKE_FUNCTION_ACTION,
                function_arn,
                &iam::no_permissions_boundary_allows(INVOKE_FUNCTION_ACTION),
            ))
        })
}

/// The sentence an invocation LAMBDA ITSELF would have refused is reported with, around the
/// authorization `reason` it was refused for.
///
/// The permissions decision is taken HERE rather than by the Lambda the invocation would have
/// been made to, but what the field reports is still an exception the SDK layer that makes the
/// call raised: the call is refused by Lambda's own front door with the status an authorization
/// refusal carries ([`AUTHORIZATION_REFUSAL_STATUS`]) and names no error that service's model
/// declares, so it is rendered as that service's BASE exception around the refusal's own
/// sentence, with the envelope naming the relayed call ([`refused_sentence`]) — the one
/// rendering of such a refusal this hop has, so a client parses the class, the service and the
/// status back out of it exactly as it does out of the one AWS states.
fn invocation_refusal(reason: &str) -> String {
    format!(
        "{EXCEPTION_PACKAGE}{BASE_EXCEPTION}: {reason}{}",
        ::service_common::relayed_refusal::relay_envelope(
            ::service_common::relayed_refusal::RelayedCall::once(
                RELAYED_SERVICE,
                AUTHORIZATION_REFUSAL_STATUS
            )
        )
    )
}

/// The HTTP status an invocation AWS does not admit is answered with: an authorization refusal
/// is forbidden rather than unauthenticated, the caller having signed the call.
const AUTHORIZATION_REFUSAL_STATUS: u16 = 403;

/// The principal a SESSION of `role_arn` is: the partition and the account are the role's own,
/// read off its ARN through the one ARN parse this workspace has, so a role of another account
/// is named as that role's session rather than as this emulator's.
fn session_principal(role_arn: &str) -> String {
    let parsed = ::service_common::arn::parse(role_arn);
    let partition = parsed.as_ref().map_or("aws", |arn| arn.partition);
    let account = parsed.as_ref().map_or("", |arn| arn.account);
    let role_name = ::service_common::iam_role::role_name(role_arn).unwrap_or(role_arn);
    format!("arn:{partition}:sts::{account}:assumed-role/{role_name}/{ASSUMED_SESSION_NAME}")
}

/// The Lambda client one hop is made with.
///
/// The transport is the emulator's own, in process, so the invocation is served by the Lambda
/// this emulator mounts and no connection is opened; the credentials are the ones the callback
/// hands over, which sign this call and are never reported or logged. The Region only selects
/// the endpoint the client is configured for — the transport serves it in process whatever that
/// label says.
fn client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_lambda::Client {
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://lambda.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. [`INVOCATION_DEADLINE`] is the deadline, applied by the caller above.
        .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lambda::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: what a failing assertion calls it, the value read, and the `(ARN, Region)` the
    /// function it names resolves to.
    type Row = (
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
    );

    #[test]
    fn a_function_is_read_out_of_every_value_that_names_one() {
        // The rows differ along the SPELLING of the value: the bare ARN a data source's
        // `lambdaFunctionArn` carries, the version and alias ARNs an `authorizerUri` may be,
        // another partition, and the values that name no function at all.
        let cases: [Row; 8] = [
            (
                "a data source's bare function ARN",
                "arn:aws:lambda:us-east-1:000000000000:function:orders",
                Some((
                    "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "us-east-1",
                )),
            ),
            (
                "an authorizer's version ARN",
                "arn:aws:lambda:eu-west-2:000000000000:function:gate:3",
                Some((
                    "arn:aws:lambda:eu-west-2:000000000000:function:gate:3",
                    "eu-west-2",
                )),
            ),
            (
                "an authorizer's alias ARN",
                "arn:aws:lambda:ap-south-1:000000000000:function:gate:live",
                Some((
                    "arn:aws:lambda:ap-south-1:000000000000:function:gate:live",
                    "ap-south-1",
                )),
            ),
            (
                "a value in another partition",
                "arn:aws-us-gov:lambda:us-gov-west-1:000000000000:function:orders",
                Some((
                    "arn:aws-us-gov:lambda:us-gov-west-1:000000000000:function:orders",
                    "us-gov-west-1",
                )),
            ),
            (
                "a function ARN embedded in a path",
                "arn:aws:apigateway:us-west-2:lambda:path/2015-03-31/functions/\
                 arn:aws:lambda:us-west-2:000000000000:function:gate/invocations",
                Some((
                    "arn:aws:lambda:us-west-2:000000000000:function:gate",
                    "us-west-2",
                )),
            ),
            (
                "an ARN of another vendor",
                "arn:aws:states:us-east-1:000000000000:stateMachine:orders",
                None,
            ),
            (
                "a function ARN with no Region field",
                "arn:aws:lambda::000000000000:function:orders",
                None,
            ),
            ("a value that is not an ARN at all", "orders", None),
        ];
        for (case, value, expected) in cases {
            let actual = function_target(value);
            let expected = expected.map(|(arn, region)| FunctionTarget {
                arn: arn.to_string(),
                region: region.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_run_is_failed_only_when_lambda_signalled_an_error() {
        let cases: [(&str, Option<&str>, bool); 4] = [
            ("a handler that returned", None, false),
            ("a handler that raised", Some("Unhandled"), true),
            ("a handled error Lambda reports", Some("Handled"), true),
            ("an empty signal, which signals nothing", Some(""), false),
        ];
        for (case, signal, expected) in cases {
            let ran = Ran {
                payload: Vec::new(),
                function_error: signal.map(str::to_string),
            };
            assert_eq!(
                ran.failed(),
                expected,
                "case {case:?}: expected failed {expected}, got {}",
                ran.failed()
            );
        }
    }

    #[test]
    fn the_class_of_a_relayed_refusal_follows_the_called_services_model() {
        // The rows differ along whether the called service's model DECLARES an error for the
        // code it answered: two it declares for this operation that the recorded case does not
        // name, one it does, two answers it declares nothing for (an authorization refusal and
        // a code of another service's model), and an answer naming no code at all.
        let cases: [(&str, Option<&str>, &str); 6] = [
            (
                "an invocation the service throttled",
                Some("TooManyRequestsException"),
                "TooManyRequestsException",
            ),
            (
                "a fault of the service's own frontend",
                Some("ServiceException"),
                "ServiceException",
            ),
            (
                "a function the service does not hold",
                Some("ResourceNotFoundException"),
                "ResourceNotFoundException",
            ),
            (
                "an authorization refusal, which the model declares no error for",
                Some("AccessDeniedException"),
                "LambdaException",
            ),
            (
                "a code of another service's model",
                Some("ConditionalCheckFailedException"),
                "LambdaException",
            ),
            ("an answer naming no code at all", None, "LambdaException"),
        ];
        for (case, code, expected) in cases {
            let actual = raised_class(code);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_refusal_lambda_answered_is_rendered_as_the_exception_the_sdk_raised() {
        /// One row: what a failing assertion calls it, the class the SDK raised, the sentence
        /// Lambda worded, the answer it came back on, and the whole rendering expected.
        type Refusal = (
            &'static str,
            &'static str,
            &'static str,
            Option<(u16, &'static str)>,
            &'static str,
        );

        // The rows differ along the class the answer was deserialized into (an error `Invoke`
        // DECLARES, and the base exception an answer the model declares none for raises), the
        // STATUS the answer carried, and the answer being absent altogether. The classes are
        // `Invoke`'s own errors
        // (`smithy_query(query="operation",operation="Invoke",
        // model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")`),
        // of which `ResourceNotFoundException` (404) and `TooManyRequestsException` (429) are
        // two.
        let cases: [Refusal; 5] = [
            (
                "a function the service does not hold",
                "ResourceNotFoundException",
                "Function not found: arn:aws:lambda:us-east-1:000000000000:function:orders:$LATEST",
                Some((404, "11111111-2222-3333-4444-555555555555")),
                "software.amazon.awssdk.services.lambda.model.ResourceNotFoundException: \
                 Function not found: \
                 arn:aws:lambda:us-east-1:000000000000:function:orders:$LATEST (Service: Lambda, \
                 Status Code: 404, Request ID: 11111111-2222-3333-4444-555555555555) \
                 (SDK Attempt Count: 1)",
            ),
            (
                "an invocation the service is throttling",
                "TooManyRequestsException",
                "Rate exceeded",
                Some((429, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")),
                "software.amazon.awssdk.services.lambda.model.TooManyRequestsException: \
                 Rate exceeded (Service: Lambda, Status Code: 429, Request ID: \
                 aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee) (SDK Attempt Count: 1)",
            ),
            (
                "an answer the model declares no error for",
                "LambdaException",
                "User: arn:aws:sts::000000000000:assumed-role/reader/APPSYNC_ASSUME_ROLE is not \
                 authorized to perform: lambda:InvokeFunction",
                Some((403, "00000000-0000-0000-0000-000000000000")),
                "software.amazon.awssdk.services.lambda.model.LambdaException: User: \
                 arn:aws:sts::000000000000:assumed-role/reader/APPSYNC_ASSUME_ROLE is not \
                 authorized to perform: lambda:InvokeFunction (Service: Lambda, Status Code: \
                 403, Request ID: 00000000-0000-0000-0000-000000000000) (SDK Attempt Count: 1)",
            ),
            (
                "a fault of the service's own frontend",
                "ServiceException",
                "An error occurred and the request cannot be processed.",
                Some((500, "99999999-8888-7777-6666-555555555555")),
                "software.amazon.awssdk.services.lambda.model.ServiceException: An error \
                 occurred and the request cannot be processed. (Service: Lambda, Status Code: \
                 500, Request ID: 99999999-8888-7777-6666-555555555555) (SDK Attempt Count: 1)",
            ),
            (
                "a refusal no answer came back on",
                "LambdaException",
                "the call did not reach the service",
                None,
                "the call did not reach the service",
            ),
        ];
        for (case, class, reason, answer, expected) in cases {
            let answered = answer.map(|(status, request_id)| Answered {
                status,
                request_id: request_id.to_string(),
            });
            let actual = refused_sentence(class, reason, answered.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn the_class_and_sentence_of_a_raised_error_are_the_runtimes_own() {
        /// One row: what a failing assertion calls it, the payload the run answered with, the
        /// signal Lambda set for it, and the `(class, sentence)` the error is reported under.
        type Raised = (&'static str, &'static str, Option<&'static str>, (&'static str, &'static str));

        // The rows differ along what the error document carries: both members, the class
        // alone, and neither — where the signal Lambda set is all that is known.
        let cases: [Raised; 4] = [
            (
                "a raised exception, class and text",
                r#"{"errorType":"ValueError","errorMessage":"no such item","stackTrace":[]}"#,
                Some("Unhandled"),
                ("ValueError", "no such item"),
            ),
            (
                "an error document with no text",
                r#"{"errorType":"KeyError"}"#,
                Some("Unhandled"),
                ("KeyError", "KeyError"),
            ),
            (
                "a payload that is no error document",
                "\"boom\"",
                Some("Unhandled"),
                ("Unhandled", "Unhandled"),
            ),
            (
                "a payload that is not a document at all",
                "not json",
                Some("Handled"),
                ("Handled", "Handled"),
            ),
        ];
        for (case, payload, signal, expected) in cases {
            let ran = Ran {
                payload: payload.as_bytes().to_vec(),
                function_error: signal.map(str::to_string),
            };
            let actual = ran.raised();
            assert_eq!(
                (actual.0.as_str(), actual.1.as_str()),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
