// SPDX-License-Identifier: CC0-1.0

//! How a queue is ADDRESSED: the url this service reports for one, and what a value
//! supplied where a `QueueUrl` is expected addresses.
//!
//! The two halves are one subject read in opposite directions, so they live together.
//!
//! # The url a call reports
//!
//! A `QueueUrl` is the only handle every queue-addressed operation takes, and a client SENDS
//! IT BACK — so the url names an endpoint this emulator ANSWERS on: the address the call
//! reached it at ([`reported_endpoint_authority`]), followed by the queue's own
//! `/<accountId>/<QueueName>` path, which is the only part that comes from the store. A host
//! composed under that address instead of being the address itself resolves nowhere, because a
//! resolver answers the names this process is served under and not labels prepended to them.
//!
//! # The queue a value addresses
//!
//! Read the other way round, the `/<accountId>/<QueueName>` path is what names the queue:
//! a value supplied for a `QueueUrl` is resolved by that pair and not by its authority
//! ([`queue_address`]), so a client reaches its queue through whichever endpoint of this
//! emulator it holds a url for.
//!
//! A value that resolves no queue is refused for one of two reasons, and they are not the
//! same fault ([`unresolved_queue_address`]). This endpoint answers for exactly ONE account,
//! so an address whose path names THAT account is one of its own: when it holds no queue of
//! the name, the queue is what is missing, and the caller has one to create or stop
//! addressing. A value that is no address of this endpoint — one naming another account's
//! id, one naming no account at all, or a lone value shaped like no queue name, a queue ARN
//! being the common one — names no
//! queue of this endpoint to be absent, so what the caller has to fix is the address itself,
//! and the refusal names where that value points. A url naming an ENDPOINT with no queue path
//! under it at all is read by what the call DOES with that path: an operation that delivers a
//! message to the queue the path names was handed no queue to deliver to, and one that answers
//! about a queue's own configuration was handed an address it does not serve
//! ([`unresolved_send_address`]).
//!
//! # The region a url addresses
//!
//! WHICH region's queue a `QueueUrl` names is the REQUEST's region for a call that has
//! already arrived: a regional endpoint serves the queues of its own region and no other's
//! ([`super::ComAmazonawsSqsAmazonsqsState::queue_by_url`]). A caller that has NOT made the
//! call yet — another service of this emulator acting on a caller's behalf at the queue one
//! of its own configurations names by url — has the opposite question: which region to
//! address, which on AWS is the one the url's authority names. A url minted on this
//! emulator's own endpoint names none, because that one endpoint answers for every region,
//! so the reading for such a caller is [`holding_region`]: the region this store holds the
//! queue that url names in.

use crate::ops::types::{InvalidAddress, QueueDoesNotExist};

/// The `host[:port]` a queue url this call reports must name: an endpoint this emulator
/// ANSWERS on.
///
/// A queue url is the one handle every queue-addressed operation takes, so a client is handed
/// it in order to SEND IT BACK — it has to address a listener of this process:
///
/// * the address the request REACHED this emulator at
///   ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`]), port
///   and all — a client dialling the url it was handed arrives back here;
/// * else the address this process is SERVED at
///   ([`::service_common::data_plane_addressing::served_endpoint_authority`]), so a url minted
///   on an in-process call of another service still names an address that service's own caller
///   can reach;
/// * else Amazon SQS's own regional endpoint host, for a caller that addressed one of AWS's
///   own hosts and so resolves those names itself
///   ([`::service_common::data_plane_addressing::service_endpoint_host`]).
///
/// What the authority is NOT is a name COMPOSED under that address — `sqs.<region>.<zone>`
/// over the zone it resolves in: a resolver answers the names this process is served under and
/// not labels prepended to them, so such a host is one no client can dial, however faithfully
/// it is shaped. WHICH queue a url addresses is decided by its `/<accountId>/<QueueName>` path
/// alone ([`queue_address`]), so a reader that recovers the queue's region from a url it was
/// handed reads it off the queue's own ARN instead ([`super::queue_arn`], reported beside it).
pub fn reported_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> String {
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| {
            ::service_common::data_plane_addressing::served_endpoint_authority(
                ctx.endpoint().as_str(),
            )
        })
        .unwrap_or_else(|| {
            ::service_common::data_plane_addressing::service_endpoint_host(
                super::ARN_SERVICE,
                region,
            )
        })
}

/// The url THIS call reports for the queue called `name`: the endpoint it reached
/// ([`reported_endpoint_authority`]) followed by the queue's own
/// `/<accountId>/<QueueName>` path.
///
/// The ONE builder every operation that hands a caller a queue url goes through
/// (`CreateQueue`, `GetQueueUrl`, `ListQueues`, `ListDeadLetterSourceQueues`), so no two of
/// them can report a queue at different addresses.
pub fn reported_queue_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> String {
    queue_url_at(
        &reported_endpoint_authority(ctx, region),
        ::engine::emulator_account_id(),
        name,
    )
}

/// A queue address written out: `https://<authority>/<accountId>/<QueueName>`.
///
/// The FORM of every queue url, wherever the authority came from — so the path a reader
/// resolves a queue by ([`queue_address`]) is composed in one place.
pub fn queue_url_at(authority: &str, account: &str, name: &str) -> String {
    format!("https://{authority}/{account}/{name}")
}

/// What a value supplied where a `QueueUrl` is expected addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueAddress<'a> {
    /// The queue called this, of the account this endpoint answers for — in whichever
    /// region the call was made in ([`super::ComAmazonawsSqsAmazonsqsState::queue_by_url`]).
    OfThisAccount(&'a str),
    /// An address of THIS account that names no queue: the account segment is the last one,
    /// or a further segment follows the queue name — and a request that addressed no queue
    /// at all, supplying no text or the root path alone. What it addressed is a queue that
    /// is not here.
    NoQueueOfThatAddress,
    /// A queue address of ANOTHER account: well formed, and no address this endpoint serves
    /// — it answers for exactly one account's addresses, so no queue can stand at one
    /// ([`super::queue_url_of_account`]).
    OfAnotherAccount,
    /// A url naming an ENDPOINT with no queue path under it at all: it addresses the service
    /// and names no queue of any account there.
    ///
    /// Which fault that is depends on what the call DOES with the path it was given, which
    /// is why it is its own variant ([`unresolved_queue_address`] against
    /// [`unresolved_send_address`]).
    EndpointWithNoQueuePath,
    /// NO queue address at all: a path naming no account id anywhere, or a lone value shaped
    /// like no `QueueName` —
    /// a queue ARN supplied where a url belongs being the common one. Nothing in it names
    /// a queue of any account, so there is no queue of it to be absent.
    NotAnAddress,
}

