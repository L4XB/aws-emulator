// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `DBInstanceClass` filter of
//! `DescribeOrderableDBInstanceOptions` — "a filter to include only the available options for
//! the specified DB instance class".
//!
//! Every call goes over the wire through the same router the production emulator mounts
//! (`crate::db_instances::emulator`), as a real awsQuery form POST, and the assertions read
//! the XML the emulator answers with.
//!
//! The rule under test: a filter NAMES one DB instance class, so the report answers for that
//! class. Which class names AWS offers is a per-region, per-engine matrix that moves with
//! every instance-type launch, and this emulator's class tables are an explicitly partial
//! sample of it, so a class the sample carries no row for is still described — one option per
//! (engine version, licence model, storage type) combination, with the class's own hardware
//! read off the published `db.<family>.<size>` naming — rather than answered with an empty
//! report, which would tell a caller sizing an instance that a class the engine really offers
//! can be ordered in no combination at all. The engines whose instances are CLUSTER members
//! publish the classes a member can be ordered in as a list of lines WITH the sizes of each,
//! and this emulator carries that list whole, so a class outside it is described by nothing;
//! and a value that is no DB instance class at all names no class of any engine.
//!
//! The rows span what the rule generalises over: the class's family (one the sample tables and
//! ones it does not), its size (one the family's row carries, ones past the largest it
//! carries, and a burstable size), the number of tokens the class name is written with (the
//! published `db.<family>.<size>.<extra>` forms), the engine's storage (its own against a
//! cluster's) and its licence models (one against two).

use crate::db_instances::{emulator, optional_text, subtrees, texts, REGION};
use crate::orderable_db_instance_options::{all_options, describe};

/// One row: the engine and class a request names, and what the report must answer.
struct Row {
    case: &'static str,
    engine: &'static str,
    /// The `DBInstanceClass` the request carries.
    class: &'static str,
    /// The storage types the class must be offered with, in the order the engine publishes
    /// them — empty for a class the engine cannot be ordered in at all.
    storage_types: &'static [&'static str],
    /// The licence models the engine is offered under, which multiply the options per
    /// version: the report carries one option per (version, licence, storage type).
    license_models: usize,
}

/// The storage types an engine whose DB instance owns its storage publishes, in the order the
/// report carries them.
const PER_INSTANCE_STORAGE: &[&str] = &["gp2", "gp3", "io1", "io2"];

/// The storage types an Aurora cluster's managed storage publishes.
const CLUSTER_STORAGE: &[&str] = &["aurora", "aurora-iopt1"];

/// No option at all.
const NONE: &[&str] = &[];

