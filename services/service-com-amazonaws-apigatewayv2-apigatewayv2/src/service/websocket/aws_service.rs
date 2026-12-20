// SPDX-License-Identifier: CC0-1.0

//! The AWS SERVICE ACTION an `AWS` integration of a WEBSOCKET route names, PERFORMED.
//!
//! `Integration$IntegrationType` gives `AWS` "for integrating the route or method request
//! with an AWS service action, including the Lambda function-invoking action", and
//! `Integration$IntegrationUri` gives the form that action is named in: "for an `AWS`
//! integration, the URI is of the form
//! `arn:aws:apigateway:{region}:{subdomain.service|service}:path|action/{service_api}`". So
//! the Lambda function-invoking action is ONE of the actions such a URI names and not the
//! only one ([`super::non_proxy`] performs it): the FIFTH field of that ARN names the
//! service the call is made to, and the resource names the call in one of the two documented
//! forms — `path/{service_api}`, that service's own REST path, or
//! `action/{ActionName}&{parameter}={value}`.
//!
//! This module performs the one the recordings of this plane exercise: AMAZON SQS, whose
//! queue the `path/{account-id}/{queue-name}` form addresses and whose action and parameters
//! the integration request then carries as that api's own QUERY protocol carries them — an
//! `Action` field naming the action and the action's inputs in the other fields of an
//! `application/x-www-form-urlencoded` body, which is exactly what the request template of a
//! route wired to a queue renders ([`super::non_proxy`] renders it, this reads it). The
//! fields come from the two places such an integration puts them, a later one standing over
//! an earlier:
//!
//! * the `&{name}={value}` tail of the `uri`'s own `action` form, which fixes parameters in
//!   the configuration itself;
//! * the RENDERED request template, read as the wire form it is written in.
//!
//! WHICH call they name is read here: the ACTION is the `action` form's own name, else the
//! `Action` field the request carries, and the QUEUE is the `path` form's
//! `{account-id}/{queue-name}`, else the `QueueUrl` field of that request.
//!
//! The call is then made THROUGH THE EMULATOR this service runs within, over the in-process
//! transport the api's socket was opened with: the fields written back out as the form body
//! such a request carries, posted to that api's root. Nothing is invented and no connection
//! is opened, so a message the route enqueues is a message the queue this emulator holds
//! really received, and what the route ANSWERS is the document that service answered —
//! `{Action}Response` carrying the `{Action}Result` for a call it served and the `Error` beside
//! the `RequestId` for one it refused, neither of them written here. A client reading a
//! two-way route's reply with the parser that api's documents owe reads the same document it
//! would have read from the service itself.
//!
//! WHICH SERIALIZATION that document is carried in is the ask the call states
//! ([`::service_common::negotiated_json_document`], the tree's one statement of that
//! negotiation): a query api that MIGRATED off its protocol serves its envelope as that form's
//! own XML and, for a caller that asks for `application/json`, as the same envelope in JSON. An
//! `AWS` integration assumes `application/json` for an integration request, and a WebSocket
//! frame is itself a document of that media type ([`super::dispatch::JSON_TEMPLATE_KEY`]), so
//! the call asks for it — which is what lets a client parse one wire for the reply of a served
//! call and of a refused one.
//!
//! # Who the call is made as
//!
//! `Integration$CredentialsArn` is "the credentials required for the integration … to specify
//! an IAM Role for API Gateway to assume, use the role's Amazon Resource Name (ARN)", so the
//! call is SIGNED with a session of that role ([`IntegrationRole`]) and the service serving it
//! judges it against the policies in force on the role, exactly as it judges any other signed
//! request — which is the same credential the HTTP data plane's first-class service action is
//! made under ([`crate::service::invoke::service_action::credentials`], the one mint). A role
//! that does not hold the called action's permission therefore performs nothing and the route
//! answers THAT SERVICE'S own refusal, and a grant added to the role takes effect on the next
//! frame.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use ::service_com_amazonaws_apigateway_backplanecontrolservice::ops::put_integration::{
    ACTION_FORM_PREFIX, APIGATEWAY_VENDOR, PATH_FORM_PREFIX,
};
use ::smithy_server_runtime::{EmbeddedEmulator, ServiceIdentity};