/// The queue `value` addresses, read off the `<accountId>/<QueueName>` path it carries.
///
/// That path is what names a queue: the OWNING ACCOUNT's id, and the queue's name as the
/// segment right after it. Reading the path rather than the whole string is what lets a
/// client reach its queue through any endpoint this emulator answers on — the url it was
/// handed, one built for another host name, the same url with its scheme, its endpoint or
/// its query dropped — and is why the authority decides nothing here. A url's query and
/// fragment name no part of the path, and a trailing `/` is part of no segment: RECORDED —
/// a `GetQueueAttributes` whose `QueueUrl` is the queue's url with a query string appended
/// is served that queue's attributes.
///
/// A value carrying no path at all is a bare `QueueName`, which addresses this account's
/// queue of that name: RECORDED — a `GetQueueAttributes` whose `QueueUrl` is the queue's
/// name alone is served that queue's attributes. It is a name, so it has to be shaped like
/// one ([`shaped_like_a_queue_name`]); a lone value that is not — a queue ARN — names no
/// queue and carries no path either, so it is no address at all.
///
/// This endpoint answers for exactly ONE account, so WHICH account the path names is what
/// decides whether the address is one it serves at all. A path naming this account's id
/// addresses a queue of this endpoint, and names it when the queue's name is the one segment
/// that follows: RECORDED — a url or an `<accountId>/<QueueName>` path with one further
/// segment appended is refused as the ABSENCE of a queue, not as a bad address. A path
/// naming another account's id is an address this endpoint does not serve, and so is one
/// naming no account at all: RECORDED — a `GetQueueAttributes` whose `QueueUrl` is a
/// well-formed queue url under another account's id is refused as an address fault.
pub fn queue_address(value: &str) -> QueueAddress<'_> {
    // A url names its path up to the query and the fragment; neither is part of it.
    let addressed = value
        .split('#')
        .next()
        .unwrap_or(value)
        .split('?')
        .next()
        .unwrap_or(value);
    let trimmed = addressed.trim_end_matches('/');
    if trimmed.is_empty() {
        // No text at all, or the root path alone: the request addressed no queue.
        return QueueAddress::NoQueueOfThatAddress;
    }
    let (path, under_an_endpoint) = match trimmed.split_once("://") {
        // A url: its path is whatever follows the authority, and an authority with nothing
        // under it names an endpoint and no queue of it.
        Some((_, after_scheme)) => match after_scheme.split_once('/') {
            Some((_, path)) => (path, true),
            None => return QueueAddress::EndpointWithNoQueuePath,
        },
        // No scheme: the value is the path itself, rooted at an endpoint or relative to it.
        None => match trimmed.strip_prefix('/') {
            Some(rooted) => (rooted, true),
            None => (trimmed, false),
        },
    };
    // The path is read a segment at a time, so no value of a request is ever collected.
    let mut after_this_account = path
        .split('/')
        .skip_while(|segment| *segment != ::engine::emulator_account_id());
    if after_this_account.next().is_some() {
        // This account's address: the queue is the ONE segment following its id.
        return match (after_this_account.next(), after_this_account.next()) {
            (Some(name), None) if !name.is_empty() => QueueAddress::OfThisAccount(name),
            _ => QueueAddress::NoQueueOfThatAddress,
        };
    }
    if path.split('/').any(addresses_an_account) {
        return QueueAddress::OfAnotherAccount;
    }
    let mut segments = path.split('/');
    match (segments.next(), segments.next()) {
        // A lone value under no endpoint is a bare `QueueName`, where it is shaped like one.
        (Some(name), None) if !under_an_endpoint && shaped_like_a_queue_name(name) => {
            QueueAddress::OfThisAccount(name)
        }
        _ => QueueAddress::NotAnAddress,
    }
}

/// Whether `value` is shaped like a `QueueName` — which is what a value carrying no path at
/// all has to be for there to be a queue it names.
///
/// The shape is the characters `CreateQueueRequest$QueueName` admits ("Valid values:
/// alphanumeric characters, hyphens (-), and underscores (_)", plus the
/// [`super::FIFO_QUEUE_NAME_SUFFIX`] a FIFO queue's name ends with). A value holding
/// anything else could be no queue's name in any account, and a lone value is nothing but a
/// name, so it addresses nothing at all: a queue ARN passed where a url belongs is exactly
/// such a value.
///
/// The published LENGTH bound is deliberately not part of this: a name-shaped value longer
/// than a queue's name can be still addresses a queue by name, one that no account can hold
/// — an absence, not an unreadable address.
fn shaped_like_a_queue_name(value: &str) -> bool {
    let body = value
        .strip_suffix(super::FIFO_QUEUE_NAME_SUFFIX)
        .unwrap_or(value);
    !body.is_empty()
        && body
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_')
}

/// Whether `segment` is shaped like the account id a queue address carries: an Amazon Web
/// Services account number, which is the only thing the segment ahead of the queue name can
/// be — read through the one reading of that form this service has
/// ([`super::names_an_account`]).
fn addresses_an_account(segment: &str) -> bool {
    super::names_an_account(segment)
}

