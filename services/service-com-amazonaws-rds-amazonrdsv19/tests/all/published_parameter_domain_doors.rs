// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DOMAIN a parameter's published record carries, and for the three
//! doors that have to agree about it.
//!
//! RULE: `Parameter$AllowedValues` and `Parameter$Description` are the ENGINE's published
//! record for that parameter — the values that engine admits and the engine's own
//! documentation of the setting — so they are read out of the one catalogue this front door
//! publishes per engine vocabulary and are never narrowed, widened or re-worded by this
//! emulator. One record therefore reaches every door that reports or enforces it: the
//! family-level report (`DescribeEngineDefaultParameters`), a group's own report
//! (`DescribeDBParameters`) and the domain a write is judged against
//! (`ModifyDBParameterGroup`), which admits each published bound and refuses one step past
//! it.
//!
//! The table spans what the rule generalises over rather than one parameter:
//!
//! * the engine vocabulary: the MySQL-compatible one and the PostgreSQL-compatible one;
//! * the family: three families of the MySQL-compatible vocabulary (RDS for MySQL, Aurora
//!   MySQL and RDS for MariaDB), which share ONE published record per parameter, so a
//!   published record is a fact of the engine and not of one family;
//! * the parameter: a byte-size setting whose published low bound sits ABOVE the floor the
//!   engine's own build admits (`max_allowed_packet`), two whose published range runs to the
//!   largest size the engine's 64-bit build admits (`innodb_buffer_pool_size`,
//!   `tmp_table_size`) and a PostgreSQL planner limit — so the cited row of the catalogue is
//!   ONE row of this table and the others are rows no issue named;
//! * the bound: the lowest admitted value, one below it, and — where the published ceiling
//!   fits a request — the highest admitted value and one above it.
//!
//! Where a published column is written out as a literal here it is the catalogue's own
//! published record for that parameter (`crate::engine_default_parameters` states where that
//! data comes from), so a drift in a column this suite pins, or in a door that reports it,
//! fails the suite. A row pins the published sentence as well where the catalogue states the
//! source it was transcribed from; the other rows only require that the published sentence is
//! reported at all and that both doors report the same one.
//!
//! Every call goes over the wire through the harness `db_instances.rs` owns, so each
//! assertion reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};
use crate::db_parameter_metadata::{
    create_group, entry_for, every_parameter_of, modify, INVALID_PARAMETER_VALUE,
};
use crate::engine_default_parameters::{reported, Reported};

/// One row of the table: a parameter of one family, the domain its published record carries,
/// and the bounds a write is judged against.
struct Row {
    /// What this row is about, named in every assertion.
    case: &'static str,
    /// The `DBParameterGroupFamily` the row reads the record through.
    family: &'static str,
    /// The parameter whose published record is under test.
    parameter: &'static str,
    /// `AllowedValues` as the engine publishes it, written out so a drift fails the test.
    domain: &'static str,
    /// `Description` as the engine publishes it, for a row whose published sentence the
    /// catalogue states the source of; `None` leaves the sentence unpinned and requires only
    /// that one is reported, and reported alike by both doors.
    sentence: Option<&'static str>,
    /// The lowest value the published range admits.
    low: &'static str,
    /// One step below `low`, which the published range does NOT admit.
    below: &'static str,
    /// The highest value the published range admits, with one step past it — `None` where
    /// that ceiling is the largest value the engine's 64-bit build admits, which no step
    /// past fits.
    high: Option<(&'static str, &'static str)>,
}

/// The rows: see this module's docs for what each one varies.
///
/// The pinned sentence is the engine's own published documentation of the variable, which is
/// what the published list carries: for the packet ceiling that is the GUIDANCE the engine
/// distributes with the setting — three sentences on sizing a packet — rather than a summary
/// of what the variable is, as the catalogue's own entry for this parameter records.
const ROWS: [Row; 6] = [
    Row {
        case: "the MySQL packet ceiling, whose published floor is above the engine's own",
        family: "mysql8.0",
        parameter: "max_allowed_packet",
        domain: "16777216-1073741824",
        sentence: Some(
            "This value by default is small, to catch large (possibly incorrect) packets. \
             Must be increased if using large BLOB columns or long strings. As big as \
             largest BLOB.",
        ),
        low: "16777216",
        below: "16777215",
        high: Some(("1073741824", "1073741825")),
    },
    Row {
        case: "the same parameter of an Aurora MySQL family, which shares the vocabulary",
        family: "aurora-mysql8.0",
        parameter: "max_allowed_packet",
        domain: "16777216-1073741824",
        sentence: Some(
            "This value by default is small, to catch large (possibly incorrect) packets. \
             Must be increased if using large BLOB columns or long strings. As big as \
             largest BLOB.",
        ),
        low: "16777216",
        below: "16777215",
        high: Some(("1073741824", "1073741825")),
    },
    Row {
        case: "the same parameter of a MariaDB family, which shares the vocabulary",
        family: "mariadb10.11",
        parameter: "max_allowed_packet",
        domain: "16777216-1073741824",
        sentence: Some(
            "This value by default is small, to catch large (possibly incorrect) packets. \
             Must be increased if using large BLOB columns or long strings. As big as \
             largest BLOB.",
        ),
        low: "16777216",
        below: "16777215",
        high: Some(("1073741824", "1073741825")),
    },
    Row {
        case: "a MySQL buffer whose published range runs to the 64-bit maximum",
        family: "mysql8.0",
        parameter: "innodb_buffer_pool_size",
        domain: "5242880-18446744073709551615",
        sentence: None,
        low: "5242880",
        below: "5242879",
        high: None,
    },
    Row {
        case: "a MySQL temporary-table ceiling, a byte range with the engine's own floor",
        family: "mysql5.7",
        parameter: "tmp_table_size",
        domain: "1024-18446744073709551615",
        sentence: None,
        low: "1024",
        below: "1023",
        high: None,
    },
    Row {
        case: "a PostgreSQL planner limit, the other engine vocabulary",
        family: "postgres17",
        parameter: "from_collapse_limit",
        domain: "1-2147483647",
        sentence: None,
        low: "1",
        below: "0",
        high: Some(("2147483647", "2147483648")),
    },
];

