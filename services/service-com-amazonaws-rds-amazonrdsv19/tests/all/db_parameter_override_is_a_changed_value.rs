// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH of a DB parameter group's settings are OVERRIDES — the question
//! a `DescribeDBParameters` read narrowed to `Source` `user` answers.
//!
//! RULE: `Parameter$Source` is "the source of the parameter value", so a parameter is reported
//! under the caller's source exactly where the group's stored value DIFFERS from the value that
//! parameter's published record carries. A parameter group is a delta over the values its family
//! publishes, and a setting that writes the very value already published is no delta: the value
//! in force is still the published one and still comes from the source that published it, so such
//! a setting leaves the parameter in the published half of the report and the caller's half
//! carries nothing for it. A parameter the published half carries no value for at all — one the
//! engine autosizes at startup, or a name the family's published list has no record of — has no
//! published value a setting could repeat, so every setting for it is the caller's.
//!
//! What this suite pins, and the sibling suites do not: the EMPTINESS of the caller's half as a
//! whole after a group has been modified (the read a client makes to ask "has this group been
//! customised?"), and the PARTITION of a filled group's whole report across the three sources.
//! `parameter_value_source_of_a_setting` pins one named row's source before and after a write,
//! `db_parameter_written_value_is_kept` that the value is kept byte for byte, and
//! `db_parameter_user_report_composition` the pages and the `Marker` of the caller's half.
//!
//! The tables span what the rule generalises over: NAMED rows over four engine vocabularies and
//! the forms a published value takes (a default published as a FORMULA over the DB instance
//! class's hardware, a word enumeration, a boolean switch, a numeric range, a value the managed
//! SERVICE supplies rather than the engine, and a record whose published value is the FAMILY's
//! own), then the same class DERIVED from two families' whole published catalogues, with every
//! value read from the catalogue the report itself serves rather than written out here.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    published_db_parameter, published_spec_for_family, ClusterParameterSpec,
    PARAMETER_SOURCE_ENGINE_DEFAULT, PARAMETER_SOURCE_SYSTEM, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{emulator, expect_ok, REGION};
use crate::db_parameter_catalog_rows::{an_admitted_value, page, write_all, writable};
use crate::db_parameters::{create_group, modify_in};
use crate::engine_default_parameters::{published_source, Reported};

/// One named row: the case, the family and the parameter whose published value a caller writes.
type Row = (&'static str, &'static str, &'static str);

/// The named rows.
///
/// Source of every parameter: the published parameter list of its family — the catalogue
/// `DescribeEngineDefaultParameters` reports — out of which this suite reads each row's published
/// VALUE, so no row can pass on a value baked into the test.
const ROWS: [Row; 6] = [
    // The InnoDB buffer pool, whose published default is a FORMULA over the instance class's
    // hardware rather than a number.
    (
        "a default published as a formula over the instance class",
        "mysql8.0",
        "innodb_buffer_pool_size",
    ),
    // A word enumeration, on the same vocabulary.
    (
        "a word enumeration",
        "mysql8.0",
        "binlog_row_image",
    ),
    // A parameter whose published value the managed SERVICE supplies, so the half the setting
    // leaves it in is that source's rather than the engine's.
    (
        "a value the managed service supplies",
        "mysql8.0",
        "binlog_format",
    ),
    // A boolean switch of another engine's vocabulary.
    (
        "a boolean switch of another engine's vocabulary",
        "mariadb10.11",
        "slow_query_log",
    ),
    // A numeric run published as a range.
    (
        "an integer run published as a range",
        "mysql8.4",
        "innodb_flush_neighbors",
    ),
    // The one record whose published value MOVES with the engine version, so the value a setting
    // is compared against is the family's own.
    (
        "a record whose published value is the family's own",
        "postgres16",
        "rds.force_ssl",
    ),
];

/// The families the derived table is read from: two engine vocabularies whose whole published
/// catalogues drive the partition.
const DERIVED_FAMILIES: [&str; 2] = ["mysql8.0", "mariadb10.11"];

/// How many parameters of a derived family's catalogue the partition is driven over: enough to
/// carry settings of both kinds either side of a page boundary, and small enough to keep the
/// walk to a handful of requests.
const DERIVED_SETTINGS: usize = 24;

/// Every row of `group`'s report under `source`, paged to the end.
///
/// The sibling suites read ONE row through the `parameter-name` filter or page the caller's half
/// at a named `MaxRecords`; what is wanted here is the whole of one source's half, so the walk is
/// over this report's own pages.
async fn half(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    source: Option<&str>,
) -> Vec<Reported> {
    let mut rows: Vec<Reported> = Vec::new();
    let mut marker: Option<String> = None;
    // A page carries a hundred rows by default and the longest published catalogue of this front
    // door is well inside sixteen of them; the loop is bounded so a marker that never clears
    // fails rather than hangs.
    for _ in 0..16 {
        let mut extra: Vec<(&str, String)> = Vec::new();
        if let Some(source) = source {
            extra.push(("Source", source.to_string()));
        }
        if let Some(marker) = &marker {
            extra.push(("Marker", marker.clone()));
        }
        let (page_rows, next) = page(router, case, group, &extra).await;
        rows.extend(page_rows);
        marker = next;
        if marker.is_none() {
            return rows;
        }
    }
    panic!("case {case:?}: the parameter report of {group} never finished paging");
}

/// The parameter names `rows` carries, sorted.
fn names(rows: &[Reported]) -> Vec<String> {
    let mut names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    names.sort_unstable();
    names
}

/// The row `rows` carries for `name`, if any.
fn row_for<'a>(rows: &'a [Reported], name: &str) -> Option<&'a Reported> {
    rows.iter().find(|row| row.name == name)
}

