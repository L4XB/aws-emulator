// SPDX-License-Identifier: CC0-1.0

//! What a served cluster's RESP wire DOES with the LIST, SET and STREAM a client writes, and
//! with the TRANSACTION a client opens on the connection.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * the cluster's keyspace holds a value of every data type the engine has, and each type's
//!   own command family reads and writes it: a list's two ends and offsets, a set's distinct
//!   members, a sorted set's scores and ranks, a stream's ids and entries;
//! * the per-key type tag is what `TYPE` answers by the type's own name, what makes a command
//!   of another family the engine's wrong-type refusal, and what the multi-key keyspace
//!   commands count — `DEL` and `EXISTS` count exactly the keys that exist, of whatever type;
//! * a command that names more than one key is served only where those keys hash to one slot,
//!   and refused with the engine's own cross-slot error where they do not;
//! * a connection's `MULTI` opens a block: every command sent inside it answers `QUEUED`
//!   instead of running, `EXEC` answers one element per queued command in the order they were
//!   queued, `DISCARD` throws the block away, and a command refused inside a block makes its
//!   `EXEC` abort.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this service
//! mounted on one shared engine, the cluster stood up over `awsJson1_1` exactly as a client
//! stands one up, and the RESP session opened on the address the control plane published.

use serde_json::json;

use super::{available_cluster, command, open_in_vpc, served_router, Resp};

/// The built-in ACL every account holds, whose `default` user a session may act as without a
/// credential — so the cases below need no `AUTH` of their own.
const OPEN_ACCESS: &str = "open-access";

/// The wrong-type refusal the engine answers a command sent against a key holding another
/// data type, which is fixed text naming nothing of the request.
const WRONG_TYPE: &str = "WRONGTYPE Operation against a key holding the wrong kind of value";

/// The refusal a cluster answers a command whose keys do not all hash to one slot, which is
/// fixed text naming nothing of the request.
const CROSS_SLOT: &str = "CROSSSLOT Keys in request don't hash to the same slot";

/// How the engine's refusal of an answer past what one reply may carry begins. The ceiling
/// itself is the data plane's own, so the case asserts the CLASS of refusal rather than the
/// number in it.
const REPLY_TOO_LARGE: &str = "ERR reply exceeds maximum allowed size";

/// What one command sent on a session must be answered.
#[derive(Debug)]
enum Answer {
    /// A status reply holding exactly this text.
    Status(&'static str),
    /// A bulk string holding exactly this text.
    Bulk(&'static str),
    /// An integer reply.
    Integer(i64),
    /// The null reply.
    Nil,
    /// An array of bulk strings.
    Bulks(&'static [&'static str]),
    /// An array of bulk strings and nulls, `None` being a null element.
    Held(&'static [Option<&'static str>]),
    /// An array of integer replies.
    Integers(&'static [i64]),
    /// An array of stream entries, each an id and that entry's flat field / value list.
    Entries(&'static [(&'static str, &'static [&'static str])]),
    /// An error reply whose whole message is this text.
    Error(&'static str),
}

impl Answer {
    /// The reply this answer stands for, as a client reads one.
    fn reply(&self) -> Resp {
        let bulks = |elements: &[&str]| -> Vec<Resp> {
            elements
                .iter()
                .map(|element| Resp::Bulk((*element).to_string()))
                .collect()
        };
        match self {
            Self::Status(text) => Resp::Status((*text).to_string()),
            Self::Bulk(text) => Resp::Bulk((*text).to_string()),
            Self::Integer(value) => Resp::Integer(*value),
            Self::Nil => Resp::Nil,
            Self::Bulks(elements) => Resp::Array(bulks(elements)),
            Self::Held(elements) => Resp::Array(
                elements
                    .iter()
                    .map(|element| match element {
                        Some(text) => Resp::Bulk((*text).to_string()),
                        None => Resp::Nil,
                    })
                    .collect(),
            ),
            Self::Integers(values) => {
                Resp::Array(values.iter().copied().map(Resp::Integer).collect())
            }
            Self::Entries(entries) => Resp::Array(
                entries
                    .iter()
                    .map(|(id, fields)| {
                        Resp::Array(vec![
                            Resp::Bulk((*id).to_string()),
                            Resp::Array(bulks(fields)),
                        ])
                    })
                    .collect(),
            ),
            Self::Error(message) => Resp::Error((*message).to_string()),
        }
    }
}

/// Stand up a cluster of this suite's own and open a RESP session on the address the control
/// plane published for it.
///
/// The router and the engine are handed back with the session so the cluster they serve it
/// from lives as long as the case does.
async fn session_on(
    name: &str,
    case: &str,
) -> (
    smithy_server_runtime::MultiServiceRouter,
    std::sync::Arc<engine::InMemoryEngine>,
    super::Session,
) {
    let (router, engine) = served_router();
    let (address, port) = available_cluster(
        &router,
        name,
        &[
            ("ACLName", json!(OPEN_ACCESS)),
            ("Engine", json!("valkey")),
            ("EngineVersion", json!("7.3")),
            ("TLSEnabled", json!(true)),
        ],
        case,
    )
    .await;
    let session = open_in_vpc(&engine, case, &address, port, true).await;
    (router, engine, session)
}

/// Send each `(command, answer)` row in order and assert the reply, naming the case and the
/// command in every assertion.
async fn exchange(case: &str, session: &mut super::Session, rows: &[(&[&str], Answer)]) {
    for (sent, expected) in rows {
        let answered = command(case, session, sent).await;
        let wanted = expected.reply();
        assert_eq!(
            answered, wanted,
            "case {case:?}: {sent:?} must answer {wanted:?}, got {answered:?}"
        );
    }
}

