// SPDX-License-Identifier: CC0-1.0

//! How a queue is ADDRESSED: the url this service reports for one, and what a value
//! supplied where a `QueueUrl` is expected addresses.
//!
//! The two halves are one subject read in opposite directions, so they live together.
//!
//! # The url a call reports
//!
//! A `QueueUrl` is the only handle every queue-addressed operation takes, and a client is
//! expected to send the string it was handed straight back — so whatever endpoint that
//! string names has to be an endpoint this emulator ANSWERS on. The authority therefore
//! comes from where the call reached this process ([`reported_endpoint_authority`]) and
//! only the `/<accountId>/<QueueName>` path comes from the store, which is the same
//! reading every other address this emulator announces for a client to reach is chosen by.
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
//! id, one naming no account at all, a url naming an endpoint with no queue path under it,
//! or a lone value shaped like no queue name, a queue ARN being the common one — names no
//! queue of this endpoint to be absent, so what the caller has to fix is the address itself,
//! and the refusal names where that value points.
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

/// The `host[:port]` a queue url this call reports must name — the endpoint the caller is
/// already talking to, so the url it is handed leads back here.
///
/// Chosen the way every other endpoint this emulator announces for a client to reach is:
///
/// * the authority the request REACHED this emulator at, for a client that resolves
///   nothing else — which is what a client pointed at this emulator's own endpoint is;
/// * else the authority this process is SERVED at, so a url minted on an in-process call
///   of another service still names an address that service's own caller can reach;
/// * else Amazon SQS's own endpoint host for the region the call was made in, the form AWS
///   publishes its queue urls at, for a caller that resolves AWS's own names.
///
/// Never a host this emulator does not answer on: a client that stored such a url and sent
/// it back would be addressing production AWS with the credentials it is holding, and would
/// never reach the queue it was told about.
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
    /// NO queue address at all: a path naming no account id anywhere, a url naming an
    /// ENDPOINT with no queue path under it, or a lone value shaped like no `QueueName` —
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
            None => return QueueAddress::NotAnAddress,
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
/// Services account number ([`super::ACCOUNT_NUMBER_DIGITS`] digits), which is the only
/// thing the segment ahead of the queue name can be.
fn addresses_an_account(segment: &str) -> bool {
    segment.len() == super::ACCOUNT_NUMBER_DIGITS
        && segment.chars().all(|character| character.is_ascii_digit())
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
    /// The value is no queue address at all ([`QueueAddress::NotAnAddress`]), so there is no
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
        QueueAddress::NotAnAddress | QueueAddress::OfAnotherAccount => {
            UnresolvedQueueAddress::NotForThisEndpoint(invalid_queue_address(value, parts))
        }
        // An address this endpoint does serve, naming a queue that is not here.
        QueueAddress::NoQueueOfThatAddress | QueueAddress::OfThisAccount(_) => {
            UnresolvedQueueAddress::NoSuchQueue(super::queue_does_not_exist(parts))
        }
    }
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

/// The ADDRESS a refusal of `value` names: where that value POINTS.
///
/// A value carrying an authority of its own points at THAT endpoint: its scheme, that
/// authority as the shared reading of a url reports it
/// ([`::service_common::data_plane_addressing::url_authority`]) and the `/` that begins the
/// path, with the path itself dropped. RECORDED: a `QueueUrl` naming another account's queue
/// on the service's own endpoint is refused naming that endpoint's root alone.
///
/// A value carrying a PATH and no authority points at the endpoint the REQUEST was sent to,
/// which is the endpoint that answered it: a client whose `QueueUrl` resolves against the
/// service endpoint it is configured for addressed that endpoint.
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
        return format!("{scheme}://{authority}/");
    }
    match value.contains('/') || value.is_empty() {
        true => reached_endpoint(parts),
        false => value.to_string(),
    }
}

/// The service endpoint the request `parts` arrived at, written as an address: its scheme,
/// the endpoint host it reached, and the `/` that begins the path.
///
/// The host is the one the shared reading of a request reports
/// ([`::service_common::data_plane_addressing::reached_endpoint_host`]) — the host the request
/// addressed where that value is SHAPED like a host, and this service's own published endpoint
/// for the request's region otherwise, so a caller cannot get a string of its own into the
/// sentence. The scheme is the one it came over, which for this emulator's data plane is TLS
/// unless a proxy in front of it says otherwise.
fn reached_endpoint(parts: &::http::request::Parts) -> String {
    let host = ::service_common::data_plane_addressing::reached_endpoint_host(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|host| host.to_str().ok()),
        super::ARN_SERVICE,
        &super::request_region(parts),
    );
    let scheme = parts
        .uri
        .scheme_str()
        .or_else(|| ::service_common::data_plane_addressing::forwarded_scheme(&parts.headers))
        .unwrap_or(SERVED_SCHEME);
    format!("{scheme}://{host}/")
}

/// The scheme this emulator's data plane is served over, which is what a request that states
/// none of its own arrived over: the endpoint is TLS.
const SERVED_SCHEME: &str = "https";

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::SystemTime;

    use super::*;

    /// An account id that is not this emulator's, for the rows about another account's
    /// address.
    const ANOTHER_ACCOUNT: &str = "111122223333";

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
                QueueAddress::NotAnAddress,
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
}