/// The record `family` publishes for `name`, resolved for that family — a record the engine moved
/// between versions reads as that family's own release carries it.
fn published(family: &str, name: &str) -> ClusterParameterSpec {
    let spec = published_db_parameter(family, name)
        .unwrap_or_else(|| panic!("{family} must publish a record for {name}"));
    published_spec_for_family(family, spec)
}

// ---------------------------------------------------------------------------
// Rule 1: a setting that repeats the published value leaves the caller's half empty
// ---------------------------------------------------------------------------

/// For each named row: a group whose only setting writes the very value its family publishes
/// reports an EMPTY caller's half — the group holds no override at all — while its whole report
/// still carries that parameter once, at the published value, under the source that value comes
/// from. A second write, of a value the parameter admits that differs from the published one,
/// then makes the parameter the caller's and the caller's half exactly that one row.
#[tokio::test]
async fn a_setting_that_repeats_the_published_value_is_no_override() {
    let router = emulator();

    for (index, (case, family, name)) in ROWS.into_iter().enumerate() {
        let case = format!("{case} ({family} {name})");
        let spec = published(family, name);
        let published_value = spec.default_value;
        assert!(
            !published_value.is_empty(),
            "case {case:?}: this row is about a parameter its family publishes a value for, got \
             {spec:?}"
        );
        let own_value = an_admitted_value(&spec);
        assert!(
            own_value != published_value,
            "case {case:?}: the second write must differ from the published value \
             {published_value:?}, got {own_value:?}"
        );
        let source = published_source(name);
        let group = create_group(&router, &case, &format!("emu-no-override-{index}"), family).await;

        // Writing the value the family already publishes.
        expect_ok(
            &case,
            modify_in(&router, REGION, &group, &[(name, published_value, None)]).await,
        );
        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        assert!(
            own.is_empty(),
            "case {case:?}: a setting repeating the published value overrides nothing, so the \
             caller's half is empty, got {:?}",
            names(&own)
        );
        let whole = half(&router, &case, &group, None).await;
        let carried = row_for(&whole, name);
        assert_eq!(
            carried.map(|row| (row.value.as_deref(), row.source.as_deref())),
            Some((Some(published_value), Some(source))),
            "case {case:?}: the whole report carries the value in force under the source it \
             comes from, got {carried:?}"
        );
        assert_eq!(
            whole.iter().filter(|row| row.name == name).count(),
            1,
            "case {case:?}: a parameter is reported once, under the one source its value comes \
             from, got {:?}",
            whole
                .iter()
                .filter(|row| row.name == name)
                .collect::<Vec<&Reported>>()
        );
        let published_half = half(&router, &case, &group, Some(source)).await;
        assert!(
            row_for(&published_half, name).is_some(),
            "case {case:?}: the published half carries the parameter the setting left to it, got \
             {:?}",
            names(&published_half)
        );

        // …and then a value of the caller's own, which the group DOES override with.
        expect_ok(
            &case,
            modify_in(&router, REGION, &group, &[(name, &own_value, None)]).await,
        );
        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        assert_eq!(
            own.iter()
                .map(|row| (row.name.clone(), row.value.clone(), row.source.clone()))
                .collect::<Vec<(String, Option<String>, Option<String>)>>(),
            vec![(
                name.to_string(),
                Some(own_value.clone()),
                Some(PARAMETER_SOURCE_USER.to_string())
            )],
            "case {case:?}: the caller's half is exactly the parameter the group now overrides"
        );
        let published_half = half(&router, &case, &group, Some(source)).await;
        assert!(
            row_for(&published_half, name).is_none(),
            "case {case:?}: the sources partition the group's parameters, so {source:?} carries \
             it no more"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the sources partition a filled group's whole report
// ---------------------------------------------------------------------------

/// The same class DERIVED from two whole published catalogues: a group filled with settings of
/// both kinds reports the caller's half as exactly the settings that override a published value,
/// the published halves as exactly the rest of its family's list, and every parameter once —
/// each at the value in force.
#[tokio::test]
async fn the_sources_partition_a_filled_groups_report() {
    let router = emulator();

    for (index, family) in DERIVED_FAMILIES.into_iter().enumerate() {
        let case = format!("the whole published catalogue of {family}");
        // Every other parameter is written with the value its family publishes and the rest with
        // a value of the caller's own, so the group carries settings of both kinds. A parameter
        // the catalogue publishes no value for cannot repeat one, so it joins the overriding
        // half.
        let mut repeating: Vec<&str> = Vec::new();
        let mut overriding: Vec<&str> = Vec::new();
        let mut unvalued = 0usize;
        let mut written: Vec<(String, String)> = Vec::new();
        for (position, (spec, own_value)) in
            writable(family).into_iter().take(DERIVED_SETTINGS).enumerate()
        {
            let published = published_spec_for_family(family, spec);
            let repeat = position % 2 == 0 && !published.default_value.is_empty();
            if published.default_value.is_empty() {
                unvalued += 1;
            }
            let value = if repeat {
                repeating.push(spec.name);
                published.default_value.to_string()
            } else {
                overriding.push(spec.name);
                own_value
            };
            written.push((spec.name.to_string(), value));
        }
        assert!(
            !repeating.is_empty() && !overriding.is_empty() && unvalued > 0,
            "case {case:?}: the derived table must span both kinds of setting and carry a \
             parameter the catalogue publishes no value for, got {} repeating, {} overriding and \
             {unvalued} unvalued",
            repeating.len(),
            overriding.len()
        );

        let group = create_group(&router, &case, &format!("emu-partition-{index}"), family).await;
        write_all(&router, &case, &group, &written).await;

        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        let mut expected = overriding.clone();
        expected.sort_unstable();
        assert_eq!(
            names(&own),
            expected
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: the caller's half is exactly the settings that override a published \
             value"
        );
        for (name, value) in &written {
            if overriding.contains(&name.as_str()) {
                let row = row_for(&own, name);
                assert_eq!(
                    row.and_then(|row| row.value.clone()),
                    Some(value.clone()),
                    "case {case:?}: {name} is reported at the value the caller wrote, got {row:?}"
                );
            }
        }

        // The three halves PARTITION the whole report: every row of it is in exactly one of
        // them, and nothing is in two.
        let whole = half(&router, &case, &group, None).await;
        let engine = half(
            &router,
            &case,
            &group,
            Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
        )
        .await;
        let system = half(&router, &case, &group, Some(PARAMETER_SOURCE_SYSTEM)).await;
        let mut halves: Vec<String> = own
            .iter()
            .chain(engine.iter())
            .chain(system.iter())
            .map(|row| row.name.clone())
            .collect();
        halves.sort_unstable();
        let mut once = halves.clone();
        once.dedup();
        assert_eq!(
            halves, once,
            "case {case:?}: no parameter is reported under two sources at once"
        );
        assert_eq!(
            halves,
            names(&whole),
            "case {case:?}: the three halves together are the whole report"
        );
        // And a setting that repeats a published value is in the published half, at that value.
        for name in &repeating {
            let row = row_for(&engine, name).or_else(|| row_for(&system, name));
            assert_eq!(
                row.and_then(|row| row.value.clone()),
                Some(published(family, name).default_value.to_string()),
                "case {case:?}: {name} repeats the published value, so the published half \
                 carries it at that value, got {row:?}"
            );
        }
    }
}