/// RULE: a key may hold a LIST, which the `L*` / `R*` family reads and writes by its two ends
/// and by offsets that may count from either of them — a push answers the length afterwards, a
/// pop takes elements off one end, a range answers the elements between two offsets, and a
/// list left with no element at all is a key the cluster no longer holds.
///
/// The rows span what the rule generalises over: which end the command works on, how many
/// elements it names, whether an offset counts from the start or the end, whether the key is
/// there at all, and the sign of a count a command reads.
#[tokio::test]
async fn a_list_is_read_and_written_by_its_ends_and_offsets() {
    let case = "list commands";
    let (_router, _engine, mut session) = session_on("lists", case).await;
    let rows: &[(&[&str], Answer)] = &[
        // A push creates the list and answers its length; the tail push keeps the order given
        // and the head push reverses it, as the engine inserts "one after the other".
        (&["RPUSH", "l", "a", "b", "c"], Answer::Integer(3)),
        (&["LPUSH", "l", "z", "y"], Answer::Integer(5)),
        (&["LRANGE", "l", "0", "-1"], Answer::Bulks(&["y", "z", "a", "b", "c"])),
        (&["LLEN", "l"], Answer::Integer(5)),
        (&["TYPE", "l"], Answer::Status("list")),
        // The conditional pushes, in both the states their condition is about.
        (&["LPUSHX", "l", "x"], Answer::Integer(6)),
        (&["RPUSHX", "absent", "a"], Answer::Integer(0)),
        (&["EXISTS", "absent"], Answer::Integer(0)),
        (&["LPOP", "l"], Answer::Bulk("x")),
        // The two ends, one element at a time and several at once.
        (&["LPOP", "l"], Answer::Bulk("y")),
        (&["RPOP", "l"], Answer::Bulk("c")),
        (&["LRANGE", "l", "0", "-1"], Answer::Bulks(&["z", "a", "b"])),
        (&["RPOP", "l", "2"], Answer::Bulks(&["b", "a"])),
        (&["LPUSH", "l", "a", "b"], Answer::Integer(3)),
        (&["LRANGE", "l", "0", "-1"], Answer::Bulks(&["b", "a", "z"])),
        // Offsets: from the start, from the end, and spans that reach past either.
        (&["LRANGE", "l", "1", "1"], Answer::Bulks(&["a"])),
        (&["LRANGE", "l", "-2", "-1"], Answer::Bulks(&["a", "z"])),
        (&["LRANGE", "l", "-100", "100"], Answer::Bulks(&["b", "a", "z"])),
        (&["LRANGE", "l", "2", "1"], Answer::Bulks(&[])),
        (&["LRANGE", "absent", "0", "-1"], Answer::Bulks(&[])),
        (&["LINDEX", "l", "0"], Answer::Bulk("b")),
        (&["LINDEX", "l", "-1"], Answer::Bulk("z")),
        (&["LINDEX", "l", "9"], Answer::Nil),
        (&["LINDEX", "absent", "0"], Answer::Nil),
        // A write at one offset, and the engine's two refusals of one.
        (&["LSET", "l", "1", "A"], Answer::Status("OK")),
        (&["LINDEX", "l", "1"], Answer::Bulk("A")),
        (&["LSET", "l", "9", "A"], Answer::Error("ERR index out of range")),
        (&["LSET", "absent", "0", "A"], Answer::Error("ERR no such key")),
        // An insertion next to a pivot, on either side of it, and the two answers for a pivot
        // or a key that is not there.
        (&["LINSERT", "l", "BEFORE", "A", "before-A"], Answer::Integer(4)),
        (&["LINSERT", "l", "AFTER", "A", "after-A"], Answer::Integer(5)),
        (
            &["LRANGE", "l", "0", "-1"],
            Answer::Bulks(&["b", "before-A", "A", "after-A", "z"]),
        ),
        (&["LINSERT", "l", "BEFORE", "missing", "x"], Answer::Integer(-1)),
        (&["LINSERT", "absent", "BEFORE", "a", "x"], Answer::Integer(0)),
        // A removal by value, in each of the three directions its count names.
        (&["RPUSH", "r", "a", "b", "a", "c", "a"], Answer::Integer(5)),
        (&["LREM", "r", "1", "a"], Answer::Integer(1)),
        (&["LRANGE", "r", "0", "-1"], Answer::Bulks(&["b", "a", "c", "a"])),
        (&["LREM", "r", "-1", "a"], Answer::Integer(1)),
        (&["LRANGE", "r", "0", "-1"], Answer::Bulks(&["b", "a", "c"])),
        (&["LREM", "r", "0", "a"], Answer::Integer(1)),
        (&["LRANGE", "r", "0", "-1"], Answer::Bulks(&["b", "c"])),
        (&["LREM", "r", "0", "never-pushed"], Answer::Integer(0)),
        // A trim keeps the span it names, and one that keeps nothing takes the key with it.
        (&["LTRIM", "r", "0", "0"], Answer::Status("OK")),
        (&["LRANGE", "r", "0", "-1"], Answer::Bulks(&["b"])),
        (&["LTRIM", "r", "5", "9"], Answer::Status("OK")),
        (&["EXISTS", "r"], Answer::Integer(0)),
        (&["TYPE", "r"], Answer::Status("none")),
        (&["LLEN", "r"], Answer::Integer(0)),
        // The last element popped takes the key with it, as the engine's does.
        (&["RPUSH", "one", "only"], Answer::Integer(1)),
        (&["LPOP", "one"], Answer::Bulk("only")),
        (&["EXISTS", "one"], Answer::Integer(0)),
        (&["LPOP", "one"], Answer::Nil),
        (&["LPOP", "one", "2"], Answer::Nil),
        (
            &["LPOP", "l", "-1"],
            Answer::Error("ERR value is out of range, must be positive"),
        ),
    ];
    exchange(case, &mut session, rows).await;
}

