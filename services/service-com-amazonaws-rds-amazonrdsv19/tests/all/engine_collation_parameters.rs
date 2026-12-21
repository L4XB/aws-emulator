// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the COLLATION settings the MySQL-compatible parameter vocabulary
//! publishes, read back through both doors that report a published parameter record:
//! `DescribeEngineDefaultParameters` (the family's own list) and `DescribeDBParameters` (a
//! group of that family).
//!
//! RULE: a character set is stored as one thing and ORDERED and COMPARED as another — the
//! collation of that set — so the published parameter list of a family carries the collation
//! setting that pairs with each character-set setting it carries, as one record of the same
//! shape: the same apply type, `string` as its data type, modifiable by a caller, the engine's
//! own COLLATION table as the values it admits, and a value pinned exactly where the list pins
//! one for the character-set setting it pairs with. The two published tables hold together:
//! every collation the list admits is a collation OF a character set the same list admits, and
//! the collation it publishes for the server is a collation of the character set it publishes
//! for the server, so a client reading the rows cannot read a server ordered by a collation of
//! another character set.
//!
//! The sibling suites own the neighbouring halves: `engine_default_parameters` pins what a
//! published record carries on every row of every family, `db_parameter_catalog_text` the TEXT
//! and the FORM of the catalogue columns, and `engine_default_parameter_page_marker` the pages
//! a filtered report is served in. What is pinned HERE is that the collation half of each
//! published character-set pair exists, at both doors, and that a caller can set it.
//!
//! The tables span what the rule generalises over: two release lines of Amazon RDS for MySQL,
//! Amazon RDS for MariaDB and Aurora MySQL — families no issue cited among them — against a
//! PostgreSQL family, whose engine names no such setting and whose list therefore carries
//! none.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    PARAMETER_SOURCE_ENGINE_DEFAULT, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{emulator, expect_ok, REGION};
use crate::db_parameters::{create_group, describe, modify_in};
use crate::engine_default_parameters::{reported, row_of, walk_parameter_report, Reported};

/// The family-level report of a published list.
const FAMILY_REPORT: &str = "DescribeEngineDefaultParameters";

/// The member that report's subject is named by.
const FAMILY_MEMBER: &str = "DBParameterGroupFamily";

/// The largest page the reports admit, so each walk below takes as few pages as it can.
const WHOLE_PAGE: usize = 100;

/// The character-set settings of the MySQL-compatible vocabulary that are ORDERED by a
/// collation, each beside the collation setting that pairs with it.
///
/// Source: the published parameter list of the MySQL-compatible families, which carries the
/// session character set of a connection, the character set of the default database and the
/// server's own — and the collation of each.
const PAIRS: [(&str, &str); 3] = [
    ("character_set_connection", "collation_connection"),
    ("character_set_database", "collation_database"),
    ("character_set_server", "collation_server"),
];

/// The families whose engine speaks the MySQL vocabulary: two release lines of Amazon RDS for
/// MySQL, one of Amazon RDS for MariaDB and one of Aurora MySQL.
const MYSQL_FAMILIES: [&str; 4] = ["mysql8.0", "mysql5.7", "mariadb10.11", "aurora-mysql8.0"];

/// The contrast: a family whose engine has no such setting at all.
const OTHER_FAMILY: &str = "postgres16";

/// The character set a collation is of: the leading segment of its name, which is the set it
/// is named for — `binary`, the one collation of the `binary` character set, is named for it
/// with nothing after it.
fn character_set_of(collation: &str) -> &str {
    match collation.split_once('_') {
        Some((set, _)) => set,
        None => collation,
    }
}

/// Every row of `family`'s published list, paged to the end.
async fn published_list(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    walk_parameter_report(
        router,
        case,
        FAMILY_REPORT,
        FAMILY_MEMBER,
        family,
        WHOLE_PAGE,
    )
    .await
    .0
}

// ---------------------------------------------------------------------------
// Rule 1: every published character-set setting's collation setting is published too
// ---------------------------------------------------------------------------

