// SPDX-License-Identifier: CC0-1.0

//! The STREAM CONSUMER-GROUP commands (`XGROUP`, `XREADGROUP`, `XACK`, `XPENDING`, `XCLAIM`,
//! `XAUTOCLAIM`): what each one does to the groups a stream carries, and the reply the engine
//! answers it with.
//!
//! The semantics are the engine's own, over the groups the keyspace holds
//! ([`super::super::keyspace::streams::groups`]): a group is created over a stream at a cursor
//! the client names, a read of new entries hands each entry to exactly one consumer and
//! records it as pending, an acknowledgement forgets that record, and a claim transfers a
//! record that has been idle at least as long as the request asks for. Nothing here is
//! synthesised from the request: every id, consumer name and idle time answered comes off the
//! group state the previous commands wrote.
//!
//! The two refusals a client of a work queue branches on are the engine's own names:
//! `BUSYGROUP` for a group that is already there, and `NOGROUP` for one that never was —
//! neither of which changes any group state.

use std::time::{Duration, SystemTime};

use super::super::super::keyspace::streams::groups::{
    AutoClaim, AutoClaimRequest, ClaimRequest, DeliveredEntry, GroupCreation, GroupOutcome,
    GroupRead, GroupStart, PendingFilter, PendingSummary, ReadFrom,
};
use super::super::super::keyspace::streams::StreamId;
use super::super::super::keyspace::{Keyspace, Limits, MAX_REPLY_BYTES};
use super::super::super::resp_frame::Reply;
use super::super::{integer, refusal_reply, reply_too_large, text, wrong_arity, CommandSpec};
use super::{bound, rendered_entries, INVALID_ID};

/// The engine's own refusal of an `XGROUP` subcommand whose key holds no stream.
const REQUIRES_KEY: &str = "ERR The XGROUP subcommand requires the key to exist. Note that for \
                            CREATE you may want to use the MKSTREAM option to create an empty \
                            stream automatically.";

/// How many pending entries one claim takes over at most, which is what bounds the answer a
/// single `XAUTOCLAIM` asks for however large its `COUNT`: a client that wants more walks the
/// list with the cursor the reply hands it back.
const MAX_AUTOCLAIMED: usize = 1024;

/// How many streams one `XREADGROUP` may name.
///
/// The reply carries one element per stream NAMED and a stream may be named more than once,
/// so neither the answer's size nor the work of building it is bounded by the keyspace unless
/// the command bounds it — one delivery is made per name, and a history read makes the same
/// one again. Far more than a client reads from at once, and the plane's own refusal past it.
const MAX_STREAMS_PER_READ: usize = 128;

/// How many pending entries `XAUTOCLAIM` claims when the request names no `COUNT` — the
/// engine's own default for that option.
const AUTOCLAIM_COUNT: usize = 100;

/// Run the consumer-group command `spec` over `keyspace`.
///
/// `keys` is what the command names: one key for every member of the family but `XREADGROUP`,
/// which names one per stream it reads.
pub(super) fn execute(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    keys: &[String],
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let key = keys.first().cloned().unwrap_or_default();
    match spec.name {
        "xgroup" => group_command(arguments, keyspace, limits, now),
        "xreadgroup" => read_command(arguments, keys, keyspace, limits, now),
        "xack" => ack_command(arguments, &key, keyspace, limits, now),
        "xpending" => pending_command(arguments, &key, keyspace, now),
        "xclaim" => claim_command(arguments, &key, keyspace, limits, now),
        "xautoclaim" => autoclaim_command(arguments, &key, keyspace, limits, now),
        _unserved => super::super::unknown_command(arguments),
    }
}

