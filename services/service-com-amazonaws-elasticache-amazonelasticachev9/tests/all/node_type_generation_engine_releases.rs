// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the cache node type GENERATIONS a LEGACY engine line
//! reports a node-type-scoped value for, and the entries that carry them.
//!
//! The rule under test: for every published family — the legacy lines included
//! — a parameter whose value the cache node type fixes is reported in
//! `CacheNodeTypeSpecificParameters` with no single `ParameterValue`, carrying
//! the range the engine bounds that value to, the earliest engine version of
//! that family it applies to, and one `CacheNodeType`/`Value` pair per cache
//! node type the family's own engine LINE can run, each value that node type's
//! published capacity or the share of it the parameter is. A node type family
//! the service publishes only from a later engine release onward
//! ([`crate::node_type_availability_per_line`]) is therefore absent from a
//! legacy line's pairs while every ungated generation is present, and a legacy
//! line's entry set is its own: the Memcached catalog publishes the cache size
//! and the thread count, and the Redis OSS-compatible lines the memory bound
//! and the two replica output-buffer bounds under the spelling their own
//! release uses.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the engine-default
//! driver in [`crate::custom_group_parameter_catalog`]; only the HTTP status
//! and the XML body are inspected, so an answer that was not projected from
//! the persisted catalog cannot pass. The table below ranges over what the rule
//! generalises over — both engine catalogs, every legacy line of each, the
//! scoped PARAMETER, the node type (its generation and its size) and the READ
//! the list is reported through (a family default group, a group of one's own
//! and the engine defaults of a family) — so the one family and the one node
//! type a recorded call happens to name are each one row of many.

use std::collections::BTreeSet;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, numeric_terms, one, reported};
use crate::harness::{Emulator, Reply};
use crate::node_type_availability_per_line::expected_node_types;

/// One node-type-scoped entry of a line: its parameter name and the
/// `AllowedValues` the engine bounds its value to.
type ScopedEntry = (&'static str, &'static str);

/// One legacy line: the family, the `MinimumEngineVersion` its own line floor
/// gives a setting the engine already carried, whether the line REACHES the
/// release the Graviton2 node type generation needs, and the node-type-scoped
/// entries its catalog reports, each with the `AllowedValues` the engine bounds
/// it to.
///
/// Source: the family lines this service publishes (`state::FAMILY_LINES`,
/// whose floors are the releases each line starts at) and the engine catalogs
/// behind them — the Memcached cache size is bounded to `1-100000` megabytes
/// and its thread count from `1-`, and the Redis OSS-compatible memory bound
/// and replica output-buffer bounds are bounded from `0-`. The entries are
/// listed in the order the catalog's one published order puts them, which is
/// the order a read reports them in. The gate column is
/// `CreateCacheClusterMessage$CacheNodeType`'s own note on the Graviton2
/// generation ("available only for Redis OSS engine version 5.0.6 onward and
/// for Memcached engine version 1.5.16 onward"): no line below the Redis OSS 5
/// one reaches it, and the Redis OSS 5 line carries 5.0.6 itself.
///
/// The rows are the legacy lines of BOTH engine catalogs: the Memcached 1.4
/// line and the Redis OSS lines from 2.6 through 5.0, which is one row per line
/// that still spells a replica `slave`, the first line that does not, and both
/// sides of the Graviton2 release.
const LEGACY_LINES: [(&str, &str, bool, &[ScopedEntry]); 6] = [
    (
        "memcached1.4",
        "1.4.5",
        false,
        &[("max_cache_memory", "1-100000"), ("num_threads", "1-")],
    ),
    (
        "redis2.6",
        "2.6.13",
        false,
        &[
            ("client-output-buffer-limit-slave-hard-limit", "0-"),
            ("client-output-buffer-limit-slave-soft-limit", "0-"),
            ("maxmemory", "0-"),
        ],
    ),
    (
        "redis2.8",
        "2.8.6",
        false,
        &[
            ("client-output-buffer-limit-slave-hard-limit", "0-"),
            ("client-output-buffer-limit-slave-soft-limit", "0-"),
            ("maxmemory", "0-"),
        ],
    ),
    (
        "redis3.2",
        "3.2.4",
        false,
        &[
            ("client-output-buffer-limit-slave-hard-limit", "0-"),
            ("client-output-buffer-limit-slave-soft-limit", "0-"),
            ("maxmemory", "0-"),
        ],
    ),
    (
        "redis4.0",
        "4.0.9",
        false,
        &[
            ("client-output-buffer-limit-slave-hard-limit", "0-"),
            ("client-output-buffer-limit-slave-soft-limit", "0-"),
            ("maxmemory", "0-"),
        ],
    ),
    (
        "redis5.0",
        "5.0.0",
        true,
        &[
            ("client-output-buffer-limit-replica-hard-limit", "0-"),
            ("client-output-buffer-limit-replica-soft-limit", "0-"),
            ("maxmemory", "0-"),
        ],
    ),
];

