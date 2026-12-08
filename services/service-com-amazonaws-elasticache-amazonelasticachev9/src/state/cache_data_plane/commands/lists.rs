// SPDX-License-Identifier: CC0-1.0

//! The LIST commands (`L*` / `R*`): what each one does to the list a key holds, and the
//! reply the engine answers it with.
//!
//! The semantics are the engine's own, over the list the keyspace holds
//! ([`super::super::keyspace::lists`]): the two ends are the head the `L*` commands work on
//! and the tail the `R*` ones do, an offset may count from the end, and a list left with no
//! element at all is a key the cluster no longer holds. Nothing here is synthesised from the
//! request.

use std::time::SystemTime;

use super::super::keyspace::lists::{End, ListInsert, ListSet};
use super::super::keyspace::{Keyspace, Limits};
use super::super::resp_frame::Reply;
use super::{integer, refusal_reply, text, wrong_arity, CommandSpec};

/// Run the list command `spec` over `keyspace`.
///
/// Reached only for a command the catalog records in the `@list` family, so every name below
/// is one this plane serves.
pub(super) fn execute(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    match spec.name {
        "lpush" | "rpush" | "lpushx" | "rpushx" => {
            let end = match spec.name.starts_with('l') {
                true => End::Head,
                false => End::Tail,
            };
            let only_existing = spec.name.ends_with('x');
            let elements = arguments.get(2..).unwrap_or_default();
            if elements.is_empty() {
                return wrong_arity(spec.name);
            }
            match keyspace.list_push(key, elements, end, only_existing, limits, now) {
                Ok(length) => Reply::Integer(i64::try_from(length).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "lpop" | "rpop" => pop_command(spec, arguments, key, keyspace, limits, now),
        "llen" => match keyspace.list_len(key, now) {
            Ok(length) => Reply::Integer(i64::try_from(length).unwrap_or(i64::MAX)),
            Err(refusal) => refusal_reply(refusal),
        },
        "lrange" => {
            let (start, stop) = match span(spec, arguments) {
                Ok(span) => span,
                Err(reply) => return reply,
            };
            match keyspace.list_range(key, start, stop, now) {
                Ok(elements) => Reply::Array(elements.into_iter().map(Reply::Bulk).collect()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "lindex" => {
            let Some(written) = arguments.get(2) else {
                return wrong_arity(spec.name);
            };
            let index = match integer(written) {
                Ok(index) => index,
                Err(reply) => return reply,
            };
            match keyspace.list_element(key, index, now) {
                Ok(Some(element)) => Reply::Bulk(element),
                Ok(None) => Reply::Nil,
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "lset" => {
            let (Some(written), Some(value)) = (arguments.get(2), arguments.get(3)) else {
                return wrong_arity(spec.name);
            };
            let index = match integer(written) {
                Ok(index) => index,
                Err(reply) => return reply,
            };
            match keyspace.list_set(key, index, value, limits, now) {
                Ok(ListSet::Done) => Reply::ok(),
                // The engine's own two refusals, each naming what is wrong with the request
                // rather than the value.
                Ok(ListSet::NoSuchKey) => Reply::Error(NO_SUCH_KEY.to_string()),
                Ok(ListSet::IndexOutOfRange) => {
                    Reply::Error("ERR index out of range".to_string())
                }
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "ltrim" => {
            let (start, stop) = match span(spec, arguments) {
                Ok(span) => span,
                Err(reply) => return reply,
            };
            match keyspace.list_trim(key, start, stop, limits, now) {
                Ok(()) => Reply::ok(),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "lrem" => {
            let (Some(written), Some(value)) = (arguments.get(2), arguments.get(3)) else {
                return wrong_arity(spec.name);
            };
            let count = match integer(written) {
                Ok(count) => count,
                Err(reply) => return reply,
            };
            match keyspace.list_remove(key, count, value, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "linsert" => {
            let (Some(side), Some(pivot), Some(value)) =
                (arguments.get(2), arguments.get(3), arguments.get(4))
            else {
                return wrong_arity(spec.name);
            };
            let before = match text(side).to_ascii_uppercase().as_str() {
                "BEFORE" => true,
                "AFTER" => false,
                _ => return Reply::Error("ERR syntax error".to_string()),
            };
            match keyspace.list_insert(key, before, pivot, value, limits, now) {
                Ok(ListInsert::Length(length)) => {
                    Reply::Integer(i64::try_from(length).unwrap_or(i64::MAX))
                }
                // "When the value pivot was not found, -1"; "when key does not exist, 0".
                Ok(ListInsert::NoSuchPivot) => Reply::Integer(-1),
                Ok(ListInsert::NoSuchKey) => Reply::Integer(0),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        _unserved => super::unknown_command(arguments),
    }
}

/// The engine's own answer for a command that names a key it does not hold, where the command
/// has no reply for one.
const NO_SUCH_KEY: &str = "ERR no such key";

/// `LPOP key [count]` / `RPOP key [count]`: the element off one end, or the `count` elements
/// off it as an array.
///
/// Without a count the reply is the element itself and the null reply for a key that holds
/// nothing; with one it is an array of what came off, and the null reply for such a key — the
/// two shapes the engine answers.
fn pop_command(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    if arguments.len() > 3 {
        return wrong_arity(spec.name);
    }
    let end = match spec.name.starts_with('l') {
        true => End::Head,
        false => End::Tail,
    };
    let counted = arguments.len() == 3;
    let count = match arguments.get(2) {
        Some(written) => match integer(written) {
            Ok(count) if count >= 0 => usize::try_from(count).unwrap_or(usize::MAX),
            // "ERR value is out of range, must be positive" is the engine's own answer for a
            // negative count.
            Ok(_) => {
                return Reply::Error("ERR value is out of range, must be positive".to_string())
            }
            Err(reply) => return reply,
        },
        None => 1,
    };
    match keyspace.list_pop(key, end, count, limits, now) {
        Ok(taken) if counted => match taken.is_empty() {
            true => Reply::Nil,
            false => Reply::Array(taken.into_iter().map(Reply::Bulk).collect()),
        },
        Ok(taken) => taken.into_iter().next().map_or(Reply::Nil, Reply::Bulk),
        Err(refusal) => refusal_reply(refusal),
    }
}

/// The `start stop` pair of a command that takes one (`LRANGE`, `LTRIM`), or the engine's own
/// wrong-arity refusal for a command line that does not carry both.
fn span(spec: &CommandSpec, arguments: &[Vec<u8>]) -> Result<(i64, i64), Reply> {
    let (Some(start), Some(stop)) = (arguments.get(2), arguments.get(3)) else {
        return Err(wrong_arity(spec.name));
    };
    Ok((integer(start)?, integer(stop)?))
}