/// `XGROUP CREATE|SETID|DESTROY|CREATECONSUMER|DELCONSUMER …`: the group management the rest
/// of the family needs a group to exist for.
fn group_command(
    arguments: &[Vec<u8>],
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let subcommand = arguments
        .get(1)
        .map(|written| text(written).to_ascii_uppercase())
        .unwrap_or_default();
    // Every subcommand names the key and the group in the same two places, so they are read
    // once here; a request that carries neither is answered the engine's own unknown-
    // subcommand refusal rather than indexed into.
    let (Some(key), Some(group)) = (arguments.get(2), arguments.get(3)) else {
        return unknown_subcommand(arguments);
    };
    let (key, group) = (text(key), text(group));
    match subcommand.as_str() {
        "CREATE" | "SETID" => {
            let Some(written) = arguments.get(4) else {
                return unknown_subcommand(arguments);
            };
            let Some(from) = group_start(written) else {
                return Reply::Error(INVALID_ID.to_string());
            };
            let mut make_stream = false;
            let mut index = 5;
            while index < arguments.len() {
                match text(&arguments[index]).to_ascii_uppercase().as_str() {
                    "MKSTREAM" if subcommand == "CREATE" => {
                        make_stream = true;
                        index = index.saturating_add(1);
                    }
                    // How many entries of the stream the group counts as read, which this
                    // plane reads and validates and reports nowhere: no reply it serves
                    // carries a group's lag.
                    "ENTRIESREAD" => match arguments.get(index + 1).map(|read| integer(read)) {
                        Some(Ok(_counted)) => index = index.saturating_add(2),
                        Some(Err(reply)) => return reply,
                        None => return Reply::Error("ERR syntax error".to_string()),
                    },
                    _unknown => return Reply::Error("ERR syntax error".to_string()),
                }
            }
            if subcommand == "SETID" {
                return match keyspace.stream_group_set_id(&key, &group, from, limits, now) {
                    Ok(GroupOutcome::Answered(())) => Reply::ok(),
                    Ok(GroupOutcome::NoGroup) => no_group_for_key(&key, &group),
                    Ok(GroupOutcome::NoStream) => Reply::Error(REQUIRES_KEY.to_string()),
                    Err(refusal) => refusal_reply(refusal),
                };
            }
            match keyspace.stream_group_create(&key, &group, from, make_stream, limits, now) {
                Ok(GroupCreation::Created) => Reply::ok(),
                // A group that is already there is refused and left exactly as it stands,
                // pending entries and cursor included.
                Ok(GroupCreation::AlreadyExists) => {
                    Reply::Error("BUSYGROUP Consumer Group name already exists".to_string())
                }
                Ok(GroupCreation::NoStream) => Reply::Error(REQUIRES_KEY.to_string()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "DESTROY" => {
            if arguments.len() != 4 {
                return unknown_subcommand(arguments);
            }
            match keyspace.stream_group_destroy(&key, &group, limits, now) {
                Ok(Some(destroyed)) => Reply::Integer(i64::from(destroyed)),
                Ok(None) => Reply::Error(REQUIRES_KEY.to_string()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "CREATECONSUMER" | "DELCONSUMER" => {
            let Some(consumer) = arguments.get(4) else {
                return unknown_subcommand(arguments);
            };
            if arguments.len() != 5 {
                return unknown_subcommand(arguments);
            }
            let consumer = text(consumer);
            let outcome = match subcommand.as_str() {
                "CREATECONSUMER" => keyspace
                    .stream_group_consumer_create(&key, &group, &consumer, limits, now)
                    .map(|outcome| match outcome {
                        GroupOutcome::Answered(created) => {
                            GroupOutcome::Answered(usize::from(created))
                        }
                        GroupOutcome::NoGroup => GroupOutcome::NoGroup,
                        GroupOutcome::NoStream => GroupOutcome::NoStream,
                    }),
                _delete => {
                    keyspace.stream_group_consumer_delete(&key, &group, &consumer, limits, now)
                }
            };
            match outcome {
                Ok(GroupOutcome::Answered(count)) => {
                    Reply::Integer(i64::try_from(count).unwrap_or(i64::MAX))
                }
                Ok(GroupOutcome::NoGroup) => no_group_for_key(&key, &group),
                Ok(GroupOutcome::NoStream) => Reply::Error(REQUIRES_KEY.to_string()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        _unknown => unknown_subcommand(arguments),
    }
}

/// The engine's own refusal of an `XGROUP` subcommand it does not serve, or of one given the
/// wrong number of arguments — which the engine answers as the same refusal.
fn unknown_subcommand(arguments: &[Vec<u8>]) -> Reply {
    let subcommand = arguments
        .get(1)
        .map(|written| text(written))
        .unwrap_or_default();
    Reply::Error(format!(
        "ERR Unknown XGROUP subcommand or wrong number of arguments for '{subcommand}'"
    ))
}

/// The cursor a `XGROUP CREATE` / `XGROUP SETID` names: `$` for the stream's last id, or an id
/// written in full.
fn group_start(written: &[u8]) -> Option<GroupStart> {
    if written == b"$" {
        return Some(GroupStart::Last);
    }
    Some(GroupStart::At(StreamId::parse(written, 0)?))
}

/// The engine's own `NOGROUP` for a key that holds a stream carrying no group of that name.
fn no_group_for_key(key: &str, group: &str) -> Reply {
    Reply::Error(format!(
        "NOGROUP No such consumer group '{group}' for key name '{key}'"
    ))
}

/// The engine's own `NOGROUP` for the commands that take the key and the group together: one
/// refusal for either of the two being absent.
fn no_key_or_group(key: &str, group: &str) -> Reply {
    Reply::Error(format!(
        "NOGROUP No such key '{key}' or consumer group '{group}'"
    ))
}

/// `XREADGROUP GROUP <group> <consumer> [COUNT n] [BLOCK ms] [NOACK] STREAMS key … id …`.
fn read_command(
    arguments: &[Vec<u8>],
    keys: &[String],
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    if !arguments
        .get(1)
        .is_some_and(|written| text(written).eq_ignore_ascii_case("GROUP"))
    {
        return Reply::Error(
            "ERR Missing GROUP keyword or consumer/group name in XREADGROUP context".to_string(),
        );
    }
    let (Some(group), Some(consumer)) = (arguments.get(2), arguments.get(3)) else {
        return wrong_arity("xreadgroup");
    };
    let (group, consumer) = (text(group), text(consumer));
    let mut count = None;
    let mut no_ack = false;
    let mut index = 4;
    loop {
        let Some(option) = arguments.get(index) else {
            return Reply::Error("ERR syntax error".to_string());
        };
        match text(option).to_ascii_uppercase().as_str() {
            // The engine reads a COUNT that is not positive as NO limit at all, which is
            // what it reads a missing one as.
            "COUNT" => match arguments.get(index + 1).map(|written| integer(written)) {
                Some(Ok(asked)) => {
                    count = (asked > 0).then(|| usize::try_from(asked).unwrap_or(usize::MAX));
                    index = index.saturating_add(2);
                }
                Some(Err(reply)) => return reply,
                None => return Reply::Error("ERR syntax error".to_string()),
            },
            // How long a client is willing to WAIT for an entry. This plane answers from the
            // stream as it stands, so a read that finds nothing answers the null array its
            // caller's own timeout would have answered rather than holding the connection.
            "BLOCK" => match arguments.get(index + 1).map(|written| integer(written)) {
                Some(Ok(span)) if span >= 0 => index = index.saturating_add(2),
                Some(Ok(_)) => {
                    return Reply::Error("ERR timeout is negative".to_string());
                }
                Some(Err(_)) => return Reply::Error("ERR timeout is not an integer".to_string()),
                None => return Reply::Error("ERR syntax error".to_string()),
            },
            "NOACK" => {
                no_ack = true;
                index = index.saturating_add(1);
            }
            "STREAMS" => {
                index = index.saturating_add(1);
                break;
            }
            _unknown => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    let written = &arguments[index.min(arguments.len())..];
    if written.is_empty() || !written.len().is_multiple_of(2) {
        return Reply::Error(
            "ERR Unbalanced 'xreadgroup' list of streams: for each stream key an ID or '$' must \
             be specified."
                .to_string(),
        );
    }
    let named = written.len() / 2;
    if named > MAX_STREAMS_PER_READ {
        return reply_too_large();
    }
    // What the whole answer carries, accumulated across the streams named rather than per
    // stream, for the reason [`MAX_STREAMS_PER_READ`] gives: a bounded command cannot ask for
    // an unbounded answer, which is the cap every multi-key read of this plane is under.
    let mut carried = 0usize;
    let mut answered = Vec::with_capacity(named);
    for (position, id) in written[named..].iter().enumerate() {
        // The keys are the ones the session already read the request's keys off, so the key a
        // reply names is the key its permissions and its slot were decided on.
        let Some(key) = keys.get(position) else {
            return Reply::Error("ERR syntax error".to_string());
        };
        let from = if id.as_slice() == b">" {
            ReadFrom::New
        } else if id.as_slice() == b"$" {
            return Reply::Error(
                "ERR The $ ID is meaningless in the context of XREADGROUP: you want to read the \
                 history of this consumer by specifying a proper ID, or use the > ID to get new \
                 messages. The $ ID would just return an empty result set."
                    .to_string(),
            );
        } else {
            match StreamId::parse(id, 0) {
                Some(id) => ReadFrom::History(id),
                None => return Reply::Error(INVALID_ID.to_string()),
            }
        };
        let read = GroupRead {
            group: &group,
            consumer: &consumer,
            from,
            count,
            no_ack,
        };
        let delivered = match keyspace.stream_group_read(key, &read, limits, now) {
            Ok(GroupOutcome::Answered(delivered)) => delivered,
            Ok(GroupOutcome::NoGroup | GroupOutcome::NoStream) => {
                return Reply::Error(format!(
                    "NOGROUP No such key '{key}' or consumer group '{group}' in XREADGROUP with \
                     GROUP option"
                ))
            }
            Err(refusal) => return refusal_reply(refusal),
        };
        // A read of NEW entries that delivered none leaves the stream out of the reply
        // altogether, so a fully drained group is answered the null array below; a read of a
        // consumer's own HISTORY always answers for the stream it named, empty or not.
        if delivered.is_empty() && from == ReadFrom::New {
            continue;
        }
        let element = Reply::Array(vec![
            Reply::Bulk(key.clone().into_bytes()),
            delivered_replies(delivered),
        ]);
        carried = carried.saturating_add(element.carried_bytes());
        if carried > MAX_REPLY_BYTES {
            // The deliveries already made are recorded as pending, so the client reads them
            // back through its own history rather than losing them to this refusal.
            return reply_too_large();
        }
        answered.push(element);
    }
    match answered.is_empty() {
        // "A fully drained group answers the NULL array": not the empty array, which is why
        // this reply type exists ([`Reply::NilArray`]).
        true => Reply::NilArray,
        false => Reply::Array(answered),
    }
}

/// The entries a group read or a claim delivered, as the engine answers them.
fn delivered_replies(delivered: Vec<DeliveredEntry>) -> Reply {
    rendered_entries(
        delivered
            .into_iter()
            .map(|entry| (entry.id, entry.fields))
            .collect(),
    )
}

/// `XACK key group id [id …]`: forget the pending records for `ids`, answering how many of
/// them the group really held.
fn ack_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let group = arguments
        .get(2)
        .map(|written| text(written))
        .unwrap_or_default();
    let ids = match parsed_ids(&arguments[3.min(arguments.len())..]) {
        Ok(ids) => ids,
        Err(reply) => return reply,
    };
    if ids.is_empty() {
        return wrong_arity("xack");
    }
    match keyspace.stream_group_ack(key, &group, &ids, limits, now) {
        Ok(acknowledged) => Reply::Integer(i64::try_from(acknowledged).unwrap_or(i64::MAX)),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// Every argument of `written` as the stream id it is, refusing the first one that is not an
/// id at all.
fn parsed_ids(written: &[Vec<u8>]) -> Result<Vec<StreamId>, Reply> {
    let mut ids = Vec::with_capacity(written.len());
    for argument in written {
        match StreamId::parse(argument, 0) {
            Some(id) => ids.push(id),
            None => return Err(Reply::Error(INVALID_ID.to_string())),
        }
    }
    Ok(ids)
}

/// `XPENDING key group` and `XPENDING key group [IDLE ms] start end count [consumer]`: what
/// the group still owes, summarised or entry by entry.
fn pending_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    now: SystemTime,
) -> Reply {
    let group = arguments
        .get(2)
        .map(|written| text(written))
        .unwrap_or_default();
    if arguments.len() == 3 {
        return match keyspace.stream_group_pending(key, &group, now) {
            Ok(GroupOutcome::Answered(summary)) => summary_reply(&summary),
            Ok(GroupOutcome::NoGroup | GroupOutcome::NoStream) => no_key_or_group(key, &group),
            Err(refusal) => refusal_reply(refusal),
        };
    }
    let mut index = 3;
    let mut min_idle = None;
    if arguments
        .get(index)
        .is_some_and(|written| text(written).eq_ignore_ascii_case("IDLE"))
    {
        match arguments.get(index + 1).map(|written| integer(written)) {
            Some(Ok(span)) => {
                min_idle = Some(Duration::from_millis(span.max(0).unsigned_abs()));
                index = index.saturating_add(2);
            }
            Some(Err(reply)) => return reply,
            None => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    let (Some(lowest), Some(highest), Some(asked)) = (
        arguments.get(index),
        arguments.get(index + 1),
        arguments.get(index + 2),
    ) else {
        return Reply::Error("ERR syntax error".to_string());
    };
    let (Some(lowest), Some(highest)) = (bound(lowest, false), bound(highest, true)) else {
        return Reply::Error(INVALID_ID.to_string());
    };
    let count = match integer(asked) {
        Ok(count) => usize::try_from(count.max(0)).unwrap_or(usize::MAX),
        Err(reply) => return reply,
    };
    let consumer = arguments.get(index + 3).map(|written| text(written));
    if arguments.len() > index + 4 {
        return Reply::Error("ERR syntax error".to_string());
    }
    let filter = PendingFilter {
        min_idle,
        lowest: lowest.id(),
        highest: highest.id(),
        count,
        consumer,
    };
    match keyspace.stream_group_pending_entries(key, &group, &filter, now) {
        Ok(GroupOutcome::Answered(details)) => Reply::Array(
            details
                .into_iter()
                .map(|detail| {
                    Reply::Array(vec![
                        Reply::Bulk(detail.id.rendered().into_bytes()),
                        Reply::Bulk(detail.consumer.into_bytes()),
                        Reply::Integer(
                            i64::try_from(detail.idle.as_millis()).unwrap_or(i64::MAX),
                        ),
                        Reply::Integer(
                            i64::try_from(detail.delivery_count).unwrap_or(i64::MAX),
                        ),
                    ])
                })
                .collect(),
        ),
        Ok(GroupOutcome::NoGroup | GroupOutcome::NoStream) => no_key_or_group(key, &group),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// The summary form's reply: how many entries are pending, the lowest and highest id among
/// them, and one pair per consumer that holds any — each absent for a group that owes
/// nothing.
fn summary_reply(summary: &PendingSummary) -> Reply {
    let (Some(lowest), Some(highest)) = (summary.lowest, summary.highest) else {
        return Reply::Array(vec![Reply::Integer(0), Reply::Nil, Reply::Nil, Reply::Nil]);
    };
    Reply::Array(vec![
        Reply::Integer(i64::try_from(summary.count).unwrap_or(i64::MAX)),
        Reply::Bulk(lowest.rendered().into_bytes()),
        Reply::Bulk(highest.rendered().into_bytes()),
        Reply::Array(
            summary
                .per_consumer
                .iter()
                .map(|(consumer, held)| {
                    Reply::Array(vec![
                        Reply::Bulk(consumer.clone().into_bytes()),
                        // The engine answers a consumer's own count as a bulk string.
                        Reply::Bulk(held.to_string().into_bytes()),
                    ])
                })
                .collect(),
        ),
    ])
}

/// `XCLAIM key group consumer min-idle-time id [id …] [IDLE ms] [TIME ms] [RETRYCOUNT n]
/// [FORCE] [JUSTID]`.
fn claim_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let (Some(group), Some(consumer), Some(written_idle)) =
        (arguments.get(2), arguments.get(3), arguments.get(4))
    else {
        return wrong_arity("xclaim");
    };
    let (group, consumer) = (text(group), text(consumer));
    let Some(min_idle) = span(written_idle) else {
        return Reply::Error("ERR Invalid min-idle-time argument for XCLAIM".to_string());
    };
    // The engine reads the ids greedily and stops at the first argument that is not one,
    // which is where this command's options begin.
    let mut index = 5;
    let mut ids = Vec::new();
    while let Some(id) = arguments.get(index).and_then(|written| StreamId::parse(written, 0)) {
        ids.push(id);
        index = index.saturating_add(1);
    }
    if ids.is_empty() {
        return Reply::Error(INVALID_ID.to_string());
    }
    let mut delivered_at = None;
    let mut retry_count = None;
    let mut force = false;
    let mut just_id = false;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            // How long the claimed entry counts as having been idle, and the instant it
            // counts as last delivered at: the two ways a client writes that record itself.
            // An idle span longer than the clock has run leaves the entry as idle as an entry
            // can be, rather than as freshly delivered.
            "IDLE" => match arguments.get(index + 1).and_then(|written| span(written)) {
                Some(idle) => {
                    delivered_at = Some(now.checked_sub(idle).unwrap_or(SystemTime::UNIX_EPOCH));
                    index = index.saturating_add(2);
                }
                None => {
                    return Reply::Error("ERR Invalid IDLE option argument for XCLAIM".to_string())
                }
            },
            "TIME" => match arguments
                .get(index + 1)
                .and_then(|written| span(written))
                .and_then(|since_epoch| SystemTime::UNIX_EPOCH.checked_add(since_epoch))
            {
                Some(instant) => {
                    delivered_at = Some(instant);
                    index = index.saturating_add(2);
                }
                None => {
                    return Reply::Error("ERR Invalid TIME option argument for XCLAIM".to_string())
                }
            },
            "RETRYCOUNT" => match arguments.get(index + 1).map(|written| integer(written)) {
                Some(Ok(asked)) if asked >= 0 => {
                    retry_count = Some(asked.unsigned_abs());
                    index = index.saturating_add(2);
                }
                Some(Ok(_)) | None => {
                    return Reply::Error(
                        "ERR Invalid RETRYCOUNT option argument for XCLAIM".to_string(),
                    )
                }
                Some(Err(reply)) => return reply,
            },
            "FORCE" => {
                force = true;
                index = index.saturating_add(1);
            }
            "JUSTID" => {
                just_id = true;
                index = index.saturating_add(1);
            }
            _unknown => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    let request = ClaimRequest {
        consumer: &consumer,
        min_idle,
        ids: &ids,
        delivered_at,
        retry_count,
        force,
        just_id,
    };
    match keyspace.stream_group_claim(key, &group, &request, limits, now) {
        Ok(GroupOutcome::Answered(claimed)) => match just_id {
            true => id_replies(claimed.iter().map(|entry| entry.id)),
            false => delivered_replies(claimed),
        },
        Ok(GroupOutcome::NoGroup | GroupOutcome::NoStream) => no_key_or_group(key, &group),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// `XAUTOCLAIM key group consumer min-idle-time start [COUNT n] [JUSTID]`.
fn autoclaim_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let (Some(group), Some(consumer), Some(written_idle), Some(written_start)) = (
        arguments.get(2),
        arguments.get(3),
        arguments.get(4),
        arguments.get(5),
    ) else {
        return wrong_arity("xautoclaim");
    };
    let (group, consumer) = (text(group), text(consumer));
    let Some(min_idle) = span(written_idle) else {
        return Reply::Error("ERR Invalid min-idle-time argument for XAUTOCLAIM".to_string());
    };
    let Some(start) = bound(written_start, false) else {
        return Reply::Error(INVALID_ID.to_string());
    };
    let mut count = AUTOCLAIM_COUNT;
    let mut just_id = false;
    let mut index = 6;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            "COUNT" => match arguments.get(index + 1).map(|written| integer(written)) {
                Some(Ok(asked)) if asked > 0 => {
                    // Clamped, so what one call claims \u2014 and so what its answer carries \u2014 is
                    // bounded by this plane and not by the number the request wrote; a client
                    // that asked for more resumes at the cursor the reply hands it back.
                    count = usize::try_from(asked)
                        .unwrap_or(usize::MAX)
                        .min(MAX_AUTOCLAIMED);
                    index = index.saturating_add(2);
                }
                Some(Ok(_)) | None => {
                    return Reply::Error("ERR COUNT must be > 0".to_string())
                }
                Some(Err(reply)) => return reply,
            },
            "JUSTID" => {
                just_id = true;
                index = index.saturating_add(1);
            }
            _unknown => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    let request = AutoClaimRequest {
        group: &group,
        consumer: &consumer,
        min_idle,
        start: start.id(),
        count,
        just_id,
    };
    match keyspace.stream_group_autoclaim(key, &request, limits, now) {
        Ok(GroupOutcome::Answered(claimed)) => autoclaim_reply(claimed, just_id),
        Ok(GroupOutcome::NoGroup | GroupOutcome::NoStream) => no_key_or_group(key, &group),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// `XAUTOCLAIM`'s three-element reply: where a further call resumes, what this one claimed,
/// and the pending ids it dropped because the stream no longer holds their entries.
fn autoclaim_reply(claimed: AutoClaim, just_id: bool) -> Reply {
    Reply::Array(vec![
        Reply::Bulk(claimed.cursor.rendered().into_bytes()),
        match just_id {
            true => id_replies(claimed.claimed.iter().map(|entry| entry.id)),
            false => delivered_replies(claimed.claimed),
        },
        id_replies(claimed.deleted.into_iter()),
    ])
}

/// A list of ids as the engine answers them: one bulk string each.
fn id_replies(ids: impl Iterator<Item = StreamId>) -> Reply {
    Reply::Array(
        ids.map(|id| Reply::Bulk(id.rendered().into_bytes()))
            .collect(),
    )
}

/// One argument as the span of MILLISECONDS it is, or `None` for an argument that is not a
/// non-negative number of them.
fn span(argument: &[u8]) -> Option<Duration> {
    let milliseconds = text(argument).trim().parse::<i64>().ok()?;
    match milliseconds >= 0 {
        true => Some(Duration::from_millis(milliseconds.unsigned_abs())),
        false => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{arity_satisfied, execute as run_command, spec};
    use super::*;

    /// Where the clock of these tests starts, so an idle time is what the test set rather than
    /// how fast the host runs: every command below is run at an instant this module names.
    const START: Duration = Duration::from_secs(1_700_000_000);

    /// The instant `offset` after the start of the test's clock.
    fn at(offset: Duration) -> SystemTime {
        SystemTime::UNIX_EPOCH + START + offset
    }

    /// Run one command against `keyspace` at the instant `now`, the way the session layer runs
    /// it: through the catalog's own record of it, with its arity checked first.
    fn run(keyspace: &mut Keyspace, now: SystemTime, arguments: &[&str]) -> Reply {
        let written: Vec<Vec<u8>> = arguments
            .iter()
            .map(|argument| argument.as_bytes().to_vec())
            .collect();
        let record = spec(arguments[0]).expect("the command is one this data plane serves");
        assert!(
            arity_satisfied(record, &written),
            "case {arguments:?}: the command's own arity must be satisfied"
        );
        run_command(record, &written, keyspace, &Limits::default(), now)
    }

    /// The stream every fixture below is built over, and the group read over it.
    const KEY: &str = "orders";
    /// See [`KEY`].
    const GROUP: &str = "workers";

    /// The entries the fixtures hold, with the ids written in full so what the tests assert
    /// does not depend on the clock the engine mints an id off.
    const ENTRIES: [(&str, &str); 4] = [
        ("1-1", "first"),
        ("1-2", "second"),
        ("2-1", "third"),
        ("3-1", "fourth"),
    ];

    /// A keyspace holding [`ENTRIES`] under [`KEY`], with no group over it yet.
    fn stream() -> Keyspace {
        let mut keyspace = Keyspace::default();
        for (id, value) in ENTRIES {
            let added = run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XADD", KEY, id, "order", value],
            );
            assert_eq!(
                added,
                Reply::Bulk(id.as_bytes().to_vec()),
                "the fixture entry {id} must be added"
            );
        }
        keyspace
    }

    /// One entry as a reply carries it: its id, then its flat field / value list.
    fn entry(id: &str, value: &str) -> Reply {
        Reply::Array(vec![
            Reply::Bulk(id.as_bytes().to_vec()),
            Reply::Array(vec![
                Reply::Bulk(b"order".to_vec()),
                Reply::Bulk(value.as_bytes().to_vec()),
            ]),
        ])
    }

    /// The ids a delivery reply carries, in the order it carries them.
    fn delivered_ids(reply: &Reply) -> Vec<String> {
        let Reply::Array(streams) = reply else {
            return Vec::new();
        };
        streams
            .iter()
            .flat_map(|named| match named {
                Reply::Array(parts) => match parts.get(1) {
                    Some(Reply::Array(entries)) => entries
                        .iter()
                        .filter_map(|entry| match entry {
                            Reply::Array(parts) => match parts.first() {
                                Some(Reply::Bulk(id)) => {
                                    Some(String::from_utf8_lossy(id).to_string())
                                }
                                _other => None,
                            },
                            _other => None,
                        })
                        .collect::<Vec<String>>(),
                    _other => Vec::new(),
                },
                _other => Vec::new(),
            })
            .collect()
    }

    /// RULE: a consumer group is created over the stream a key holds at the cursor the request
    /// names, which is where its first read of new entries starts; a key that holds no stream
    /// is refused unless the request asks for the stream to be made.
    ///
    /// The rows span the forms a cursor is written in: the whole log, an id inside it, an id
    /// past its end, and the stream's own last id (`$`).
    #[test]
    fn a_group_is_created_at_the_cursor_the_request_names() {
        let rows: [(&str, &str, &[&str]); 4] = [
            ("the whole log", "0", &["1-1", "1-2", "2-1", "3-1"]),
            ("an id inside the log", "1-2", &["2-1", "3-1"]),
            ("an id past the log", "9-9", &[]),
            ("the stream's own last id", "$", &[]),
        ];
        for (case, cursor, expected) in rows {
            let mut keyspace = stream();
            let created = run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XGROUP", "CREATE", KEY, GROUP, cursor],
            );
            assert_eq!(
                created,
                Reply::ok(),
                "case {case:?}: XGROUP CREATE must answer OK, got {created:?}"
            );
            let read = run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XREADGROUP", "GROUP", GROUP, "c1", "STREAMS", KEY, ">"],
            );
            assert_eq!(
                delivered_ids(&read),
                expected,
                "case {case:?}: a first read of new entries must start past the cursor, got \
                 {read:?}"
            );
        }
    }

    /// RULE: a group can only be created over a stream, so a key holding none is refused —
    /// unless the request asks for the empty stream to be made, which makes it.
    #[test]
    fn a_group_over_a_key_that_holds_no_stream() {
        let mut keyspace = Keyspace::default();
        let refused = run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", "absent", GROUP, "$"],
        );
        assert_eq!(
            refused,
            Reply::Error(REQUIRES_KEY.to_string()),
            "case \"no stream and no MKSTREAM\": the create must be refused, got {refused:?}"
        );
        assert_eq!(
            run(&mut keyspace, at(Duration::ZERO), &["EXISTS", "absent"]),
            Reply::Integer(0),
            "case \"no stream and no MKSTREAM\": the refusal must create nothing"
        );
        let made = run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", "absent", GROUP, "$", "MKSTREAM"],
        );
        assert_eq!(
            made,
            Reply::ok(),
            "case \"MKSTREAM\": the create must answer OK, got {made:?}"
        );
        assert_eq!(
            run(&mut keyspace, at(Duration::ZERO), &["TYPE", "absent"]),
            Reply::Status("stream".to_string()),
            "case \"MKSTREAM\": the key must hold the stream the create made"
        );
        assert_eq!(
            run(&mut keyspace, at(Duration::ZERO), &["XLEN", "absent"]),
            Reply::Integer(0),
            "case \"MKSTREAM\": the stream it made must be empty"
        );
    }

    /// RULE: a group's entries are delivered to exactly ONE of its consumers — a read of new
    /// entries starts past the group's cursor and moves it — and a group with nothing left to
    /// deliver answers the NULL array, which is not the empty one.
    ///
    /// The rows span how the delivery is SPLIT between two consumers: one entry at a time, a
    /// half each, and one read asking for more than the log holds.
    #[test]
    fn each_entry_is_delivered_to_exactly_one_consumer() {
        for (case, first_count) in [
            ("one entry at a time", "1"),
            ("half the log each", "2"),
            ("more than the log holds", "40"),
        ] {
            let mut keyspace = stream();
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XGROUP", "CREATE", KEY, GROUP, "0"],
            );
            let mut delivered = Vec::new();
            for consumer in ["c1", "c2", "c3", "c4"] {
                let read = run(
                    &mut keyspace,
                    at(Duration::ZERO),
                    &[
                        "XREADGROUP", "GROUP", GROUP, consumer, "COUNT", first_count, "STREAMS",
                        KEY, ">",
                    ],
                );
                if read == Reply::NilArray {
                    continue;
                }
                delivered.extend(delivered_ids(&read));
            }
            let mut ordered = delivered.clone();
            ordered.sort();
            ordered.dedup();
            assert_eq!(
                ordered.len(),
                delivered.len(),
                "case {case:?}: no entry may be delivered to two consumers, got {delivered:?}"
            );
            assert_eq!(
                ordered,
                ENTRIES.iter().map(|(id, _)| (*id).to_string()).collect::<Vec<_>>(),
                "case {case:?}: every entry of the log must be delivered once, got \
                 {delivered:?}"
            );
            // Drained: both a consumer that has read and one the group has never seen are
            // answered the NULL array rather than an empty one.
            for consumer in ["c1", "never-seen"] {
                let drained = run(
                    &mut keyspace,
                    at(Duration::ZERO),
                    &["XREADGROUP", "GROUP", GROUP, consumer, "STREAMS", KEY, ">"],
                );
                assert_eq!(
                    drained,
                    Reply::NilArray,
                    "case {case:?}: a drained group must answer the null array to {consumer}, \
                     got {drained:?}"
                );
            }
        }
    }

    /// RULE: a delivered entry is PENDING until it is acknowledged — `XPENDING` reports how
    /// many each consumer owes, over which ids, and how long since each was last delivered —
    /// and an acknowledgement forgets exactly the records it names.
    #[test]
    fn xpending_reports_what_each_consumer_owes_and_its_idle_time() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        for consumer in ["c1", "c2"] {
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &[
                    "XREADGROUP", "GROUP", GROUP, consumer, "COUNT", "2", "STREAMS", KEY, ">",
                ],
            );
        }
        let reported = at(Duration::from_secs(5));
        let summary = run(&mut keyspace, reported, &["XPENDING", KEY, GROUP]);
        assert_eq!(
            summary,
            Reply::Array(vec![
                Reply::Integer(4),
                Reply::Bulk(b"1-1".to_vec()),
                Reply::Bulk(b"3-1".to_vec()),
                Reply::Array(vec![
                    Reply::Array(vec![Reply::Bulk(b"c1".to_vec()), Reply::Bulk(b"2".to_vec())]),
                    Reply::Array(vec![Reply::Bulk(b"c2".to_vec()), Reply::Bulk(b"2".to_vec())]),
                ]),
            ]),
            "case \"two consumers holding two entries each\": the summary must report them, got \
             {summary:?}"
        );
        // The extended form: one row per entry, carrying the idle time in milliseconds since
        // its last delivery and the number of deliveries it has had.
        let detailed = run(
            &mut keyspace,
            reported,
            &["XPENDING", KEY, GROUP, "IDLE", "0", "-", "+", "10"],
        );
        assert_eq!(
            detailed,
            Reply::Array(
                [("1-1", "c1"), ("1-2", "c1"), ("2-1", "c2"), ("3-1", "c2")]
                    .into_iter()
                    .map(|(id, consumer)| Reply::Array(vec![
                        Reply::Bulk(id.as_bytes().to_vec()),
                        Reply::Bulk(consumer.as_bytes().to_vec()),
                        Reply::Integer(5_000),
                        Reply::Integer(1),
                    ]))
                    .collect()
            ),
            "case \"the extended form\": every pending entry must carry its owner, its idle \
             milliseconds and its delivery count, got {detailed:?}"
        );
        // The idle threshold is inclusive of the entries that have been idle exactly that
        // long, and selects nothing past it.
        for (case, threshold, expected) in [
            ("exactly the entries' idle time", "5000", 4),
            ("one millisecond past it", "5001", 0),
        ] {
            let selected = run(
                &mut keyspace,
                reported,
                &["XPENDING", KEY, GROUP, "IDLE", threshold, "-", "+", "10"],
            );
            let Reply::Array(rows) = &selected else {
                panic!("case {case:?}: the extended form answers an array, got {selected:?}");
            };
            assert_eq!(
                rows.len(),
                expected,
                "case {case:?}: expected {expected} rows, got {selected:?}"
            );
        }
        // Narrowed to one consumer, and then acknowledged: an acknowledgement forgets exactly
        // the records it names.
        let narrowed = run(
            &mut keyspace,
            reported,
            &["XPENDING", KEY, GROUP, "-", "+", "10", "c2"],
        );
        let Reply::Array(rows) = &narrowed else {
            panic!("case \"narrowed to one consumer\": expected an array, got {narrowed:?}");
        };
        assert_eq!(
            rows.len(),
            2,
            "case \"narrowed to one consumer\": only that consumer's entries, got {narrowed:?}"
        );
        let acknowledged = run(&mut keyspace, reported, &["XACK", KEY, GROUP, "1-1", "2-1"]);
        assert_eq!(
            acknowledged,
            Reply::Integer(2),
            "case \"two entries acknowledged\": both must be forgotten, got {acknowledged:?}"
        );
        let again = run(&mut keyspace, reported, &["XACK", KEY, GROUP, "1-1"]);
        assert_eq!(
            again,
            Reply::Integer(0),
            "case \"an entry acknowledged twice\": the second must count nothing, got {again:?}"
        );
        let left = run(&mut keyspace, reported, &["XPENDING", KEY, GROUP]);
        assert_eq!(
            left,
            Reply::Array(vec![
                Reply::Integer(2),
                Reply::Bulk(b"1-2".to_vec()),
                Reply::Bulk(b"3-1".to_vec()),
                Reply::Array(vec![
                    Reply::Array(vec![Reply::Bulk(b"c1".to_vec()), Reply::Bulk(b"1".to_vec())]),
                    Reply::Array(vec![Reply::Bulk(b"c2".to_vec()), Reply::Bulk(b"1".to_vec())]),
                ]),
            ]),
            "case \"after the acknowledgements\": the summary must report what is left, got \
             {left:?}"
        );
    }

    /// RULE: a group that owes nothing is reported as owing nothing, with no id and no
    /// consumer — not as an absent group.
    #[test]
    fn a_group_that_owes_nothing() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "$"],
        );
        let summary = run(&mut keyspace, at(Duration::ZERO), &["XPENDING", KEY, GROUP]);
        assert_eq!(
            summary,
            Reply::Array(vec![Reply::Integer(0), Reply::Nil, Reply::Nil, Reply::Nil]),
            "case \"a group that has delivered nothing\": got {summary:?}"
        );
    }

    /// RULE: `XAUTOCLAIM` transfers exactly the pending entries idle at least the
    /// `min-idle-time` the request names, answering where a further call resumes (`0-0` once
    /// the whole pending list has been walked), what it claimed and the pending ids whose
    /// entries are gone — and it never reclaims an entry that has been acknowledged.
    ///
    /// The rows span the threshold: one no entry reaches, one a millisecond past their idle
    /// time, exactly their idle time, and no threshold at all.
    #[test]
    fn xautoclaim_claims_exactly_the_entries_idle_at_least_the_threshold() {
        let rows: [(&str, &str, &[&str]); 4] = [
            ("a threshold a day away", "86400000", &[]),
            ("one millisecond past their idle time", "5001", &[]),
            ("exactly their idle time", "5000", &["1-2", "3-1"]),
            ("no threshold at all", "0", &["1-2", "3-1"]),
        ];
        for (case, threshold, expected) in rows {
            let mut keyspace = stream();
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XGROUP", "CREATE", KEY, GROUP, "0"],
            );
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XREADGROUP", "GROUP", GROUP, "c1", "STREAMS", KEY, ">"],
            );
            // Two of the four are acknowledged, so a claim must never hand them on: nobody
            // owes them any more.
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XACK", KEY, GROUP, "1-1", "2-1"],
            );
            let claimed = run(
                &mut keyspace,
                at(Duration::from_secs(5)),
                &["XAUTOCLAIM", KEY, GROUP, "c2", threshold, "0", "COUNT", "10"],
            );
            let expected_entries: Vec<Reply> = expected
                .iter()
                .map(|id| {
                    let (_, value) = ENTRIES
                        .iter()
                        .find(|(written, _)| written == id)
                        .expect("the fixture holds the entry");
                    entry(id, value)
                })
                .collect();
            assert_eq!(
                claimed,
                Reply::Array(vec![
                    // The whole pending list was walked, so a further call starts over.
                    Reply::Bulk(b"0-0".to_vec()),
                    Reply::Array(expected_entries),
                    Reply::Array(Vec::new()),
                ]),
                "case {case:?}: expected the entries {expected:?} claimed, got {claimed:?}"
            );
            // And what the claim left: every entry it claimed is owned by the claiming
            // consumer, with one more delivery to its name, and the rest are untouched.
            let owned = run(
                &mut keyspace,
                at(Duration::from_secs(5)),
                &["XPENDING", KEY, GROUP, "-", "+", "10"],
            );
            let Reply::Array(rows) = &owned else {
                panic!("case {case:?}: XPENDING answers an array, got {owned:?}");
            };
            for row in rows {
                let Reply::Array(parts) = row else {
                    panic!("case {case:?}: every row is an array, got {row:?}");
                };
                let Some(Reply::Bulk(id)) = parts.first() else {
                    panic!("case {case:?}: every row names its id, got {row:?}");
                };
                let id = String::from_utf8_lossy(id).to_string();
                let claimed_here = expected.contains(&id.as_str());
                let owner = match claimed_here {
                    true => b"c2".to_vec(),
                    false => b"c1".to_vec(),
                };
                assert_eq!(
                    parts.get(1),
                    Some(&Reply::Bulk(owner.clone())),
                    "case {case:?}: {id} must be owned by {}, got {row:?}",
                    String::from_utf8_lossy(&owner)
                );
                assert_eq!(
                    parts.get(3),
                    Some(&Reply::Integer(1 + i64::from(claimed_here))),
                    "case {case:?}: a claim is a delivery, so {id} must carry its count, got \
                     {row:?}"
                );
            }
        }
    }

    /// RULE: a pending entry whose stream entry is gone cannot be handed to anybody, so a
    /// claim drops it from the pending list and reports its id as deleted.
    #[test]
    fn a_pending_entry_whose_entry_is_gone_is_dropped_rather_than_claimed() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XREADGROUP", "GROUP", GROUP, "c1", "STREAMS", KEY, ">"],
        );
        assert_eq!(
            run(&mut keyspace, at(Duration::ZERO), &["XDEL", KEY, "1-2"]),
            Reply::Integer(1),
            "the entry under test must be taken off the stream"
        );
        let claimed = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XAUTOCLAIM", KEY, GROUP, "c2", "0", "0", "COUNT", "10"],
        );
        let Reply::Array(parts) = &claimed else {
            panic!("XAUTOCLAIM answers a three-element array, got {claimed:?}");
        };
        assert_eq!(
            parts.get(2),
            Some(&Reply::Array(vec![Reply::Bulk(b"1-2".to_vec())])),
            "case \"an entry deleted after it was delivered\": its id must be reported as \
             deleted, got {claimed:?}"
        );
        let left = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XPENDING", KEY, GROUP, "-", "+", "10"],
        );
        let Reply::Array(rows) = &left else {
            panic!("XPENDING answers an array, got {left:?}");
        };
        assert!(
            rows.iter().all(|row| match row {
                Reply::Array(parts) => parts.first() != Some(&Reply::Bulk(b"1-2".to_vec())),
                _other => true,
            }),
            "case \"an entry deleted after it was delivered\": nobody may still owe it, got \
             {left:?}"
        );
    }

    /// RULE: `XCLAIM` transfers the ids it names as far as each has been idle at least the
    /// request's `min-idle-time`, a claim counts as a delivery, and `JUSTID` answers the ids
    /// alone and leaves the delivery count where it was.
    #[test]
    fn xclaim_transfers_the_ids_it_names() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XREADGROUP", "GROUP", GROUP, "c1", "STREAMS", KEY, ">"],
        );
        let too_fresh = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XCLAIM", KEY, GROUP, "c2", "9000", "1-1"],
        );
        assert_eq!(
            too_fresh,
            Reply::Array(Vec::new()),
            "case \"an entry below the idle threshold\": nothing may be claimed, got \
             {too_fresh:?}"
        );
        let claimed = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XCLAIM", KEY, GROUP, "c2", "0", "1-1"],
        );
        assert_eq!(
            claimed,
            Reply::Array(vec![entry("1-1", "first")]),
            "case \"an entry idle long enough\": the whole entry must be answered, got \
             {claimed:?}"
        );
        let just_ids = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XCLAIM", KEY, GROUP, "c3", "0", "1-2", "JUSTID"],
        );
        assert_eq!(
            just_ids,
            Reply::Array(vec![Reply::Bulk(b"1-2".to_vec())]),
            "case \"JUSTID\": the ids alone must be answered, got {just_ids:?}"
        );
        let reported = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XPENDING", KEY, GROUP, "-", "+", "10"],
        );
        let Reply::Array(rows) = &reported else {
            panic!("XPENDING answers an array, got {reported:?}");
        };
        let counted: Vec<(String, String, i64)> = rows
            .iter()
            .filter_map(|row| match row {
                Reply::Array(parts) => match (parts.first(), parts.get(1), parts.get(3)) {
                    (
                        Some(Reply::Bulk(id)),
                        Some(Reply::Bulk(consumer)),
                        Some(Reply::Integer(count)),
                    ) => Some((
                        String::from_utf8_lossy(id).to_string(),
                        String::from_utf8_lossy(consumer).to_string(),
                        *count,
                    )),
                    _other => None,
                },
                _other => None,
            })
            .collect();
        assert_eq!(
            counted,
            vec![
                // A claim is a delivery, so the transferred entry carries one more.
                ("1-1".to_string(), "c2".to_string(), 2),
                // Claimed for the ids alone, which leaves the count where it was.
                ("1-2".to_string(), "c3".to_string(), 1),
                ("2-1".to_string(), "c1".to_string(), 1),
                ("3-1".to_string(), "c1".to_string(), 1),
            ],
            "case \"after the two claims\": got {reported:?}"
        );
    }

    /// RULE: a command that names a group the stream does not carry is refused with the
    /// engine's own `NOGROUP`, a second create of a group that is there with `BUSYGROUP`, a
    /// subcommand given arguments it does not take with the engine's own unknown-subcommand
    /// refusal — and no refusal changes any group state.
    #[test]
    fn a_refusal_leaves_the_group_as_it_stands() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", GROUP, "c1", "COUNT", "2", "STREAMS", KEY, ">",
            ],
        );
        let before = run(&mut keyspace, at(Duration::ZERO), &["XPENDING", KEY, GROUP]);
        let refusals: [(&str, Vec<&str>, &str); 7] = [
            (
                "a second create of the same group",
                vec!["XGROUP", "CREATE", KEY, GROUP, "0"],
                "BUSYGROUP",
            ),
            (
                "a read of a group that was never created",
                vec!["XREADGROUP", "GROUP", "nosuchgroup", "c1", "STREAMS", KEY, ">"],
                "NOGROUP",
            ),
            (
                "a pending report of a group that was never created",
                vec!["XPENDING", KEY, "nosuchgroup"],
                "NOGROUP",
            ),
            (
                "a claim against a group that was never created",
                vec!["XCLAIM", KEY, "nosuchgroup", "c2", "0", "1-1"],
                "NOGROUP",
            ),
            (
                "an automatic claim against a group that was never created",
                vec!["XAUTOCLAIM", KEY, "nosuchgroup", "c2", "0", "0"],
                "NOGROUP",
            ),
            // A subcommand takes the arguments it takes: one more is not ignored.
            (
                "a destroy carrying an argument it does not take",
                vec!["XGROUP", "DESTROY", KEY, GROUP, "surplus"],
                "ERR Unknown XGROUP subcommand",
            ),
            (
                "a consumer created with an argument too many",
                vec!["XGROUP", "CREATECONSUMER", KEY, GROUP, "c5", "surplus"],
                "ERR Unknown XGROUP subcommand",
            ),
        ];
        for (case, sent, code) in refusals {
            let refused = run(&mut keyspace, at(Duration::ZERO), &sent);
            let Reply::Error(message) = &refused else {
                panic!("case {case:?}: expected the {code} refusal, got {refused:?}");
            };
            assert!(
                message.starts_with(code),
                "case {case:?}: expected a {code} refusal, got {message:?}"
            );
            let after = run(&mut keyspace, at(Duration::ZERO), &["XPENDING", KEY, GROUP]);
            assert_eq!(
                after, before,
                "case {case:?}: the refusal must leave the group's pending entries as they \
                 stand, got {after:?}"
            );
        }
    }

    /// RULE: a group forgets the consumers and the deliveries it is told to — `XGROUP
    /// DELCONSUMER` answers how many pending entries the consumer still held, and `XGROUP
    /// DESTROY` takes the whole group with its pending list.
    #[test]
    fn a_group_forgets_what_it_is_told_to() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", GROUP, "c1", "COUNT", "3", "STREAMS", KEY, ">",
            ],
        );
        for (case, sent, expected) in [
            (
                "a consumer the group has not seen",
                vec!["XGROUP", "CREATECONSUMER", KEY, GROUP, "c9"],
                Reply::Integer(1),
            ),
            (
                "a consumer it already knows",
                vec!["XGROUP", "CREATECONSUMER", KEY, GROUP, "c1"],
                Reply::Integer(0),
            ),
            (
                "a consumer holding three deliveries",
                vec!["XGROUP", "DELCONSUMER", KEY, GROUP, "c1"],
                Reply::Integer(3),
            ),
            (
                "the group itself",
                vec!["XGROUP", "DESTROY", KEY, GROUP],
                Reply::Integer(1),
            ),
            (
                "a group that is already gone",
                vec!["XGROUP", "DESTROY", KEY, GROUP],
                Reply::Integer(0),
            ),
        ] {
            let answered = run(&mut keyspace, at(Duration::ZERO), &sent);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
        // The entries themselves are untouched by any of it: a group is a reader of the log,
        // not the log.
        assert_eq!(
            run(&mut keyspace, at(Duration::ZERO), &["XLEN", KEY]),
            Reply::Integer(4),
            "the log must outlive the group read over it"
        );
    }

    /// RULE: a consumer re-reads its OWN pending entries by naming an id instead of `>`, which
    /// delivers nothing new and answers for the stream it named even when the consumer owes
    /// nothing.
    #[test]
    fn a_consumer_rereads_its_own_pending_entries() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", GROUP, "c1", "COUNT", "2", "STREAMS", KEY, ">",
            ],
        );
        let history = run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XREADGROUP", "GROUP", GROUP, "c1", "STREAMS", KEY, "0"],
        );
        assert_eq!(
            delivered_ids(&history),
            vec!["1-1".to_string(), "1-2".to_string()],
            "case \"a consumer's own history\": it must answer what that consumer owes, got \
             {history:?}"
        );
        let other = run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XREADGROUP", "GROUP", GROUP, "c2", "STREAMS", KEY, "0"],
        );
        assert_eq!(
            other,
            Reply::Array(vec![Reply::Array(vec![
                Reply::Bulk(KEY.as_bytes().to_vec()),
                Reply::Array(Vec::new()),
            ])]),
            "case \"a consumer that owes nothing\": a history read must answer for the stream \
             with nothing in it, got {other:?}"
        );
    }

    /// RULE: the keys a group read names are the ones after its `STREAMS` keyword, and that
    /// keyword is the one at the option position — a group, a consumer or an option value that
    /// happens to be the word `STREAMS` is a NAME, so the key the command serves is still the
    /// key the request names (which is also the key the session's permission and slot checks
    /// were decided on, since both read the request through the same reading of it).
    #[test]
    fn a_group_named_like_the_keyword_still_names_its_key() {
        let mut keyspace = stream();
        // A second stream, so a read that split the arguments wrongly would answer for the
        // wrong key rather than for none.
        assert_eq!(
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XADD", "c1", "5-5", "order", "elsewhere"],
            ),
            Reply::Bulk(b"5-5".to_vec()),
            "the fixture's second stream must be written"
        );
        assert_eq!(
            run(
                &mut keyspace,
                at(Duration::ZERO),
                &["XGROUP", "CREATE", KEY, "STREAMS", "0"],
            ),
            Reply::ok(),
            "a group may be named like the keyword"
        );
        let read = run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", "STREAMS", "c1", "COUNT", "2", "STREAMS", KEY, ">",
            ],
        );
        assert_eq!(
            read,
            Reply::Array(vec![Reply::Array(vec![
                Reply::Bulk(KEY.as_bytes().to_vec()),
                Reply::Array(vec![entry("1-1", "first"), entry("1-2", "second")]),
            ])]),
            "case \"a group named like the keyword\": the read must answer for the key the \
             request names, got {read:?}"
        );
    }

    /// RULE: `NOACK` delivers without recording anything to acknowledge, so the group owes
    /// nothing for what it delivered that way.
    #[test]
    fn a_delivery_that_records_nothing_to_acknowledge() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        let read = run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", GROUP, "c1", "NOACK", "STREAMS", KEY, ">",
            ],
        );
        assert_eq!(
            delivered_ids(&read).len(),
            ENTRIES.len(),
            "case \"NOACK\": the whole log must still be delivered, got {read:?}"
        );
        let summary = run(&mut keyspace, at(Duration::ZERO), &["XPENDING", KEY, GROUP]);
        assert_eq!(
            summary,
            Reply::Array(vec![Reply::Integer(0), Reply::Nil, Reply::Nil, Reply::Nil]),
            "case \"NOACK\": the group must owe nothing, got {summary:?}"
        );
    }

    /// RULE: a group's cursor is where the request puts it, so a cursor moved back re-delivers
    /// the entries past it — and a re-delivery of an entry the group is already owed for is
    /// one MORE delivery of it, carrying its count forward rather than starting over. A read
    /// asking for no particular count is asked for no limit, which is what a count that is not
    /// positive asks for too.
    #[test]
    fn a_cursor_moved_back_redelivers_and_counts_the_delivery() {
        let mut keyspace = stream();
        run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "CREATE", KEY, GROUP, "0"],
        );
        // `COUNT 0` is no limit at all, so the whole log is delivered by this one read.
        let read = run(
            &mut keyspace,
            at(Duration::ZERO),
            &[
                "XREADGROUP", "GROUP", GROUP, "c1", "COUNT", "0", "STREAMS", KEY, ">",
            ],
        );
        assert_eq!(
            delivered_ids(&read).len(),
            ENTRIES.len(),
            "case \"a count that is not positive\": the whole log must be delivered, got {read:?}"
        );
        let moved = run(
            &mut keyspace,
            at(Duration::ZERO),
            &["XGROUP", "SETID", KEY, GROUP, "0"],
        );
        assert_eq!(
            moved,
            Reply::ok(),
            "case \"the cursor moved back\": XGROUP SETID must answer OK, got {moved:?}"
        );
        let again = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XREADGROUP", "GROUP", GROUP, "c2", "STREAMS", KEY, ">"],
        );
        assert_eq!(
            delivered_ids(&again).len(),
            ENTRIES.len(),
            "case \"the cursor moved back\": the entries past it must be delivered again, got \
             {again:?}"
        );
        let owed = run(
            &mut keyspace,
            at(Duration::from_secs(5)),
            &["XPENDING", KEY, GROUP, "-", "+", "10"],
        );
        let Reply::Array(rows) = &owed else {
            panic!("XPENDING answers an array, got {owed:?}");
        };
        for row in rows {
            let Reply::Array(parts) = row else {
                panic!("every pending row is an array, got {row:?}");
            };
            assert_eq!(
                (parts.get(1), parts.get(3)),
                (
                    Some(&Reply::Bulk(b"c2".to_vec())),
                    Some(&Reply::Integer(2)),
                ),
                "case \"the cursor moved back\": the re-delivered record must be owed by the \
                 consumer that got it, with its deliveries counted, got {row:?}"
            );
        }
    }
}
