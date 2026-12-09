// SPDX-License-Identifier: CC0-1.0

//! The PATCH of an object this API server holds: the document a client sends to change
//! the members it names, and the object that document leaves behind.
//!
//! # The rule this module implements
//!
//! A client that wants to change ONE member of an object does not send the whole object:
//! it PATCHES it. A merge patch is "a JSON document that describes changes to be made to
//! a target JSON document" (RFC 7386): a member the patch carries replaces the member of
//! the same name, a member whose value is `null` is REMOVED from the target, and two
//! objects are merged member by member — recursively — so a patch naming one member
//! leaves every other member of the object exactly as it was.
//!
//! The STRATEGIC form differs in one thing that matters for a Kubernetes object: a LIST
//! whose entries are objects carrying a `name` is merged by that name rather than
//! replaced, because `name` is the merge key the core types declare for every such list
//! (a pod's containers, its volumes, a container's `volumeMounts`, `env` and `ports`).
//! So a strategic patch naming one container changes that container and leaves the pod's
//! other containers — and the rest of the named container's own members — alone, which is
//! what a client that patches a workload's image relies on. A list whose entries carry no
//! such key is replaced, as the merge form replaces one.
//!
//! The result is an OBJECT, not an instruction: what the patched object is, is decided
//! here, and storing it is the ordinary replace of that object
//! ([`super::kubernetes_api`]) — so an object a patch produced is validated, versioned and
//! answered exactly as the same object sent whole would be.
//!
//! # Bounds
//!
//! Both documents are a caller's: the patch is the request body and the target is an
//! object an earlier request stored. So the merge is held to this emulator's own figures
//! rather than to what those documents nest or hold — [`MAX_PATCH_DEPTH`] levels, at most
//! [`MAX_MERGED_LIST_ENTRIES`] entries of a list merged by name, and a list past that
//! replaced rather than merged. The by-name merge indexes the patch's entries ONCE, so the
//! cost of merging two lists is their sum rather than their product.
//!
//! The merge is written here rather than taken from a crate for that reason: the
//! maintained merge-patch implementations of this workspace's lock recurse over the
//! document with no depth or size budget of their own, and the strategic form — the one a
//! Kubernetes client sends by default — is not a form any of them implement.

use ::std::collections::BTreeMap;

/// How deeply ONE patch is merged.
///
/// EMULATOR ceiling: the depth is the nesting of a document an untrusted caller sent, and
/// a merge descends once per level, so a document nested past this is not descended into —
/// the member it names replaces what the target held, rather than being merged into it. It
/// is far deeper than any Kubernetes object nests, and it is the nesting bound this service
/// already reads a manifest under ([`super::kubernetes_api`]).
pub const MAX_PATCH_DEPTH: usize = 64;

/// How many entries of a list are merged BY NAME.
///
/// EMULATOR ceiling, for the same reason: a list either side of which holds more entries
/// than this is REPLACED by the patch's, which is what the merge form does with every
/// list — so the work of one merge cannot grow with what a caller put in either document.
pub const MAX_MERGED_LIST_ENTRIES: usize = 256;

/// The object `patch` leaves behind when it is applied to `stored`.
///
/// `strategic` says which of the two forms the client wrote: the strategic one merges a
/// list of named entries by their name, where the merge form replaces the list (see this
/// module's header).
#[must_use]
pub fn patched(
    stored: &::serde_json::Value,
    patch: &::serde_json::Value,
    strategic: bool,
) -> ::serde_json::Value {
    merged(stored, patch, strategic, MAX_PATCH_DEPTH)
}

/// [`patched`], with the levels still LEFT of its depth budget.
///
/// A patch nested past the budget is applied as the value it is: the member it names
/// replaces what the target held, which is what the merge form does with every value that
/// is not an object. Nothing is read past that depth, so no document can make this descend
/// without a bound.
#[must_use]
fn merged(
    stored: &::serde_json::Value,
    patch: &::serde_json::Value,
    strategic: bool,
    left: usize,
) -> ::serde_json::Value {
    // "If the patch is anything other than an object, the result is always to replace the
    // target with the entire patch" (RFC 7386) — and so is every patch past the depth this
    // merge descends to.
    let (Some(target), Some(changes)) = (stored.as_object(), patch.as_object()) else {
        return patch.clone();
    };
    let Some(left) = left.checked_sub(1) else {
        return patch.clone();
    };
    let mut merged_object = target.clone();
    for (member, value) in changes {
        // A member the patch holds `null` for is REMOVED from the target, rather than set
        // to null.
        if value.is_null() {
            merged_object.remove(member);
            continue;
        }
        let held = merged_object.get(member);
        let replacement = match (held, value) {
            // Two objects are merged member by member.
            (Some(held @ ::serde_json::Value::Object(_)), ::serde_json::Value::Object(_)) => {
                merged(held, value, strategic, left)
            }
            // Two lists of NAMED entries are merged by that name, for the strategic form.
            (Some(::serde_json::Value::Array(entries)), ::serde_json::Value::Array(sent))
                if strategic && merged_by_name(entries, sent) =>
            {
                merged_lists(entries, sent, left)
            }
            // Everything else the patch names replaces what the target held.
            _ => value.clone(),
        };
        merged_object.insert(member.clone(), replacement);
    }
    ::serde_json::Value::Object(merged_object)
}

