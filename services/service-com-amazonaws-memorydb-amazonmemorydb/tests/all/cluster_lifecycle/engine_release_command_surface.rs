// SPDX-License-Identifier: CC0-1.0

//! The command surface a served cluster answers with: the forms the engine RELEASE it runs
//! takes, and how its CONTAINER commands word the two refusals a subcommand can get.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * a cluster answers the command set of the engine release the control plane provisioned
//!   for it, so an argument form a LATER release added is refused by an earlier one with its
//!   own wrong-argument-count error — never as a command the server does not know, because
//!   the command itself is one that release has;
//! * a container command refuses a subcommand it does not have by quoting that ONE token as
//!   the client wrote it and pointing at the container's own `HELP`, while a subcommand it
//!   DOES have called with a number of arguments it does not take is the other class,
//!   naming `<container>|<subcommand>`;
//! * what a container's `HELP` advertises is what it answers, so no name it lists is refused
//!   as a subcommand the container does not have;
//! * `COMMAND LIST` reports the commands this server really serves, narrowed by the filter the
//!   request states rather than answered whole under a filter nothing applied.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this service
//! mounted on one shared engine, the cluster stood up over `awsJson1_1` exactly as a client
//! stands one up, and the RESP session opened on the address the control plane published.

use serde_json::json;

use super::{available_cluster, command, open_in_vpc, served_router, Resp};

/// The built-in ACL every account holds, whose `default` user a session may act as without a
/// credential — so the cases below need no `AUTH` of their own.
const OPEN_ACCESS: &str = "open-access";

/// One engine line to stand a cluster up on, and the command FORMS that line takes.
struct Release {
    case: &'static str,
    /// `Cluster$Engine`: which engine the control plane reports for the cluster.
    engine: &'static str,
    /// `Cluster$EngineVersion`: the line it runs.
    version: &'static str,
    /// Whether the cluster is served TLS-from-the-first-byte (`TLSEnabled`).
    tls: bool,
    /// Whether this release takes the rank commands' optional score argument, which the
    /// engine added in 7.2.0.
    takes_with_score: bool,
}

/// Every engine line this service publishes
/// (`service_com_amazonaws_memorydb_amazonmemorydb::state::ENGINE_VERSIONS`, the catalog
/// `DescribeEngineVersions` answers from), so the rows span BOTH published bounds — the
/// oldest line offered and the newest — and both sides of the release boundary the form under
/// test was added at, in both engine families. A line past either bound is not among them
/// because no cluster can run one: `CreateCluster` refuses a version the catalog does not
/// publish, which the crate's own engine-version suite pins.
const RELEASES: &[Release] = &[
    Release {
        case: "the oldest Redis OSS line this service offers, served in the clear",
        engine: "redis",
        version: "6.2",
        tls: false,
        takes_with_score: false,
    },
    Release {
        case: "a Redis OSS line below the release that added the form",
        engine: "redis",
        version: "7.0",
        tls: true,
        takes_with_score: false,
    },
    Release {
        case: "the newest Redis OSS line, one release below the form",
        engine: "redis",
        version: "7.1",
        tls: true,
        takes_with_score: false,
    },
    Release {
        case: "the Valkey line the form was added in",
        engine: "valkey",
        version: "7.2",
        tls: true,
        takes_with_score: true,
    },
    Release {
        case: "the newest Valkey line this service offers",
        engine: "valkey",
        version: "7.3",
        tls: true,
        takes_with_score: true,
    },
];

/// The commands whose optional score argument the rule is tested on: the one the recorded
/// case cited and its reverse-order twin, which it did not.
///
/// Source: the engine's own history for each — "Added the optional `WITHSCORE` argument" in
/// 7.2.0 — which is the one release boundary inside the range of lines this service offers.
const RANK_COMMANDS: &[&str] = &["ZRANK", "ZREVRANK"];

