// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the facts the REFERENCE CATALOGUE reports answer with, over the four
//! reports this suite covers: the orderable DB instance options, the major engine versions, the
//! Serverless v2 platform versions and the engine-default parameters.
//!
//! The rules under test, each asserted over a TABLE spanning what it generalises over rather
//! than over one recorded response:
//!
//! 1. A bound a storage type publishes belongs to THAT type: an option ordered with a
//!    provisioned-IOPS type reports the IOPS window and the IOPS-to-GiB ratio its own type
//!    publishes, and a type that provisions no IOPS reports neither. The rows span every
//!    storage type an instance of a provisioned-storage engine is ordered with.
//! 2. `DBMajorEngineVersion$SupportedEngineLifecycles` is reported on EVERY row, and is EMPTY
//!    for an engine/major pair whose support windows nothing publishes — an engine that
//!    publishes no lifecycle at all, and an open-source family whose own support dates the
//!    engine's release calendar does not state. The rows span both kinds and the families that
//!    do publish windows.
//! 3. A Serverless v2 platform version's description is the capacity ceiling it offers for THAT
//!    ENGINE, plus the performance improvement that engine's catalog publishes for the version
//!    — so an engine that publishes no improvement for a version describes it by its ceiling
//!    alone. The rows span every engine that runs on the platform and every release of it.
//! 4. A family's engine-default parameters are its engine's published list in ascending
//!    `ParameterName` order, so the report OPENS with the names that sort first, and each entry
//!    is reported under the source its value comes from. The rows span two release lines of one
//!    engine and a second engine of the same vocabulary, since a line carries only the entries
//!    its own release has.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, so every
//! assertion reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};
use crate::engine_default_parameters::reported;

// ---------------------------------------------------------------------------
// 1. The IOPS bounds of a provisioned-IOPS storage type
// ---------------------------------------------------------------------------

/// What one storage type publishes about provisioned IOPS: whether it takes any, and — where it
/// does — the window one DB instance may provision and the IOPS-to-GiB ratio its volume admits.
///
/// Source: the "Amazon RDS DB instance storage" section of the Amazon RDS User Guide, which
/// publishes the provisioned-IOPS range and the IOPS-to-GiB ratio per storage type: General
/// Purpose SSD `gp3` takes provisioned IOPS from its 3,000 baseline, and the two Provisioned
/// IOPS SSD types run to 256,000 IOPS at the ratio each of them publishes — up to 50 IOPS per
/// GiB for `io1` and up to 1,000 for `io2` Block Express. `gp2` derives its IOPS
/// from the volume size and `standard` (magnetic) configures none, so neither is ordered with
/// provisioned IOPS at all.
struct IopsRule {
    storage_type: &'static str,
    /// `MinIopsPerDbInstance` / `MaxIopsPerDbInstance`, absent for a type that takes none.
    per_instance: Option<(i64, i64)>,
    /// `MinIopsPerGib` / `MaxIopsPerGib`, absent for the same types.
    per_gib: Option<(f64, f64)>,
}

/// Every storage type an instance of a provisioned-storage engine is ordered with, with the
/// bounds that type publishes.
const IOPS_RULES: [IopsRule; 4] = [
    IopsRule {
        storage_type: "gp2",
        per_instance: None,
        per_gib: None,
    },
    IopsRule {
        storage_type: "gp3",
        per_instance: Some((3_000, 64_000)),
        per_gib: Some((0.5, 500.0)),
    },
    IopsRule {
        storage_type: "io1",
        per_instance: Some((1_000, 256_000)),
        per_gib: Some((0.5, 50.0)),
    },
    IopsRule {
        storage_type: "io2",
        per_instance: Some((1_000, 256_000)),
        per_gib: Some((0.5, 1_000.0)),
    },
];

/// The (engine, DB instance class) pairs the IOPS rule is read over: two engines whose DB
/// instance keeps its own storage, on classes of different families — the class is not part of
/// what a storage type publishes, so the same bounds answer on either.
const IOPS_CASES: [(&str, &str); 3] = [
    ("mysql", "db.m5.large"),
    ("postgres", "db.r5d.4xlarge"),
    ("mariadb", "db.t4g.micro"),
];