/// Each family of the MySQL-compatible vocabulary publishes the collation setting that pairs
/// with each character-set setting it publishes, carrying the same kind of record — and the
/// collation the list pins for the SERVER is a collation of the character set it pins for the
/// server.
#[tokio::test]
async fn a_published_character_set_setting_publishes_the_collation_that_pairs_with_it() {
    let router = emulator();

    for family in MYSQL_FAMILIES {
        let case = format!("the published list of {family}");
        let rows = published_list(&router, &case, family).await;
        for (character_set, collation) in PAIRS {
            let case = format!("{collation} of {family}");
            let partner = row_of(&rows, character_set).unwrap_or_else(|| {
                panic!("case {case:?}: the list must carry {character_set}")
            });
            let row = row_of(&rows, collation).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the list carries {character_set}, so it must carry \
                     {collation} too"
                )
            });
            assert_eq!(
                (
                    row.apply_type.as_deref(),
                    row.data_type.as_deref(),
                    row.is_modifiable.as_deref(),
                    row.source.as_deref(),
                ),
                (
                    partner.apply_type.as_deref(),
                    Some("string"),
                    Some("true"),
                    Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
                ),
                "case {case:?}: expected the published record of a session-settable text \
                 setting, the apply type of its {character_set} partner included, got {row:?}"
            );
            assert!(
                row.description.as_deref().is_some_and(|text| !text.is_empty()),
                "case {case:?}: the published list describes this setting, got {row:?}"
            );
            assert_eq!(
                row.value.is_some(),
                partner.value.is_some(),
                "case {case:?}: the list pins a value for {collation} exactly where it pins \
                 one for {character_set}, got {:?} against {:?}",
                row.value,
                partner.value
            );

            // The domain is the engine's COLLATION table, and it holds together with the
            // character-set table its partner publishes: every collation it admits is a
            // collation of a set that table admits.
            let collations = row.allowed_values.as_deref().unwrap_or_else(|| {
                panic!("case {case:?}: the list publishes the collations it admits, got {row:?}")
            });
            let sets: Vec<&str> = partner
                .allowed_values
                .as_deref()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {character_set} publishes the sets it admits, got \
                         {partner:?}"
                    )
                })
                .split(',')
                .collect();
            let named: Vec<&str> = collations.split(',').collect();
            assert!(
                named.len() >= sets.len(),
                "case {case:?}: every character set is collated by at least one collation, so \
                 the collation table is no shorter than the {} sets, got {}",
                sets.len(),
                named.len()
            );
            for value in &named {
                assert!(
                    sets.contains(&character_set_of(value)),
                    "case {case:?}: {value} is collated for the character set \
                     {:?}, which {character_set} does not publish",
                    character_set_of(value)
                );
            }
            for set in &sets {
                assert!(
                    named.iter().any(|value| character_set_of(value) == *set),
                    "case {case:?}: the character set {set} the list admits must be collated by \
                     a collation the list admits"
                );
            }
        }

        // The server's pair, read as one: the published collation belongs to the published
        // character set, so a client reading both rows reads one server configuration.
        let case = format!("the server pair of {family}");
        let set = row_of(&rows, "character_set_server")
            .and_then(|row| row.value.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the list pins the server character set"));
        let collation = row_of(&rows, "collation_server")
            .and_then(|row| row.value.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the list pins the server collation"));
        assert!(
            collation.starts_with(&format!("{set}_")),
            "case {case:?}: expected a collation of the published character set {set:?}, got \
             {collation:?}"
        );
    }

    // The contrast: an engine with no such setting publishes neither half of any pair.
    let case = format!("the published list of {OTHER_FAMILY}");
    let rows = published_list(&router, &case, OTHER_FAMILY).await;
    for (character_set, collation) in PAIRS {
        assert!(
            row_of(&rows, character_set).is_none() && row_of(&rows, collation).is_none(),
            "case {case:?}: this engine names neither {character_set} nor {collation}, so its \
             list carries neither"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: a group of the family reports the same record, and a caller may set it
// ---------------------------------------------------------------------------

/// A group of a MySQL-compatible family reports each collation setting with the family's own
/// published record, and a value a caller writes to one is read back under the caller's own
/// source with that same record around it.
#[tokio::test]
async fn a_group_reports_the_published_collation_record_and_keeps_what_a_caller_sets() {
    let router = emulator();

    for (index, family) in MYSQL_FAMILIES.into_iter().enumerate() {
        let case = format!("a group of {family}");
        let published = published_list(&router, &case, family).await;
        let group = create_group(&router, &case, &format!("collations-{index}"), family).await;

        let body = expect_ok(
            &case,
            describe(
                &router,
                &group,
                &[("Source", PARAMETER_SOURCE_ENGINE_DEFAULT.to_string())],
            )
            .await,
        );
        let group_rows = reported(&body);
        for (_, collation) in PAIRS {
            let case = format!("{collation} of {family}");
            let family_row = row_of(&published, collation)
                .unwrap_or_else(|| panic!("case {case:?}: the family publishes this setting"));
            let group_row = row_of(&group_rows, collation).unwrap_or_else(|| {
                panic!("case {case:?}: a group of the family reports this setting")
            });
            assert_eq!(
                (
                    group_row.value.as_deref(),
                    group_row.description.as_deref(),
                    group_row.apply_type.as_deref(),
                    group_row.data_type.as_deref(),
                    group_row.allowed_values.as_deref(),
                    group_row.is_modifiable.as_deref(),
                ),
                (
                    family_row.value.as_deref(),
                    family_row.description.as_deref(),
                    family_row.apply_type.as_deref(),
                    family_row.data_type.as_deref(),
                    family_row.allowed_values.as_deref(),
                    family_row.is_modifiable.as_deref(),
                ),
                "case {case:?}: the group reports the family's own published record, got \
                 {group_row:?} against {family_row:?}"
            );
        }

        // A collation a caller writes is kept, which is what makes the setting worth
        // publishing: the value is the caller's and every other column stays the family's.
        let written = "utf8mb4_general_ci";
        let (status, body) = modify_in(
            &router,
            REGION,
            &group,
            &[("collation_connection", written, None)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published setting admits a collation of the engine, got {body}"
        );
        let body = expect_ok(
            &case,
            describe(
                &router,
                &group,
                &[("Source", PARAMETER_SOURCE_USER.to_string())],
            )
            .await,
        );
        let row = row_of(&reported(&body), "collation_connection")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the caller's own setting is reported"));
        assert_eq!(
            (row.value.as_deref(), row.source.as_deref()),
            (Some(written), Some(PARAMETER_SOURCE_USER)),
            "case {case:?}: expected the caller's collation under the caller's source, got \
             {row:?}"
        );
    }
}
