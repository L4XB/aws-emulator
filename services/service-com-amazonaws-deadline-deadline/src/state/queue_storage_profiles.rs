// SPDX-License-Identifier: CC0-1.0

//! Whether the storage profiles a queue allows can serve the file system locations that
//! queue requires.
//!
//! A queue states the file system locations its work needs BY NAME
//! (`requiredFileSystemLocationNames`, "a list of the required file system location names in
//! the queue"), and those names address locations of the storage profiles the queue allows
//! (`allowedStorageProfileIds`, "the storage profile IDs to include in the queue"). The two
//! members therefore only hold together when every profile the queue allows defines every one
//! of the names the queue requires: a profile that does not is a profile whose worker could
//! not reach a location the queue's work needs, so a call that would pair such a profile with
//! such a name is refused and the queue keeps what it held.
//!
//! The pairing is established by the calls that configure the queue — the create, which names
//! both lists at once, and the patch, which adds to either of them — so each of them asks
//! [`profile_lacking_required_location`] about the pairs IT would establish before it writes
//! anything. The same relation decides a read addressed at one pair: a profile the farm holds
//! that the queue does not allow is refused for the pair the request named
//! ([`storage_profile_not_allowed_for_queue`]) rather than reported as missing.
//!
//! The precondition is about the locations a profile DEFINES, so it is checked against the
//! profiles the farm holds: an id naming no profile of the farm defines nothing this module
//! can read, and whether such an id may be allowed at all is a question about the id rather
//! than about the locations.

use super::ComAmazonawsDeadlineDeadlineState;

/// The first id of `profile_ids` naming a storage profile of `farm_id` that does not define a
/// file system location for every name in `required_names`.
///
/// Walks the ids in the order the caller gave them, which is the order the request named them
/// in, so the id reported is the first one the caller asked for. `None` when every pair holds,
/// which includes a queue requiring no names at all (there is nothing a profile could fail to
/// define) and an id naming no profile of the farm (see the module docs).
pub fn profile_lacking_required_location<'a>(
    store: &ComAmazonawsDeadlineDeadlineState,
    farm_id: &str,
    profile_ids: &'a [String],
    required_names: &[String],
) -> Option<&'a String> {
    profile_ids.iter().find(|profile_id| {
        store
            .storage_profile(farm_id, profile_id)
            .is_some_and(|profile| {
                let defined = profile.file_system_locations.as_deref().unwrap_or_default();
                required_names
                    .iter()
                    .any(|name| !defined.iter().any(|location| &location.name == name))
            })
    })
}

/// The modelled 400 a read of a storage profile through a queue that does not allow it earns.
///
/// A profile the farm holds EXISTS, so a queue that does not allow it is not a missing
/// resource: what does not hold together is the request's own pair of values — the profile the
/// path names and the queue it names it under. The sentence states that pair, with the storage
/// profile id and the queue id both read from the request path; nothing else varies.
///
/// The sentence the service words this refusal with ENDS IN A SPACE, after the queue id: the
/// trailing space is part of its fixed text, so it is written here rather than trimmed away.
pub fn storage_profile_not_allowed_for_queue(
    storage_profile_id: &str,
    queue_id: &str,
) -> crate::ops::types::ValidationException {
    super::field_validation_failed_message(&format!(
        "Storage profile {storage_profile_id} not in allowed list of storage profiles for \
         {queue_id} "
    ))
}

/// The modelled 400 a queue's configuration earns when a storage profile it would allow does
/// not define a file system location the queue requires.
///
/// The sentence names the offending storage profile id — the one variable part, read from the
/// list member of the request that named it — and the trailing period is part of it. The
/// `fieldList` names that member, because a client walks the list to point its user at the
/// input to correct.
pub fn storage_profile_lacking_required_location(
    member: &str,
    storage_profile_id: &str,
) -> crate::ops::types::ValidationException {
    super::field_validation_failed(
        member,
        &format!(
            "Storage profile id: {storage_profile_id} does not have required file system \
             location."
        ),
    )
}