/// A reported `<Double>`-valued member, parsed, or `None` where the row carries no such member.
fn optional_double(xml: &str, member: &str) -> Option<f64> {
    optional_text(xml, member).map(|reported| {
        reported
            .parse::<f64>()
            .unwrap_or_else(|_| panic!("{member} must be a number, got {reported:?}"))
    })
}

/// The same for an integer-valued member.
fn optional_int(xml: &str, member: &str) -> Option<i64> {
    optional_text(xml, member).map(|reported| {
        reported
            .parse::<i64>()
            .unwrap_or_else(|_| panic!("{member} must be a whole number, got {reported:?}"))
    })
}

#[tokio::test]
async fn a_storage_type_publishes_its_own_provisioned_iops_bounds() {
    let router = emulator();

    for (engine, class) in IOPS_CASES {
        let case = format!("{engine} {class}");
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeOrderableDBInstanceOptions",
                &[
                    ("Engine", engine.to_string()),
                    ("DBInstanceClass", class.to_string()),
                    ("MaxRecords", "100".to_string()),
                ],
            )
            .await,
        );
        let options = subtrees(&body, "OrderableDBInstanceOption");
        assert!(
            !options.is_empty(),
            "case {case:?}: the class is one this service offers, so it must be reported"
        );

        for rule in &IOPS_RULES {
            let rows: Vec<&String> = options
                .iter()
                .filter(|option| text(option, "StorageType") == rule.storage_type)
                .collect();
            assert!(
                !rows.is_empty(),
                "case {case:?}: the class is ordered with {}, got {:?}",
                rule.storage_type,
                options
                    .iter()
                    .map(|option| text(option, "StorageType"))
                    .collect::<Vec<_>>()
            );
            for option in rows {
                let case = format!("{case} {}", rule.storage_type);
                assert_eq!(
                    text(option, "SupportsIops"),
                    rule.per_instance.is_some().to_string(),
                    "case {case:?}: expected SupportsIops {}, got {option}",
                    rule.per_instance.is_some()
                );
                let reported_per_instance = (
                    optional_int(option, "MinIopsPerDbInstance"),
                    optional_int(option, "MaxIopsPerDbInstance"),
                );
                let expected_per_instance = match rule.per_instance {
                    Some((low, high)) => (Some(low), Some(high)),
                    None => (None, None),
                };
                assert_eq!(
                    reported_per_instance, expected_per_instance,
                    "case {case:?}: expected the published Min/MaxIopsPerDbInstance \
                     {expected_per_instance:?}, got {reported_per_instance:?}"
                );
                let reported_per_gib = (
                    optional_double(option, "MinIopsPerGib"),
                    optional_double(option, "MaxIopsPerGib"),
                );
                let expected_per_gib = match rule.per_gib {
                    Some((low, high)) => (Some(low), Some(high)),
                    None => (None, None),
                };
                assert_eq!(
                    reported_per_gib, expected_per_gib,
                    "case {case:?}: expected the published Min/MaxIopsPerGib \
                     {expected_per_gib:?}, got {reported_per_gib:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. The lifecycle list of a major engine version
// ---------------------------------------------------------------------------

/// One row of the lifecycle table: the case, the engine, the major engine version, and how many
/// support windows the published calendar gives it.
type LifecycleRow = (&'static str, &'static str, &'static str, usize);

/// The families the lifecycle rule is read over: an open-source family offered both windows, the
/// one open-source engine offered standard support alone, a family whose support dates the
/// engine's release calendar does not state, and a commercial engine, which publishes no
/// lifecycle at all.
const LIFECYCLE_ROWS: [LifecycleRow; 5] = [
    ("an engine offered Extended Support", "postgres", "17", 2),
    ("another one, of the other open-source family", "mysql", "8.0", 2),
    ("the engine offered standard support alone", "mariadb", "10.11", 1),
    ("a family whose support dates are unpublished", "aurora-mysql", "8.4", 0),
    ("a commercial engine", "sqlserver-se", "15.00", 0),
];

#[tokio::test]
async fn every_major_engine_version_reports_its_lifecycle_list() {
    let router = emulator();

    for (row, engine, major, windows) in LIFECYCLE_ROWS {
        let case = format!("{row} ({engine} {major})");
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBMajorEngineVersions",
                &[
                    ("Engine", engine.to_string()),
                    ("MajorEngineVersion", major.to_string()),
                ],
            )
            .await,
        );
        let families = subtrees(&body, "DBMajorEngineVersion");
        let family = match families.as_slice() {
            [family] => family.clone(),
            other => panic!("case {case:?}: expected exactly this family, got {other:?}"),
        };
        // The member is reported on EVERY row: "no published window" is an empty list, which a
        // caller can tell from a value, rather than a member the answer left out.
        assert_eq!(
            subtrees(&family, "SupportedEngineLifecycles").len(),
            1,
            "case {case:?}: every row reports its lifecycle list, got {family}"
        );
        assert_eq!(
            subtrees(&family, "SupportedEngineLifecycle").len(),
            windows,
            "case {case:?}: expected {windows} published support window(s), got {family}"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. The description of a Serverless v2 platform version
// ---------------------------------------------------------------------------

/// One engine that runs on the Serverless v2 platform: the engine, the unit its capacity is
/// measured in where a description names a ceiling, and the performance improvement its catalog
/// publishes per platform version as `(version, whole percent)`.
///
/// Source: the platform-version catalogue each engine's own control plane publishes. The Aurora
/// engines' capacity is measured in Aurora Capacity Units and their third and current releases
/// each published an improvement over the release before it; Amazon DocumentDB measures its
/// capacity in DocumentDB Capacity Units and publishes an improvement for its current release
/// alone; Amazon Neptune measures its capacity in Neptune Capacity Units and publishes none.
struct PlatformEngineRule {
    engine: &'static str,
    capacity_unit: &'static str,
    improvements: &'static [(&'static str, u32)],
}

/// Every engine whose platform versions this report publishes.
const PLATFORM_ENGINE_RULES: [PlatformEngineRule; 4] = [
    PlatformEngineRule {
        engine: "aurora-postgresql",
        capacity_unit: "ACUs",
        improvements: &[("3", 30), ("4", 30)],
    },
    PlatformEngineRule {
        engine: "aurora-mysql",
        capacity_unit: "ACUs",
        improvements: &[("3", 30), ("4", 30)],
    },
    PlatformEngineRule {
        engine: "docdb",
        capacity_unit: "DCUs",
        improvements: &[("4", 35)],
    },
    PlatformEngineRule {
        engine: "neptune",
        capacity_unit: "NCUs",
        improvements: &[],
    },
];

/// Every platform version one engine publishes, retired ones included.
async fn platform_versions(
    router: &MultiServiceRouter,
    case: &str,
    engine: &str,
) -> Vec<(String, String, f64)> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeServerlessV2PlatformVersions",
            &[
                ("Engine", engine.to_string()),
                ("IncludeAll", "true".to_string()),
                ("MaxRecords", "100".to_string()),
            ],
        )
        .await,
    );
    let Some(list) = subtrees(&body, "ServerlessV2PlatformVersions").first().cloned() else {
        return Vec::new();
    };
    subtrees(&list, "member")
        .into_iter()
        .map(|entry| {
            let support = subtrees(&entry, "ServerlessV2FeaturesSupport")
                .first()
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: every entry reports its limits"));
            let ceiling = text(&support, "MaxCapacity");
            let ceiling = ceiling.parse::<f64>().unwrap_or_else(|_| {
                panic!("case {case:?}: expected a number of capacity units, got {ceiling:?}")
            });
            (
                text(&entry, "ServerlessV2PlatformVersion"),
                text(&entry, "ServerlessV2PlatformVersionDescription"),
                ceiling,
            )
        })
        .collect()
}

