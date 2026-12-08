// SPDX-License-Identifier: CC0-1.0

//! The SORTED SET commands (`Z*`): what each one does to the sorted set a key holds, and the
//! reply the engine answers it with.
//!
//! The semantics are the engine's own, over the sorted set the keyspace holds
//! ([`super::super::keyspace::sorted_sets`]): a member carries a score, the set is read in
//! score order with ties broken by the member itself, a rank range takes offsets that may
//! count from the end, and a score range takes bounds that may be exclusive or infinite.

use std::time::SystemTime;

use super::super::keyspace::lists::resolved_span;
use super::super::keyspace::sorted_sets::{
    rendered_score, score, score_bound, AddOptions, ScoreBound, SortedAdd,
};
use super::super::keyspace::{Keyspace, Limits};
use super::super::resp_frame::Reply;
use super::{integer, refusal_reply, text, wrong_arity, CommandSpec};

/// The engine's own answer for an argument that should be a score and is not.
const NOT_A_FLOAT: &str = "ERR value is not a valid float";

/// The engine's own answer for a score RANGE bound that is not a score.
const NOT_A_RANGE: &str = "ERR min or max is not a float";

/// Run the sorted-set command `spec` over `keyspace`.
///
/// Reached only for a command the catalog records in the `@sortedset` family, so every name
/// below is one this plane serves.
pub(super) fn execute(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    match spec.name {
        "zadd" => add_command(arguments, key, keyspace, limits, now),
        "zincrby" => {
            let (Some(written), Some(member)) = (arguments.get(2), arguments.get(3)) else {
                return wrong_arity(spec.name);
            };
            let Some(increment) = score(written) else {
                return Reply::Error(NOT_A_FLOAT.to_string());
            };
            match keyspace.sorted_increment(key, increment, member, limits, now) {
                Ok(total) => Reply::Bulk(rendered_score(total).into_bytes()),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "zscore" => {
            let Some(member) = arguments.get(2) else {
                return wrong_arity(spec.name);
            };
            match keyspace.sorted_score(key, member, now) {
                Ok(Some(held)) => Reply::Bulk(rendered_score(held).into_bytes()),
                Ok(None) => Reply::Nil,
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "zmscore" => {
            let members = arguments.get(2..).unwrap_or_default();
            if members.is_empty() {
                return wrong_arity(spec.name);
            }
            let mut answers = Vec::with_capacity(members.len());
            for member in members {
                match keyspace.sorted_score(key, member, now) {
                    Ok(Some(held)) => {
                        answers.push(Reply::Bulk(rendered_score(held).into_bytes()));
                    }
                    Ok(None) => answers.push(Reply::Nil),
                    Err(refusal) => return refusal_reply(refusal),
                }
            }
            Reply::Array(answers)
        }
        "zcard" => match keyspace.sorted_card(key, now) {
            Ok(held) => Reply::Integer(i64::try_from(held).unwrap_or(i64::MAX)),
            Err(refusal) => refusal_reply(refusal),
        },
        "zcount" => {
            let (lowest, highest) = match bounded_range(spec, arguments) {
                Ok(range) => range,
                Err(reply) => return reply,
            };
            match keyspace.sorted_ranked(key, now) {
                Ok(ranked) => Reply::Integer(
                    i64::try_from(
                        ranked
                            .iter()
                            .filter(|(_, held)| {
                                lowest.admits_above(*held) && highest.admits_below(*held)
                            })
                            .count(),
                    )
                    .unwrap_or(i64::MAX),
                ),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "zrank" | "zrevrank" => {
            let reverse = spec.name == "zrevrank";
            let Some(member) = arguments.get(2) else {
                return wrong_arity(spec.name);
            };
            let with_score = arguments
                .get(3)
                .is_some_and(|option| text(option).eq_ignore_ascii_case("withscore"));
            if arguments.len() > 4 || (arguments.len() == 4 && !with_score) {
                return Reply::Error("ERR syntax error".to_string());
            }
            let ranked = match keyspace.sorted_ranked(key, now) {
                Ok(ranked) => ranked,
                Err(refusal) => return refusal_reply(refusal),
            };
            let found = ranked
                .iter()
                .position(|(held, _)| held.as_slice() == member.as_slice());
            let Some(at) = found else {
                // "If member does not exist in the sorted set … nil".
                return Reply::Nil;
            };
            let rank = match reverse {
                true => ranked.len().saturating_sub(at).saturating_sub(1),
                false => at,
            };
            let rank = Reply::Integer(i64::try_from(rank).unwrap_or(i64::MAX));
            match with_score {
                false => rank,
                true => Reply::Array(vec![
                    rank,
                    Reply::Bulk(rendered_score(ranked[at].1).into_bytes()),
                ]),
            }
        }
        "zrem" => {
            let members = arguments.get(2..).unwrap_or_default();
            if members.is_empty() {
                return wrong_arity(spec.name);
            }
            match keyspace.sorted_remove(key, members, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        "zrange" | "zrevrange" | "zrangebyscore" | "zrevrangebyscore" => {
            range_command(spec, arguments, key, keyspace, now)
        }
        "zremrangebyrank" | "zremrangebyscore" => {
            let ranked = match keyspace.sorted_ranked(key, now) {
                Ok(ranked) => ranked,
                Err(refusal) => return refusal_reply(refusal),
            };
            let selected = match spec.name {
                "zremrangebyrank" => {
                    let (start, stop) = match rank_range(spec, arguments) {
                        Ok(range) => range,
                        Err(reply) => return reply,
                    };
                    match resolved_span(ranked.len(), start, stop) {
                        Some((from, to)) => ranked[from..=to].to_vec(),
                        None => Vec::new(),
                    }
                }
                _byscore => {
                    let (lowest, highest) = match bounded_range(spec, arguments) {
                        Ok(range) => range,
                        Err(reply) => return reply,
                    };
                    ranked
                        .iter()
                        .filter(|(_, held)| {
                            lowest.admits_above(*held) && highest.admits_below(*held)
                        })
                        .cloned()
                        .collect()
                }
            };
            let members: Vec<Vec<u8>> = selected.into_iter().map(|(member, _)| member).collect();
            match keyspace.sorted_remove(key, &members, limits, now) {
                Ok(removed) => Reply::Integer(i64::try_from(removed).unwrap_or(i64::MAX)),
                Err(refusal) => refusal_reply(refusal),
            }
        }
        _unserved => super::unknown_command(arguments),
    }
}

/// `ZADD key [NX|XX] [GT|LT] [CH] [INCR] score member [score member …]`.
fn add_command(
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    limits: &Limits,
    now: SystemTime,
) -> Reply {
    let mut options = AddOptions::default();
    let mut index = 2;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            "NX" => options.only_absent = true,
            "XX" => options.only_present = true,
            "GT" => options.greater = true,
            "LT" => options.less = true,
            "CH" => options.changed = true,
            "INCR" => options.increment = true,
            // Anything else is the first score, and the score / member pairs follow.
            _score => break,
        }
        index = index.saturating_add(1);
    }
    if options.only_absent && options.only_present {
        return Reply::Error("ERR XX and NX options at the same time are not compatible".to_string());
    }
    if options.greater && options.less
        || options.only_absent && (options.greater || options.less)
    {
        return Reply::Error(
            "ERR GT, LT, and/or NX options at the same time are not compatible".to_string(),
        );
    }
    let pairs = arguments.get(index..).unwrap_or_default();
    if pairs.is_empty() || !pairs.len().is_multiple_of(2) {
        return wrong_arity("zadd");
    }
    if options.increment && pairs.len() > 2 {
        return Reply::Error("ERR INCR option supports a single increment-element pair".to_string());
    }
    let mut scored = Vec::with_capacity(pairs.len() / 2);
    for pair in pairs.chunks(2) {
        match score(&pair[0]) {
            Some(score) => scored.push((score, pair[1].clone())),
            None => return Reply::Error(NOT_A_FLOAT.to_string()),
        }
    }
    match keyspace.sorted_add(key, &scored, options, limits, now) {
        Ok(SortedAdd::Counted(count)) => Reply::Integer(i64::try_from(count).unwrap_or(i64::MAX)),
        Ok(SortedAdd::Incremented(Some(total))) => {
            Reply::Bulk(rendered_score(total).into_bytes())
        }
        // "ZADD … INCR … returns nil when the operation was aborted" by its own condition.
        Ok(SortedAdd::Incremented(None)) => Reply::Nil,
        Err(refusal) => refusal_reply(refusal),
    }
}

/// `ZRANGE key start stop [WITHSCORES]` and its three siblings: the members of one range of
/// the sorted set, by RANK or by SCORE, in score order or reversed.
fn range_command(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
    key: &str,
    keyspace: &mut Keyspace,
    now: SystemTime,
) -> Reply {
    let reverse = spec.name.starts_with("zrev");
    let by_score = spec.name.ends_with("byscore");
    let mut with_scores = false;
    let mut limit: Option<(i64, i64)> = None;
    let mut index = 4;
    while index < arguments.len() {
        match text(&arguments[index]).to_ascii_uppercase().as_str() {
            "WITHSCORES" => {
                with_scores = true;
                index = index.saturating_add(1);
            }
            // `LIMIT offset count` narrows a SCORE range, as the engine takes it there alone.
            "LIMIT" if by_score => {
                let (Some(offset), Some(count)) =
                    (arguments.get(index + 1), arguments.get(index + 2))
                else {
                    return Reply::Error("ERR syntax error".to_string());
                };
                match (integer(offset), integer(count)) {
                    (Ok(offset), Ok(count)) => limit = Some((offset, count)),
                    (Err(reply), _) | (_, Err(reply)) => return reply,
                }
                index = index.saturating_add(3);
            }
            _unknown => return Reply::Error("ERR syntax error".to_string()),
        }
    }
    let ranked = match keyspace.sorted_ranked(key, now) {
        Ok(ranked) => ranked,
        Err(refusal) => return refusal_reply(refusal),
    };
    let mut selected: Vec<(Vec<u8>, f64)> = if by_score {
        // A reversed score range takes its bounds the other way round, the highest first.
        let (lowest, highest) = match bounded_range(spec, arguments) {
            Ok((lowest, highest)) => match reverse {
                true => (highest, lowest),
                false => (lowest, highest),
            },
            Err(reply) => return reply,
        };
        ranked
            .iter()
            .filter(|(_, held)| lowest.admits_above(*held) && highest.admits_below(*held))
            .cloned()
            .collect()
    } else {
        let (start, stop) = match rank_range(spec, arguments) {
            Ok(range) => range,
            Err(reply) => return reply,
        };
        // A reversed RANK range counts its offsets from the other end, so the range is taken
        // over the reversed order.
        let order: Vec<(Vec<u8>, f64)> = match reverse {
            true => ranked.iter().rev().cloned().collect(),
            false => ranked.clone(),
        };
        match resolved_span(order.len(), start, stop) {
            Some((from, to)) => order[from..=to].to_vec(),
            None => Vec::new(),
        }
    };
    if by_score && reverse {
        selected.reverse();
    }
    if let Some((offset, count)) = limit {
        let offset = usize::try_from(offset).unwrap_or(usize::MAX);
        selected = match offset >= selected.len() {
            true => Vec::new(),
            false => selected.split_off(offset),
        };
        if count >= 0 {
            selected.truncate(usize::try_from(count).unwrap_or(usize::MAX));
        }
    }
    Reply::Array(
        selected
            .into_iter()
            .flat_map(|(member, held)| match with_scores {
                true => vec![
                    Reply::Bulk(member),
                    Reply::Bulk(rendered_score(held).into_bytes()),
                ],
                false => vec![Reply::Bulk(member)],
            })
            .collect(),
    )
}

/// The score range a `*BYSCORE` command names at argument positions 2 and 3, or the engine's
/// own refusal of a bound that is not a score — and its wrong-arity refusal for a command line
/// that carries no bounds at all, so a positional read never reaches past the request.
fn bounded_range(
    spec: &CommandSpec,
    arguments: &[Vec<u8>],
) -> Result<(ScoreBound, ScoreBound), Reply> {
    let (Some(lower), Some(upper)) = (arguments.get(2), arguments.get(3)) else {
        return Err(wrong_arity(spec.name));
    };
    let (Some(lowest), Some(highest)) = (score_bound(lower), score_bound(upper)) else {
        return Err(Reply::Error(NOT_A_RANGE.to_string()));
    };
    Ok((lowest, highest))
}

/// The `start stop` rank pair a range over RANKS names, read the same way.
fn rank_range(spec: &CommandSpec, arguments: &[Vec<u8>]) -> Result<(i64, i64), Reply> {
    let (Some(start), Some(stop)) = (arguments.get(2), arguments.get(3)) else {
        return Err(wrong_arity(spec.name));
    };
    Ok((integer(start)?, integer(stop)?))
}
