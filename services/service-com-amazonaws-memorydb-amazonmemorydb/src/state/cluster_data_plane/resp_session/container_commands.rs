// SPDX-License-Identifier: CC0-1.0

//! The CONTAINER commands this plane serves: which subcommand each one carries, and the two
//! classes of refusal a request asking for anything else gets.
//!
//! A container command (`ACL`, `CLIENT`, `CLUSTER`, `COMMAND`) is a family of subcommands
//! under one verb, so a request that names one is refused in one of two classes, each with
//! its own wording:
//!
//! * a subcommand the container does NOT have is the unknown-subcommand class: the reply
//!   quotes the ONE token the client asked for — never the arguments after it, which are no
//!   part of what is missing — and points at the container's own `HELP`;
//! * a subcommand the container HAS, called with a number of arguments it does not take, is
//!   the wrong-arity class, which names `<container>|<subcommand>` the way the engine
//!   addresses a subcommand.
//!
//! One table decides both, and the same table is what each container's `HELP` reads back, so
//! what a container advertises is what it answers.
//!
//! A subcommand the SERVICE took away from a container it otherwise serves is in neither
//! class: it is refused at the container level ([`super::restricted_commands`]) before this is
//! reached.

use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::commands;
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::resp_frame::Reply;

/// How many characters of the asked-for token the unknown-subcommand reply quotes.
///
/// The same bound this plane's unknown-COMMAND refusal puts on a token it quotes off a
/// request ([`commands::unknown_command`]): the token is the client's own, so it cannot
/// choose how long the reply is.
const QUOTED_SUBCOMMAND_CHARS: usize = 128;

/// One subcommand a container command serves.
pub(super) struct Subcommand {
    /// Its name, lower case, as the dispatch reads it off the request.
    pub name: &'static str,
    /// How many arguments the whole request carries, the container's verb and this
    /// subcommand included — positive for an exact count, negative for a minimum, as the
    /// engine records an arity.
    pub arity: i32,
}

/// A container command of this plane: its own name, upper case as both its refusals and its
/// `HELP` name it, and the subcommands it serves.
pub(super) struct Container {
    pub name: &'static str,
    pub subcommands: &'static [Subcommand],
}

/// `ACL`: what the SESSION is subject to.
///
/// The subcommands that would EDIT the access control are not here because they are not
/// served at all — a cluster's users and ACLs are the control plane's resources — and one of
/// those is refused at the container level ([`super::restricted_commands`]) rather than as a
/// subcommand this container lacks.
pub(super) const ACL: Container = Container {
    name: "ACL",
    subcommands: &[
        Subcommand {
            name: "whoami",
            arity: 2,
        },
        Subcommand {
            name: "help",
            arity: 2,
        },
    ],
};

/// `CLIENT`: the CONNECTION's own metadata, which every client library sets as it connects.
pub(super) const CLIENT: Container = Container {
    name: "CLIENT",
    subcommands: &[
        Subcommand {
            name: "id",
            arity: 2,
        },
        Subcommand {
            name: "getname",
            arity: 2,
        },
        Subcommand {
            name: "setname",
            arity: 3,
        },
        Subcommand {
            name: "setinfo",
            arity: 4,
        },
        Subcommand {
            name: "info",
            arity: 2,
        },
        Subcommand {
            name: "help",
            arity: 2,
        },
    ],
};

/// `CLUSTER`: the cluster's own partition, as a cluster-aware client discovers it.
pub(super) const CLUSTER: Container = Container {
    name: "CLUSTER",
    subcommands: &[
        Subcommand {
            name: "info",
            arity: 2,
        },
        Subcommand {
            name: "slots",
            arity: 2,
        },
        Subcommand {
            name: "shards",
            arity: 2,
        },
        Subcommand {
            name: "nodes",
            arity: 2,
        },
        Subcommand {
            name: "myid",
            arity: 2,
        },
        Subcommand {
            name: "keyslot",
            arity: 3,
        },
        Subcommand {
            name: "help",
            arity: 2,
        },
    ],
};