use super::dispatch::Unserved;
use crate::service::invoke::service_action::credentials::{
    self, SigningIdentity, Unassumable,
};

/// The subdomain field that names Amazon SQS, which is that service's `endpointPrefix` and
/// its `sigv4Name` (`smithy_query(query="service_info")` on the Amazon SQS model) — so it
/// names the host the call is addressed at and the name it is signed under too.
const SQS_SUBDOMAIN: &str = "sqs";

/// The version of that api a query request names itself against, which every such request
/// carries: the api version its model declares (`2012-11-05`, from the same `service_info`).
const SQS_API_VERSION: &str = "2012-11-05";

/// The media type a query api's request body carries.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// The header a TEMPORARY credential presents its own session token in, which is how AWS
/// serves one: a session of a role is served only with the token it was minted with, so the
/// token travels on the request — among the headers the signature is computed over, and
/// nowhere else.
const SECURITY_TOKEN_HEADER: &str = "x-amz-security-token";

/// The serialization the call asks that api to answer its envelope in.
///
/// A query api that migrated off its protocol serves that envelope in two serializations and
/// answers the one the request ASKS for ([`::service_common::negotiated_json_document`]). An
/// `AWS` integration assumes `application/json` for an integration request, and a WebSocket
/// frame is itself a document of that media type ([`super::dispatch::JSON_TEMPLATE_KEY`], the
/// content type a frame carries), so that is the ask this call places.
const ASKED_SERIALIZATION: &str = ::service_common::negotiated_json_document::JSON_MEDIA_TYPE;

/// The field that names the action, which is how a query api carries one.
const ACTION_PARAMETER: &str = "Action";

/// The field that names the api version.
const VERSION_PARAMETER: &str = "Version";

/// The field that names the queue, which every action of a queue takes (`QueueUrl`, which
/// each of those inputs marks required).
const QUEUE_URL_PARAMETER: &str = "QueueUrl";

/// The most bytes of a rendered request this module reads as that api's wire form.
///
/// The body is the request template RENDERED, which the renderer already bounds, and the frame
/// it was rendered from arrived inside the per-message ceiling this socket reads one under
/// ([`super::transport`]); this is the bound stated HERE, where the bytes are read as a form, so
/// the limit the reading is held to does not have to be traced to another module. A body past
/// it is REFUSED rather than read as a prefix: half a form is a different call from the one the
/// configuration named.
const MAX_FORM_BYTES: usize = 1024 * 1024;

/// What a call API Gateway makes FOR AN API under the role that api's record names is signed
/// with, as a SOCKET keeps it.
///
/// A connection arriving on an api's own socket carries no request and no `OperationContext`
/// of its own, while a session of a role is minted in the records of the SHARED ENGINE and
/// recorded in the emulator's own credential store. Both are therefore taken when the socket
/// is opened and kept for its whole life, the way every other store that plane reads is
/// ([`super::transport`]).
#[derive(Clone)]
pub struct IntegrationRole {
    /// The shared engine, as an owned handle: the role, the session registry and the sessions
    /// this gateway holds all live in it.
    engine: Arc<dyn Any + Send + Sync>,
    /// This service's own vended identity, which the context the credential store is reached
    /// through names.
    identity: ServiceIdentity,
}

impl ::std::fmt::Debug for IntegrationRole {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str("IntegrationRole")
    }
}

