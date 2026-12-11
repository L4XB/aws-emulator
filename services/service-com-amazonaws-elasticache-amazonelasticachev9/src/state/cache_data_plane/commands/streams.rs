// SPDX-License-Identifier: CC0-1.0

//! The STREAM commands (`X*`): what each one does to the stream a key holds, and the reply
//! the engine answers it with.
//!
//! The semantics are the engine's own, over the log the keyspace holds
//! ([`super::super::keyspace::streams`]): `XADD` appends an entry under an id that is always
//! past the last one handed out, a range read answers each entry as its id followed by its
//! flat field / value list, and the ids a client writes are read exactly as the engine reads
//! them — `<ms>`, `<ms>-<seq>`, `<ms>-*`, `*`, `-`, `+`, and an exclusive `(<id>`.

use std::time::SystemTime;

use super::super::keyspace::streams::{
    Bound, RequestedId, StreamAdd, StreamEntry, StreamId, StreamWrite, TrimBy,
};
use super::super::keyspace::{HashFieldList, Keyspace, Limits};
use super::super::keyspace::MAX_REPLY_BYTES;
use super::super::resp_frame::Reply;
use super::{integer, refusal_reply, text, wrong_arity, CommandSpec};

/// The CONSUMER-GROUP commands of the family (`XGROUP`, `XREADGROUP`, `XACK`, `XPENDING`,
/// `XCLAIM`, `XAUTOCLAIM`), which read and write the groups a stream carries rather than its
/// entries.
mod groups;

/// The engine's own answer for an argument that is not a stream id at all.
const INVALID_ID: &str = "ERR Invalid stream ID specified as stream command argument";