/// RULE: a cluster answers the command set of the engine release the control plane
/// provisioned for it — a form a LATER release added is more arguments than the command takes
/// there, so it is refused with that release's own wrong-argument-count error and NOT as a
/// command the server does not know, while the release that added the form answers it.
#[tokio::test]
async fn a_cluster_takes_the_command_forms_of_the_release_it_runs() {
    for (index, row) in RELEASES.iter().enumerate() {
        let Release {
            case,
            engine: cluster_engine,
            version,
            tls,
            takes_with_score,
        } = row;
        // A router and an engine per row, so one cluster's keyspace is never another's.
        let (router, engine) = served_router();
        let name = format!("release-{index}");
        let (address, port) = available_cluster(
            &router,
            &name,
            &[
                ("ACLName", json!(OPEN_ACCESS)),
                ("Engine", json!(cluster_engine)),
                ("EngineVersion", json!(version)),
                ("TLSEnabled", json!(tls)),
            ],
            case,
        )
        .await;
        let mut session = open_in_vpc(&engine, case, &address, port, *tls).await;

        // The sorted set the rank commands are read off: a member the release stored, so what
        // the forms below answer comes out of the cluster's own keyspace.
        assert_eq!(
            command(case, &mut session, &["ZADD", "{t}zset", "1", "a"]).await,
            Resp::Integer(1),
            "case {case:?}: ZADD on a missing key must create the sorted set and count the \
             member it added"
        );

        for sent_command in RANK_COMMANDS {
            let lowered = sent_command.to_ascii_lowercase();
            let arity_refusal =
                Resp::Error(format!("ERR wrong number of arguments for '{lowered}' command"));

            // The form EVERY published release has answers out of the keyspace, so the
            // command is one this cluster knows whichever release it runs.
            let answered = command(case, &mut session, &[sent_command, "{t}zset", "a"]).await;
            assert_eq!(
                answered,
                Resp::Integer(0),
                "case {case:?}: {sent_command} must answer the rank of the member the cluster \
                 holds, got {answered:?}"
            );

            // The form only 7.2 and later have.
            let with_score = command(
                case,
                &mut session,
                &[sent_command, "{t}zset", "a", "WITHSCORE"],
            )
            .await;
            let expected = match takes_with_score {
                true => Resp::Array(vec![Resp::Integer(0), Resp::Bulk("1".to_string())]),
                false => arity_refusal.clone(),
            };
            assert_eq!(
                with_score, expected,
                "case {case:?}: {sent_command} with the score argument must answer {expected:?} \
                 on engine version {version}, got {with_score:?}"
            );

            // An extra token that is NOT that form: a release that has the form reads it as a
            // syntax error, and one that does not still counts the arguments.
            let bogus =
                command(case, &mut session, &[sent_command, "{t}zset", "a", "BOGUS"]).await;
            let expected = match takes_with_score {
                true => Resp::Error("ERR syntax error".to_string()),
                false => arity_refusal.clone(),
            };
            assert_eq!(
                bogus, expected,
                "case {case:?}: {sent_command} with a token the release does not take must \
                 answer {expected:?}, got {bogus:?}"
            );

            // Whatever the refusal, the command is never reported unknown: that would tell a
            // client the engine is a different one than the control plane reports.
            for refused in [&with_score, &bogus] {
                if let Resp::Error(message) = refused {
                    assert!(
                        !message.contains("unknown command"),
                        "case {case:?}: {sent_command} is a command engine version {version} \
                         has, so no form of it may be refused as unknown, got {refused:?}"
                    );
                }
            }
        }

        // Nothing the refusals touched: the sorted set is as the session left it.
        assert_eq!(
            command(case, &mut session, &["ZCARD", "{t}zset"]).await,
            Resp::Integer(1),
            "case {case:?}: a refused form must change nothing of the keyspace"
        );
    }
}

/// One container-command request and the refusal it must be answered with.
struct Refused {
    /// The command line a client sends.
    sent: &'static [&'static str],
    /// The whole message of the error it must come back with.
    message: &'static str,
}

/// The requests that ask a container for a subcommand it does not have.
///
/// The rows span what the rule generalises over: which container is asked, whether the
/// subcommand carries arguments of its own (which are no part of the refusal), the CASE the
/// client wrote it in, and whether the name is one a later engine release has
/// (`CLIENT NO-TOUCH` and `CLUSTER MYSHARDID`, both added in 7.2.0) or one no release of this
/// family ever had.
const UNKNOWN_SUBCOMMANDS: &[Refused] = &[
    Refused {
        sent: &["CLIENT", "NO-TOUCH", "ON"],
        message: "ERR unknown subcommand 'NO-TOUCH'. Try CLIENT HELP.",
    },
    Refused {
        sent: &["CLUSTER", "MYSHARDID"],
        message: "ERR unknown subcommand 'MYSHARDID'. Try CLUSTER HELP.",
    },
    // The token is quoted as the CLIENT wrote it, while the container is named in the case
    // the engine addresses it by.
    Refused {
        sent: &["client", "no-touch", "on"],
        message: "ERR unknown subcommand 'no-touch'. Try CLIENT HELP.",
    },
    Refused {
        sent: &["ACL", "GETUSER", "default"],
        message: "ERR unknown subcommand 'GETUSER'. Try ACL HELP.",
    },
    Refused {
        sent: &["ACL", "CAT"],
        message: "ERR unknown subcommand 'CAT'. Try ACL HELP.",
    },
    Refused {
        sent: &["CLUSTER", "COUNTKEYSINSLOT", "0"],
        message: "ERR unknown subcommand 'COUNTKEYSINSLOT'. Try CLUSTER HELP.",
    },
    Refused {
        sent: &["COMMAND", "NOSUCHSUBCOMMAND"],
        message: "ERR unknown subcommand 'NOSUCHSUBCOMMAND'. Try COMMAND HELP.",
    },
    // An error reply is ONE line, so the two characters that would end it early are the
    // spaces the engine maps them to: the token is still quoted, and the client reads one
    // reply rather than a frame its own token broke.
    Refused {
        sent: &["CLIENT", "no\r\ntouch"],
        message: "ERR unknown subcommand 'no  touch'. Try CLIENT HELP.",
    },
];

