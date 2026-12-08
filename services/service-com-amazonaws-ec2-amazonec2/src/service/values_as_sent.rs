// SPDX-License-Identifier: CC0-1.0

//! The SPELLING a request gave a member this service reads WITHOUT REGARD TO CASE, for the
//! handlers whose resource REPORTS that member back.
//!
//! EC2 reads some members' modelled values without regard to ASCII case
//! (`crate::state::CASE_INSENSITIVE_MEMBERS`), and the one place this service reads a request
//! re-spells such a value as the model declares it, so the framework's constraint walk admits
//! it ([`super::Ec2QueryEnvelope::deserialize_input`]). That rewrite is about READING the
//! request; it is not what the resource then reports. The recorded traffic is one step: a
//! `CreateApplicationStatusCheck` whose `Protocol` PARAMETER reads `HTTP` against the declared
//! `[http, https]` (the request spelling that table records EC2 serving rather than refusing)
//! answered with a created check whose `protocol` reads `HTTP` as well — so what the check
//! carries is the spelling its request gave, and the same step's `DeleteApplicationStatusCheck`
//! echoes that stored spelling. A request that spells the value as the model declares it is
//! reported as it stands, which is what the other recorded create of this resource shows.
//!
//! The spelling is therefore held here for the span of the request walk — put there by the
//! rewrite, which is the only place it is still known, and read by the handler that stores the
//! resource.
//!
//! # The invariant this rests on
//!
//! The same one [`super::parameter_refusals`] holds the input shape being read under: the
//! framework reads the request through [`super::Ec2QueryEnvelope::deserialize_input`] and then
//! runs the handler, on this thread, with nothing awaited in between
//! (`smithy_server_runtime::run_operation_http`), so a handler that asks before it awaits
//! anything is asking about its own request. Nothing is left to be quietly wrong if that ever
//! stops holding: the run about to serve a call CLEARS the slot
//! ([`forget_values_as_sent`]) before anything is read, an empty slot answers `None`, and a
//! `None` leaves the handler with the value the model declares — never another call's
//! spelling.

use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    /// The value AS SENT of each member of this request that was re-spelled while the request
    /// was read, keyed by the member name the model gives it (`Protocol`).
    static VALUES_AS_SENT: RefCell<BTreeMap<String, String>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// Hold `as_sent` as the spelling this request gave the member `member`, which the reading of
/// the request re-spelled as the model declares it.
pub fn hold_value_as_sent(member: &str, as_sent: &str) {
    VALUES_AS_SENT.with(|slot| {
        slot.borrow_mut()
            .insert(member.to_string(), as_sent.to_string())
    });
}

/// Drop whatever spellings this thread may still hold: they belong to no call the run about to
/// start serves.
pub fn forget_values_as_sent() {
    VALUES_AS_SENT.with(|slot| slot.borrow_mut().clear());
}

/// The spelling this request gave the member `member`, when it differed from the one the model
/// declares and `declared` is still that same value in another case — `None` otherwise, which
/// leaves a caller with the declared spelling it already holds.
///
/// The second condition is what keeps a handler reading its OWN member: the slot is keyed by
/// member name, and a name is shared by members of several input shapes, so the spelling is
/// only answered when it spells the value the handler was handed.
pub fn value_as_sent(member: &str, declared: &str) -> Option<String> {
    VALUES_AS_SENT.with(|slot| {
        slot.borrow()
            .get(member)
            .filter(|as_sent| as_sent.eq_ignore_ascii_case(declared))
            .cloned()
    })
}