/// RULE: a key may hold a SET, whose members it holds once however often they are added — so
/// an add answers how many members were NEW, the counting commands answer the distinct
/// members, the membership commands answer per member named, the algebra commands read every
/// key they name as a set, and a set left with no member at all is a key the cluster no longer
/// holds.
///
/// The rows span what the rule generalises over: whether a member is new, how many members are
/// named (including the same one twice), whether the key is there, and which of the three
/// algebra commands combines the operands.
#[tokio::test]
async fn a_set_holds_each_member_once_and_combines_with_other_sets() {
    let case = "set commands";
    let (_router, _engine, mut session) = session_on("sets", case).await;
    let rows: &[(&[&str], Answer)] = &[
        // A member named twice in one command counts once.
        (&["SADD", "s", "a", "b", "a"], Answer::Integer(2)),
        (&["SCARD", "s"], Answer::Integer(2)),
        (&["TYPE", "s"], Answer::Status("set")),
        (&["SADD", "s", "b", "c"], Answer::Integer(1)),
        (&["SCARD", "s"], Answer::Integer(3)),
        (&["SISMEMBER", "s", "a"], Answer::Integer(1)),
        (&["SISMEMBER", "s", "never-added"], Answer::Integer(0)),
        (&["SISMEMBER", "absent", "a"], Answer::Integer(0)),
        (&["SCARD", "absent"], Answer::Integer(0)),
        (
            &["SMISMEMBER", "s", "a", "never-added", "a"],
            Answer::Integers(&[1, 0, 1]),
        ),
        (&["SMEMBERS", "s"], Answer::Bulks(&["a", "b", "c"])),
        (&["SMEMBERS", "absent"], Answer::Bulks(&[])),
        // A removal answers how many of the members it named were there.
        (&["SREM", "s", "c", "never-added"], Answer::Integer(1)),
        (&["SCARD", "s"], Answer::Integer(2)),
        (&["SREM", "absent", "a"], Answer::Integer(0)),
        // The algebra, over a set that overlaps, one that does not, and a key that holds
        // nothing at all. Every key carries one hash tag, because a cluster serves a
        // multi-key command only within one slot
        // ([`multi_key_commands_are_served_only_within_one_hash_slot`]).
        (&["SADD", "{alg}t", "b", "d"], Answer::Integer(2)),
        (&["SADD", "{alg}s", "a", "b"], Answer::Integer(2)),
        (&["SINTER", "{alg}s", "{alg}t"], Answer::Bulks(&["b"])),
        (&["SUNION", "{alg}s", "{alg}t"], Answer::Bulks(&["a", "b", "d"])),
        (&["SDIFF", "{alg}s", "{alg}t"], Answer::Bulks(&["a"])),
        (&["SDIFF", "{alg}t", "{alg}s"], Answer::Bulks(&["d"])),
        (&["SINTER", "{alg}s", "{alg}absent"], Answer::Bulks(&[])),
        (&["SUNION", "{alg}s", "{alg}absent"], Answer::Bulks(&["a", "b"])),
        (&["SINTER", "{alg}s"], Answer::Bulks(&["a", "b"])),
        // The last member taken away takes the key with it.
        (&["SADD", "last", "only"], Answer::Integer(1)),
        (&["SREM", "last", "only"], Answer::Integer(1)),
        (&["EXISTS", "last"], Answer::Integer(0)),
        (&["TYPE", "last"], Answer::Status("none")),
        (&["SPOP", "absent"], Answer::Nil),
        // A pop takes members off and shortens the set by what it took.
        (&["SADD", "p", "a", "b", "c"], Answer::Integer(3)),
        (&["SPOP", "p", "2"], Answer::Bulks(&["a", "b"])),
        (&["SCARD", "p"], Answer::Integer(1)),
        (&["SRANDMEMBER", "p"], Answer::Bulk("c")),
        (&["SRANDMEMBER", "p", "2"], Answer::Bulks(&["c"])),
        (&["SRANDMEMBER", "p", "-3"], Answer::Bulks(&["c", "c", "c"])),
        (&["SRANDMEMBER", "absent"], Answer::Nil),
        (&["SPOP", "p"], Answer::Bulk("c")),
        (&["EXISTS", "p"], Answer::Integer(0)),
    ];
    exchange(case, &mut session, rows).await;
}

