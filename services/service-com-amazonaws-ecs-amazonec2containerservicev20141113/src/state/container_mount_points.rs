// SPDX-License-Identifier: CC0-1.0

//! What a `mountPoints` entry has to CARRY to mount anything at all: the path inside the
//! container the volume is presented at.
//!
//! # The rule this module implements
//!
//! `MountPoint$containerPath` is "the path on the container to mount the host volume at" — the
//! one place the volume the entry names appears inside the container, so an entry that states
//! no path mounts the volume nowhere and the container it belongs to would be given no storage
//! by it. Amazon ECS therefore refuses the registration, naming the member
//! ([`MOUNT_POINT_CONTAINER_PATH_MESSAGE`]), BEFORE any revision is allocated — so a
//! registration it refuses advances the family's revision counter by nothing.
//!
//! The VOLUME such an entry mounts is resolved against the registration's own `volumes` beside
//! it ([`super::container_references`]); this module is about the entry's own member, which is
//! weighed first: a path is part of the entry whatever volume it goes on to name.
//!
//! Read off either container shape this API declares — the plain `ContainerDefinition` and the
//! daemon one, whose `mountPoints` member is the same.

use crate::ops::types::MountPoint;

/// `ClientException$message` for a `mountPoints` entry that states no path inside the
/// container.
///
/// RECORDED behaviour: the whole sentence is fixed text — it names the member, spelled as the
/// model spells it, and carries neither the container the entry was read off nor the volume it
/// named.
pub const MOUNT_POINT_CONTAINER_PATH_MESSAGE: &str = "containerPath should not be null or empty.";

/// The refusal ONE container earns for a `mountPoints` entry that states no path to mount at,
/// or `None` when every entry states one.
///
/// The entries are walked in the order the request lists them. A member the request left out
/// and one that spells nothing are the same condition — neither names a path inside the
/// container — which is what the sentence states: the value is null or empty.
pub fn mount_point_violation(mounts: Option<&[MountPoint]>) -> Option<String> {
    mounts?
        .iter()
        .any(|mount| {
            mount
                .container_path
                .as_deref()
                .is_none_or(|path| path.trim().is_empty())
        })
        .then(|| MOUNT_POINT_CONTAINER_PATH_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `mountPoints` entry mounting the volume `state`, with `container_path` as the row
    /// states it.
    fn mount(container_path: Option<&str>) -> MountPoint {
        MountPoint {
            source_volume: Some("state".to_string()),
            container_path: container_path.map(str::to_string),
            read_only: None,
        }
    }

    /// RULE: every `mountPoints` entry states the path inside the container it mounts at, and
    /// an entry that states none is refused naming the member.
    ///
    /// The rows differ along what the rule generalises over: the FORM the path takes (an
    /// absolute path, a deeper one, a Windows path), and the forms that state none (the member
    /// left out, the empty string, blank text).
    #[test]
    fn every_mount_point_states_the_path_it_mounts_at() {
        // (case, the path the entry states, refused)
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("a path at the root", Some("/data"), false),
            ("a deeper path", Some("/var/lib/app/state"), false),
            ("a path on Windows", Some("C:\\data"), false),
            ("the member left out", None, true),
            ("an empty path", Some(""), true),
            ("blank text", Some("   "), true),
        ];
        for (case, container_path, refused) in rows {
            let answer = mount_point_violation(Some(&[mount(*container_path)]));
            assert_eq!(
                answer.as_deref(),
                refused.then_some(MOUNT_POINT_CONTAINER_PATH_MESSAGE),
                "case {case:?}: expected refused == {refused}, got {answer:?}"
            );
        }
        // The rule is about every entry of the list, and a container that declares no mount
        // point at all mounts nothing.
        let second = [mount(Some("/data")), mount(None)];
        let answer = mount_point_violation(Some(&second));
        assert_eq!(
            answer.as_deref(),
            Some(MOUNT_POINT_CONTAINER_PATH_MESSAGE),
            "case \"the SECOND entry states no path\": expected the refusal, got {answer:?}"
        );
        for (case, mounts) in [
            ("no list at all", None),
            ("an empty list", Some(&[][..])),
        ] {
            let answer = mount_point_violation(mounts);
            assert!(
                answer.is_none(),
                "case {case:?}: expected no refusal, got {answer:?}"
            );
        }
    }
}