/// The requests that name a subcommand the container HAS with a number of arguments it does
/// not take.
///
/// The rows span both sides of every arity a container's table records: too few arguments and
/// too many, for a subcommand that takes none of its own, one that takes one and one that
/// takes two — across all four containers.
const WRONG_ARITIES: &[Refused] = &[
    Refused {
        sent: &["CLIENT", "SETNAME"],
        message: "ERR wrong number of arguments for 'client|setname' command",
    },
    Refused {
        sent: &["CLIENT", "SETNAME", "one", "two"],
        message: "ERR wrong number of arguments for 'client|setname' command",
    },
    Refused {
        sent: &["CLIENT", "GETNAME", "extra"],
        message: "ERR wrong number of arguments for 'client|getname' command",
    },
    Refused {
        sent: &["CLIENT", "SETINFO", "lib-name"],
        message: "ERR wrong number of arguments for 'client|setinfo' command",
    },
    Refused {
        sent: &["ACL", "WHOAMI", "extra"],
        message: "ERR wrong number of arguments for 'acl|whoami' command",
    },
    Refused {
        sent: &["CLUSTER", "KEYSLOT"],
        message: "ERR wrong number of arguments for 'cluster|keyslot' command",
    },
    Refused {
        sent: &["CLUSTER", "KEYSLOT", "one", "two"],
        message: "ERR wrong number of arguments for 'cluster|keyslot' command",
    },
    Refused {
        sent: &["CLUSTER", "INFO", "extra"],
        message: "ERR wrong number of arguments for 'cluster|info' command",
    },
    Refused {
        sent: &["COMMAND", "COUNT", "extra"],
        message: "ERR wrong number of arguments for 'command|count' command",
    },
    // A container's VERB with no subcommand at all is the CONTAINER's own argument count
    // being wrong, so the refusal names the container and quotes no subcommand.
    Refused {
        sent: &["CLIENT"],
        message: "ERR wrong number of arguments for 'client' command",
    },
    Refused {
        sent: &["ACL"],
        message: "ERR wrong number of arguments for 'acl' command",
    },
    Refused {
        sent: &["CLUSTER"],
        message: "ERR wrong number of arguments for 'cluster' command",
    },
];

/// The containers whose `HELP` must advertise exactly what the container answers.
const CONTAINERS: &[&str] = &["ACL", "CLIENT", "CLUSTER", "COMMAND"];

/// The highest hash slot of the keyspace, which every key of a cluster falls in one of.
const LAST_SLOT: i64 = 16_383;