/// One value row: a legacy family, a node-type-scoped parameter of it, a cache
/// node type its line runs, and the value that node type fixes.
///
/// Source: the node type's published capacity
/// (`state::NODE_TYPE_CAPACITIES`, the per-node-type memory the ElastiCache
/// node-type-specific parameter tables publish) and the share each parameter is
/// of it — the Memcached cache size is that capacity in mebibytes, the thread
/// count is one per vCPU, the Redis OSS-compatible memory bound is the whole
/// capacity in bytes and a replica's output-buffer bound a tenth of it, rounded
/// to the nearest whole unit. The rows span the generations and sizes a legacy
/// line runs — the previous generation, the fourth and the fifth, at the
/// smallest and the largest size of each — so no row is one node type repeated.
const LEGACY_VALUES: [(&str, &str, &str, &str); 10] = [
    ("memcached1.4", "max_cache_memory", "cache.m4.large", "6573"),
    (
        "memcached1.4",
        "max_cache_memory",
        "cache.m4.10xlarge",
        "158355",
    ),
    ("memcached1.4", "max_cache_memory", "cache.t1.micro", "136"),
    ("memcached1.4", "num_threads", "cache.m2.4xlarge", "8"),
    ("redis2.6", "maxmemory", "cache.m1.small", "943718400"),
    ("redis2.6", "maxmemory", "cache.r4.16xlarge", "437021573120"),
    (
        "redis2.6",
        "client-output-buffer-limit-slave-hard-limit",
        "cache.m4.large",
        "689259315",
    ),
    (
        "redis4.0",
        "client-output-buffer-limit-slave-soft-limit",
        "cache.r4.large",
        "1320157184",
    ),
    ("redis5.0", "maxmemory", "cache.m5.24xlarge", "337499914240"),
    (
        "redis5.0",
        "client-output-buffer-limit-replica-hard-limit",
        "cache.t2.medium",
        "346134938",
    ),
];

/// A cache node type of a generation every published line runs, and one of a
/// generation only the lines from a later release onward run.
///
/// Source: `CreateCacheClusterMessage$CacheNodeType`, which gives the fourth
/// generation and the previous one no engine floor at all and states for the
/// Graviton2 generation that it is "available only for Redis OSS engine version
/// 5.0.6 onward and for Memcached engine version 1.5.16 onward" — a release the
/// Redis OSS 5 line reaches and no line below it does (the gate column of
/// [`LEGACY_LINES`]).
const UNGATED_NODE_TYPES: [&str; 3] = ["cache.m4.large", "cache.r4.16xlarge", "cache.m3.medium"];
/// See [`UNGATED_NODE_TYPES`].
const GATED_NODE_TYPES: [&str; 3] = ["cache.m6g.large", "cache.r6g.16xlarge", "cache.t4g.micro"];

/// The three reads of one family that carry a `CacheNodeTypeSpecificParameters`
/// list: its default group, a group created from the same family, and the
/// family's engine defaults.
async fn reads(emulator: &Emulator, family: &str, own: &str) -> Vec<(&'static str, Reply)> {
    vec![
        (
            "default group",
            describe_ok(
                emulator,
                &format!("default.{family}"),
                &[("MaxRecords", "100")],
            )
            .await,
        ),
        (
            "own group",
            describe_ok(emulator, own, &[("MaxRecords", "100")]).await,
        ),
        ("engine defaults", engine_defaults(emulator, family).await),
    ]
}