#[tokio::test]
async fn a_named_db_instance_class_is_described_whether_or_not_the_sample_tables_it() {
    let router = emulator();

    let rows: &[Row] = &[
        Row {
            case: "a class the sample tables",
            engine: "mysql",
            class: "db.c6gd.12xlarge",
            storage_types: PER_INSTANCE_STORAGE,
            license_models: 1,
        },
        Row {
            // The family is tabled and this SIZE is past the largest size its row carries.
            case: "a size past the largest the family's row carries",
            engine: "mysql",
            class: "db.m5.24xlarge",
            storage_types: PER_INSTANCE_STORAGE,
            license_models: 1,
        },
        Row {
            // A family the sample tables no row for at all, in the current Intel
            // memory-optimised generation.
            case: "a family the sample tables no row for",
            engine: "postgres",
            class: "db.r7i.48xlarge",
            storage_types: PER_INSTANCE_STORAGE,
            license_models: 1,
        },
        Row {
            case: "a burstable size of an untabled burstable family",
            engine: "mariadb",
            class: "db.t2.small",
            storage_types: PER_INSTANCE_STORAGE,
            license_models: 1,
        },
        Row {
            // A class written with the published optional tokens
            // (`crate::db_instances` creates on classes of the same form): still one class.
            case: "a class written with the published extra tokens",
            engine: "oracle-se2",
            class: "db.r5b.4xlarge.tpc2.mem8x",
            storage_types: PER_INSTANCE_STORAGE,
            // Oracle Standard Edition Two is offered under two licence models, so each
            // combination is offered once per licence.
            license_models: 2,
        },
        Row {
            // A class of a family that engine's control plane does not publish for a cluster
            // member at all.
            case: "a family a cluster engine does not publish",
            engine: "aurora-mysql",
            class: "db.m5.24xlarge",
            storage_types: NONE,
            license_models: 1,
        },
        Row {
            // A cluster engine publishes its class list with the sizes of each line, so a
            // size outside that list is no class of it either.
            case: "a size a cluster engine's own line does not publish",
            engine: "aurora-postgresql",
            class: "db.r5.32xlarge",
            storage_types: NONE,
            license_models: 1,
        },
        Row {
            // A cluster engine's own published class, for the other side of the rule: the
            // list it carries whole is served, with its cluster-managed storage types.
            case: "a class a cluster engine publishes",
            engine: "aurora-postgresql",
            class: "db.r6g.4xlarge",
            storage_types: CLUSTER_STORAGE,
            license_models: 1,
        },
        Row {
            case: "a value that is no DB instance class",
            engine: "mysql",
            class: "db.nonexistent",
            storage_types: NONE,
            license_models: 1,
        },
        Row {
            // The serverless capacity class is published by the engines that offer serverless
            // capacity, and names no class of an engine whose instance owns its storage.
            case: "the serverless capacity class named for a provisioned engine",
            engine: "mysql",
            class: "db.serverless",
            storage_types: NONE,
            license_models: 1,
        },
    ];

    for row in rows {
        let case = format!("{}: {} on {}", row.case, row.engine, row.class);
        let offered = all_options(
            &router,
            &case,
            &[
                ("Engine", row.engine.to_string()),
                ("DBInstanceClass", row.class.to_string()),
            ],
        )
        .await;
        if row.storage_types.is_empty() {
            assert!(
                offered.is_empty(),
                "case {case:?}: expected no option, got {} of them",
                offered.len()
            );
            continue;
        }

        assert!(
            !offered.is_empty(),
            "case {case:?}: a class a request names must be described, got an empty report"
        );
        // Every option is the class the request named, for the engine it named.
        for option in &offered {
            assert_eq!(
                (option.engine.as_str(), option.db_instance_class.as_str()),
                (row.engine, row.class),
                "case {case:?}: an option answers the request's own engine and class, got {}",
                option.xml
            );
            // The zones a caller places the instance in are the signed-for region's, and the
            // storage bounds are reported exactly where the storage is ordered per instance.
            let zones = subtrees(&option.xml, "AvailabilityZones");
            assert_eq!(
                texts(&zones[0], "Name"),
                ::service_common::aws_availability_zones::availability_zones(REGION),
                "case {case:?}: an option's zones are the signed-for region's, got {}",
                option.xml
            );
            let cluster_managed = row.storage_types == CLUSTER_STORAGE;
            let bounds = (
                optional_text(&option.xml, "MinStorageSize"),
                optional_text(&option.xml, "MaxStorageSize"),
            );
            assert_eq!(
                bounds.0.is_none() && bounds.1.is_none(),
                cluster_managed,
                "case {case:?}: storage bounds are reported exactly where the storage is \
                 ordered with the instance, got {bounds:?}"
            );
        }

        // One option per (engine version, licence model, storage type): the storage types the
        // engine publishes repeat once per version and licence, in the engine's own order.
        let versions: Vec<String> = offered
            .iter()
            .map(|option| option.engine_version.clone())
            .collect::<std::collections::BTreeSet<String>>()
            .into_iter()
            .collect();
        assert!(
            !versions.is_empty(),
            "case {case:?}: the class is offered for the engine's available versions"
        );
        assert_eq!(
            offered.len(),
            versions.len() * row.license_models * row.storage_types.len(),
            "case {case:?}: expected one option per (version, licence, storage type) over \
             {} versions, got {} options",
            versions.len(),
            offered.len()
        );
        for version in &versions {
            let reported: Vec<String> = offered
                .iter()
                .filter(|option| &option.engine_version == version)
                .filter(|option| option.license_model == offered[0].license_model)
                .map(|option| option.storage_type.clone())
                .collect();
            assert_eq!(
                reported, row.storage_types,
                "case {case:?}: {version} must be offered once per storage type the engine \
                 publishes, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_named_class_narrows_the_report_to_itself() {
    let router = emulator();

    // The unfiltered report enumerates the sample, so a filter naming a class the sample
    // tables selects exactly that class's own options out of it — and a filter naming one it
    // does not table reports options no unfiltered page carries, which is the other half of
    // the same rule.
    for (case, engine, class, in_the_sample) in [
        ("a tabled class", "mysql", "db.r5d.4xlarge", true),
        ("an untabled class", "mysql", "db.r5d.24xlarge", false),
    ] {
        let case = format!("{case}: {engine} on {class}");
        let (filtered, _) = describe(
            &router,
            &case,
            &[
                ("Engine", engine.to_string()),
                ("DBInstanceClass", class.to_string()),
            ],
        )
        .await;
        assert!(
            !filtered.is_empty(),
            "case {case:?}: the named class must be described, got an empty report"
        );
        for option in &filtered {
            assert_eq!(
                option.db_instance_class, class,
                "case {case:?}: DBInstanceClass narrows the report, got {}",
                option.xml
            );
        }

        let unfiltered = all_options(
            &router,
            &case,
            &[("Engine", engine.to_string())],
        )
        .await;
        let tabled = unfiltered
            .iter()
            .any(|option| option.db_instance_class == class);
        assert_eq!(
            tabled, in_the_sample,
            "case {case:?}: the unfiltered report enumerates the sample, so it carries this \
             class exactly when the sample tables it"
        );
    }
}