impl IntegrationRole {
    /// This handle, over the engine this service was mounted on and the identity it vends.
    pub(in crate::service) fn of<Eng: Send + Sync + 'static>(
        engine: &Arc<Eng>,
        identity: ServiceIdentity,
    ) -> Self {
        Self {
            engine: Arc::clone(engine) as Arc<dyn Any + Send + Sync>,
            identity,
        }
    }

    /// The credential a call this integration makes is signed with: a session of the role its
    /// `CredentialsArn` names.
    ///
    /// `Ok(None)` is a call signed with the credential the in-process transport hands this
    /// service, and `Err` a role this emulator's IAM holds that API Gateway may not assume —
    /// the two cases [`credentials::assumed_role_identity`] states, which is the ONE mint
    /// either half of this service reaches a role session through.
    fn signing_identity(
        &self,
        callback: &EmbeddedEmulator,
        credentials_arn: Option<&str>,
    ) -> Result<Option<SigningIdentity>, Unassumable> {
        let Some(engine) = self.engine.downcast_ref::<::engine::InMemoryEngine>() else {
            return Ok(None);
        };
        // The context the emulator's own CREDENTIAL STORE is reached through: a minted session
        // has to be recorded there for a request presenting it to verify. Its request parts
        // are the ones a call made off any request has — this call is made for a frame, which
        // is no HTTP request of its own — and nothing of them is read: the store belongs to
        // the emulator this handle was taken from.
        let parts = ::http::Request::new(()).into_parts().0;
        let ctx = ::smithy_server_runtime::OperationContext::new(
            &parts,
            &self.identity,
            callback.clone(),
        );
        credentials::assumed_role_identity(engine, ctx.credential_store(), credentials_arn)
    }
}

/// What an `AWS` integration of a WebSocket route addresses when its `IntegrationUri` names a
/// queue action, as that URI and the rendered request together name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::service) struct QueueCall {
    /// The Region of the endpoint the call is addressed at: the one the integration ARN names,
    /// and the api's own where it names none.
    region: String,
    /// The account the queue belongs to, as a queue's url names one.
    account: String,
    /// The queue's own name.
    queue: String,
    /// The action the call names, by that operation's own name.
    action: String,
    /// Every field of the request, by name.
    parameters: BTreeMap<String, String>,
}

impl QueueCall {
    /// The url the call addresses the queue by: `{endpoint}/{account}/{name}`, the form
    /// `CreateQueue` hands back and `GetQueueUrl` reports. A queue url names its queue by that
    /// `{account}/{name}` pair, so this reaches the same queue a url minted on any other
    /// endpoint of this emulator does.
    fn queue_url(&self) -> String {
        format!(
            "https://{SQS_SUBDOMAIN}.{region}.amazonaws.com/{account}/{queue}",
            region = self.region,
            account = self.account,
            queue = self.queue
        )
    }

    /// The body the call travels in: every field it named written back out as the
    /// `application/x-www-form-urlencoded` body a query request carries them in. The `Action`
    /// it names and the `QueueUrl` of the queue the CONFIGURATION resolved are written from
    /// the call — the `path` form names the queue in the URI rather than in the request, so
    /// the field is written from the queue this call resolved to either way — and the api
    /// `Version` every such request states is added only where the request stated none.
    fn form_body(&self) -> Vec<u8> {
        let mut fields = self.parameters.clone();
        fields.insert(ACTION_PARAMETER.to_string(), self.action.clone());
        fields.insert(QUEUE_URL_PARAMETER.to_string(), self.queue_url());
        fields
            .entry(VERSION_PARAMETER.to_string())
            .or_insert_with(|| SQS_API_VERSION.to_string());
        let mut written = ::url::form_urlencoded::Serializer::new(String::new());
        for (field, value) in &fields {
            written.append_pair(field, value);
        }
        written.finish().into_bytes()
    }
}

/// What the service ANSWERED one such call, as the route relays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::service) struct Relayed {
    /// The status that service answered with, which is the status the call produced and so the
    /// status this integration's own responses are selected by.
    pub(in crate::service) status: u16,
    /// The document it answered, as it sent it — the served call's `{Action}Response` envelope
    /// and the refused call's `ErrorResponse` alike.
    pub(in crate::service) document: String,
}