/// `COMMAND`: what this server serves, counted and listed off the catalog it dispatches from.
pub(super) const COMMAND: Container = Container {
    name: "COMMAND",
    subcommands: &[
        Subcommand {
            name: "count",
            arity: 2,
        },
        Subcommand {
            name: "list",
            arity: -2,
        },
        Subcommand {
            name: "docs",
            arity: -2,
        },
        Subcommand {
            name: "info",
            arity: -2,
        },
        Subcommand {
            name: "help",
            arity: 2,
        },
    ],
};

/// What a request on a container command resolves to.
pub(super) enum Asked {
    /// The subcommand it names, as the container's own table records it — so what the
    /// dispatch below reads is a name off that table rather than a token off the request.
    Served(&'static str),
    /// What the request is answered instead of running a subcommand: one of the two classes
    /// above.
    Refused(Reply),
}

/// Which subcommand of `container` the request `arguments` asks for, or the refusal it gets.
pub(super) fn asked(container: &Container, arguments: &[Vec<u8>]) -> Asked {
    let Some(token) = arguments.get(1) else {
        // A request carrying the container's verb and nothing else named no subcommand at
        // all, which is the CONTAINER's own argument count being wrong rather than a
        // subcommand it does not have.
        return Asked::Refused(commands::wrong_arity(container.name));
    };
    let written = String::from_utf8_lossy(token).to_ascii_lowercase();
    let Some(served) = container
        .subcommands
        .iter()
        .find(|subcommand| subcommand.name == written)
    else {
        return Asked::Refused(unknown_subcommand(container, arguments));
    };
    let given = i32::try_from(arguments.len()).unwrap_or(i32::MAX);
    let satisfied = match served.arity < 0 {
        true => given >= -served.arity,
        false => given == served.arity,
    };
    match satisfied {
        true => Asked::Served(served.name),
        false => Asked::Refused(wrong_arity(container, served.name)),
    }
}

/// The refusal a subcommand `container` HAS gets when it is called with a number of arguments
/// it does not take: the wrong-argument-count class, naming `<container>|<subcommand>` the way
/// the engine addresses a subcommand of a container.
pub(super) fn wrong_arity(container: &Container, subcommand: &str) -> Reply {
    commands::wrong_arity(&format!("{}|{subcommand}", container.name))
}

/// The refusal a subcommand `container` does not have gets: the token the client asked for,
/// quoted as the client wrote it, and the container's own `HELP` to ask what it does serve.
///
/// Nothing of the request but that one token is in it — what is missing is the subcommand
/// itself, not the way it was called, which is the other class ([`wrong_arity`]).
pub(super) fn unknown_subcommand(container: &Container, arguments: &[Vec<u8>]) -> Reply {
    let asked: String = arguments
        .get(1)
        .map(|token| String::from_utf8_lossy(token).to_string())
        .unwrap_or_default()
        .chars()
        .take(QUOTED_SUBCOMMAND_CHARS)
        // An error reply is ONE line, so the two characters that would end it early are the
        // spaces the engine maps them to rather than a frame break the client's own token
        // chose: the quoted word stays readable and the reply stays one line.
        .map(|written| match written {
            '\r' | '\n' => ' ',
            kept => kept,
        })
        .collect();
    Reply::Error(format!(
        "ERR unknown subcommand '{asked}'. Try {} HELP.",
        container.name
    ))
}

/// `<CONTAINER> HELP`: the subcommands this container serves, read back off its own table —
/// so a client that follows an unknown-subcommand refusal to `HELP` is told the surface that
/// really answers, and not one advertising a subcommand the refusal above would refuse.
pub(super) fn help(container: &Container) -> Reply {
    let mut lines = vec![Reply::text(format!(
        "{} <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
        container.name
    ))];
    lines.extend(
        container
            .subcommands
            .iter()
            .map(|subcommand| Reply::text(subcommand.name.to_ascii_uppercase())),
    );
    Reply::Array(lines)
}
