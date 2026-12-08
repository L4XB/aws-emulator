// SPDX-License-Identifier: CC0-1.0

//! The orderable-option catalog the shared `rds` Query front door publishes for an engine a
//! SIBLING control plane owns: the classes that control plane offers, the capacity it offers
//! them with, and the capability answers its own catalog holds.
//!
//! The rule under test: `DescribeOrderableDBInstanceOptions` publishes, per engine version,
//! one option per (DB instance class, storage type) the ENGINE's own control plane offers —
//! every family-and-size class of its published table and the serverless CAPACITY class
//! beside them — each carrying that control plane's own capability answers, narrowed by what
//! the CLASS offers; a class the table does not name is published for no storage type at all,
//! and the capacity class, which is not placed per zone, carries no Availability Zone list.
//!
//! The rows below drive the rule over what it generalises over rather than over one request:
//! every family of the document engine's table crossed with the smallest and largest size
//! each one publishes, the sizes NEIGHBOURING those its lines stop at (one step past each
//! bound), the two storage types it is ordered with, three of its published releases, and
//! both the family-and-size form and the capacity form of a class. A class of a family
//! another control plane of the same door publishes is a row too, so "offered" cannot be
//! satisfied by offering everything.
//!
//! Every call goes over the wire through the same harness the sibling suites use
//! (`crate::db_instances::emulator`), so what is asserted is what a client reads.

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text, texts};

/// The engine whose own control plane publishes the class table under test, as its `Engine`
/// member spells it ("Valid values: docdb").
const DOCUMENT_ENGINE: &str = "docdb";

/// The serverless CAPACITY class, which has no family-and-size form.
const SERVERLESS_CLASS: &str = "db.serverless";

/// One family of the engine's published table: the family part of a `db.<family>.<size>`
/// class, the smallest and largest size it publishes, and a size one step OUTSIDE its own
/// range — the size below the smallest it offers or above the largest, which is what a client
/// reading a neighbouring size would order.
struct Family {
    family: &'static str,
    smallest: &'static str,
    largest: &'static str,
    outside: &'static str,
}

/// Every family the document engine's own table publishes, with its published bounds.
///
/// Source: the table the emulator holds that catalog in
/// (`service_common::docdb_engine_catalog::INSTANCE_FAMILIES`): the two burstable `medium`
/// classes, the Intel memory-optimised `r5` line from `large` to `24xlarge`, the Graviton
/// `r6g` line from `large` to `16xlarge`, the NVMe-backed `r6gd` line from `xlarge` to
/// `16xlarge` and the current `r8g` line from `large` to `48xlarge`. The `outside` column is a
/// size of the same family the line does not reach — `large` for the NVMe line, which opens at
/// `xlarge`, and the next size up for the lines that stop earlier than their own generation
/// does.
const FAMILIES: &[Family] = &[
    Family {
        family: "t3",
        smallest: "medium",
        largest: "medium",
        outside: "large",
    },
    Family {
        family: "t4g",
        smallest: "medium",
        largest: "medium",
        outside: "small",
    },
    Family {
        family: "r5",
        smallest: "large",
        largest: "24xlarge",
        outside: "32xlarge",
    },
    Family {
        family: "r6g",
        smallest: "large",
        largest: "16xlarge",
        outside: "24xlarge",
    },
    Family {
        family: "r6gd",
        smallest: "xlarge",
        largest: "16xlarge",
        outside: "large",
    },
    Family {
        family: "r8g",
        smallest: "large",
        largest: "48xlarge",
        outside: "medium",
    },
];

/// A family of another control plane of the same door, which the document engine's table does
/// not name: the Graviton generation between the two the document engine publishes, offered
/// for this door's own Aurora engines and for the graph engine.
const FAMILY_OF_ANOTHER_CONTROL_PLANE: &str = "r7g";

/// The releases of that engine the rows are read for: its oldest line, the release a create
/// without an `EngineVersion` runs, and its newest line, so the rule is read over the engine's
/// release range rather than over one version. Read from the shared catalog, so a release
/// added to it moves these rows with it.
fn released_versions() -> Vec<String> {
    let published: Vec<&str> = ::service_common::docdb_engine_catalog::engine_versions()
        .map(|row| row.version)
        .collect();
    let oldest = published.first().copied().unwrap_or_default();
    let newest = published.last().copied().unwrap_or_default();
    let mut versions = vec![
        oldest.to_string(),
        ::service_common::docdb_engine_catalog::DEFAULT_ENGINE_VERSION.to_string(),
        newest.to_string(),
    ];
    versions.dedup();
    versions
}

/// The storage types an option of that engine is offered with, in the order the engine's own
/// value list publishes them.
fn storage_types() -> Vec<String> {
    ::service_common::docdb_engine_catalog::STORAGE_TYPES
        .iter()
        .map(|storage_type| (*storage_type).to_string())
        .collect()
}

/// The options the report answers for one (engine version, class) of the document engine.
async fn options_for(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    version: &str,
    class: &str,
) -> Vec<String> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeOrderableDBInstanceOptions",
            &[
                ("Engine", DOCUMENT_ENGINE),
                ("EngineVersion", version),
                ("DBInstanceClass", class),
            ],
        )
        .await,
    );
    subtrees(&body, "OrderableDBInstanceOption")
}

