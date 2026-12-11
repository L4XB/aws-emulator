// SPDX-License-Identifier: CC0-1.0

//! Every service crate rooted on disk is ASSEMBLED into this workspace.
//!
//! The root manifest lists its members one line at a time, so a service crate directory that is
//! not on that list is referenced by nothing: cargo never reads its manifest, the lock
//! legitimately carries no `[[package]]` for it, and a `--locked` build is perfectly happy —
//! while the router registers only the services it depends on, so that service answers no
//! request and no test of it ever runs. Nothing else reports that, which is why the rule is read
//! here, against the members list and the directories on disk.
//!
//! It reads files only; it starts no router and reaches no network.

use std::collections::BTreeSet;
use std::fs;

use crate::all_rs_declares_each_suite_once::workspace_root;

/// The member paths the root manifest lists, as they are written in it.
///
/// The list is read line by line rather than parsed: a member line is a quoted path, and the
/// `[workspace]` table's `members` array is the only array of quoted `services/...` paths the
/// manifest holds.
fn declared_members(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix('"'))
        .filter_map(|line| line.split('"').next())
        .filter(|path| path.starts_with("services/"))
        .map(str::to_string)
        .collect()
}

/// Every directory under `services/` that holds a SERVICE crate: one named `service-<name>`,
/// which is the layout every generated service follows.
///
/// The shared crates that live beside them (`common` and the guest substrates) are reached as
/// PATH DEPENDENCIES of the members that use them rather than as members of their own, so a
/// rule about the members list has nothing to say about those.
fn crates_on_disk() -> BTreeSet<String> {
    let services = workspace_root().join("services");
    let entries = fs::read_dir(&services)
        .unwrap_or_else(|error| panic!("read {}: {error}", services.display()));
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .filter_map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .filter(|name| name.starts_with("service-"))
                .map(|name| format!("services/{name}"))
        })
        .collect()
}

#[test]
fn every_service_crate_under_services_is_a_workspace_member() {
    let root = workspace_root();
    let manifest_path = root.join("Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let declared = declared_members(&manifest);
    let on_disk = crates_on_disk();
    assert!(
        on_disk.len() > 100,
        "expected one crate directory per service under {}, read {} of them",
        root.join("services").display(),
        on_disk.len()
    );

    let unassembled: Vec<&String> = on_disk.difference(&declared).collect();
    assert!(
        unassembled.is_empty(),
        "expected every service crate under services/ to be a member of the workspace, got {} \
         that the root manifest does not list — nothing builds them, so nothing they serve is \
         reachable and no test of them runs: {unassembled:#?}",
        unassembled.len()
    );

    let absent: Vec<&String> = declared
        .difference(&on_disk)
        .filter(|member| member.starts_with("services/service-"))
        .collect();
    assert!(
        absent.is_empty(),
        "expected every service member the root manifest lists to be a crate on disk, got {} \
         that are not: {absent:#?}",
        absent.len()
    );
}