/// RULE: a container command answers a request for a subcommand it does not have with the
/// unknown-subcommand class — the one token asked for, quoted as the client wrote it, and the
/// container's own `HELP` — while a subcommand it HAS, called with a number of arguments it
/// does not take, is the wrong-argument-count class naming `<container>|<subcommand>`; and
/// everything the container's `HELP` lists is a subcommand it really serves.
#[tokio::test]
async fn a_containers_two_refusal_classes_are_worded_apart() {
    let case = "container refusal classes";
    let (router, engine) = served_router();
    let (address, port) = available_cluster(
        &router,
        "containers",
        &[
            ("ACLName", json!(OPEN_ACCESS)),
            ("Engine", json!("valkey")),
            ("EngineVersion", json!("7.3")),
            ("TLSEnabled", json!(true)),
        ],
        case,
    )
    .await;
    let mut session = open_in_vpc(&engine, case, &address, port, true).await;

    for Refused { sent, message } in UNKNOWN_SUBCOMMANDS {
        let answered = command(case, &mut session, sent).await;
        assert_eq!(
            answered,
            Resp::Error((*message).to_string()),
            "case {case:?}: {sent:?} asks for a subcommand the container does not have, so it \
             must be refused {message:?}, got {answered:?}"
        );
    }

    for Refused { sent, message } in WRONG_ARITIES {
        let answered = command(case, &mut session, sent).await;
        assert_eq!(
            answered,
            Resp::Error((*message).to_string()),
            "case {case:?}: {sent:?} names a subcommand the container has with the wrong number \
             of arguments, so it must be refused {message:?}, got {answered:?}"
        );
    }

    // The served side of the same containers still answers out of the cluster's own state,
    // and a subcommand called the way it is defined is refused neither class.
    assert_eq!(
        command(case, &mut session, &["CLIENT", "SETNAME", "harness"]).await,
        Resp::Status("OK".to_string()),
        "case {case:?}: a subcommand called with the arguments it takes must be served"
    );
    assert_eq!(
        command(case, &mut session, &["CLIENT", "GETNAME"]).await,
        Resp::Bulk("harness".to_string()),
        "case {case:?}: CLIENT GETNAME must answer the name the connection was given"
    );
    let slot = command(case, &mut session, &["CLUSTER", "KEYSLOT", "a"]).await;
    assert!(
        matches!(slot, Resp::Integer(held) if (0..=LAST_SLOT).contains(&held)),
        "case {case:?}: CLUSTER KEYSLOT must answer the slot its key falls in, got {slot:?}"
    );

    // What each container's HELP advertises is what it answers: every name it lists is a
    // subcommand the container really has, so none of them comes back as one it does not.
    for container in CONTAINERS {
        let container = *container;
        let help = command(case, &mut session, &[container, "HELP"]).await;
        let Resp::Array(lines) = &help else {
            panic!("case {case:?}: {container} HELP must answer a list of lines, got {help:?}");
        };
        let Some((header, advertised)) = lines.split_first() else {
            panic!("case {case:?}: {container} HELP must carry at least its own header");
        };
        let usage = format!("{container} <subcommand>");
        assert!(
            header.text().starts_with(&usage),
            "case {case:?}: {container} HELP must open with the container's own usage line, got \
             {header:?}"
        );
        assert!(
            !advertised.is_empty(),
            "case {case:?}: {container} HELP must list the subcommands it serves, got {help:?}"
        );
        for line in advertised {
            let name = line.text().to_string();
            let answered = command(case, &mut session, &[container, name.as_str()]).await;
            let unknown = format!("unknown subcommand '{name}'");
            assert!(
                !matches!(&answered, Resp::Error(message) if message.contains(&unknown)),
                "case {case:?}: {container} HELP advertises {name:?}, so it must not be refused \
                 as a subcommand the container does not have, got {answered:?}"
            );
        }
    }
}

/// One `COMMAND LIST` form and the names it must select out of the catalog this server
/// dispatches from: entries the reply must carry, entries it must not, and whether the
/// selection is empty.
struct Listing {
    /// The command line a client sends.
    sent: &'static [&'static str],
    /// Names the reply must carry.
    carries: &'static [&'static str],
    /// Names the reply must not carry.
    omits: &'static [&'static str],
    /// Whether the filter selects nothing at all.
    empty: bool,
}

/// The listings the rows drive. They span what the rule generalises over: no filter at all,
/// each filter the subcommand has (a module, an ACL category, a glob), a filter that selects
/// nothing, and the forms that name no filter this server knows.
///
/// The commands named are entries of the shared catalog this plane serves, each with the ACL
/// categories its own record carries (`commands::CATALOG`, the `@hash` and `@sortedset`
/// families below).
const LISTINGS: &[Listing] = &[
    Listing {
        sent: &["COMMAND", "LIST"],
        carries: &["get", "set", "zadd", "hset"],
        // What a managed cluster does not carry is in no listing of what it serves.
        omits: &["config", "slowlog"],
        empty: false,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "ACLCAT", "hash"],
        carries: &["hset", "hget", "hdel"],
        omits: &["get", "set", "zadd"],
        empty: false,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "ACLCAT", "sortedset"],
        carries: &["zadd", "zrank"],
        omits: &["hset", "get"],
        empty: false,
    },
    // The category is read in the case the catalog records it, so a client's own case selects
    // the same commands.
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "ACLCAT", "SortedSet"],
        carries: &["zadd"],
        omits: &["hset"],
        empty: false,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "ACLCAT", "nosuchcategory"],
        carries: &[],
        omits: &["get", "zadd"],
        empty: true,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "PATTERN", "z*"],
        carries: &["zadd", "zrank", "zcard"],
        omits: &["get", "hset"],
        empty: false,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "PATTERN", "h[gs]et"],
        carries: &["hget", "hset"],
        omits: &["hdel", "get"],
        empty: false,
    },
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "PATTERN", "nosuch*"],
        carries: &[],
        omits: &["get"],
        empty: true,
    },
    // This server loads no module at all — its handshake announces none — so a filter naming
    // one selects nothing rather than the whole catalog.
    Listing {
        sent: &["COMMAND", "LIST", "FILTERBY", "MODULE", "search"],
        carries: &[],
        omits: &["get", "zadd"],
        empty: true,
    },
];