#[tokio::test]
async fn every_class_the_document_engines_table_publishes_is_offered_once_per_storage_type() {
    let router = emulator();
    let expected_types = storage_types();

    for version in released_versions() {
        for family in FAMILIES {
            // The bounds of the family's own range, and one size outside it. A size inside
            // the range is offered once per storage type; one outside is offered for none.
            let rows = [
                (format!("db.{}.{}", family.family, family.smallest), true),
                (format!("db.{}.{}", family.family, family.largest), true),
                (format!("db.{}.{}", family.family, family.outside), false),
            ];
            for (class, offered) in rows {
                let case = format!("{version} {class}");
                let found = options_for(&router, &case, &version, &class).await;
                let reported: Vec<String> = found
                    .iter()
                    .map(|option| text(option, "StorageType"))
                    .collect();
                let want = match offered {
                    true => expected_types.clone(),
                    false => Vec::new(),
                };
                assert_eq!(
                    reported, want,
                    "case {case:?}: expected the storage types {want:?} this class is \
                     orderable with, got {reported:?}"
                );
                for option in &found {
                    let named = (
                        text(option, "Engine"),
                        text(option, "EngineVersion"),
                        text(option, "DBInstanceClass"),
                    );
                    assert_eq!(
                        named,
                        (
                            DOCUMENT_ENGINE.to_string(),
                            version.clone(),
                            class.clone()
                        ),
                        "case {case:?}: an option answers the engine, release and class the \
                         request named, got {named:?}"
                    );
                }
            }
        }

        // A class of a family only ANOTHER control plane of the same door publishes is
        // offered for no storage type of this engine, whatever size it names.
        for size in ["large", "16xlarge"] {
            let class = format!("db.{FAMILY_OF_ANOTHER_CONTROL_PLANE}.{size}");
            let case = format!("{version} {class}");
            let found = options_for(&router, &case, &version, &class).await;
            assert!(
                found.is_empty(),
                "case {case:?}: this engine's table does not name that family, so no option \
                 of it is offered, got {found:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_serverless_capacity_class_is_offered_without_a_zone_list() {
    let router = emulator();
    let expected_types = storage_types();

    for version in released_versions() {
        // The capacity form of a class and the family-and-size form, read side by side: both
        // are offered once per storage type, and only the family-and-size one is placed per
        // Availability Zone.
        for (class, placed_in_zones) in [
            (SERVERLESS_CLASS.to_string(), false),
            ("db.r8g.large".to_string(), true),
        ] {
            let case = format!("{version} {class}");
            let found = options_for(&router, &case, &version, &class).await;
            let reported: Vec<String> = found
                .iter()
                .map(|option| text(option, "StorageType"))
                .collect();
            assert_eq!(
                reported, expected_types,
                "case {case:?}: the class is offered once per storage type, got {reported:?}"
            );
            for option in &found {
                let zones = texts(option, "Name");
                assert_eq!(
                    !zones.is_empty(),
                    placed_in_zones,
                    "case {case:?}: a family-and-size class is offered in the Region's zones \
                     and the capacity class in none, got {zones:?}"
                );
                // The capacity the class is ordered with is the one mode this engine's own
                // catalog publishes for a cluster member of it, whichever form the class takes.
                let modes = subtrees(option, "SupportedEngineModes");
                let named: Vec<String> = modes.iter().flat_map(|list| texts(list, "member")).collect();
                assert_eq!(
                    named,
                    ::service_common::docdb_engine_catalog::ENGINE_MODES
                        .iter()
                        .map(|mode| (*mode).to_string())
                        .collect::<Vec<String>>(),
                    "case {case:?}: an option reports the capacity modes this engine's \
                     catalog publishes, got {named:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_capability_an_option_reports_is_the_one_the_class_offers() {
    let router = emulator();

    // The capability that turns on the CLASS rather than the engine: a global cluster of this
    // engine is built from memory-optimised cluster members, so a burstable class is not one
    // a member of one is ordered in. Read over a burstable class and a memory-optimised class
    // of each of the engine's memory-optimised lines, so the rule is asserted over the class
    // set and not over one class.
    let rows: [(&str, bool); 6] = [
        ("db.t3.medium", false),
        ("db.t4g.medium", false),
        ("db.r5.large", true),
        ("db.r6g.16xlarge", true),
        ("db.r6gd.xlarge", true),
        ("db.r8g.48xlarge", true),
    ];
    let version = ::service_common::docdb_engine_catalog::DEFAULT_ENGINE_VERSION;

    for (class, in_a_global_cluster) in rows {
        let case = format!("{version} {class}");
        let found = options_for(&router, &case, version, class).await;
        assert!(
            !found.is_empty(),
            "case {case:?}: the class is one this engine's table publishes, so it must be \
             offered"
        );
        for option in &found {
            assert_eq!(
                text(option, "SupportsGlobalDatabases"),
                in_a_global_cluster.to_string(),
                "case {case:?}: expected the answer this class offers, got {option}"
            );
            // The capabilities the ENGINE answers for every class of it, whatever the class:
            // its cluster owns the storage and the readers, and a member of it is only ever
            // part of a cluster.
            for (member, value) in [
                ("MultiAZCapable", "false"),
                ("ReadReplicaCapable", "false"),
                ("SupportsClusters", "true"),
                ("SupportsStorageEncryption", "true"),
                ("LicenseModel", "na"),
            ] {
                assert_eq!(
                    optional_text(option, member),
                    Some(value.to_string()),
                    "case {case:?}: {member} is the engine's own answer for every class of \
                     it, got {option}"
                );
            }
        }
    }
}
