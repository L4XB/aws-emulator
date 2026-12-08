// SPDX-License-Identifier: CC0-1.0

//! The channel a write arriving on the git transport publishes what it recorded over.
//!
//! # Why this exists
//!
//! Every face of this service that moves a reference owes the same handover: the event the
//! move is published as onto the account's default event bus
//! ([`super::repository_state_events`]), the records the repository's triggers owe their
//! destinations, and the pull-request changes the move recorded
//! ([`super::reference_changes::ReferenceChange`]). A modelled operation makes it over the
//! callback its own request was served with. The git transport's push is served through the
//! framework's SYNCHRONOUS routing hook ([`crate::service`]), which is handed no callback at
//! all — so without this a push moved references and delivered nothing, and a consumer
//! watching the bus saw a `PutFile` commit and never a `git push`, though both move the same
//! reference.
//!
//! # What it is
//!
//! The handle of the emulator a served call of THIS service gave the store, remembered on
//! the store ([`super::ComAmazonawsCodecommitCodecommit20150413State::served_over`]) when
//! the call that creates a repository opens the git transport's address
//! ([`super::git_endpoint::ensure_git_endpoint`]) — the same call that makes a repository
//! pushable at all, so a push always finds one. It is an IN-PROCESS handle to the router
//! that served that call: nothing here opens a socket or dials out, and the handle addresses
//! the same engine and the same stores the push itself was served from.
//!
//! Remembering it is not a second source of truth for anything: it carries no state of its
//! own, nothing is read off it, and a store that was never given one simply delivers nothing
//! from a push, which is what this service did for every push before. It is also not a new
//! thing for the store to hold: the listener the git address is served on already holds the
//! same handle, because that is what the connections it accepts are dispatched through
//! ([`super::git_endpoint`]).

use ::smithy_server_runtime::EmbeddedEmulator;

/// The emulator handle a served call of this service left behind, for a write that arrives
/// without one.
///
/// `Debug` is written by hand because the handle wraps a whole router, which has none and
/// whose contents say nothing about this store: what is useful in a dump of the state is
/// whether a channel is there at all.
#[derive(Clone)]
pub struct ServedOver(EmbeddedEmulator);

impl ::std::fmt::Debug for ServedOver {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str("ServedOver(<this emulator>)")
    }
}

impl ServedOver {
    /// Remember `callback`: the emulator the call being served belongs to.
    #[must_use]
    pub fn new(callback: &EmbeddedEmulator) -> Self {
        Self(callback.clone())
    }

    /// The handle itself, to publish over.
    #[must_use]
    pub fn callback(&self) -> &EmbeddedEmulator {
        &self.0
    }
}