/// The record the FAMILY-level report publishes for `parameter`, selected with the one filter
/// that report supports so the answer carries that row alone.
async fn engine_default(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
    parameter: &str,
) -> Reported {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeEngineDefaultParameters",
            &[
                ("DBParameterGroupFamily", family),
                ("Filters.Filter.1.Name", "parameter-name"),
                ("Filters.Filter.1.Values.Value.1", parameter),
            ],
        )
        .await,
    );
    let entries = reported(&body);
    entry_for(case, &entries, parameter).clone()
}

/// A value outside the published range is refused, in the wording Amazon RDS refuses one
/// with, and the published domain the refusal names is the record's own.
async fn refuses(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    row: &Row,
    value: &str,
) {
    let answered = expect_error(
        case,
        modify(router, group, row.parameter, value).await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    let message = text(&answered, "Message");
    let expected = format!(
        "Value: {value} is outside of range: {} for parameter: {}",
        row.domain, row.parameter
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected the refusal to name the published domain, got {message:?}"
    );
}

/// The published record of a parameter is the engine's: both reporting doors carry the same
/// `AllowedValues` and the same `Description`, and that same domain is what a write is
/// admitted or refused against at each of its bounds.
#[tokio::test]
async fn a_parameters_published_domain_is_the_engines_at_every_door() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let published = engine_default(&router, case, row.family, row.parameter).await;
        assert_eq!(
            published.allowed_values.as_deref(),
            Some(row.domain),
            "case {case:?}: expected the engine's published domain for {}, got {published:?}",
            row.parameter
        );
        // The engine's own documentation of the setting: a row whose source the catalogue
        // states pins the published sentence, and every row requires that one is reported at
        // all rather than nothing for a parameter whose published record states one.
        if let Some(sentence) = row.sentence {
            assert_eq!(
                published.description.as_deref(),
                Some(sentence),
                "case {case:?}: expected the engine's published sentence for {}, got \
                 {published:?}",
                row.parameter
            );
        }
        assert!(
            published
                .description
                .as_deref()
                .is_some_and(|text| !text.is_empty()),
            "case {case:?}: expected {} to publish the engine's own description, got \
             {published:?}",
            row.parameter
        );

        // The group door reads the SAME record: one catalogue per engine vocabulary, so a
        // group just created reports what the family-level report reported.
        let name = format!(
            "pub-domain-{index}-{}",
            row.family.replace(['.', '_'], "-")
        );
        let group = create_group(&router, case, &name, row.family).await;
        let held = every_parameter_of(&router, case, &group).await;
        let entry = entry_for(case, &held, row.parameter);
        assert_eq!(
            (entry.allowed_values.as_deref(), entry.description.as_deref()),
            (
                published.allowed_values.as_deref(),
                published.description.as_deref()
            ),
            "case {case:?}: the two reports of {} must carry one published record, got \
             {entry:?} against {published:?}",
            row.parameter
        );

        // The published bounds are what a write is judged against: each admitted value is
        // served, and one step past the bound is refused naming that domain.
        expect_ok(case, modify(&router, &group, row.parameter, row.low).await);
        refuses(&router, case, &group, row, row.below).await;
        if let Some((high, above)) = row.high {
            expect_ok(case, modify(&router, &group, row.parameter, high).await);
            refuses(&router, case, &group, row, above).await;
        }

        // A refused write changed nothing: the group still carries the last admitted value,
        // and the published record it is judged against is unchanged.
        let after = every_parameter_of(&router, case, &group).await;
        let settled = entry_for(case, &after, row.parameter);
        let admitted = row.high.map_or(row.low, |(high, _)| high);
        assert_eq!(
            (settled.value.as_deref(), settled.allowed_values.as_deref()),
            (Some(admitted), Some(row.domain)),
            "case {case:?}: expected {} to carry the admitted value against its published \
             domain, got {settled:?}",
            row.parameter
        );
    }
}