/// What `integration_uri` addresses when it names a queue action, with `body` — the rendered
/// request template — read as the wire form that api carries a call in.
///
/// `None` when the URI names no such call, which leaves it to the reader of the Lambda
/// function-invoking action; `Some(Err(…))` when it DOES name that service and no call can be
/// read off the configuration; `Some(Ok(call))` for the call to make.
pub(in crate::service) fn addressed(
    integration_uri: &str,
    default_region: &str,
    body: &str,
) -> Option<Result<QueueCall, Unserved>> {
    let arn = ::service_common::arn::parse(integration_uri)?;
    if arn.vendor != APIGATEWAY_VENDOR || named_service(arn.account) != SQS_SUBDOMAIN {
        return None;
    }
    Some(resolved(&arn, default_region, body))
}

/// The SERVICE the fifth field of an integration ARN names, from the two spellings
/// `Integration$IntegrationUri` documents for it (`{subdomain.service|service}`): the field
/// itself, or the label after its last dot where the URI carries a subdomain in front of it —
/// which names the same service either way.
fn named_service(field: &str) -> &str {
    match field.rsplit_once('.') {
        Some((_, service)) => service,
        None => field,
    }
}

/// The call the integration ARN `arn` and the rendered request `body` together name.
fn resolved(
    arn: &::service_common::arn::Arn<'_>,
    default_region: &str,
    body: &str,
) -> Result<QueueCall, Unserved> {
    let region = match arn.region.is_empty() {
        true => default_region,
        false => arn.region,
    };
    if body.len() > MAX_FORM_BYTES {
        return Err(Unserved::Unperformable(format!(
            "this route's rendered request of {bytes} bytes is larger than the {MAX_FORM_BYTES} \
             bytes this emulator reads one as the service's wire form, so the call it names \
             cannot be read",
            bytes = body.len()
        )));
    }
    let named_queue = match arn.resource.strip_prefix(PATH_FORM_PREFIX) {
        Some(path) => Some(addressed_path(path).ok_or_else(|| {
            Unserved::Unperformable(
                "this route's integration addresses the Amazon SQS path form but names no \
                 {account-id}/{queue-name} under it"
                    .to_string(),
            )
        })?),
        None => None,
    };
    let (named_action, fixed) = match arn.resource.strip_prefix(ACTION_FORM_PREFIX) {
        Some(named) => match named.split_once('&') {
            Some((name, pairs)) => (Some(name.to_string()), pairs),
            None => (Some(named.to_string()), ""),
        },
        None => (None, ""),
    };
    if named_queue.is_none() && named_action.is_none() {
        return Err(Unserved::Unperformable(
            "this route's integration addresses neither the path nor the action form of an \
             Amazon SQS call"
                .to_string(),
        ));
    }
    // The two places such an integration carries the fields of a query api's request, in the
    // order a later one overrides an earlier.
    let mut parameters = BTreeMap::new();
    for (field, value) in form_fields(fixed.as_bytes()) {
        parameters.insert(field, value);
    }
    for (field, value) in form_fields(body.as_bytes()) {
        parameters.insert(field, value);
    }
    let action = named_action
        .or_else(|| parameters.get(ACTION_PARAMETER).cloned())
        .ok_or_else(|| {
            Unserved::Unperformable(
                "this route's integration names no Amazon SQS action and its request carries \
                 no Action field, so it names no call"
                    .to_string(),
            )
        })?;
    // The action travels in the request as that api's own wire form names one, so a value
    // that is no action name at all places no call rather than being sent as a field.
    if action.is_empty() || !action.chars().all(char::is_alphanumeric) {
        return Err(Unserved::Unperformable(format!(
            "this route's integration names {action:?}, which is no Amazon SQS action"
        )));
    }
    let (account, queue) = match named_queue {
        Some(addressed) => addressed,
        None => {
            let url = parameters.get(QUEUE_URL_PARAMETER).ok_or_else(|| {
                Unserved::Unperformable(
                    "this route's integration names no queue and its request carries no \
                     QueueUrl field, so the call addresses no queue"
                        .to_string(),
                )
            })?;
            split_queue_path(url).ok_or_else(|| {
                Unserved::Unperformable(
                    "this route's integration request names a QueueUrl that is no \
                     {account-id}/{queue-name}, so the call addresses no queue"
                        .to_string(),
                )
            })?
        }
    };
    Ok(QueueCall {
        region: region.to_string(),
        account,
        queue,
        action,
        parameters,
    })
}