/// Whether the two lists are merged BY NAME: every entry of both is an object carrying a
/// `name`, which is the merge key the core types declare for such a list, and neither is
/// longer than [`MAX_MERGED_LIST_ENTRIES`].
///
/// A list either side of which holds an entry without one is replaced instead: there is no
/// key to merge its entries by, so nothing of the stored list can be matched to the
/// patch's.
#[must_use]
fn merged_by_name(held: &[::serde_json::Value], sent: &[::serde_json::Value]) -> bool {
    !sent.is_empty()
        && held.len() <= MAX_MERGED_LIST_ENTRIES
        && sent.len() <= MAX_MERGED_LIST_ENTRIES
        && held
            .iter()
            .chain(sent.iter())
            .all(|entry| name_of(entry).is_some())
}

/// The list `sent` leaves behind when it is merged into `held` by the entries' names: an
/// entry of both is the patched entry, an entry only `sent` carries is added after the
/// ones that were there, and an entry only `held` carries stays as it was.
///
/// The patch's entries are indexed by their name ONCE, so merging two lists costs their
/// sum rather than their product.
#[must_use]
fn merged_lists(
    held: &[::serde_json::Value],
    sent: &[::serde_json::Value],
    left: usize,
) -> ::serde_json::Value {
    let changes: BTreeMap<&str, &::serde_json::Value> = sent
        .iter()
        .filter_map(|change| Some((name_of(change)?, change)))
        .collect();
    let standing: BTreeMap<&str, ()> = held
        .iter()
        .filter_map(|entry| Some((name_of(entry)?, ())))
        .collect();
    let mut merged_list: Vec<::serde_json::Value> = held
        .iter()
        .map(|entry| match name_of(entry).and_then(|name| changes.get(name)) {
            Some(change) => merged(entry, change, true, left),
            None => entry.clone(),
        })
        .collect();
    for change in sent {
        if name_of(change).is_none_or(|name| !standing.contains_key(name)) {
            merged_list.push(change.clone());
        }
    }
    ::serde_json::Value::Array(merged_list)
}