/// RULE: a key may hold a STREAM, an append-only log of entries each under an id that is
/// always past the last id the stream handed out — an `XADD` answers the id the entry was
/// given, a range read answers each entry as its id followed by its flat field / value list,
/// and an id that is not past the last one is the engine's own refusal.
///
/// The rows span what the rule generalises over: whether the id is written in full, has its
/// sequence number generated or is taken off the clock, which bounds a range names (the whole
/// stream, an id, an exclusive id, a count), and whether the entries asked for are there.
#[tokio::test]
async fn a_stream_appends_entries_under_ever_growing_ids() {
    let case = "stream commands";
    let (_router, _engine, mut session) = session_on("streams", case).await;
    let rows: &[(&[&str], Answer)] = &[
        // An id written in full is the id the entry gets.
        (&["XADD", "x", "1-1", "field", "value"], Answer::Bulk("1-1")),
        (&["XLEN", "x"], Answer::Integer(1)),
        (&["TYPE", "x"], Answer::Status("stream")),
        (
            &["XRANGE", "x", "-", "+"],
            Answer::Entries(&[("1-1", &["field", "value"])]),
        ),
        // A sequence number the client leaves out is the engine's: the next one of that
        // millisecond.
        (&["XADD", "x", "1-*", "f2", "v2"], Answer::Bulk("1-2")),
        (&["XADD", "x", "2-0", "f3", "v3", "f4", "v4"], Answer::Bulk("2-0")),
        (&["XLEN", "x"], Answer::Integer(3)),
        (
            &["XRANGE", "x", "-", "+"],
            Answer::Entries(&[
                ("1-1", &["field", "value"]),
                ("1-2", &["f2", "v2"]),
                ("2-0", &["f3", "v3", "f4", "v4"]),
            ]),
        ),
        // An id without a sequence number covers the whole millisecond on either bound.
        (
            &["XRANGE", "x", "1", "1"],
            Answer::Entries(&[("1-1", &["field", "value"]), ("1-2", &["f2", "v2"])]),
        ),
        (
            &["XRANGE", "x", "1-2", "+"],
            Answer::Entries(&[("1-2", &["f2", "v2"]), ("2-0", &["f3", "v3", "f4", "v4"])]),
        ),
        // An exclusive bound starts past the id it names.
        (
            &["XRANGE", "x", "(1-2", "+"],
            Answer::Entries(&[("2-0", &["f3", "v3", "f4", "v4"])]),
        ),
        (
            &["XRANGE", "x", "-", "+", "COUNT", "1"],
            Answer::Entries(&[("1-1", &["field", "value"])]),
        ),
        (
            &["XREVRANGE", "x", "+", "-", "COUNT", "1"],
            Answer::Entries(&[("2-0", &["f3", "v3", "f4", "v4"])]),
        ),
        (&["XRANGE", "x", "9", "+"], Answer::Entries(&[])),
        (&["XRANGE", "absent", "-", "+"], Answer::Entries(&[])),
        (&["XLEN", "absent"], Answer::Integer(0)),
        // An id that is not past the last one handed out, and the id no entry may carry.
        (
            &["XADD", "x", "1-1", "f", "v"],
            Answer::Error(
                "ERR The ID specified in XADD is equal or smaller than the target stream top \
                 item",
            ),
        ),
        (
            &["XADD", "fresh", "0-0", "f", "v"],
            Answer::Error("ERR The ID specified in XADD must be greater than 0-0"),
        ),
        (&["EXISTS", "fresh"], Answer::Integer(0)),
        (
            &["XADD", "x", "not-an-id", "f", "v"],
            Answer::Error("ERR Invalid stream ID specified as stream command argument"),
        ),
        // `NOMKSTREAM` writes only where the key already holds a stream.
        (&["XADD", "absent", "NOMKSTREAM", "1-1", "f", "v"], Answer::Nil),
        (&["EXISTS", "absent"], Answer::Integer(0)),
        // A deletion answers how many of the ids it named were there, and the ids it took away
        // are not handed out again.
        (&["XDEL", "x", "1-1", "9-9"], Answer::Integer(1)),
        (&["XLEN", "x"], Answer::Integer(2)),
        (
            &["XADD", "x", "1-1", "f", "v"],
            Answer::Error(
                "ERR The ID specified in XADD is equal or smaller than the target stream top \
                 item",
            ),
        ),
        // A trim takes the oldest entries off and answers how many came off.
        (&["XTRIM", "x", "MAXLEN", "1"], Answer::Integer(1)),
        (
            &["XRANGE", "x", "-", "+"],
            Answer::Entries(&[("2-0", &["f3", "v3", "f4", "v4"])]),
        ),
        (&["XTRIM", "x", "MAXLEN", "~", "5"], Answer::Integer(0)),
        (&["XTRIM", "x", "MINID", "3"], Answer::Integer(1)),
        (&["XLEN", "x"], Answer::Integer(0)),
        (&["XTRIM", "absent", "MAXLEN", "1"], Answer::Integer(0)),
        // An `XADD` that trims applies the trim after the entry it appended.
        (&["XADD", "t", "1-1", "f", "v"], Answer::Bulk("1-1")),
        (&["XADD", "t", "MAXLEN", "1", "2-1", "f", "v"], Answer::Bulk("2-1")),
        (&["XLEN", "t"], Answer::Integer(1)),
        (
            &["XRANGE", "t", "-", "+"],
            Answer::Entries(&[("2-1", &["f", "v"])]),
        ),
    ];
    exchange(case, &mut session, rows).await;

    // An id the ENGINE takes (`*`) is the clock's, so the case asserts the rule rather than a
    // value: it is a `<ms>-<seq>` id, and every later one is greater.
    let generated = |answered: &Resp, step: &str| -> (u64, u64) {
        let Resp::Bulk(text) = answered else {
            panic!("case {case:?}: {step}: XADD must answer the id it assigned, got {answered:?}")
        };
        let (milliseconds, sequence) = text.split_once('-').unwrap_or_else(|| {
            panic!("case {case:?}: {step}: an assigned id must read <ms>-<seq>, got {text:?}")
        });
        let read = |part: &str| -> u64 {
            part.parse::<u64>().unwrap_or_else(|_| {
                panic!("case {case:?}: {step}: both halves of an id must be numbers, got {text:?}")
            })
        };
        (read(milliseconds), read(sequence))
    };
    let first = command(case, &mut session, &["XADD", "g", "*", "f", "v"]).await;
    let first = generated(&first, "the first generated id");
    assert!(
        first.0 > 0,
        "case {case:?}: a generated id must carry the millisecond it was taken at, got {first:?}"
    );
    let second = command(case, &mut session, &["XADD", "g", "*", "f", "v"]).await;
    let second = generated(&second, "the second generated id");
    assert!(
        second > first,
        "case {case:?}: every id a stream hands out must be greater than the last, got \
         {second:?} after {first:?}"
    );
    assert_eq!(
        command(case, &mut session, &["XLEN", "g"]).await,
        Resp::Integer(2),
        "case {case:?}: both entries must be in the stream the generated ids were added to"
    );
}