/// The queue the `path` form of an integration URI names: `{account-id}/{queue-name}`, which
/// is that api's own REST path for a queue, or a name alone — a path that names only the
/// queue, and so one of THIS account, whose queues this emulator holds.
fn addressed_path(path: &str) -> Option<(String, String)> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.contains('/') {
        true => split_queue_path(trimmed),
        false => Some((
            ::engine::emulator_account_id().to_string(),
            trimmed.to_string(),
        )),
    }
}

/// The `{account-id}` and `{queue-name}` a queue url ends in, which is how a `QueueUrl` field
/// names a queue.
fn split_queue_path(path: &str) -> Option<(String, String)> {
    let (before, queue) = path.trim_end_matches('/').rsplit_once('/')?;
    let account = match before.rsplit_once('/') {
        Some((_, account)) => account,
        None => before,
    };
    (!queue.is_empty() && !account.is_empty()).then(|| (account.to_string(), queue.to_string()))
}

/// The fields of an `application/x-www-form-urlencoded` body, decoded by the maintained
/// reader for that media type rather than by a split written here — so a field whose value
/// carries a `&`, a `=` or a percent escape is read as the one value it is, exactly as the
/// `$util.urlEncode` of a request template wrote it.
fn form_fields(body: &[u8]) -> Vec<(String, String)> {
    ::url::form_urlencoded::parse(body)
        .map(|(field, value)| (field.into_owned(), value.into_owned()))
        .collect()
}