/// Run the stream command `spec` over `keyspace`.
///
/// Reached only for a command the catalog records in the `@stream` family, so every name below
/// is one this plane serves. `keys` is what the command names — one key for all of them but
/// `XREADGROUP`, which names one per stream it reads.
pub(super) fn execute(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    keys: &[String],
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let key: &str = keys.first().map(String::as_str).unwrap_or_default();
    match spec.name {
        "xadd" => add_command(arguments, key, keyspace, limits, now),
        "xlen" => match keyspace.stream_len(key, now) {
            Ok(held) => Reply::Integer(i64::try_from(held).unwrap_or(i64::MAX)),
            Err(refusal) => refusal_reply(refusal),
        },
        "xrange" | "xrevrange" => range_command(spec, arguments, key, keyspace, now),
        "xdel" => {
            let ids = &arguments[2.min(arguments.len())..];
            let mut parsed = Vec::with_capacity(ids.len());
            for written in ids {
                match StreamId::parse(written, 0) {
                    Some(id) => parsed.push(id),
                    None => return Reply::Error(INVALID_ID.to_string()),
                }
            }
            if parsed.is_empty() {
                return wrong_arity(spec.name);
            }
            match keyspace.stream_remove(key, &parsed, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "xtrim" => {
            let (trim, read) = match trim_option(arguments, 2) {
                Ok(Some(trim)) => trim,
                Ok(None) => return wrong_arity(spec.name),
                Err(reply) => return reply,
            };
            if read < arguments.len() {
                return Reply::Error("ERR syntax error".to_string());
            }
            match keyspace.stream_trim(key, trim, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        _group_family => groups::execute(spec, arguments, keys, keyspace, limits, now),
    }
}

/// `XADD key [NOMKSTREAM] [MAXLEN|MINID [=|~] threshold] <*|id> field value [field value …]`.
fn add_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let mut make_stream = true;
    let mut trim = None;
    let mut index = 2;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            "NOMKSTREAM" => {
                make_stream = false;
                index = index.saturating_add(1);
            }
            "MAXLEN" | "MINID" => match trim_option(arguments, index) {
                Ok(Some((asked, read))) => {
                    trim = Some(asked);
                    index = read;
                }
                Ok(None) => return Reply::Error("ERR syntax error".to_string()),
                Err(reply) => return reply,
            },
            // Anything else is the id, and the fields follow it.
            _id => break,
        }
    }
    let Some(written) = arguments.get(index) else {
        return wrong_arity("xadd");
    };
    let requested = match requested_id(written) {
        Some(requested) => requested,
        None => return Reply::Error(INVALID_ID.to_string()),
    };
    let fields = &arguments[index.saturating_add(1)..];
    if fields.is_empty() || !fields.len().is_multiple_of(2) {
        return wrong_arity("xadd");
    }
    let fields: HashFieldList = fields
        .chunks(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect();
    let write = StreamWrite {
        requested,
        trim,
        make_stream,
    };
    match keyspace.stream_add(key, write, &fields, limits, now) {
        Ok(StreamAdd::Added(id)) => Reply::Bulk(id.rendered().into_bytes()),
        Ok(StreamAdd::NotGreaterThanLast) => Reply::Error(
            "ERR The ID specified in XADD is equal or smaller than the target stream top item"
                .to_string(),
        ),
        Ok(StreamAdd::MustBeGreaterThanZero) => {
            Reply::Error("ERR The ID specified in XADD must be greater than 0-0".to_string())
        }
        // "NOMKSTREAM … the command returns a null reply" for a key that holds no stream.
        Ok(StreamAdd::NoStream) => Reply::Nil,
        Err(refusal) => refusal_reply(refusal),
    }
}

/// `XRANGE key start end [COUNT n]` / `XREVRANGE key end start [COUNT n]`: the entries between
/// two bounds, oldest first for the one and newest first for the other.
fn range_command(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    now: SystemTime,
) -> Reply {
    let reverse = spec.name == "xrevrange";
    // The two bounds, read off the request rather than indexed into it: this module answers
    // the engine's own wrong-arity refusal for a command line that does not carry them, so it
    // serves itself whatever reached it.
    let (Some(first), Some(second)) = (arguments.get(2), arguments.get(3)) else {
        return wrong_arity(spec.name);
    };
    // `XREVRANGE` takes its bounds the other way round, the end before the start.
    let (lower, upper) = match reverse {
        true => (second, first),
        false => (first, second),
    };
    let (Some(from), Some(to)) = (bound(lower, false), bound(upper, true)) else {
        return Reply::Error(INVALID_ID.to_string());
    };
    let mut count = None;
    let mut index = 4;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            "COUNT" => {
                let Some(written) = arguments.get(index + 1) else {
                    return Reply::Error("ERR syntax error".to_string());
                };
                match integer(written) {
                    Ok(asked) if asked >= 0 => {
                        count = Some(usize::try_from(asked).unwrap_or(usize::MAX));
                    }
                    Ok(_) => return Reply::Error("ERR syntax error".to_string()),
                    Err(reply) => return reply,
                }
                index = index.saturating_add(2);
            }
            _unknown => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    match keyspace.stream_range(key, from, to, count, reverse, now) {
        Ok(entries) => entry_replies(entries),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// The entries `entries` as the engine answers them: one element per entry, each the entry's
/// id followed by its flat field / value list.
///
/// Bounded by what one reply may carry ([`MAX_REPLY_BYTES`]), which the stream itself is
/// already under — a range cannot ask for more than the key holds.
fn entry_replies(entries: Vec<StreamEntry>) -> Reply {
    rendered_entries(
        entries
            .into_iter()
            .map(|entry| (entry.id, Some(entry.fields)))
            .collect(),
    )
}

/// One reply element per entry: its id, followed by its flat field / value list — or the null
/// reply for an entry the stream no longer holds the fields of, which is what a read of a
/// consumer's pending history answers for an entry deleted since it was delivered.
///
/// Bounded by what one reply may carry ([`MAX_REPLY_BYTES`]), which the stream itself is
/// already under — a range cannot ask for more than the key holds.
fn rendered_entries(entries: Vec<(StreamId, Option<HashFieldList>)>) -> Reply {
    let mut answers = Vec::with_capacity(entries.len());
    let mut carried = 0usize;
    for (id, fields) in entries {
        let Some(fields) = fields else {
            answers.push(Reply::Array(vec![
                Reply::Bulk(id.rendered().into_bytes()),
                Reply::Nil,
            ]));
            continue;
        };
        let mut flat = Vec::with_capacity(fields.len().saturating_mul(2));
        for (field, value) in fields {
            carried = carried.saturating_add(field.len().saturating_add(value.len()));
            flat.push(Reply::Bulk(field));
            flat.push(Reply::Bulk(value));
        }
        if carried > MAX_REPLY_BYTES {
            return refusal_reply(super::super::keyspace::WriteRefusal::ReplyTooLarge);
        }
        answers.push(Reply::Array(vec![
            Reply::Bulk(id.rendered().into_bytes()),
            Reply::Array(flat),
        ]));
    }
    Reply::Array(answers)
}

/// The id an `XADD` asks for: `*` for one the engine takes off its clock, `<ms>-*` for one
/// whose millisecond the client fixed, or an id written in full.
fn requested_id(written: &[u8]) -> Option<RequestedId> {
    if written == b"*" {
        return Some(RequestedId::Generated);
    }
    let text = std::str::from_utf8(written).ok()?;
    if let Some(milliseconds) = text.strip_suffix("-*") {
        return Some(RequestedId::Sequenced(milliseconds.parse::<u64>().ok()?));
    }
    // A sequence number the client left out of an `XADD` is `0`, so `<ms>` alone is the first
    // id of that millisecond.
    Some(RequestedId::Written(StreamId::parse(written, 0)?))
}

/// One end of a range over a stream as a client writes it.
///
/// `-` and `+` are the whole stream's ends; an id without a sequence number covers the whole
/// millisecond, so it is its first id as a lower bound and its last as an upper one; and a `(`
/// in front makes the bound EXCLUSIVE, which is the next (or previous) id along.
fn bound(written: &[u8], upper: bool) -> Option<Bound> {
    if written == b"-" {
        return Some(Bound::Smallest);
    }
    if written == b"+" {
        return Some(Bound::Largest);
    }
    let (exclusive, written) = match written.split_first() {
        Some((b'(', rest)) => (true, rest),
        _inclusive => (false, written),
    };
    let sequence = match upper {
        true => u64::MAX,
        false => 0,
    };
    let id = StreamId::parse(written, sequence)?;
    Some(Bound::At(match (exclusive, upper) {
        (false, _) => id,
        (true, true) => id.previous(),
        (true, false) => id.next(),
    }))
}

/// The `MAXLEN` / `MINID` option written AT `index`, and the index after the whole of it.
///
/// `Ok(None)` is an option this command does not have at that position; the `=` and `~` the
/// engine takes between the option and its threshold are both read, because this emulator
/// trims exactly either way — there is no background trimming to be approximate about.
fn trim_option(arguments: &[Vec<u8>], index: usize) -> Result<Option<(TrimBy, usize)>, Reply> {
    let Some(option) = arguments.get(index) else {
        return Ok(None);
    };
    let option = text(option).to_ascii_uppercase();
    let mut next = index.saturating_add(1);
    if matches!(
        arguments.get(next).map(|exact| text(exact)).as_deref(),
        Some("=") | Some("~")
    ) {
        next = next.saturating_add(1);
    }
    let Some(threshold) = arguments.get(next) else {
        return Ok(None);
    };
    let trim = match option.as_str() {
        "MAXLEN" => {
            let kept = match integer(threshold) {
                Ok(kept) if kept >= 0 => usize::try_from(kept).unwrap_or(usize::MAX),
                Ok(_) => return Err(Reply::Error("ERR syntax error".to_string())),
                Err(reply) => return Err(reply),
            };
            TrimBy::MaxLength(kept)
        }
        "MINID" => match StreamId::parse(threshold, 0) {
            Some(lowest) => TrimBy::MinimumId(lowest),
            None => return Err(Reply::Error(INVALID_ID.to_string())),
        },
        _other => return Ok(None),
    };
    Ok(Some((trim, next.saturating_add(1))))
}