/// RULE: a key may hold a SORTED SET, which gives each member a SCORE and is read in score
/// order with ties broken by the member itself — an add answers how many members were new, an
/// increment answers the score afterwards, a rank range takes offsets that may count from
/// either end, and a score range takes bounds that may be exclusive or infinite.
///
/// The rows span what the rule generalises over: whether a member is new, whether its score
/// moves up or down, whether a range is over ranks or scores, whether a bound is inclusive,
/// exclusive or infinite, and which direction the read goes in.
#[tokio::test]
async fn a_sorted_set_orders_its_members_by_score() {
    let case = "sorted set commands";
    let (_router, _engine, mut session) = session_on("sorted-sets", case).await;
    let rows: &[(&[&str], Answer)] = &[
        (&["ZADD", "z", "2", "b", "1", "a"], Answer::Integer(2)),
        (&["TYPE", "z"], Answer::Status("zset")),
        (&["ZCARD", "z"], Answer::Integer(2)),
        // The set is READ in score order, whatever order the members were written in.
        (&["ZRANGE", "z", "0", "-1"], Answer::Bulks(&["a", "b"])),
        (
            &["ZRANGE", "z", "0", "-1", "WITHSCORES"],
            Answer::Bulks(&["a", "1", "b", "2"]),
        ),
        (&["ZSCORE", "z", "a"], Answer::Bulk("1")),
        (&["ZSCORE", "z", "never-added"], Answer::Nil),
        (&["ZSCORE", "absent", "a"], Answer::Nil),
        (
            &["ZMSCORE", "z", "a", "never-added"],
            Answer::Held(&[Some("1"), None]),
        ),
        // A member written again carries its new score and is not counted as added.
        (&["ZADD", "z", "5", "a"], Answer::Integer(0)),
        (&["ZADD", "z", "CH", "6", "a"], Answer::Integer(1)),
        (&["ZSCORE", "z", "a"], Answer::Bulk("6")),
        (
            &["ZRANGE", "z", "0", "-1", "WITHSCORES"],
            Answer::Bulks(&["b", "2", "a", "6"]),
        ),
        // An increment answers the score afterwards, and a member the set does not carry
        // starts at zero.
        (&["ZINCRBY", "z", "1.5", "a"], Answer::Bulk("7.5")),
        (&["ZINCRBY", "z", "-2", "a"], Answer::Bulk("5.5")),
        (&["ZINCRBY", "z", "3", "fresh"], Answer::Bulk("3")),
        (&["ZREM", "z", "fresh", "never-added"], Answer::Integer(1)),
        // The conditional writes, each in the state its condition is about.
        (&["ZADD", "z", "NX", "9", "a"], Answer::Integer(0)),
        (&["ZSCORE", "z", "a"], Answer::Bulk("5.5")),
        (&["ZADD", "z", "XX", "9", "never-added"], Answer::Integer(0)),
        (&["ZSCORE", "z", "never-added"], Answer::Nil),
        (&["ZADD", "z", "GT", "CH", "1", "a"], Answer::Integer(0)),
        (&["ZSCORE", "z", "a"], Answer::Bulk("5.5")),
        (&["ZADD", "z", "GT", "CH", "9", "a"], Answer::Integer(1)),
        (&["ZADD", "z", "LT", "CH", "4", "a"], Answer::Integer(1)),
        (&["ZSCORE", "z", "a"], Answer::Bulk("4")),
        (&["ZADD", "z", "INCR", "1", "a"], Answer::Bulk("5")),
        (&["ZADD", "z", "NX", "INCR", "1", "a"], Answer::Nil),
        (
            &["ZADD", "z", "NX", "XX", "1", "a"],
            Answer::Error("ERR XX and NX options at the same time are not compatible"),
        ),
        (
            &["ZADD", "z", "GT", "LT", "1", "a"],
            Answer::Error(
                "ERR GT, LT, and/or NX options at the same time are not compatible",
            ),
        ),
        (
            &["ZADD", "z", "not-a-score", "a"],
            Answer::Error("ERR value is not a valid float"),
        ),
        // Ranks, from either end, and the null reply for a member that is not there.
        (&["ZRANK", "z", "b"], Answer::Integer(0)),
        (&["ZRANK", "z", "a"], Answer::Integer(1)),
        (&["ZREVRANK", "z", "b"], Answer::Integer(1)),
        (&["ZRANK", "z", "never-added"], Answer::Nil),
        // Rank ranges, including offsets that count from the end and spans past either end.
        (&["ZRANGE", "z", "-1", "-1"], Answer::Bulks(&["a"])),
        (&["ZRANGE", "z", "-100", "100"], Answer::Bulks(&["b", "a"])),
        (&["ZRANGE", "z", "2", "1"], Answer::Bulks(&[])),
        (&["ZRANGE", "absent", "0", "-1"], Answer::Bulks(&[])),
        (&["ZREVRANGE", "z", "0", "-1"], Answer::Bulks(&["a", "b"])),
        // Score ranges: inclusive, exclusive and infinite bounds.
        (&["ZADD", "z", "3", "c"], Answer::Integer(1)),
        (
            &["ZRANGEBYSCORE", "z", "-inf", "+inf"],
            Answer::Bulks(&["b", "c", "a"]),
        ),
        (&["ZRANGEBYSCORE", "z", "2", "3"], Answer::Bulks(&["b", "c"])),
        (&["ZRANGEBYSCORE", "z", "(2", "3"], Answer::Bulks(&["c"])),
        (&["ZRANGEBYSCORE", "z", "(2", "(3"], Answer::Bulks(&[])),
        (
            &["ZRANGEBYSCORE", "z", "-inf", "+inf", "LIMIT", "1", "1"],
            Answer::Bulks(&["c"]),
        ),
        (
            &["ZREVRANGEBYSCORE", "z", "+inf", "-inf"],
            Answer::Bulks(&["a", "c", "b"]),
        ),
        (&["ZCOUNT", "z", "-inf", "+inf"], Answer::Integer(3)),
        (&["ZCOUNT", "z", "(2", "+inf"], Answer::Integer(2)),
        (&["ZCOUNT", "absent", "-inf", "+inf"], Answer::Integer(0)),
        (
            &["ZCOUNT", "z", "low", "high"],
            Answer::Error("ERR min or max is not a float"),
        ),
        // The range removals, by rank and by score, and the key going with the last member.
        (&["ZREMRANGEBYSCORE", "z", "(2", "3"], Answer::Integer(1)),
        (&["ZRANGE", "z", "0", "-1"], Answer::Bulks(&["b", "a"])),
        (&["ZREMRANGEBYRANK", "z", "0", "0"], Answer::Integer(1)),
        (&["ZRANGE", "z", "0", "-1"], Answer::Bulks(&["a"])),
        (&["ZREM", "z", "a"], Answer::Integer(1)),
        (&["EXISTS", "z"], Answer::Integer(0)),
        (&["TYPE", "z"], Answer::Status("none")),
        (&["ZCARD", "z"], Answer::Integer(0)),
    ];
    exchange(case, &mut session, rows).await;
}

/// RULE: a MemoryDB cluster divides its keyspace into the protocol's hash slots, so a command
/// that names more than one key is served only where every one of those keys hashes to the SAME
/// slot — which is what a hash tag `{…}` in a key name is for — and one whose keys straddle the
/// slots is refused with the engine's own cross-slot error and writes nothing.
///
/// The rows span what the rule generalises over: how many keys the command names, whether they
/// share a hash tag, whether the command reads or writes, and whether it names one key at all.
#[tokio::test]
async fn multi_key_commands_are_served_only_within_one_hash_slot() {
    let case = "hash slots over a multi-key command";
    let (_router, _engine, mut session) = session_on("hash-slots", case).await;
    let rows: &[(&[&str], Answer)] = &[
        // Keys under one hash tag land in one slot, which is what `CLUSTER KEYSLOT` reports
        // and what makes the multi-key commands below servable.
        (&["MSET", "{one}a", "1", "{one}b", "2"], Answer::Status("OK")),
        (
            &["MGET", "{one}a", "{one}b"],
            Answer::Held(&[Some("1"), Some("2")]),
        ),
        (&["EXISTS", "{one}a", "{one}b"], Answer::Integer(2)),
        // Keys of different slots: every multi-key form is refused, read and write alike.
        (
            &["MGET", "first-key", "second-key"],
            Answer::Error(CROSS_SLOT),
        ),
        (
            &["MSET", "first-key", "1", "second-key", "2"],
            Answer::Error(CROSS_SLOT),
        ),
        (
            &["EXISTS", "first-key", "second-key"],
            Answer::Error(CROSS_SLOT),
        ),
        (&["DEL", "first-key", "second-key"], Answer::Error(CROSS_SLOT)),
        (
            &["SINTER", "first-key", "second-key"],
            Answer::Error(CROSS_SLOT),
        ),
        // Nothing the refused writes named was written.
        (&["EXISTS", "first-key"], Answer::Integer(0)),
        (&["EXISTS", "second-key"], Answer::Integer(0)),
        // A command that names ONE key is never refused, whatever slot that key is in, and
        // neither is one that names no key at all.
        (&["SET", "first-key", "1"], Answer::Status("OK")),
        (&["GET", "first-key"], Answer::Bulk("1")),
        (&["MGET", "second-key"], Answer::Held(&[None])),
        (&["PING"], Answer::Status("PONG")),
        // The same key named twice is one slot, so it is served.
        (&["EXISTS", "first-key", "first-key"], Answer::Integer(2)),
        (&["DEL", "{one}a", "{one}b"], Answer::Integer(2)),
    ];
    exchange(case, &mut session, rows).await;

    // The slot a key lands in is its hash tag's, which is what puts the keys of a multi-key
    // command together: the cluster reports the slot itself, so the rule is read off the
    // cluster rather than recomputed here.
    let slot_of = |answered: &Resp, key: &str| -> i64 {
        match answered {
            Resp::Integer(slot) => *slot,
            other => panic!("case {case:?}: CLUSTER KEYSLOT {key} must answer a slot, got {other:?}"),
        }
    };
    let tagged = command(case, &mut session, &["CLUSTER", "KEYSLOT", "{one}a"]).await;
    let tagged = slot_of(&tagged, "{one}a");
    let also_tagged = command(case, &mut session, &["CLUSTER", "KEYSLOT", "{one}b"]).await;
    let also_tagged = slot_of(&also_tagged, "{one}b");
    assert_eq!(
        tagged, also_tagged,
        "case {case:?}: two keys under one hash tag must land in one slot"
    );
    let untagged = command(case, &mut session, &["CLUSTER", "KEYSLOT", "second-key"]).await;
    let untagged = slot_of(&untagged, "second-key");
    assert_ne!(
        untagged, tagged,
        "case {case:?}: the keys the cross-slot rows use must really be in different slots"
    );
}