#[tokio::test]
async fn a_platform_version_is_described_by_what_its_engine_publishes_for_it() {
    let router = emulator();

    for rule in PLATFORM_ENGINE_RULES {
        let engine = rule.engine;
        let reported = platform_versions(&router, engine, engine).await;
        assert!(
            !reported.is_empty(),
            "case {engine:?}: the engine runs on the platform, so it must publish versions"
        );
        for (version, description, ceiling) in &reported {
            let case = format!("{engine} platform version {version}");
            let mut expected = format!(
                "Version {version} offering scaling up to {ceiling:.0} {}",
                rule.capacity_unit
            );
            if let Some((_, percent)) = rule
                .improvements
                .iter()
                .find(|(published, _)| published == version)
            {
                let previous = version
                    .parse::<u32>()
                    .unwrap_or_else(|_| panic!("case {case:?}: a version is a whole number"))
                    - 1;
                expected.push_str(&format!(
                    ", and performance improvement up to {percent}% compared to version \
                     {previous}"
                ));
            }
            assert_eq!(
                description, &expected,
                "case {case:?}: expected the description {expected:?}, got {description:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 4. The head of a family's engine-default parameter list
// ---------------------------------------------------------------------------

/// The names that sort first in the PostgreSQL vocabulary's published default-parameter list,
/// each with the engine release line from which the list carries it (`""` for an entry every
/// line carries).
///
/// Source: the published default parameters of an Amazon RDS for PostgreSQL family, which is the
/// engine's own settings catalogue: the command that writes the server configuration file, which
/// the engine added in its 17 line; the name a connection reports itself by; the archiving
/// module the managed service loads, which the engine added in its 15 line; the switch that
/// turns write-ahead-log archiving on; the switch for NULL elements in arrays; and the time a
/// client has to authenticate in.
const POSTGRES_HEAD: [(&str, &str); 6] = [
    ("allow_alter_system", "17"),
    ("application_name", ""),
    ("archive_library", "15"),
    ("archive_mode", ""),
    ("array_nulls", ""),
    ("authentication_timeout", ""),
];

/// The families the head is read over: the current line of the engine, an earlier line of the
/// same engine — which carries neither of the entries a later release added — and the second
/// engine of the same vocabulary.
const POSTGRES_FAMILIES: [&str; 3] = ["postgres17", "postgres14", "aurora-postgresql16"];

/// Whether the family version `version` names a release line at or past `release`, read on the
/// components the family's own version carries — the comparison a published release column of a
/// parameter is read by.
fn line_carries(version: &str, release: &str) -> bool {
    let line: u32 = version.parse().unwrap_or(0);
    let from: u32 = release.parse().unwrap_or(0);
    line >= from
}

#[tokio::test]
async fn a_familys_engine_defaults_open_at_the_names_that_sort_first() {
    let router = emulator();

    for family in POSTGRES_FAMILIES {
        let body = expect_ok(
            family,
            call(
                &router,
                "DescribeEngineDefaultParameters",
                &[
                    ("DBParameterGroupFamily", family.to_string()),
                    ("MaxRecords", "100".to_string()),
                ],
            )
            .await,
        );
        let rows = reported(&body);
        let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let version: String = family
            .chars()
            .skip_while(|character| !character.is_ascii_digit())
            .collect();
        let expected: Vec<String> = POSTGRES_HEAD
            .iter()
            .filter(|(_, from)| from.is_empty() || line_carries(&version, from))
            .map(|(name, _)| (*name).to_string())
            .collect();
        assert_eq!(
            names.iter().take(expected.len()).cloned().collect::<Vec<_>>(),
            expected,
            "case {family:?}: the report is in parameter-name order, so it opens with \
             {expected:?}, got {names:?}"
        );
        // An entry a later release added is not among an earlier line's parameters at all.
        for (name, from) in POSTGRES_HEAD {
            if from.is_empty() || line_carries(&version, from) {
                continue;
            }
            assert!(
                !names.iter().any(|reported| reported == name),
                "case {family:?}: {name} is published from the {from} line, so this line \
                 carries no entry for it, got {names:?}"
            );
        }

        // The archiving module's value is taken from the engine installation the managed
        // service owns, so the report sources it `system` where the line carries it; every
        // other head entry runs at the engine's own default.
        for row in &rows {
            let expected_source = if row.name == "archive_library" {
                "system"
            } else {
                "engine-default"
            };
            if !POSTGRES_HEAD.iter().any(|(name, _)| *name == row.name) {
                continue;
            }
            assert_eq!(
                row.source.as_deref(),
                Some(expected_source),
                "case {family:?}: {} is reported under the source its value comes from, got {:?}",
                row.name,
                row.source
            );
        }
    }
}