/// The region this emulator HOLDS the queue `queue_url` addresses in, for a CALLER that
/// holds that url and has to address its call to one region — another service of this
/// emulator making a call on a caller's behalf at the queue a configuration of its own
/// names by url ([`QueueAddress`] read for a request that is not yet made).
///
/// A queue url is the queue's whole address: its `/<accountId>/<QueueName>` path names the
/// queue and its authority names the region, which is how a caller holding one reaches a
/// queue of a region other than its own. A url minted on THIS emulator's endpoint names no
/// region at all — one endpoint answers for every one of them
/// ([`reported_endpoint_authority`]) — so what such a url addresses is decided by where the
/// queue it names is held: `caller_region` wherever that region holds a queue of the name,
/// since a queue of the caller's own region is the one its endpoint serves and two queues
/// of one name are addressed here by one identical string, and otherwise the single region
/// that does hold it.
///
/// `None` when nothing of the kind can be read — the value addresses no queue of this
/// account, this engine carries no queue store, or no single region holds the name — which
/// leaves the call where its caller already is.
pub fn holding_region<Eng: Send + Sync + 'static>(
    engine: &Eng,
    queue_url: &str,
    caller_region: &str,
) -> Option<String> {
    let name = super::queue_name_from_url(queue_url)?;
    let store = super::service_state(engine)?;
    let state = store.lock();
    let holding = state.regions_holding_queue(name);
    if holding.contains(&caller_region) {
        return Some(caller_region.to_string());
    }
    match holding.as_slice() {
        [only] => Some((*only).to_string()),
        _ => None,
    }
}

/// Which modelled refusal a `QueueUrl` that resolved no queue earns.
///
/// The two faults are not the same, and a client recovers from them differently: an address
/// this endpoint does not serve is the caller's url to fix or re-address, while an address
/// whose queue is absent is a queue to create or stop addressing. Keying retries or
/// create-on-absence logic on one when the service means the other is what makes a bad url
/// look like a missing queue forever.
#[derive(Debug)]
pub enum UnresolvedQueueAddress {
    /// The value is no queue address of this endpoint ([`QueueAddress::NotAnAddress`],
    /// [`QueueAddress::OfAnotherAccount`], and [`QueueAddress::EndpointWithNoQueuePath`] at
    /// the operations that answer about a queue), so there is no
    /// queue of it to be absent.
    NotForThisEndpoint(InvalidAddress),
    /// A queue ADDRESS whose queue this region does not hold — one naming no queue of any
    /// account ([`QueueAddress::NoQueueOfThatAddress`]), one of another account, or one this
    /// region simply holds no queue under.
    NoSuchQueue(QueueDoesNotExist),
}

impl UnresolvedQueueAddress {
    /// This refusal as the operation's own error, named by the two variants every
    /// queue-addressed operation's model declares for these faults.
    pub fn into_error<E>(
        self,
        not_valid_for_this_endpoint: fn(InvalidAddress) -> E,
        no_such_queue: fn(QueueDoesNotExist) -> E,
    ) -> E {
        match self {
            Self::NotForThisEndpoint(error) => not_valid_for_this_endpoint(error),
            Self::NoSuchQueue(error) => no_such_queue(error),
        }
    }
}

/// How a `QueueUrl` that resolved no queue is refused: `InvalidAddress` for a value that is
/// no queue address this endpoint serves, and `QueueDoesNotExist` for one of its own
/// addresses whose queue is absent.
///
/// The ONE classification every operation that resolves a `QueueUrl` refuses through, so
/// the fault a caller is told about is the one its value has.
///
/// RECORDED: a `GetQueueAttributes` whose `QueueUrl` is a well-formed queue url under
/// ANOTHER account's id, and a `SetQueueAttributes` whose `QueueUrl` is the queue's ARN, are
/// each refused `InvalidAddress`; a url or an `<accountId>/<QueueName>` path of THIS account
/// carrying a further segment is refused `QueueDoesNotExist`, which is the same answer the
/// address of a queue that was never created earns.
pub fn unresolved_queue_address(
    value: &str,
    parts: &::http::request::Parts,
) -> UnresolvedQueueAddress {
    match queue_address(value) {
        QueueAddress::NotAnAddress
        | QueueAddress::OfAnotherAccount
        | QueueAddress::EndpointWithNoQueuePath => {
            UnresolvedQueueAddress::NotForThisEndpoint(invalid_queue_address(value, parts))
        }
        // An address this endpoint does serve, naming a queue that is not here.
        QueueAddress::NoQueueOfThatAddress | QueueAddress::OfThisAccount(_) => {
            UnresolvedQueueAddress::NoSuchQueue(super::queue_does_not_exist(parts))
        }
    }
}

/// How a `QueueUrl` that resolved no queue is refused at an operation that DELIVERS a message
/// to the queue the value's path names.
///
/// [`unresolved_queue_address`] with one difference, which is the difference the recordings
/// draw: a value naming an endpoint with no queue path under it at all
/// ([`QueueAddress::EndpointWithNoQueuePath`]) is refused as a queue that is not here rather
/// than as an address this endpoint does not serve. A delivery is made to the queue its
/// value's path names, so a value carrying no path named no queue to deliver to, while an
/// operation that answers ABOUT a queue's own configuration answers for the address it was
/// handed. Every other form classifies the same way at both, so the ARN a caller supplied
/// where a url belongs stays an address fault wherever it is supplied.
///
/// RECORDED: a `SendMessage` whose `QueueUrl` is this service's endpoint root alone is
/// refused `QueueDoesNotExist`, where a `GetQueueAttributes` carrying the same value is
/// refused `InvalidAddress`.
pub fn unresolved_send_address(
    value: &str,
    parts: &::http::request::Parts,
) -> UnresolvedQueueAddress {
    match queue_address(value) {
        QueueAddress::EndpointWithNoQueuePath => {
            UnresolvedQueueAddress::NoSuchQueue(super::queue_does_not_exist(parts))
        }
        _ => unresolved_queue_address(value, parts),
    }
}

/// Whether `operation` delivers a message to the queue its `QueueUrl`'s path names, and so
/// refuses an unresolved address through [`unresolved_send_address`] rather than through
/// [`unresolved_queue_address`].
///
/// The send of one message and the send of a batch of them are the same delivery, so the
/// pair answers alike; every other operation of this API answers about a queue rather than
/// delivering to one.
#[must_use]
pub fn delivers_to_the_addressed_queue(operation: &str) -> bool {
    matches!(operation, "SendMessage" | "SendMessageBatch")
}