/// The `name` one entry of a list carries, and `None` for an entry that is no object or
/// carries none.
#[must_use]
fn name_of(entry: &::serde_json::Value) -> Option<&str> {
    entry.get("name").and_then(::serde_json::Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a patch changes the members it names and nothing else — a member it carries
    /// replaces the stored one, a member it holds `null` for is removed, and two objects
    /// are merged member by member.
    #[test]
    fn a_patch_changes_the_members_it_names() {
        let stored = ::serde_json::json!({
            "kind": "ConfigMap",
            "metadata": { "name": "site", "resourceVersion": "12", "labels": { "tier": "web" } },
            "data": { "app.conf": "listen=80", "MODE": "staged", "retired": "yes" },
        });
        let rows: &[(&str, ::serde_json::Value, ::serde_json::Value)] = &[
            (
                "one key of a map the patch names",
                ::serde_json::json!({ "data": { "MODE": "promoted" } }),
                ::serde_json::json!({
                    "kind": "ConfigMap",
                    "metadata": {
                        "name": "site",
                        "resourceVersion": "12",
                        "labels": { "tier": "web" },
                    },
                    "data": { "app.conf": "listen=80", "MODE": "promoted", "retired": "yes" },
                }),
            ),
            (
                "a key the patch holds null for",
                ::serde_json::json!({ "data": { "retired": null } }),
                ::serde_json::json!({
                    "kind": "ConfigMap",
                    "metadata": {
                        "name": "site",
                        "resourceVersion": "12",
                        "labels": { "tier": "web" },
                    },
                    "data": { "app.conf": "listen=80", "MODE": "staged" },
                }),
            ),
            (
                "a member nested under another",
                ::serde_json::json!({ "metadata": { "labels": { "tier": "edge" } } }),
                ::serde_json::json!({
                    "kind": "ConfigMap",
                    "metadata": {
                        "name": "site",
                        "resourceVersion": "12",
                        "labels": { "tier": "edge" },
                    },
                    "data": { "app.conf": "listen=80", "MODE": "staged", "retired": "yes" },
                }),
            ),
            (
                "a member the stored object does not hold yet",
                ::serde_json::json!({ "data": { "added": "new" } }),
                ::serde_json::json!({
                    "kind": "ConfigMap",
                    "metadata": {
                        "name": "site",
                        "resourceVersion": "12",
                        "labels": { "tier": "web" },
                    },
                    "data": {
                        "app.conf": "listen=80",
                        "MODE": "staged",
                        "retired": "yes",
                        "added": "new",
                    },
                }),
            ),
            (
                "a patch that names nothing at all",
                ::serde_json::json!({}),
                stored.clone(),
            ),
        ];
        for (case, patch, expected) in rows {
            let merged = patched(&stored, patch, false);
            assert_eq!(
                &merged, expected,
                "case {case:?}: expected {expected:?}, got {merged:?}"
            );
        }
    }

    /// RULE: under the strategic form a list of NAMED entries is merged by that name —
    /// the entry the patch names is patched, the others stay — while a list whose entries
    /// carry no name is replaced, as the merge form replaces one.
    #[test]
    fn a_strategic_patch_merges_a_named_list_by_its_name() {
        let stored = ::serde_json::json!({
            "spec": {
                "replicas": 2,
                "containers": [
                    { "name": "web", "image": "web:1", "command": ["serve"] },
                    { "name": "side", "image": "side:1" },
                ],
                "ports": [8080, 8443],
            },
        });
        let patch = ::serde_json::json!({
            "spec": { "containers": [{ "name": "web", "image": "web:2" }] },
        });
        let strategic = patched(&stored, &patch, true);
        assert_eq!(
            strategic["spec"]["containers"],
            ::serde_json::json!([
                { "name": "web", "image": "web:2", "command": ["serve"] },
                { "name": "side", "image": "side:1" },
            ]),
            "case \"a named list under the strategic form\": expected the named entry \
             patched and the others kept, got {strategic:?}"
        );
        let merge = patched(&stored, &patch, false);
        assert_eq!(
            merge["spec"]["containers"],
            ::serde_json::json!([{ "name": "web", "image": "web:2" }]),
            "case \"a named list under the merge form\": expected the list replaced, got \
             {merge:?}"
        );
        // An entry the stored list does not hold is ADDED, and a list of values carrying
        // no name is replaced whichever form was sent.
        let added = patched(
            &stored,
            &::serde_json::json!({
                "spec": {
                    "containers": [{ "name": "extra", "image": "extra:1" }],
                    "ports": [9090],
                },
            }),
            true,
        );
        assert_eq!(
            added["spec"]["containers"]
                .as_array()
                .map(|entries| entries.len()),
            Some(3),
            "case \"an entry the stored list does not hold\": expected it added, got \
             {added:?}"
        );
        assert_eq!(
            added["spec"]["ports"],
            ::serde_json::json!([9090]),
            "case \"a list of values\": expected it replaced, got {added:?}"
        );
        // A patch that is not an object at all replaces the target whole, which is what
        // RFC 7386 states for one.
        let replaced = patched(&stored, &::serde_json::json!("text"), false);
        assert_eq!(
            replaced,
            ::serde_json::json!("text"),
            "case \"a patch that is not an object\": expected the target replaced, got \
             {replaced:?}"
        );
    }

    /// RULE: the merge is held to this emulator's own figures whatever the two documents
    /// hold — a document nested past the depth it descends to replaces the member it
    /// names, and a list past the entries it merges by name is replaced rather than
    /// merged. Neither makes the merge descend or scan without a bound.
    #[test]
    fn a_patch_is_merged_within_this_services_own_bounds() {
        // A patch nested far past the budget: it is applied, and what it names is the
        // value it carries rather than a merge of it.
        let mut nested = ::serde_json::json!("leaf");
        for _ in 0..(MAX_PATCH_DEPTH * 4) {
            nested = ::serde_json::json!({ "under": nested });
        }
        let merged = patched(&::serde_json::json!({ "under": { "kept": true } }), &nested, true);
        assert!(
            merged.get("under").is_some(),
            "case \"a patch nested past the budget\": expected the member it names, got \
             {merged:?}"
        );
        // A list longer than the entries merged by name is REPLACED, which is what the
        // merge form does with every list.
        let entry = |index: usize| ::serde_json::json!({ "name": format!("c{index}") });
        let held: Vec<::serde_json::Value> =
            (0..=MAX_MERGED_LIST_ENTRIES).map(entry).collect();
        let sent = vec![entry(0)];
        let merged = patched(
            &::serde_json::json!({ "containers": held }),
            &::serde_json::json!({ "containers": sent }),
            true,
        );
        assert_eq!(
            merged["containers"].as_array().map(Vec::len),
            Some(1),
            "case \"a list past the entries merged by name\": expected it replaced, got \
             {merged:?}"
        );
    }
}
