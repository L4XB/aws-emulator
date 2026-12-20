// SPDX-License-Identifier: CC0-1.0

//! Which REGION's endpoint a repository is reachable at — the regional scope of every
//! request that addresses a repository by name, decided once in front of the service.
//!
//! # The rule
//!
//! A CodeCommit repository exists in the Region it was created in and nowhere else: its
//! ARN names that Region, its clone URLs are served from that Region's git host, and the
//! KMS key it is encrypted under lives at the same Region's endpoint
//! ([`crate::state::Repository`] records all three). Another Region's endpoint therefore
//! holds no such repository, and a request addressed to it is answered with the modelled
//! `RepositoryDoesNotExistException` ("The specified repository does not exist", client,
//! 400) — the same answer that endpoint gives for a name no repository of the account
//! ever had. Nothing of the repository is read or written on the way to it, so a client
//! that targets the wrong Region is told the repository is not there instead of being
//! served metadata whose own ARN contradicts the endpoint it came from.
//!
//! A repository NAME is unique across the account — "the repository name must be unique
//! across the calling Amazon Web Services account"
//! (`smithy_query(query="doc",shape="CreateRepositoryInput",member="repositoryName")`) —
//! so a name belongs to at most one Region, and that Region is the one the stored
//! repository records.
//!
//! # Where the decision is taken
//!
//! Here, once, for every operation of this service, beside the IAM decision
//! ([`super::identity_authorization`], which runs first: a caller its policies do not
//! cover is told it is not authorized rather than told anything about what any Region
//! holds). Taking it in front of the handlers is what makes it ONE resolution of a
//! repository address that no handler can forget, in the same place and for the same
//! reason the IAM decision is taken there.
//!
//! The refusal is the MODEL's own shape, schema and name
//! ([`crate::ops::types::RepositoryDoesNotExistException`]), rendered in the envelope
//! every other error of this endpoint is rendered in, with the message this crate words
//! that code with ([`crate::state::repository_does_not_exist_message`]) — so a client
//! cannot tell this answer apart from the one a handler gives, which is the point.
//!
//! # Which requests it decides
//!
//! The requests that address ONE repository by name: `repositoryName`, the `oldName` a
//! rename carries, and the `resourceArn` of a tagging call — read off the request's own
//! body, which on this protocol is the operation's input as JSON. Every operation that
//! takes such a member models `RepositoryDoesNotExistException` except the two below,
//! which address a repository by a name the endpoint may legitimately hold none for and
//! model no such refusal:
//!
//! * `CreateRepository`, whose name must be FREE rather than held, and which answers
//!   `RepositoryNameExistsException` for a name the account already holds — in any
//!   Region, since the name is account-unique;
//! * `DeleteRepository`, which reports the id of what it removed and nothing when it
//!   removed nothing, so its own handler resolves the repository within the request's
//!   Region.
//!
//! The reads that name SEVERAL repositories (`repositoryNames`) and the listing that
//! names none report per-repository rather than refusing the call, so they resolve the
//! Region in their own handlers too.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{OperationContext, ServerHttpProtocol};

use crate::ops::types::RepositoryDoesNotExistException;

/// The member a request names the one repository it addresses by.
const REPOSITORY_NAME_MEMBER: &str = "repositoryName";

/// The member a RENAME names the repository it is about by, which is the name the
/// account holds it under.
const OLD_NAME_MEMBER: &str = "oldName";

/// The member a tagging call names the repository it is about by, as that repository's
/// ARN.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The operations that address a repository by a name this endpoint may hold none for,
/// and model no `RepositoryDoesNotExistException` to answer with (see the module docs).
const NOT_REGION_SCOPED: [&str; 2] = ["CreateRepository", "DeleteRepository"];

/// The HTTP status the refusal travels with: `RepositoryDoesNotExistException` is a
/// client error, which is a 400 in this `awsJson1_1` service's envelope — the status the
/// handlers that answer the same shape carry.
const DOES_NOT_EXIST_STATUS: u16 = 400;

/// The response this gate answers `req` with — the Region it was addressed to holds no
/// repository of the name it names — or `None` to leave the request to the operation
/// `key` names.
pub(super) fn refusal_response<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    key: &str,
) -> Option<RtResponse> {
    let name = addressed_repository_name(key, req)?;
    let region = crate::state::region_of(ctx.parts());
    let state = crate::state::service_state(engine)?;
    // The guard is taken, read and dropped here, before the request is served: the
    // operation this gate admits takes that guard itself.
    let elsewhere = {
        let store = state.lock();
        store
            .repositories
            .get(&name)
            .is_some_and(|repository| repository.region != region)
    };
    if !elsewhere {
        return None;
    }
    let refusal = RepositoryDoesNotExistException {
        message: Some(crate::state::repository_does_not_exist_message(&name)),
    };
    match protocol.serialize_error(
        &refusal,
        &crate::ops::types::SCHEMA_REPOSITORY_DOES_NOT_EXIST_EXCEPTION,
        RepositoryDoesNotExistException::shape_name(),
        DOES_NOT_EXIST_STATUS,
    ) {
        Ok(response) => Some(response),
        // Built from the model's own shape and a message of this crate's, so it cannot
        // fail to render; a failure is traced and the request is then served by the
        // operation the routing table names, which answers for the Region its own
        // handler resolves — never as a success of this gate's.
        Err(error) => {
            ::tracing::warn!(
                %error,
                "the regional-scope refusal would not serialize in this service's envelope"
            );
            None
        }
    }
}

/// The name of the ONE repository `req` addresses, for an operation whose refusal this
/// gate may answer; `None` for every other request.
fn addressed_repository_name(key: &str, req: &RtRequest) -> Option<String> {
    if NOT_REGION_SCOPED.contains(&key) {
        return None;
    }
    let submitted: ::serde_json::Value = req
        .body()
        .bytes()
        .and_then(|body| ::serde_json::from_slice(body).ok())?;
    let member = |name: &str| {
        submitted
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
    };
    if let Some(name) = member(REPOSITORY_NAME_MEMBER).or_else(|| member(OLD_NAME_MEMBER)) {
        return Some(name.to_string());
    }
    // A tagging call is addressed by the repository's ARN, read the one way this crate
    // reads one: an ARN that names no repository of this service addresses none here,
    // and the handler answers for the ARN itself.
    let resource = member(RESOURCE_ARN_MEMBER)?;
    crate::state::repository_name_of_resource_arn(resource)
        .ok()
        .map(str::to_string)
}