/// The modelled refusal of a value that is no queue address this endpoint serves, worded as
/// Amazon SQS words it ([`super::invalid_address_for_endpoint_message`]).
///
/// The one variable part is the ADDRESS the refusal is about ([`refused_address`]): the
/// endpoint the value points at, or the value itself where it points at no endpoint.
///
/// RECORDED: a `QueueUrl` naming a queue of another account is refused naming the ENDPOINT
/// root its url carried, with the path dropped, and one that is a queue ARN naming that ARN
/// verbatim.
pub fn invalid_queue_address(value: &str, parts: &::http::request::Parts) -> InvalidAddress {
    InvalidAddress {
        message: Some(super::invalid_address_for_endpoint_message(
            &refused_address(value, parts),
        )),
    }
}

/// The ADDRESS a refusal of `value` names: the endpoint that value POINTS at.
///
/// A value carrying an authority of this EMULATOR's own
/// ([`::service_common::data_plane_addressing::names_an_emulator_address`]) points at the
/// endpoint this process answers Amazon SQS's calls on, which is the endpoint the REQUEST was
/// addressed to ([`addressed_endpoint_root`]) — the address the caller itself dialled, since
/// that is the endpoint doing the refusing and the one the caller can act on.
/// RECORDED: a `ListQueueTags` whose `QueueUrl` is the endpoint root the call was addressed to
/// is refused naming that root, and a `GetQueueAttributes` naming another account's queue on
/// it is refused naming that root alone, with the path dropped.
///
/// A value carrying ANOTHER authority — a host naming some other service or site — points at
/// THAT endpoint: its scheme, that authority as the shared reading of a url reports it
/// ([`::service_common::data_plane_addressing::url_authority`]) and the `/` that begins the
/// path, with the path itself dropped. Nothing of this emulator answers for it, and the
/// caller has that host to fix.
///
/// A value carrying a PATH and no authority names no endpoint of its own, so the endpoint it
/// resolved against is the one the REQUEST was addressed to, and it points at THAT endpoint's
/// root ([`addressed_endpoint_root`]).
/// RECORDED: a `QueueUrl` that is a rooted path whose first segment is a word rather than an
/// account id is refused naming the root of the endpoint the call was addressed to, with the
/// path dropped.
///
/// A value that is neither — no authority and no path — points at no endpoint at all, so
/// there is nothing to name but the value itself. RECORDED: a `SetQueueAttributes` whose
/// `QueueUrl` is the queue's ARN is refused naming that ARN verbatim, and a caller that
/// passed an ARN has only that string to fix.
///
/// A value carrying ANOTHER authority — a host naming some other service or site — points at
/// THAT endpoint: its scheme, that authority as the shared reading of a url reports it
/// ([`::service_common::data_plane_addressing::url_authority`]) and the `/` that begins the
/// path, with the path itself dropped. Nothing of this emulator answers for it, and the
/// caller has that host to fix.
///
/// A value carrying a PATH and no authority names no endpoint of its own, so the endpoint it
/// resolved against is the one the REQUEST was addressed to, and it points at THAT endpoint's
/// root ([`addressed_endpoint_root`]).
/// RECORDED: a `QueueUrl` that is a rooted path whose first segment is a word rather than an
/// account id is refused naming the root of the endpoint the call was addressed to, with the
/// path dropped.
///
/// A value that is neither — no authority and no path — points at no endpoint at all, so
/// there is nothing to name but the value itself. RECORDED: a `SetQueueAttributes` whose
/// `QueueUrl` is the queue's ARN is refused naming that ARN verbatim, and a caller that
/// passed an ARN has only that string to fix.
pub fn refused_address(value: &str, parts: &::http::request::Parts) -> String {
    if let Some((scheme, _)) = value.split_once("://") {
        // The shared reading drops the scheme; what it leaves is the authority followed by
        // the path, and the path is what this drops.
        let after_scheme = ::service_common::data_plane_addressing::url_authority(value);
        let authority = after_scheme.split('/').next().unwrap_or(after_scheme);
        if ::service_common::data_plane_addressing::names_an_emulator_address(authority) {
            return addressed_endpoint_root(parts);
        }
        return format!("{scheme}://{authority}/");
    }
    match value.contains('/') || value.is_empty() {
        true => addressed_endpoint_root(parts),
        false => value.to_string(),
    }
}

/// The root of the endpoint THIS REQUEST was addressed to: the scheme it was dialled over,
/// the `host[:port]` it carried, and the `/` that begins the path.
///
/// What a refusal states when it names the endpoint it is refusing FOR. The caller reads that
/// address to find out which endpoint its value resolved against, so it is the address the
/// caller itself ADDRESSED — on AWS the Region's own endpoint, because that is where the
/// request was sent, and here whatever address of this emulator the client dialled. A sentence
/// naming an endpoint the caller never used tells it nothing it can act on.
///
/// The address is read off the request: the host a forwarding front end states the client
/// dialled, else the `Host` field or an absolute-form target, and Amazon SQS's own endpoint
/// host for the region the call was made in only when the request states no host at all. The
/// scheme is the one the client dialled over where a front end states it, and otherwise the
/// scheme every Amazon SQS endpoint is published under.
fn addressed_endpoint_root(parts: &::http::request::Parts) -> String {
    use ::service_common::data_plane_addressing as addressing;

    let stated = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok());
    let authority = addressing::forwarded_authority(&parts.headers).unwrap_or_else(|| {
        addressing::reached_endpoint_host(
            &parts.uri.to_string(),
            stated,
            super::ARN_SERVICE,
            &super::request_region(parts),
        )
    });
    let scheme = addressing::forwarded_scheme(&parts.headers).unwrap_or(PUBLISHED_SCHEME);
    format!("{scheme}://{authority}/")
}