/// RULE: what one request can make the cluster HOLD is bounded — a container value is
/// accounted by what it costs to hold rather than by the payload alone, so a key grown one
/// empty element at a time is refused at the same ceiling a long value is; a count that asks
/// for repeated members past what one reply may carry is refused rather than served; and a
/// transaction block whose replies would carry more than that is refused rather than built.
///
/// The rows span what the rule generalises over: which container type grows, whether the
/// elements carry any payload at all, and whether the size comes from the stored value, from a
/// count the request chose or from the number of commands a block queued.
#[tokio::test]
async fn what_one_request_can_make_the_cluster_hold_is_bounded() {
    let case = "the bounds on one request";
    let (_router, _engine, mut session) = session_on("bounds", case).await;

    // A container of very many EMPTY elements: the payload is nothing and the write is still
    // refused, because holding an element costs something whatever it carries.
    let mut many: Vec<&str> = vec!["RPUSH", "wide"];
    many.extend(std::iter::repeat_n("", 40_000));
    let answered = command(case, &mut session, &many).await;
    assert!(
        matches!(&answered, Resp::Error(message) if message.starts_with("ERR string exceeds")),
        "case {case:?}: a list of 40000 empty elements must be refused as past what one value \
         may hold, got {answered:?}"
    );
    assert_eq!(
        command(case, &mut session, &["EXISTS", "wide"]).await,
        Resp::Integer(0),
        "case {case:?}: a refused push must leave no key behind"
    );
    let mut some: Vec<&str> = vec!["SADD", "narrow"];
    some.extend(std::iter::repeat_n("", 1));
    assert_eq!(
        command(case, &mut session, &some).await,
        Resp::Integer(1),
        "case {case:?}: a member that carries no bytes is still a member"
    );

    // A COUNT that repeats members: `SRANDMEMBER` with a negative count answers that many
    // members, so a count past what one reply may carry is refused.
    assert_eq!(
        command(case, &mut session, &["SADD", "members", "a", "b"]).await,
        Resp::Integer(2),
        "case {case:?}: the set the counts below are read over must be stored"
    );
    let answered = command(case, &mut session, &["SRANDMEMBER", "members", "-9000000"]).await;
    assert!(
        matches!(&answered, Resp::Error(message) if message.starts_with(REPLY_TOO_LARGE)),
        "case {case:?}: a repeat count past what one reply may carry must be refused, got \
         {answered:?}"
    );
    // A count the set itself bounds is served: a positive count answers distinct members.
    assert_eq!(
        command(case, &mut session, &["SRANDMEMBER", "members", "9000000"]).await,
        Resp::Array(vec![
            Resp::Bulk("a".to_string()),
            Resp::Bulk("b".to_string())
        ]),
        "case {case:?}: a positive count is bounded by the set, so it is served"
    );
    assert_eq!(
        command(case, &mut session, &["SRANDMEMBER", "members", "-3"]).await,
        Resp::Array(vec![
            Resp::Bulk("a".to_string()),
            Resp::Bulk("b".to_string()),
            Resp::Bulk("a".to_string())
        ]),
        "case {case:?}: a small repeat count must still be served, repeating members"
    );

    // A BLOCK's replies: each queued command's answer is bounded on its own, so the block
    // bounds their total — one short request cannot queue a block whose answer is unbounded.
    let value = "v".repeat(900_000);
    assert_eq!(
        command(case, &mut session, &["SET", "big", &value]).await,
        Resp::Status("OK".to_string()),
        "case {case:?}: the value the block below reads must be stored"
    );
    assert_eq!(
        command(case, &mut session, &["MULTI"]).await,
        Resp::Status("OK".to_string()),
        "case {case:?}: the block must open"
    );
    for _ in 0..20 {
        assert_eq!(
            command(case, &mut session, &["GET", "big"]).await,
            Resp::Status("QUEUED".to_string()),
            "case {case:?}: every command of the block must queue"
        );
    }
    let answered = command(case, &mut session, &["EXEC"]).await;
    assert!(
        matches!(&answered, Resp::Error(message) if message.starts_with(REPLY_TOO_LARGE)),
        "case {case:?}: a block whose replies would carry more than one reply may must be \
         refused rather than built, got {answered:?}"
    );
    // The connection is still serving, and a block whose replies fit is still served.
    let rows: &[(&[&str], Answer)] = &[
        (&["MULTI"], Answer::Status("OK")),
        (&["STRLEN", "big"], Answer::Status("QUEUED")),
        (&["EXEC"], Answer::Integers(&[900_000])),
        (&["PING"], Answer::Status("PONG")),
    ];
    exchange(case, &mut session, rows).await;
}

