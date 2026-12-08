// SPDX-License-Identifier: CC0-1.0

//! The command surface of the engine RELEASE a cluster runs.
//!
//! A cluster answers the command set of the engine release the control plane provisioned for
//! it (`Cluster$EngineVersion`), not the newest one the shared catalog could serve: an
//! argument form a LATER release added is not accepted by an earlier one, which answers its
//! own wrong-number-of-arguments error for the extra argument. The command itself is one that
//! release HAS, so it is never refused as a command the server does not know — the two say
//! very different things to a client, which probes exactly this to tell which release it
//! reached.
//!
//! Only the ARGUMENT forms are gated here. Which commands exist at all is the catalog's own
//! question, and every command this plane serves is in every release this service publishes
//! ([`crate::state::ENGINE_VERSIONS`]), so there is nothing a release of that range lacks
//! altogether.

use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::commands;
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::resp_frame::Reply;

/// One command form a later engine release added.
struct LaterForm {
    /// The command it belongs to, as the catalog names it (lower case).
    command: &'static str,
    /// The release that added the form, as `(major, minor)`.
    since: (u32, u32),
    /// How many arguments the releases BEFORE `since` take, the command's own name included.
    arity_before: i32,
}

/// The forms of this plane's command set that an engine release inside the range this service
/// publishes added.
///
/// Source: the engine's own per-command history. `ZRANK` and `ZREVRANK` took the optional
/// `WITHSCORE` argument in 7.2.0, which is what carries their argument count from the 3 of
/// the form before it to 4. Both engine families continue ONE version line across that
/// boundary — the Valkey releases this service publishes start at 7.2, the Redis OSS ones end
/// at 7.1 — so one `(major, minor)` decides it whichever family a cluster runs.
///
/// A form whose release is at or below the oldest line this service offers needs no entry:
/// every cluster has it. One the catalog serves no command for needs none either.
const LATER_FORMS: &[LaterForm] = &[
    LaterForm {
        command: "zrank",
        since: (7, 2),
        arity_before: 3,
    },
    LaterForm {
        command: "zrevrank",
        since: (7, 2),
        arity_before: 3,
    },
];

/// The refusal `arguments` gets on a cluster running `engine_version` because it uses a form
/// only a later release has, or `None` where the release running takes the form as sent.
///
/// The reply is the wrong-argument-count class, as that release words it: the arguments are
/// more than the command takes THERE.
pub(super) fn earlier_release_refusal(
    command: &str,
    arguments: &[Vec<u8>],
    engine_version: &str,
) -> Option<Reply> {
    let given = i32::try_from(arguments.len()).unwrap_or(i32::MAX);
    // The command and its argument count first, so the cluster's release is resolved only for
    // a request that really carries more arguments than some release of the command takes —
    // this is on the path of EVERY command the session dispatches. A verb is matched the way
    // the wire spells one, which is in any case.
    let form = LATER_FORMS
        .iter()
        .find(|form| form.command.eq_ignore_ascii_case(command) && given > form.arity_before)?;
    (release(engine_version)? < form.since).then(|| commands::wrong_arity(form.command))
}

/// The `(major, minor)` release `engine_version` names, resolved against the catalog this
/// service publishes (`crate::state::ENGINE_VERSIONS`) — the same list the control plane
/// admits a `Cluster$EngineVersion` from, so the release gated on here is the release the
/// cluster was created with rather than a reading of its own.
///
/// `None` for a version the catalog does not publish, where no form is gated at all rather
/// than a release being guessed at.
fn release(engine_version: &str) -> Option<(u32, u32)> {
    crate::state::ENGINE_VERSIONS
        .iter()
        .find(|line| line.version() == engine_version)
        .map(|line| (line.major, line.minor))
}