/// The `COMMAND LIST` forms that name no filter this server knows, each refused the engine's
/// own syntax error: a filter it does not have, the filter keyword with nothing after it, one
/// argument too many, and a token where `FILTERBY` belongs.
const UNREADABLE_LISTINGS: &[&[&str]] = &[
    &["COMMAND", "LIST", "FILTERBY", "BOGUS", "x"],
    &["COMMAND", "LIST", "FILTERBY"],
    &["COMMAND", "LIST", "FILTERBY", "PATTERN"],
    &["COMMAND", "LIST", "FILTERBY", "PATTERN", "z*", "extra"],
    &["COMMAND", "LIST", "extra"],
];

/// The names a `COMMAND LIST` reply carries, read as a client reads the array of bulk strings.
fn listed_names(case: &str, sent: &[&str], answered: &Resp) -> Vec<String> {
    let Resp::Array(entries) = answered else {
        panic!("case {case:?}: {sent:?} must answer an array of names, got {answered:?}");
    };
    entries
        .iter()
        .map(|entry| Resp::text(entry).to_string())
        .collect()
}

/// RULE: `COMMAND LIST` reports the commands this server really serves, narrowed by the filter
/// the request states — the catalog's own ACL category, the engine's own glob over the command
/// names, and nothing at all for a module, which this server loads none of — so a filtered
/// listing is the selection and never the whole catalog answered under a filter nothing
/// applied; a form stating a filter this server does not have is refused the engine's syntax
/// error instead.
#[tokio::test]
async fn command_list_reports_the_commands_its_filter_selects() {
    let case = "command list filters";
    let (router, engine) = served_router();
    let (address, port) = available_cluster(
        &router,
        "listings",
        &[
            ("ACLName", json!(OPEN_ACCESS)),
            ("Engine", json!("valkey")),
            ("EngineVersion", json!("7.3")),
            ("TLSEnabled", json!(true)),
        ],
        case,
    )
    .await;
    let mut session = open_in_vpc(&engine, case, &address, port, true).await;

    for row in LISTINGS {
        let Listing {
            sent,
            carries,
            omits,
            empty,
        } = row;
        let answered = command(case, &mut session, sent).await;
        let names = listed_names(case, sent, &answered);
        assert_eq!(
            names.is_empty(),
            *empty,
            "case {case:?}: {sent:?} must select {} command(s), got {names:?}",
            match empty {
                true => "no",
                false => "some",
            }
        );
        for carried in *carries {
            assert!(
                names.iter().any(|name| name == carried),
                "case {case:?}: {sent:?} must select {carried:?}, got {names:?}"
            );
        }
        for omitted in *omits {
            assert!(
                !names.iter().any(|name| name == omitted),
                "case {case:?}: {sent:?} must not select {omitted:?}, got {names:?}"
            );
        }
    }

    // A glob filter selects by the command's own name, so every name it answers matches it.
    let pattern = &["COMMAND", "LIST", "FILTERBY", "PATTERN", "z*"];
    let answered = command(case, &mut session, pattern).await;
    for name in listed_names(case, pattern, &answered) {
        assert!(
            name.starts_with('z'),
            "case {case:?}: {pattern:?} selected {name:?}, which the pattern does not match"
        );
    }

    // An unfiltered listing is what the server reports it serves, which is what it counts.
    let whole = command(case, &mut session, &["COMMAND", "LIST"]).await;
    let whole = listed_names(case, &["COMMAND", "LIST"], &whole);
    let counted = command(case, &mut session, &["COMMAND", "COUNT"]).await;
    assert_eq!(
        counted,
        Resp::Integer(i64::try_from(whole.len()).unwrap_or_default()),
        "case {case:?}: COMMAND COUNT must count the commands COMMAND LIST lists, got \
         {counted:?} against {} name(s)",
        whole.len()
    );

    for sent in UNREADABLE_LISTINGS {
        let answered = command(case, &mut session, sent).await;
        assert_eq!(
            answered,
            Resp::Error("ERR syntax error".to_string()),
            "case {case:?}: {sent:?} states no filter this server has, so it must be refused \
             the engine's syntax error, got {answered:?}"
        );
    }
}