/// Make `call` against the service it addresses, in process, and answer what that service
/// answered.
///
/// `Err` only where there is no answer FROM THE SERVICE at all — the request could not be
/// signed or rendered, or it reached no such service in this emulator. Every answer the
/// service DID give, refusals included, is a [`Relayed`] answer for the route to map.
pub(in crate::service) async fn answered(
    callback: &EmbeddedEmulator,
    role: &IntegrationRole,
    credentials_arn: Option<&str>,
    call: &QueueCall,
) -> Result<Relayed, Unserved> {
    let signing = role
        .signing_identity(callback, credentials_arn)
        .map_err(|Unassumable(reason)| Unserved::Unperformable(reason))?;
    let host = format!("{SQS_SUBDOMAIN}.{}.amazonaws.com", call.region);
    let built = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header(::http::header::HOST, &host)
        .header(::http::header::CONTENT_TYPE, FORM_CONTENT_TYPE)
        .header(::http::header::ACCEPT, ASKED_SERIALIZATION);
    // The token a session of the role was minted with, stated before the request is signed so
    // the signature covers it ([`SECURITY_TOKEN_HEADER`]).
    let built = match signing.as_ref().and_then(|identity| identity.session_token.as_deref()) {
        Some(token) => built.header(SECURITY_TOKEN_HEADER, token),
        None => built,
    };
    let mut request = built
        .body(call.form_body())
        .map_err(|error| {
            Unserved::Unperformable(format!(
                "this route's integration does not render a request to Amazon SQS, so no call \
                 was made: {error}"
            ))
        })?;
    // Signed the ONE way this tree signs an in-process call: with the session of the role the
    // integration names where there is one, and otherwise with the credential the in-process
    // transport hands this service. The secret reaches the request's `Authorization` and
    // nothing else.
    let signed = match &signing {
        Some(identity) => {
            ::service_common::in_process_sigv4::sign_in_process_request_as(
                &mut request,
                SQS_SUBDOMAIN,
                &call.region,
                &identity.access_key_id,
                &identity.secret_access_key,
            )
            .await
        }
        None => {
            ::service_common::in_process_sigv4::sign_callback_request(
                &mut request,
                SQS_SUBDOMAIN,
                &call.region,
                callback,
            )
            .await
        }
    };
    signed.map_err(|error| {
        ::tracing::warn!(%error, "this route's Amazon SQS call could not be signed");
        Unserved::Unperformable(
            "this route's integration request to Amazon SQS could not be signed, so no call \
             was made"
                .to_string(),
        )
    })?;
    let (parts, body) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    ))
    .map_err(|error| {
        Unserved::Unperformable(format!(
            "this route's integration does not render a request to Amazon SQS, so no call was \
             made: {error}"
        ))
    })?;
    let answer = ::aws_smithy_runtime_api::client::http::HttpConnector::call(
        &callback.http_connector(),
        request,
    )
    .await
    .map_err(|error| {
        Unserved::Undelivered(format!(
            "this route's integration request to Amazon SQS was not answered: {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        ))
    })?;
    let status = answer.status().as_u16();
    let document = answer.body().bytes().unwrap_or_default().to_vec();
    // The emulator's own FRONT DOOR refusal is not an answer from the service: an emulator
    // with no queue api mounted answers the call that way, and relaying it would hand the
    // client a status and a document for a call nothing served. `service_common` owns the one
    // reading of that refusal.
    if ::service_common::in_process_refusal::is_transport_refusal(&document) {
        return Err(Unserved::Undelivered(
            "this route's integration request reached no Amazon SQS in this emulator, so there \
             is no answer to relay"
                .to_string(),
        ));
    }
    Ok(Relayed {
        status,
        document: String::from_utf8_lossy(&document).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account whose queues this emulator holds, written as a queue url and a path form
    /// name it.
    fn account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// The URI an `AWS` integration names a queue with, in the `path` form.
    fn path_uri(region: &str, queue: &str) -> String {
        format!(
            "arn:aws:apigateway:{region}:sqs:path/{}/{queue}",
            account()
        )
    }

    /// RULE: the fifth field of an integration ARN names the service, in either documented
    /// spelling — the service label alone, or a subdomain in front of it.
    #[test]
    fn the_service_is_the_label_after_the_last_dot_of_the_field() {
        // Rows span the spellings the member documents, plus the ones that name another
        // service entirely.
        let rows: &[(&str, &str, &str)] = &[
            ("the service label alone", "sqs", "sqs"),
            ("a subdomain in front of it", "eu-west-1.sqs", "sqs"),
            ("two labels in front of it", "a.b.sqs", "sqs"),
            ("another service", "lambda", "lambda"),
            ("an empty field", "", ""),
        ];
        for (case, field, expected) in rows {
            let actual = named_service(field);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a URI naming no queue action of that service is read by no part of this module,
    /// which is what leaves the Lambda function-invoking action to its own reader.
    #[test]
    fn only_an_integration_uri_naming_the_queue_api_addresses_one() {
        // Rows span the values an `IntegrationUri` carries: the queue api in either spelling,
        // the function-invoking action, another vendor's ARN, an upstream URL and a value that
        // is no ARN at all.
        let rows: &[(&str, String, bool)] = &[
            ("the queue api's path form", path_uri("us-east-1", "orders"), true),
            (
                "the queue api behind a subdomain",
                "arn:aws:apigateway:us-east-1:eu-west-1.sqs:action/SendMessage".to_string(),
                true,
            ),
            (
                "the function-invoking action",
                "arn:aws:apigateway:us-east-1:lambda:path/2015-03-31/functions/\
                 arn:aws:lambda:us-east-1:000000000000:function:orders/invocations"
                    .to_string(),
                false,
            ),
            (
                "another vendor's ARN",
                "arn:aws:sqs:us-east-1:000000000000:orders".to_string(),
                false,
            ),
            ("an upstream URL", "https://example.test/orders".to_string(), false),
            ("a value that is no ARN", "orders".to_string(), false),
        ];
        for (case, uri, addresses) in rows {
            let read = addressed(uri, "us-east-1", "Action=SendMessage&MessageBody=hi").is_some();
            assert_eq!(
                read, *addresses,
                "case {case:?}: expected the queue api addressed={addresses}, got {read} for \
                 {uri:?}"
            );
        }
    }

    /// RULE: the action is the `action` form's own name, else the `Action` field the rendered
    /// request carries; the queue is the `path` form's `{account-id}/{queue-name}`, else the
    /// `QueueUrl` field of that request; and the request's own fields stand over the ones the
    /// URI fixes.
    #[test]
    fn the_uri_and_the_rendered_request_together_name_the_call() {
        let account = account();
        /// One case: what a failing assertion calls it, the URI, the rendered request, and the
        /// `(action, queue, the value of one named field)` it names.
        type Row = (&'static str, String, String, Option<(&'static str, String, Option<String>)>);
        // Rows differ along WHERE each part of the call comes from: the two URI forms, the
        // action and the queue stated in the request instead, a parameter the URI fixes, the
        // same parameter overridden by the request, a queue named by bare name, and the forms
        // that name no call at all.
        let rows: Vec<Row> = vec![
            (
                "the path form with the action in the request",
                path_uri("us-east-1", "orders"),
                "Action=SendMessage&MessageBody=hello".to_string(),
                Some(("SendMessage", "orders".to_string(), Some("hello".to_string()))),
            ),
            (
                "the action form with the queue in the request",
                "arn:aws:apigateway:us-east-1:sqs:action/ReceiveMessage".to_string(),
                format!("QueueUrl=https%3A%2F%2Fsqs.us-east-1.amazonaws.com%2F{account}%2Finbox"),
                Some(("ReceiveMessage", "inbox".to_string(), None)),
            ),
            (
                "a parameter the action form fixes",
                "arn:aws:apigateway:us-east-1:sqs:action/SendMessage&MessageBody=fixed"
                    .to_string(),
                format!("QueueUrl={account}%2Forders"),
                Some(("SendMessage", "orders".to_string(), Some("fixed".to_string()))),
            ),
            (
                "the request overriding a parameter the URI fixes",
                "arn:aws:apigateway:us-east-1:sqs:action/SendMessage&MessageBody=fixed"
                    .to_string(),
                format!("QueueUrl={account}%2Forders&MessageBody=rendered"),
                Some((
                    "SendMessage",
                    "orders".to_string(),
                    Some("rendered".to_string()),
                )),
            ),
            (
                "a path form naming only the queue",
                "arn:aws:apigateway:us-east-1:sqs:path/orders".to_string(),
                "Action=PurgeQueue".to_string(),
                Some(("PurgeQueue", "orders".to_string(), None)),
            ),
            (
                "a path form naming nothing under it",
                "arn:aws:apigateway:us-east-1:sqs:path/".to_string(),
                "Action=SendMessage&MessageBody=hello".to_string(),
                None,
            ),
            (
                "neither form",
                "arn:aws:apigateway:us-east-1:sqs:queues/orders".to_string(),
                "Action=SendMessage".to_string(),
                None,
            ),
            (
                "the action form naming no action the api publishes a name for",
                "arn:aws:apigateway:us-east-1:sqs:action/send message".to_string(),
                String::new(),
                None,
            ),
            (
                "a request naming no action at all",
                path_uri("us-east-1", "orders"),
                "MessageBody=hello".to_string(),
                None,
            ),
            (
                "an action form whose request names no queue",
                "arn:aws:apigateway:us-east-1:sqs:action/SendMessage".to_string(),
                "MessageBody=hello".to_string(),
                None,
            ),
        ];
        for (case, uri, body, expected) in rows {
            let read = addressed(&uri, "us-west-2", &body)
                .unwrap_or_else(|| panic!("case {case:?}: the queue api must be addressed"));
            match (&expected, &read) {
                (None, Err(_)) => {}
                (Some((action, queue, message)), Ok(call)) => {
                    assert_eq!(
                        (call.action.as_str(), call.queue.as_str()),
                        (*action, queue.as_str()),
                        "case {case:?}: expected ({action:?}, {queue:?}), got {call:?}"
                    );
                    let carried = call.parameters.get("MessageBody").cloned();
                    assert_eq!(
                        carried, *message,
                        "case {case:?}: expected MessageBody {message:?}, got {carried:?}"
                    );
                }
                _ => panic!("case {case:?}: expected {expected:?}, got {read:?}"),
            }
        }
    }

    /// RULE, at its boundary: a rendered request larger than the bytes this emulator reads one
    /// as that api's wire form names no call at all — it is refused rather than read as a
    /// prefix, which would be a different call from the one the configuration named.
    #[test]
    fn a_rendered_request_past_the_form_bound_names_no_call() {
        // Rows span the bound: the largest body that is read, and one byte past it.
        let filler = |bytes: usize| {
            let prefix = "Action=SendMessage&MessageBody=";
            format!("{prefix}{}", "a".repeat(bytes - prefix.len()))
        };
        let rows: &[(&str, usize, bool)] = &[
            ("the largest body that is read", MAX_FORM_BYTES, true),
            ("one byte past the bound", MAX_FORM_BYTES + 1, false),
        ];
        for (case, bytes, read) in rows {
            let body = filler(*bytes);
            let answered = addressed(&path_uri("eu-west-1", "orders"), "eu-west-1", &body)
                .unwrap_or_else(|| panic!("case {case:?}: the queue api must be addressed"));
            assert_eq!(
                answered.is_ok(),
                *read,
                "case {case:?}: expected a call to be read={read}, got {answered:?}"
            );
        }
    }

    /// RULE: the Region the call is addressed at is the one the integration ARN names, and the
    /// api's own where it names none — and the queue url the call carries names the queue by
    /// its `{account}/{name}` pair at that endpoint.
    #[test]
    fn the_call_is_addressed_in_the_region_the_uri_names() {
        let account = account();
        // Rows differ along the ARN's own Region field: one stated, one left empty, and one of
        // another partition's Region.
        let rows: &[(&str, String, &str)] = &[
            ("a Region the ARN states", path_uri("eu-west-1", "orders"), "eu-west-1"),
            (
                "an ARN stating no Region, which is the api's own",
                format!("arn:aws:apigateway::sqs:path/{account}/orders"),
                "ap-south-1",
            ),
            ("another Region entirely", path_uri("us-west-2", "orders"), "us-west-2"),
        ];
        for (case, uri, expected) in rows {
            let call = addressed(uri, "ap-south-1", "Action=SendMessage&MessageBody=hi")
                .unwrap_or_else(|| panic!("case {case:?}: the queue api must be addressed"))
                .unwrap_or_else(|unserved| {
                    panic!("case {case:?}: a call must be read, got {unserved:?}")
                });
            assert_eq!(
                call.region, *expected,
                "case {case:?}: expected the Region {expected:?}, got {:?}",
                call.region
            );
            let url = call.queue_url();
            let owed = format!("https://sqs.{expected}.amazonaws.com/{account}/orders");
            assert_eq!(
                url, owed,
                "case {case:?}: expected the queue url {owed:?}, got {url:?}"
            );
        }
    }

    /// RULE: the body the call travels in carries the `Action` it names, the `QueueUrl` of the
    /// queue the configuration addressed and the api `Version` every such request states,
    /// beside every field the rendered request carried.
    #[test]
    fn the_call_travels_as_the_wire_form_that_api_carries_one_in() {
        let account = account();
        let call = addressed(
            &path_uri("us-east-1", "orders"),
            "us-east-1",
            "Action=SendMessage&MessageBody=a%20b%26c",
        )
        .expect("the queue api is addressed")
        .expect("a call is read");
        let written = String::from_utf8(call.form_body()).expect("a form body is text");
        let read: BTreeMap<String, String> = form_fields(written.as_bytes()).into_iter().collect();
        // Each field the request owes, and the value it owes: the action, the queue this call
        // addressed, the api version, and the message as the template rendered it.
        let owed: &[(&str, String)] = &[
            ("Action", "SendMessage".to_string()),
            (
                "QueueUrl",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/orders"),
            ),
            ("Version", SQS_API_VERSION.to_string()),
            ("MessageBody", "a b&c".to_string()),
        ];
        for (field, value) in owed {
            let carried = read.get(*field).cloned();
            assert_eq!(
                carried.as_deref(),
                Some(value.as_str()),
                "case {field:?}: expected {value:?} in {written:?}, got {carried:?}"
            );
        }
    }
}