/// The scheme this API's endpoints are published under: every Amazon SQS endpoint is TLS.
const PUBLISHED_SCHEME: &str = "https";

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::SystemTime;

    use super::*;

    /// An account id that is not this emulator's, for the rows about another account's
    /// address.
    const ANOTHER_ACCOUNT: &str = "111122223333";

    /// The root of the endpoint this API publishes for a region OTHER than the one the rows
    /// are driven in: a value pointing at it points at an endpoint of this service that is not
    /// the one the call was made to.
    const ANOTHER_REGIONS_ROOT: &str = "https://sqs.ap-southeast-2.amazonaws.com/";

    /// RULE: this endpoint answers for exactly ONE account, so what a value addresses is
    /// read off the account its path names — the queue being the one segment that follows
    /// that account's id, or the whole value where it carries no path and is shaped like a
    /// `QueueName`. A path naming another account's id, or none at all, addresses no queue
    /// of this endpoint; one naming this account's with anything else after it addresses a
    /// queue of this endpoint that is not here.
    ///
    /// The rows span WHOSE account the path names, WHAT follows the account id (the name,
    /// a further segment, nothing), whether an endpoint stands before the path, and the
    /// forms that carry no path at all — a bare name, a queue ARN, an endpoint root, no
    /// text.
    #[test]
    fn what_a_value_supplied_for_a_queue_url_addresses() {
        let account = ::engine::emulator_account_id();
        assert_ne!(
            ANOTHER_ACCOUNT, account,
            "the rows about another account need an account this endpoint does not answer for"
        );
        let name = "addressing-unit";
        // (case, the value, what it addresses)
        let rows: Vec<(&str, String, QueueAddress<'_>)> = vec![
            (
                "the url this endpoint mints",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "that url with a query string",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}?probe=1"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "that url with a fragment",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}#top"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "that url with a trailing slash",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}/"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "the path alone",
                format!("/{account}/{name}"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "the account and the name alone",
                format!("{account}/{name}"),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "the bare QueueName",
                name.to_string(),
                QueueAddress::OfThisAccount(name),
            ),
            (
                "this account's url with a further path segment",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}/inbound"),
                QueueAddress::NoQueueOfThatAddress,
            ),
            (
                "this account's id with nothing after it",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/"),
                QueueAddress::NoQueueOfThatAddress,
            ),
            (
                "no text at all",
                String::new(),
                QueueAddress::NoQueueOfThatAddress,
            ),
            (
                "the root path alone",
                "/".to_string(),
                QueueAddress::NoQueueOfThatAddress,
            ),
            (
                "another account's url",
                format!("https://sqs.us-east-1.amazonaws.com/{ANOTHER_ACCOUNT}/{name}"),
                QueueAddress::OfAnotherAccount,
            ),
            (
                "another account's path alone",
                format!("{ANOTHER_ACCOUNT}/{name}"),
                QueueAddress::OfAnotherAccount,
            ),
            (
                "a url naming no account id at all",
                format!("https://sqs.us-east-1.amazonaws.com/{name}"),
                QueueAddress::NotAnAddress,
            ),
            (
                "a path whose first segment is a word",
                format!("/queue-owner/{name}"),
                QueueAddress::NotAnAddress,
            ),
            (
                "an endpoint root",
                "https://sqs.us-east-1.amazonaws.com/".to_string(),
                QueueAddress::EndpointWithNoQueuePath,
            ),
            (
                "the queue's ARN",
                format!("arn:aws:sqs:us-east-1:{account}:{name}"),
                QueueAddress::NotAnAddress,
            ),
            (
                "a lone value holding characters no queue name admits",
                "addressing unit!".to_string(),
                QueueAddress::NotAnAddress,
            ),
        ];
        for (case, value, expected) in &rows {
            let actual = queue_address(value);
            assert_eq!(
                actual, *expected,
                "case {case} ({value:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: WHICH of the two faults an unresolved `QueueUrl` earns is the value's own at
    /// every form but one — a url naming an endpoint with no queue path under it, which an
    /// operation that DELIVERS to the queue the path names reports as a queue that is not
    /// here and one that answers ABOUT a queue reports as an address this endpoint does not
    /// serve.
    ///
    /// The rows span every form a value takes: this account's addresses, another account's,
    /// the forms carrying no path, and the endpoint root the two classifications differ on.
    #[test]
    fn the_endpoint_root_is_the_one_form_a_delivery_reads_differently() {
        let account = ::engine::emulator_account_id();
        let name = "addressing-unit";
        let parts = ::http::Request::builder()
            .uri("https://sqs.us-east-1.amazonaws.com/")
            .body(())
            .expect("a request to read the reached endpoint from")
            .into_parts()
            .0;
        // (case, the value, whether an operation ABOUT a queue reports no such queue,
        // whether a DELIVERY reports no such queue)
        let rows: Vec<(&str, String, bool, bool)> = vec![
            (
                "this account's url of a queue that is not here",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}"),
                true,
                true,
            ),
            (
                "this account's url with a further path segment",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}/inbound"),
                true,
                true,
            ),
            (
                "another account's url",
                format!("https://sqs.us-east-1.amazonaws.com/111122223333/{name}"),
                false,
                false,
            ),
            (
                "a url naming no account id at all",
                format!("https://sqs.us-east-1.amazonaws.com/{name}"),
                false,
                false,
            ),
            (
                "the queue's ARN",
                format!("arn:aws:sqs:us-east-1:{account}:{name}"),
                false,
                false,
            ),
            (
                "the endpoint root alone",
                "https://sqs.us-east-1.amazonaws.com/".to_string(),
                false,
                true,
            ),
            (
                "no text at all",
                String::new(),
                true,
                true,
            ),
        ];
        for (case, value, about_a_queue, delivering) in &rows {
            let read = matches!(
                unresolved_queue_address(value, &parts),
                UnresolvedQueueAddress::NoSuchQueue(_)
            );
            let sent = matches!(
                unresolved_send_address(value, &parts),
                UnresolvedQueueAddress::NoSuchQueue(_)
            );
            assert_eq!(
                (read, sent),
                (*about_a_queue, *delivering),
                "case {case} ({value:?}): expected (no such queue when read about, when \
                 delivered to) {:?}, got {:?}",
                (*about_a_queue, *delivering),
                (read, sent)
            );
        }
        // And WHICH operations read it as a delivery: the send of one message and the send
        // of a batch of them, and nothing that answers about a queue.
        for operation in ["SendMessage", "SendMessageBatch"] {
            assert!(
                delivers_to_the_addressed_queue(operation),
                "case {operation}: expected a delivery to the addressed queue"
            );
        }
        for operation in [
            "GetQueueAttributes",
            "SetQueueAttributes",
            "ReceiveMessage",
            "DeleteMessage",
            "PurgeQueue",
        ] {
            assert!(
                !delivers_to_the_addressed_queue(operation),
                "case {operation}: expected an operation that answers about a queue"
            );
        }
    }

    /// An engine whose queue store holds a queue called `name` in each of `regions`.
    fn store_holding(regions: &[&str], name: &str) -> Arc<::engine::InMemoryEngine> {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let store = super::super::service_state(&*engine).expect("this engine holds the store");
        for region in regions {
            store.lock().insert_queue(super::super::Queue::created(
                region,
                name,
                BTreeMap::new(),
                BTreeMap::new(),
                SystemTime::now(),
            ));
        }
        engine
    }

    /// RULE: a url minted on this emulator's own endpoint names no region, so the region
    /// it addresses is the one this store holds the queue it names in — the caller's own
    /// wherever that region holds one, and otherwise the single region that does.
    ///
    /// The rows span what the rule generalises over: WHICH regions hold the name (the
    /// caller's own, one other, the caller's own beside another, two others, none at all)
    /// and where the caller is.
    #[test]
    fn a_region_less_url_addresses_the_region_that_holds_the_queue() {
        let name = "holding-region";
        let caller = "us-west-2";
        // (case, the regions holding the name, the region the call is addressed to)
        let rows: &[(&str, &[&str], Option<&str>)] = &[
            (
                "only another region holds it, which is the queue the url names",
                &["us-east-1"],
                Some("us-east-1"),
            ),
            (
                "the caller's own region holds it",
                &["us-west-2"],
                Some("us-west-2"),
            ),
            (
                "both hold it, and the caller's own endpoint serves its own",
                &["eu-central-1", "us-west-2"],
                Some("us-west-2"),
            ),
            (
                "two other regions hold it, so one url names two queues and neither is \
                 addressed",
                &["ap-southeast-2", "eu-central-1"],
                None,
            ),
            ("no region holds it", &[], None),
        ];
        for (case, holding, expected) in rows {
            let engine = store_holding(holding, name);
            let url = queue_url_at(
                "127.0.0.1:9297",
                ::engine::emulator_account_id(),
                name,
            );
            let actual = holding_region(&*engine, &url, caller);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// An account id that is not this emulator's, for the row about another account's
    /// address.
    const OTHER_ACCOUNT: &str = "123456789012";

    /// RULE, at its boundary: a value that addresses no queue of this account addresses no
    /// region either, whatever this store holds.
    ///
    /// The rows span the forms such a value arrives in: another account's address, a value
    /// that is no queue address at all, and an empty one — beside the bare `QueueName`,
    /// which IS an address of this account.
    #[test]
    fn a_value_addressing_no_queue_of_this_account_addresses_no_region() {
        let name = "no-account-region";
        let engine = store_holding(&["us-east-1"], name);
        assert_ne!(
            OTHER_ACCOUNT,
            ::engine::emulator_account_id(),
            "the row about another account needs an account this endpoint does not answer for"
        );
        // (case, the value, the region it addresses)
        let rows: &[(&str, String, Option<&str>)] = &[
            (
                "another account's address",
                queue_url_at("127.0.0.1:9297", OTHER_ACCOUNT, name),
                None,
            ),
            (
                "a value that names no queue at all",
                "https://127.0.0.1:9297/".to_string(),
                None,
            ),
            ("an empty value", String::new(), None),
            (
                "the bare QueueName, which is an address of this account",
                name.to_string(),
                Some("us-east-1"),
            ),
        ];
        for (case, value, expected) in rows {
            let actual = holding_region(&*engine, value, "us-west-2");
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// What the refusal of one value must name.
    enum Named {
        /// The ROOT of the endpoint the request was ADDRESSED to, which is the Amazon SQS
        /// endpoint AWS publishes for the region the call was made in, however that call
        /// reached this process.
        AddressedEndpointRoot,
        /// Exactly this, whatever endpoint the call arrived on.
        This(String),
    }

    /// One endpoint a request reaches this service on: where it arrived and what a forwarding
    /// front end states about where the client dialled IT.
    struct Reached {
        /// What the row is about, for the assertion messages.
        case: &'static str,
        /// The address the request arrived on, its `Host`.
        reached_on: &'static str,
        /// The address a front end states the client dialled it at, and the scheme it
        /// presented there (`None` for a request that reached this process directly).
        forwarded: Option<(&'static str, Option<&'static str>)>,
    }

    /// A request made in `region` that ARRIVED on `reached_on`, with `forwarded` the address
    /// a front end states the client dialled IT at and the scheme it presented there (`None`
    /// for a request that reached this process directly).
    fn request_reaching(
        reached_on: &str,
        forwarded: Option<(&str, Option<&str>)>,
        region: &str,
    ) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder()
            .uri("/")
            .header(::http::header::HOST, reached_on)
            .header(
                ::http::header::AUTHORIZATION,
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{region}/sqs/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            );
        if let Some((stated, scheme)) = forwarded {
            builder = builder.header(
                ::service_common::data_plane_addressing::FORWARDED_HOST_HEADER,
                stated,
            );
            if let Some(scheme) = scheme {
                builder = builder.header(
                    ::service_common::data_plane_addressing::FORWARDED_PROTO_HEADER,
                    scheme,
                );
            }
        }
        builder
            .body(())
            .expect("a request this endpoint was reached by")
            .into_parts()
            .0
    }

    /// RULE: the one variable part of the invalid-address refusal is the ENDPOINT the
    /// supplied value points at, with any queue path dropped: the endpoint root the REQUEST
    /// itself was addressed to — the scheme and `host[:port]` the caller dialled — where the
    /// value points at an address of this emulator or carries a path alone, the value's own
    /// authority where that authority is some other host, and the value itself where it names
    /// no endpoint at all.
    ///
    /// Every row is driven on each form of receiving endpoint, because the address the refusal
    /// names is the one the CALL was addressed to: a loopback socket of this emulator's own,
    /// the region's own published endpoint, a named host, a request a front end states the
    /// client dialled elsewhere, and one it states the client dialled over the other scheme.
    /// The value rows span the forms a value takes — an
    /// authority of its own (the published endpoint, the endpoint another region publishes,
    /// another address of this emulator, a host of some other site), with a queue path under
    /// that authority and with no path at all, a path alone (rooted,
    /// relative, with and without a trailing queue name), and neither (a queue ARN, a lone
    /// unnameable value, no text).
    #[test]
    fn a_refusal_names_the_endpoint_the_value_points_at() {
        let region = "eu-central-1";
        let published = format!("https://sqs.{region}.amazonaws.com/");
        let published_host = format!("sqs.{region}.amazonaws.com");
        let account = ::engine::emulator_account_id();
        let name = "refused-address-unit";
        let arn = format!("arn:aws:sqs:{region}:{account}:{name}");
        // (case, the value, the address its refusal names)
        let rows: Vec<(&str, String, Named)> = vec![
            (
                "another account's url on the region's published endpoint",
                format!("{published}{ANOTHER_ACCOUNT}/{name}"),
                Named::This(published.clone()),
            ),
            (
                "a url naming no account id at all",
                format!("{published}{name}"),
                Named::This(published.clone()),
            ),
            (
                "the region's published endpoint root alone, with no queue path under it",
                published.clone(),
                Named::This(published.clone()),
            ),
            (
                "the endpoint root another region publishes, with no queue path under it",
                ANOTHER_REGIONS_ROOT.to_string(),
                Named::This(ANOTHER_REGIONS_ROOT.to_string()),
            ),
            (
                "a url on another address this emulator answers on",
                format!("http://127.0.0.2:40193/{ANOTHER_ACCOUNT}/{name}"),
                Named::AddressedEndpointRoot,
            ),
            (
                "another address this emulator answers on, with no queue path under it",
                "http://127.0.0.2:40193/".to_string(),
                Named::AddressedEndpointRoot,
            ),
            (
                "a host of some other site, with no queue path under it",
                "https://queues.example.test/".to_string(),
                Named::This("https://queues.example.test/".to_string()),
            ),
            (
                "a url on a host of some other site",
                format!("https://queues.example.test/{ANOTHER_ACCOUNT}/{name}"),
                Named::This("https://queues.example.test/".to_string()),
            ),
            (
                "a rooted path naming no account id",
                format!("/queue-owner/{name}"),
                Named::AddressedEndpointRoot,
            ),
            (
                "another account's path with no endpoint before it",
                format!("{ANOTHER_ACCOUNT}/{name}"),
                Named::AddressedEndpointRoot,
            ),
            (
                "this account's path with a further segment after the queue name",
                format!("/{account}/{name}/inbound"),
                Named::AddressedEndpointRoot,
            ),
            (
                "the root path alone",
                "/".to_string(),
                Named::AddressedEndpointRoot,
            ),
            (
                "no text at all",
                String::new(),
                Named::AddressedEndpointRoot,
            ),
            (
                "the queue's ARN, which points at no endpoint",
                arn.clone(),
                Named::This(arn.clone()),
            ),
            (
                "a lone value holding characters no queue name admits",
                "url refusal!".to_string(),
                Named::This("url refusal!".to_string()),
            ),
        ];
        let endpoints: Vec<Reached> = vec![
            Reached {
                case: "a loopback socket of this emulator's own",
                reached_on: "127.0.0.1:45261",
                forwarded: None,
            },
            Reached {
                case: "the published endpoint of the region the call was made in",
                reached_on: "sqs.eu-central-1.amazonaws.com",
                forwarded: None,
            },
            Reached {
                case: "a named host carrying no port",
                reached_on: "emulator-host",
                forwarded: None,
            },
            Reached {
                case: "a front end stating where the client dialled it",
                reached_on: "127.0.0.1:45261",
                forwarded: Some(("127.0.0.2:8443", None)),
            },
            Reached {
                case: "a front end stating the client dialled it over the other scheme",
                reached_on: "127.0.0.1:45261",
                forwarded: Some(("127.0.0.2:8080", Some("http"))),
            },
        ];
        assert_ne!(
            ANOTHER_REGIONS_ROOT, published,
            "case another region's endpoint: the row above needs an endpoint of this service \
             that is not the one the call was made to"
        );
        assert_eq!(
            published_host,
            endpoints[1].reached_on,
            "case the published endpoint: the row above must name the endpoint this API \
             publishes for {region}"
        );
        for endpoint in &endpoints {
            let parts = request_reaching(endpoint.reached_on, endpoint.forwarded, region);
            // The root the request was addressed to: the address a front end states the
            // client dialled it at where there is one, else the address the request itself
            // carried, each over the scheme it was dialled over.
            let addressed_root = match endpoint.forwarded {
                Some((stated, scheme)) => {
                    format!("{}://{stated}/", scheme.unwrap_or(PUBLISHED_SCHEME))
                }
                None => format!("{PUBLISHED_SCHEME}://{}/", endpoint.reached_on),
            };
            for (case, value, expected) in &rows {
                let expected = match expected {
                    Named::AddressedEndpointRoot => addressed_root.clone(),
                    Named::This(address) => address.clone(),
                };
                let actual = refused_address(value, &parts);
                assert_eq!(
                    actual, expected,
                    "case {case:?} ({value:?}) received on {} ({}, forwarded {:?}): expected \
                     {expected:?}, got {actual:?}",
                    endpoint.case, endpoint.reached_on, endpoint.forwarded
                );
            }
        }
    }

    /// Amazon SQS's own sentence for a queue the account does not hold, as the `awsJson1_0`
    /// surface every current SDK sends words it — written out here rather than read off the
    /// service, so the served text stays pinned to AWS's.
    ///
    /// RECORDED: a call on the url of a queue that was deleted is refused HTTP 400
    /// `AWS.SimpleQueueService.NonExistentQueue` with exactly this text. The model
    /// (`smithy_query(query="shape", shape="QueueDoesNotExist",
    /// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
    /// fixes no message text, so the served sentence is the requirement; it names no queue,
    /// so it has no variable part.
    const JSON_SURFACE_SENTENCE: &str = "The specified queue does not exist.";

    /// The sentence the WSDL-versioned AWS Query surface of the same API words that one class
    /// with, which the surface above never serves.
    const QUERY_SURFACE_SENTENCE: &str = "The specified queue does not exist for this wsdl version.";

    /// One row of the wire-form table: the case, the headers the request carries, and the
    /// sentence a refusal of an absent queue is worded with on that form.
    type FormRow = (&'static str, Vec<(&'static str, &'static str)>, &'static str);

    /// A request carrying exactly `headers`, which is all the reading of a wire form takes.
    fn request_carrying(headers: &[(&str, &str)]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().uri("/");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder
            .body(())
            .expect("a request this endpoint was reached by")
            .into_parts()
            .0
    }

    /// RULE: the sentence a `QueueDoesNotExist` refusal carries is decided by the WIRE FORM
    /// the request arrived in and by nothing else — the WSDL-versioned statement only for a
    /// request that arrived in the AWS Query form (`content-type:
    /// application/x-www-form-urlencoded`), and Amazon SQS's own sentence for every request
    /// that did not, whichever operation it named, however the absent queue was addressed, and
    /// whether or not the caller opted into the legacy report of the class.
    ///
    /// The rows span what the rule generalises over: the WIRE FORM the request names (the JSON
    /// one by its target header, by its media type, with the query-compatible report opted
    /// into, and asking for a JSON document; the query form plainly, with a charset parameter
    /// and asking for a JSON document; and a request naming no form at all), the ADDRESS the
    /// absent queue was named by (a url of this account, that url with a further segment, the
    /// account path alone, a bare name, no text), and WHAT the call does with that address (a
    /// call that answers about the queue and one that delivers a message to it, the two
    /// classifications every operation of this API refuses an unresolved address through).
    #[test]
    fn the_wire_form_alone_decides_the_sentence_an_absent_queue_is_refused_with() {
        let account = ::engine::emulator_account_id();
        let name = "wire-form-unit";
        // (case, the headers the request carries, the sentence it is refused with)
        let forms: Vec<FormRow> = vec![
            (
                "the JSON request every current SDK sends",
                vec![
                    ("content-type", "application/x-amz-json-1.0"),
                    ("x-amz-target", "AmazonSQS.GetQueueAttributes"),
                ],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "a JSON request naming its target and no media type",
                vec![("x-amz-target", "AmazonSQS.SendMessage")],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "a JSON request naming its media type and no target",
                vec![("content-type", "application/x-amz-json-1.0")],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "a JSON request that opted into the legacy report of the class",
                vec![
                    ("content-type", "application/x-amz-json-1.0"),
                    ("x-amz-target", "AmazonSQS.GetQueueAttributes"),
                    ("x-amzn-query-mode", "true"),
                ],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "a JSON request asking for a JSON document",
                vec![
                    ("content-type", "application/x-amz-json-1.0"),
                    ("x-amz-target", "AmazonSQS.GetQueueAttributes"),
                    ("accept", "application/json"),
                ],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "a request naming no wire form at all",
                vec![],
                JSON_SURFACE_SENTENCE,
            ),
            (
                "the AWS Query form an older client sends",
                vec![("content-type", "application/x-www-form-urlencoded")],
                QUERY_SURFACE_SENTENCE,
            ),
            (
                "that form stating its charset",
                vec![("content-type", "application/x-www-form-urlencoded; charset=utf-8")],
                QUERY_SURFACE_SENTENCE,
            ),
            (
                "that form asking for a JSON document",
                vec![
                    ("content-type", "application/x-www-form-urlencoded"),
                    ("accept", "application/json"),
                ],
                QUERY_SURFACE_SENTENCE,
            ),
        ];
        // (case, the value the absent queue was addressed by, the text the refusal must not
        // report back)
        let addresses: Vec<(&str, String, Option<&str>)> = vec![
            (
                "this account's url of a queue that is not here",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}"),
                Some(name),
            ),
            (
                "this account's url with a further segment after the name",
                format!("https://sqs.us-east-1.amazonaws.com/{account}/{name}/inbound"),
                Some(name),
            ),
            (
                "this account's path with no endpoint before it",
                format!("{account}/{name}"),
                Some(name),
            ),
            ("a bare queue name", name.to_string(), Some(name)),
            ("no text at all", String::new(), None),
        ];

        for (form, headers, expected) in &forms {
            let parts = request_carrying(headers);
            for (address, value, probed) in &addresses {
                // The two classifications every operation refuses an unresolved address
                // through: one that answers ABOUT the queue, and one that DELIVERS to it.
                let refusals = [
                    ("a call about the queue", unresolved_queue_address(value, &parts)),
                    ("a delivery to the queue", unresolved_send_address(value, &parts)),
                ];
                for (call, refusal) in refusals {
                    let UnresolvedQueueAddress::NoSuchQueue(error) = refusal else {
                        panic!(
                            "case {form} / {address} / {call} ({value:?}): expected the absent \
                             queue refusal, got an address this endpoint does not serve"
                        );
                    };
                    let message = error.message.unwrap_or_default();
                    assert_eq!(
                        message, *expected,
                        "case {form} / {address} / {call} ({value:?}): expected \
                         {expected:?}, got {message:?}"
                    );
                    if let Some(probed) = probed {
                        assert!(
                            !message.contains(probed),
                            "case {form} / {address} / {call} ({value:?}): the refusal must not \
                             report the probed {probed:?} back, got {message:?}"
                        );
                    }
                }
            }
        }
    }
}
