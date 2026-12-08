// SPDX-License-Identifier: CC0-1.0

//! The SET commands (`S*`): what each one does to the set a key holds, and the reply the
//! engine answers it with.
//!
//! The semantics are the engine's own, over the set the keyspace holds
//! ([`super::super::keyspace::sets`]): a member is held once however often it is added, the
//! counting commands answer the distinct members, the algebra commands read every key they
//! name as a set, and a set left with no member at all is a key the cluster no longer holds.

use std::collections::BTreeSet;
use std::time::SystemTime;

use super::super::keyspace::sets::random_members;
use super::super::keyspace::{Keyspace, Limits, WriteRefusal};
use super::super::resp_frame::Reply;
use super::{integer, refusal_reply, CommandSpec};

/// Run the set command `spec` over `keyspace`.
///
/// Reached only for a command the catalog records in the `@set` family, so every name below is
/// one this plane serves. `keys` is every key the command names, which is one for the commands
/// about a single set and all of its operands for the algebra.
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
        "sadd" => {
            let members = arguments.get(2..).unwrap_or_default();
            if members.is_empty() {
                return super::wrong_arity(spec.name);
            }
            match keyspace.set_add(&key, members, limits, now) {
                Ok(added) => Reply::Integer(i64::try_from(added).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "srem" => {
            let members = arguments.get(2..).unwrap_or_default();
            if members.is_empty() {
                return super::wrong_arity(spec.name);
            }
            match keyspace.set_remove(&key, members, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "scard" => match keyspace.set_card(&key, now) {
            Ok(held) => Reply::Integer(i64::try_from(held).unwrap_or(i64::MAX)),
            Err(refusal) => refusal_reply(refusal),
        },
        "sismember" => {
            let Some(member) = arguments.get(2) else {
                return super::wrong_arity(spec.name);
            };
            match keyspace.set_contains(&key, member, now) {
                Ok(held) => Reply::Integer(i64::from(held)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        // "SMISMEMBER key member [member …]": one element per member NAMED, in the order they
        // were named, so a member named twice is answered twice.
        "smismember" => {
            let members = arguments.get(2..).unwrap_or_default();
            if members.is_empty() {
                return super::wrong_arity(spec.name);
            }
            let mut answers = Vec::with_capacity(members.len());
            for member in members {
                match keyspace.set_contains(&key, member, now) {
                    Ok(held) => answers.push(Reply::Integer(i64::from(held))),
                    Err(refusal) => return refusal_reply(refusal),
                }
            }
            Reply::Array(answers)
        }
        "smembers" => match keyspace.set_members(&key, now) {
            Ok(members) => Reply::Array(members.into_iter().map(Reply::Bulk).collect()),
            Err(refusal) => refusal_reply(refusal),
        },
        "spop" => {
            if arguments.len() > 3 {
                return super::wrong_arity(spec.name);
            }
            let counted = arguments.len() == 3;
            let count = match arguments.get(2) {
                Some(written) => match integer(written) {
                    Ok(count) if count >= 0 => usize::try_from(count).unwrap_or(usize::MAX),
                    Ok(_) => {
                        return Reply::Error(
                            "ERR value is out of range, must be positive".to_string(),
                        )
                    }
                    Err(reply) => return reply,
                },
                None => 1,
            };
            match keyspace.set_pop(&key, count, limits, now) {
                Ok(taken) if counted => {
                    Reply::Array(taken.into_iter().map(Reply::Bulk).collect())
                }
                Ok(taken) => taken.into_iter().next().map_or(Reply::Nil, Reply::Bulk),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "srandmember" => {
            if arguments.len() > 3 {
                return super::wrong_arity(spec.name);
            }
            let held = match keyspace.set_members(&key, now) {
                Ok(held) => held,
                Err(refusal) => return refusal_reply(refusal),
            };
            match arguments.get(2) {
                Some(written) => {
                    let count = match integer(written) {
                        Ok(count) => count,
                        Err(reply) => return reply,
                    };
                    // The COUNT is the caller's, and a negative one repeats members, so the
                    // answer is bounded before anything is built: past what one reply may
                    // carry the request is refused rather than served
                    // ([`random_members`]).
                    match random_members(&held, count) {
                        Ok(members) => {
                            Reply::Array(members.into_iter().map(Reply::Bulk).collect())
                        }
                        Err(refusal) => refusal_reply(refusal),
                    }
                }
                // Without a count the reply is one member, and the null reply for a key that
                // holds no set at all.
                None => held.into_iter().next().map_or(Reply::Nil, Reply::Bulk),
            }
        }
        "sinter" | "sunion" | "sdiff" => {
            match combined(spec.name, keys, keyspace, now) {
                Ok(members) => Reply::Array(members.into_iter().map(Reply::Bulk).collect()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        _unserved => super::unknown_command(arguments),
    }
}

/// The members the set algebra `name` answers over the sets `keys` name, in member order.
///
/// Each key is read as the set it holds, and a key that holds nothing is the empty set — which
/// is what makes `SINTER` with such a key answer nothing and `SUNION` answer the rest. The
/// answer is bounded by what one reply may carry ([`super::super::keyspace::MAX_REPLY_BYTES`]),
/// since a command may name many keys.
fn combined(
    name: &str,
    keys: &[String],
    keyspace: &mut Keyspace,
    now: SystemTime,
) -> Result<Vec<Vec<u8>>, WriteRefusal> {
    let mut combined: Option<BTreeSet<Vec<u8>>> = None;
    let mut carried = 0usize;
    for key in keys {
        let held: BTreeSet<Vec<u8>> = keyspace.set_members(key, now)?.into_iter().collect();
        carried = carried.saturating_add(held.iter().map(Vec::len).sum::<usize>());
        if carried > super::super::keyspace::MAX_REPLY_BYTES {
            return Err(WriteRefusal::ReplyTooLarge);
        }
        combined = Some(match combined {
            None => held,
            Some(sofar) => match name {
                "sinter" => sofar.intersection(&held).cloned().collect(),
                "sunion" => sofar.union(&held).cloned().collect(),
                _difference => sofar.difference(&held).cloned().collect(),
            },
        });
    }
    Ok(combined.unwrap_or_default().into_iter().collect())
}