/// One key of the type table: a key holding one data type, the command that writes it, and a
/// command of ANOTHER family that must be refused on it.
struct Typed {
    /// The name `TYPE` must answer for this key.
    type_name: &'static str,
    /// The key this row writes.
    key: &'static str,
    /// The command that puts a value of this type under the key.
    write: &'static [&'static str],
    /// Commands of other families, each of which must be refused on this key.
    refused: &'static [&'static [&'static str]],
}

/// Every data type this plane serves, each with the family commands the OTHER types' keys must
/// refuse — the rule's rows: one per type, and per type one refused command of each other
/// family, read or write.
const TYPES: &[Typed] = &[
    Typed {
        type_name: "string",
        key: "{types}k-string",
        write: &["SET", "{types}k-string", "held"],
        refused: &[
            &["LLEN", "{types}k-string"],
            &["RPUSH", "{types}k-string", "a"],
            &["SCARD", "{types}k-string"],
            &["SADD", "{types}k-string", "a"],
            &["ZADD", "{types}k-string", "1", "a"],
            &["XLEN", "{types}k-string"],
            &["XADD", "{types}k-string", "1-1", "f", "v"],
            &["HLEN", "{types}k-string"],
        ],
    },
    Typed {
        type_name: "hash",
        key: "{types}k-hash",
        write: &["HSET", "{types}k-hash", "f", "v"],
        refused: &[
            &["LRANGE", "{types}k-hash", "0", "-1"],
            &["LPOP", "{types}k-hash"],
            &["SMEMBERS", "{types}k-hash"],
            &["SREM", "{types}k-hash", "a"],
            &["XRANGE", "{types}k-hash", "-", "+"],
            &["GET", "{types}k-hash"],
        ],
    },
    Typed {
        type_name: "list",
        key: "{types}k-list",
        write: &["RPUSH", "{types}k-list", "a"],
        refused: &[
            &["SCARD", "{types}k-list"],
            &["SADD", "{types}k-list", "a"],
            &["ZRANGE", "{types}k-list", "0", "-1"],
            &["XLEN", "{types}k-list"],
            &["HGETALL", "{types}k-list"],
            &["GET", "{types}k-list"],
            &["INCR", "{types}k-list"],
        ],
    },
    Typed {
        type_name: "set",
        key: "{types}k-set",
        write: &["SADD", "{types}k-set", "a"],
        refused: &[
            &["LLEN", "{types}k-set"],
            &["LPUSH", "{types}k-set", "a"],
            &["XLEN", "{types}k-set"],
            &["HLEN", "{types}k-set"],
            &["STRLEN", "{types}k-set"],
            &["ZCARD", "{types}k-set"],
            &["SINTER", "{types}k-set", "{types}k-list"],
        ],
    },
    Typed {
        type_name: "zset",
        key: "{types}k-zset",
        write: &["ZADD", "{types}k-zset", "1", "a"],
        refused: &[
            &["LLEN", "{types}k-zset"],
            &["SCARD", "{types}k-zset"],
            &["SADD", "{types}k-zset", "a"],
            &["XLEN", "{types}k-zset"],
            &["HLEN", "{types}k-zset"],
            &["GET", "{types}k-zset"],
        ],
    },
    Typed {
        type_name: "stream",
        key: "{types}k-stream",
        write: &["XADD", "{types}k-stream", "1-1", "f", "v"],
        refused: &[
            &["LLEN", "{types}k-stream"],
            &["SCARD", "{types}k-stream"],
            &["HLEN", "{types}k-stream"],
            &["GET", "{types}k-stream"],
            &["ZSCORE", "{types}k-stream", "a"],
            &["RPOP", "{types}k-stream"],
        ],
    },
];

/// RULE: every key holds a value of ONE data type, which `TYPE` reports by that type's own
/// name; a command defined on one data type is refused on a key holding another with the
/// engine's fixed wrong-type text and writes nothing; and the commands that work on the KEY
/// rather than on its value serve a key of any type, so a multi-key `EXISTS` / `DEL` counts
/// exactly the keys that exist.
///
/// Every key of the table carries ONE hash tag, because a cluster serves a multi-key command
/// only where its keys hash to one slot
/// ([`multi_key_commands_are_served_only_within_one_hash_slot`]).
#[tokio::test]
async fn every_data_type_reports_itself_and_refuses_the_other_families() {
    let case = "data types across every family";
    let (_router, _engine, mut session) = session_on("types", case).await;

    for typed in TYPES {
        let answered = command(case, &mut session, typed.write).await;
        assert!(
            !matches!(answered, Resp::Error(_)),
            "case {case:?}: {:?} must write a {} value, got {answered:?}",
            typed.write,
            typed.type_name
        );
        assert_eq!(
            command(case, &mut session, &["TYPE", typed.key]).await,
            Resp::Status(typed.type_name.to_string()),
            "case {case:?}: TYPE of {:?} must answer {:?}",
            typed.key,
            typed.type_name
        );
    }
    for typed in TYPES {
        for refused in typed.refused {
            let answered = command(case, &mut session, refused).await;
            assert_eq!(
                answered,
                Resp::Error(WRONG_TYPE.to_string()),
                "case {case:?}: {refused:?} against a key holding a {} must be refused the \
                 wrong-type error, got {answered:?}",
                typed.type_name
            );
        }
        // Nothing the refusals touched was written: the key holds the type it held.
        assert_eq!(
            command(case, &mut session, &["TYPE", typed.key]).await,
            Resp::Status(typed.type_name.to_string()),
            "case {case:?}: a refused command must leave {:?} holding its own type",
            typed.key
        );
    }

    // The commands that work on the KEY count exactly the keys that exist, of whatever type.
    let keys: Vec<&str> = TYPES.iter().map(|typed| typed.key).collect();
    let mut existing = vec!["EXISTS"];
    existing.extend_from_slice(&keys);
    let counted = i64::try_from(keys.len()).expect("the table is small");
    assert_eq!(
        command(case, &mut session, &existing).await,
        Resp::Integer(counted),
        "case {case:?}: EXISTS must count every key written, of whatever type"
    );
    let mut with_absent = existing.clone();
    with_absent.push("{types}never-written");
    assert_eq!(
        command(case, &mut session, &with_absent).await,
        Resp::Integer(counted),
        "case {case:?}: EXISTS must count only the keys that exist"
    );
    let mut removal = vec!["DEL"];
    removal.extend_from_slice(&keys);
    removal.push("{types}never-written");
    assert_eq!(
        command(case, &mut session, &removal).await,
        Resp::Integer(counted),
        "case {case:?}: DEL must count exactly the keys it took away"
    );
    assert_eq!(
        command(case, &mut session, &existing).await,
        Resp::Integer(0),
        "case {case:?}: no key may be left after the removal of every one of them"
    );
}