#[tokio::test]
async fn a_legacy_line_reports_its_own_node_type_scoped_entries() {
    let emulator = Emulator::new();

    for (family, floor, _, entries) in LEGACY_LINES {
        let own = format!("legacy-scoped-{}", family.replace('.', ""));
        create_group(&emulator, &own, family).await;
        for (read, reply) in reads(&emulator, family, &own).await {
            let case = format!("{family}/{read}");
            // The entry set of this line, in the catalog's published order and
            // with nothing else in that list.
            let reported_entries: Vec<String> = reported(&reply)
                .into_iter()
                .filter(|row| row.node_type_specific)
                .map(|row| row.name)
                .collect();
            let expected_entries: Vec<&str> = entries.iter().map(|(name, _)| *name).collect();
            assert_eq!(
                reported_entries, expected_entries,
                "case {case}: expected the node-type-scoped entries {expected_entries:?}, got \
                 {reported_entries:?}"
            );
            for (parameter, allowed) in entries {
                let case = format!("{case}/{parameter}");
                let row = one(&reply, &case, parameter);
                assert!(
                    row.node_type_specific,
                    "case {case}: a value the node type fixes is reported in the \
                     node-type-specific list, got {row:?}"
                );
                // A value the node type fixes is not a single value, and the
                // entry still publishes the range the engine holds it to and
                // the earliest version of this family it applies to.
                assert_eq!(
                    row.field("ParameterValue"),
                    None,
                    "case {case}: an entry whose value the node type fixes carries no single \
                     value, got {row:?}"
                );
                assert_eq!(
                    row.field("AllowedValues"),
                    Some(*allowed),
                    "case {case}: expected the published range {allowed}, got {:?}",
                    row.field("AllowedValues")
                );
                assert!(
                    numeric_terms(allowed).is_some(),
                    "case {case}: the published range {allowed} is numeric"
                );
                assert_eq!(
                    row.field("MinimumEngineVersion"),
                    Some(floor),
                    "case {case}: a setting older than this line is reported at its floor \
                     {floor}, got {:?}",
                    row.field("MinimumEngineVersion")
                );
                assert_eq!(
                    row.field("Source"),
                    Some(state::PARAMETER_SOURCE_SYSTEM),
                    "case {case}: an unset entry reports the service's own source, got {:?}",
                    row.field("Source")
                );
                // The same parameter is never reported among the plain
                // parameters, which carry one value each.
                assert!(
                    !reported(&reply)
                        .iter()
                        .any(|other| !other.node_type_specific && other.name == *parameter),
                    "case {case}: a node-type-scoped parameter carries no single value, got {}",
                    reply.body
                );
            }
        }
    }
}

#[tokio::test]
async fn a_legacy_line_carries_the_generations_it_runs_and_no_later_one() {
    let emulator = Emulator::new();

    for (family, _, runs_gated, entries) in LEGACY_LINES {
        let own = format!("legacy-generation-{}", family.replace('.', ""));
        create_group(&emulator, &own, family).await;
        let expected = expected_node_types(family);
        for (read, reply) in reads(&emulator, family, &own).await {
            for (parameter, _) in entries {
                let case = format!("{family}/{read}/{parameter}");
                let row = one(&reply, &case, parameter);
                let pairs = row.node_type_values();
                let reported_types: BTreeSet<String> = pairs
                    .iter()
                    .map(|(node_type, _)| node_type.clone())
                    .collect();
                assert_eq!(
                    reported_types, expected,
                    "case {case}: expected a value for every node type this line runs, got \
                     {pairs:?}"
                );
                assert_eq!(
                    pairs.len(),
                    expected.len(),
                    "case {case}: every node type is reported once, got {pairs:?}"
                );
                for node_type in UNGATED_NODE_TYPES {
                    assert!(
                        reported_types.contains(node_type),
                        "case {case}/{node_type}: a generation no release gates is reported by \
                         every line, got {reported_types:?}"
                    );
                }
                for node_type in GATED_NODE_TYPES {
                    assert_eq!(
                        reported_types.contains(node_type),
                        runs_gated,
                        "case {case}/{node_type}: a generation is reported exactly by the lines \
                         that reach the release it needs (this line reaches it: {runs_gated}), \
                         got {reported_types:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_legacy_line_fixes_the_share_the_parameter_is_of_the_published_capacity() {
    let emulator = Emulator::new();

    // One group of its own per family, created once: a group a read is
    // answered through is the same group for every row of that family.
    let mut created: Vec<&str> = Vec::new();
    for (family, parameter, node_type, expected) in LEGACY_VALUES {
        let own = format!("legacy-value-{}", family.replace('.', ""));
        if !created.contains(&family) {
            create_group(&emulator, &own, family).await;
            created.push(family);
        }
        // The value a node type fixes is the node type's own, so the three
        // reads of one family answer the same number for it.
        for (read, reply) in reads(&emulator, family, &own).await {
            let case = format!("{family}/{read}/{parameter}/{node_type}");
            let row = one(&reply, &case, parameter);
            let value = row
                .node_type_values()
                .into_iter()
                .find(|(reported_type, _)| reported_type == node_type)
                .map(|(_, value)| value);
            assert_eq!(
                value.as_deref(),
                Some(expected),
                "case {case}: expected the published value {expected}, got {value:?}"
            );
        }
    }
}