/// RULE: a connection's `MULTI` opens a transaction block — every command sent inside it
/// answers `QUEUED` instead of running, and `EXEC` answers one element per queued command, in
/// the order they were queued, each being that command's own reply.
#[tokio::test]
async fn a_transaction_queues_its_commands_and_exec_runs_them_in_order() {
    let case = "transaction blocks";
    let (_router, _engine, mut session) = session_on("transactions", case).await;
    let rows: &[(&[&str], Answer)] = &[
        (&["SET", "c", "42"], Answer::Status("OK")),
        (&["MULTI"], Answer::Status("OK")),
        // Every family's commands queue alike, and none of them runs yet.
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (&["HSET", "h", "f", "v"], Answer::Status("QUEUED")),
        (&["RPUSH", "l", "a", "b"], Answer::Status("QUEUED")),
        (&["SADD", "s", "a"], Answer::Status("QUEUED")),
        (&["ZADD", "z", "1", "a"], Answer::Status("QUEUED")),
        (&["XADD", "x", "1-1", "f", "v"], Answer::Status("QUEUED")),
        (&["GET", "c"], Answer::Status("QUEUED")),
    ];
    exchange(case, &mut session, rows).await;
    // A block opened inside one is the engine's nesting error, and leaves the block open.
    assert_eq!(
        command(case, &mut session, &["MULTI"]).await,
        Resp::Error("ERR MULTI calls can not be nested".to_string()),
        "case {case:?}: a MULTI inside a block must be refused as nested"
    );
    // Nothing the block queued has run: the value is the one before it.
    let executed = command(case, &mut session, &["EXEC"]).await;
    assert_eq!(
        executed,
        Resp::Array(vec![
            Resp::Integer(43),
            Resp::Integer(1),
            Resp::Integer(2),
            Resp::Integer(1),
            Resp::Integer(1),
            Resp::Bulk("1-1".to_string()),
            Resp::Bulk("43".to_string()),
        ]),
        "case {case:?}: EXEC must answer one reply per queued command, in order, got \
         {executed:?}"
    );
    // What the block wrote is in the keyspace afterwards, and only once.
    let rows: &[(&[&str], Answer)] = &[
        (&["GET", "c"], Answer::Bulk("43")),
        (&["HGET", "h", "f"], Answer::Bulk("v")),
        (&["LRANGE", "l", "0", "-1"], Answer::Bulks(&["a", "b"])),
        (&["SCARD", "s"], Answer::Integer(1)),
        (&["ZSCORE", "z", "a"], Answer::Bulk("1")),
        (&["XLEN", "x"], Answer::Integer(1)),
        // The block is over, so a command after it runs at once again.
        (&["INCR", "c"], Answer::Integer(44)),
        (&["EXEC"], Answer::Error("ERR EXEC without MULTI")),
        (&["DISCARD"], Answer::Error("ERR DISCARD without MULTI")),
    ];
    exchange(case, &mut session, rows).await;
}

/// RULE: a block that is not run changes nothing — `DISCARD` throws away what it queued, and a
/// command REFUSED inside a block makes its `EXEC` abort rather than run a block the client's
/// commands are missing from.
#[tokio::test]
async fn a_block_that_is_not_run_changes_nothing() {
    let case = "transaction blocks that do not run";
    let (_router, _engine, mut session) = session_on("discarded", case).await;
    let rows: &[(&[&str], Answer)] = &[
        (&["SET", "c", "1"], Answer::Status("OK")),
        // A block thrown away runs nothing of what it queued.
        (&["MULTI"], Answer::Status("OK")),
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (&["SET", "written-by-a-discarded-block", "v"], Answer::Status("QUEUED")),
        (&["DISCARD"], Answer::Status("OK")),
        (&["GET", "c"], Answer::Bulk("1")),
        (&["EXISTS", "written-by-a-discarded-block"], Answer::Integer(0)),
        // A command the server does not have, and one given the wrong number of arguments,
        // are refused inside the block exactly as outside it — and each marks the block.
        (&["MULTI"], Answer::Status("OK")),
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (
            &["NOSUCHCOMMAND", "argument"],
            Answer::Error(
                "ERR unknown command 'NOSUCHCOMMAND', with args beginning with: 'argument' ",
            ),
        ),
        (
            &["EXEC"],
            Answer::Error("EXECABORT Transaction discarded because of previous errors."),
        ),
        (&["GET", "c"], Answer::Bulk("1")),
        (&["MULTI"], Answer::Status("OK")),
        (
            &["LLEN"],
            Answer::Error("ERR wrong number of arguments for 'llen' command"),
        ),
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (
            &["EXEC"],
            Answer::Error("EXECABORT Transaction discarded because of previous errors."),
        ),
        (&["GET", "c"], Answer::Bulk("1")),
        // An error the queued command itself answers is one element of the EXEC reply rather
        // than an abort: the command ran, and the ones beside it ran too.
        (&["MULTI"], Answer::Status("OK")),
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (&["LPUSH", "c", "a"], Answer::Status("QUEUED")),
        (&["INCR", "c"], Answer::Status("QUEUED")),
    ];
    exchange(case, &mut session, rows).await;
    let executed = command(case, &mut session, &["EXEC"]).await;
    assert_eq!(
        executed,
        Resp::Array(vec![
            Resp::Integer(2),
            Resp::Error(WRONG_TYPE.to_string()),
            Resp::Integer(3),
        ]),
        "case {case:?}: a queued command's own error must be one element of the EXEC reply, got \
         {executed:?}"
    );
    // An empty block runs nothing and answers an empty array, and RESET forgets a block
    // whatever it holds.
    let rows: &[(&[&str], Answer)] = &[
        (&["MULTI"], Answer::Status("OK")),
        (&["EXEC"], Answer::Bulks(&[])),
        (&["MULTI"], Answer::Status("OK")),
        (&["INCR", "c"], Answer::Status("QUEUED")),
        (&["RESET"], Answer::Status("RESET")),
        (&["EXEC"], Answer::Error("ERR EXEC without MULTI")),
        (&["GET", "c"], Answer::Bulk("3")),
    ];
    exchange(case, &mut session, rows).await;
}
