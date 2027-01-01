// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the domain a PostgreSQL audit-extension parameter admits, at BOTH
//! parameter-group levels.
//!
//! The rule under test: a parameter-group write is refused with `InvalidParameterValue`, and
//! changes nothing, when a submitted `ParameterValue` falls outside the `AllowedValues` the
//! parameter's published record carries — element-wise for a parameter whose published
//! `DataType` is a list, where the element outside the set is what the refusal names — and is
//! stored, readable back as the caller's own value, exactly where the whole of it is inside
//! that set. Both halves read the ONE published record, so the domain a report publishes for a
//! parameter can never disagree with the values a write admits for it.
//!
//! Every call goes over the wire as a real awsQuery form POST against the service mounted on a
//! `MultiServiceRouter`, and every assertion reads the XML the emulator answered with: the
//! values come back out of the store through `DescribeDBParameters` and
//! `DescribeDBClusterParameters` rather than out of the request.
//!
//! The table spans the class the rule generalises over: one setting of the extension at each
//! published `DataType` its settings take (a list of keywords, an enumeration of them, and a
//! boolean), over both group levels and over both PostgreSQL-compatible engines' families. The
//! extension's OTHER booleans are not repeated here: `boolean_parameter_value` beside this suite
//! tables every boolean parameter of every catalog this front door publishes, so they are driven
//! there by the record this change added rather than by a row of their own.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    DATA_TYPE_BOOLEAN, DATA_TYPE_LIST, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, REGION};
use crate::engine_default_parameters::{reported, row_of, Reported};
// The level a row drives, the create that makes a group of it and the one row a group's report
// carries for a parameter: read from the suite that owns them rather than copied, so every suite
// of this target drives a group of either level through the one writer and the one reader.
use crate::parameter_value_source_of_a_setting::{create, one_row, Level};

/// The error code Amazon RDS answers a value it cannot serve for a parameter with: the Query
/// API's common client error, which no modelled error list of these operations carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The groups the rule is asserted over: both levels, and at the instance level both
/// PostgreSQL-compatible engines' families, so the rule is read off the published record rather
/// than off one family's name.
const GROUPS: [(&str, Level, &str); 3] = [
    (
        "an RDS for PostgreSQL DB parameter group",
        Level::Instance,
        "postgres17",
    ),
    (
        "an Aurora PostgreSQL DB parameter group",
        Level::Instance,
        "aurora-postgresql16",
    ),
    (
        "an Aurora PostgreSQL DB cluster parameter group",
        Level::Cluster,
        "aurora-postgresql16",
    ),
];

/// One setting of the audit extension, with the published domain its record carries and the
/// values inside and outside that domain.
#[derive(Debug, Clone, Copy)]
struct Setting {
    /// The parameter name, as the engine's own namespace spells it.
    name: &'static str,
    /// The `DataType` its published record carries, which decides how a submitted value is read
    /// and how a refusal is worded.
    data_type: &'static str,
    /// The `AllowedValues` its published record carries, which is the domain a submitted value
    /// is held to and the domain every report of the parameter publishes.
    allowed: &'static str,
    /// Values the whole of which is inside that domain: `(case, value)`.
    admitted: &'static [(&'static str, &'static str)],
    /// Values outside it, with the PART of the value the refusal names:
    /// `(case, value, rejected part)`.
    refused: &'static [(&'static str, &'static str, &'static str)],
}

/// The statement classes session audit logging selects, which the parameter publishes as its
/// `AllowedValues`: each audited class, the two keywords naming none and all of them, and the
/// subtraction spelling of every class.
///
/// Source: the audit extension's own documentation of `pgaudit.log`, which lists the classes it
/// takes and states that a class is subtracted by prefacing it with a `-` sign — the same
/// string the service publishes in `Parameter$AllowedValues`
/// (`smithy_query(query="doc", shape="Parameter", member="AllowedValues")`: "Specifies the
/// valid range of values for the parameter").
const LOG_CLASSES: &str =
    "ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write";

/// The log levels the extension writes an audit entry at, as its own documentation of
/// `pgaudit.log_level` lists them: every level of the engine below an error.
const LOG_LEVELS: &str = "debug5,debug4,debug3,debug2,debug1,info,notice,warning,log";

/// The two values a boolean parameter of this service publishes, as every boolean entry of the
/// published catalogs writes them.
const BOOLEAN_VALUES: &str = "0,1";

/// The settings the rule is asserted over: ONE of the extension's settings at each published
/// `DataType` its settings take, each with values inside and outside its own domain. The
/// boolean row is the one the recorded request named; the extension's other booleans carry the
/// same published domain and are driven by the suite that tables every boolean parameter of
/// every catalog (`boolean_parameter_value`), so they are not given a second row here.
const SETTINGS: &[Setting] = &[
    Setting {
        name: "pgaudit.log",
        data_type: DATA_TYPE_LIST,
        allowed: LOG_CLASSES,
        admitted: &[
            ("the keyword naming no class", "none"),
            ("the keyword naming them all", "all"),
            ("one class", "ddl"),
            ("several classes", "read,write"),
            ("classes with one subtracted", "ddl,role,-misc"),
            ("a bare subtraction", "-write"),
            (
                "every audited class",
                "ddl,function,misc,read,role,write",
            ),
            ("classes spelled in another case", "DDL,Role"),
            ("a selection written with spaces", "read, write"),
        ],
        refused: &[
            ("a class of no such set", "schema", "schema"),
            ("such a class inside a published selection", "ddl,schema", "schema"),
            (
                "an unknown class subtracted",
                "ddl,role,-select",
                "-select",
            ),
            (
                "the subtraction spelling of a keyword that is not a class",
                "-all",
                "-all",
            ),
            ("a statement keyword of the engine's own logging", "select", "select"),
            (
                "a selection written with the wrong separator",
                "ddl;role",
                "ddl;role",
            ),
        ],
    },
    Setting {
        name: "pgaudit.log_catalog",
        data_type: DATA_TYPE_BOOLEAN,
        allowed: BOOLEAN_VALUES,
        admitted: &[("off", "0"), ("on", "1")],
        refused: &[
            ("a word that is no boolean", "maybe", "maybe"),
            ("the other spelling of the switch", "on", "on"),
            ("a number past the two it admits", "2", "2"),
        ],
    },
    Setting {
        name: "pgaudit.log_level",
        data_type: "string",
        allowed: LOG_LEVELS,
        admitted: &[
            ("the level it logs at by default", "log"),
            ("the first published level", "debug5"),
            ("a level inside the published set", "notice"),
            ("the last published level before the default", "warning"),
            ("a level spelled in another case", "NOTICE"),
        ],
        refused: &[
            ("a level past the published set", "fatal", "fatal"),
            ("the severest level of the engine", "panic", "panic"),
            (
                "the level an audit entry may not abort on",
                "error",
                "error",
            ),
            (
                "a debug level the engine does not have",
                "debug6",
                "debug6",
            ),
        ],
    },
];

/// Set one parameter on `group` at `level`, answered as it came back — every row of this suite
/// is about whether the write is taken at all, so neither outcome is asserted here.
async fn modify(
    router: &MultiServiceRouter,
    level: Level,
    group: &str,
    name: &str,
    value: &str,
) -> (u16, String) {
    match level {
        Level::Instance => {
            crate::db_parameters::modify_in(router, REGION, group, &[(name, value, None)]).await
        }
        Level::Cluster => {
            crate::cluster_parameter_groups::modify(router, group, name, value, None).await
        }
    }
}

/// The row `group`'s report carries for `name` among the parameters a CALLER set, or `None`
/// where the group carries no setting of its own for it.
///
/// Read under `Source` `user`, which is the half of the group's report its own settings are.
async fn reported_setting(
    router: &MultiServiceRouter,
    level: Level,
    case: &str,
    group: &str,
    name: &str,
) -> Option<Reported> {
    one_row(router, level, case, group, name, Some(PARAMETER_SOURCE_USER)).await
}

/// How Amazon RDS words the refusal of `rejected` for `setting`: the boolean data type's own
/// sentence where the TYPE is what bounds the value, and otherwise the sentence naming the
/// rejected part, the parameter and its published domain.
fn refusal_message(setting: &Setting, rejected: &str) -> String {
    if setting.data_type == DATA_TYPE_BOOLEAN {
        format!("Invalid boolean value: {rejected}")
    } else {
        format!(
            "Invalid parameter value: {rejected} for: {} allowed values are: {}",
            setting.name, setting.allowed
        )
    }
}

/// Every audit-extension setting is held to its own published domain by both write operations:
/// a value inside it is stored and read back as the caller's own, and a value outside it is
/// refused by naming the part at fault, leaving the group carrying what it carried.
#[tokio::test]
async fn an_audit_parameter_is_held_to_the_domain_its_published_record_carries() {
    let router = emulator();

    for (index, (group_case, level, family)) in GROUPS.into_iter().enumerate() {
        let group = create(
            &router,
            level,
            group_case,
            &format!("emu-pgaudit-values-{index}"),
            family,
        )
        .await;

        for setting in SETTINGS {
            // A value inside the published domain is stored, and the group reports it as the
            // caller's own beside the very record it was held to.
            for (row, value) in setting.admitted {
                let case = format!("{group_case}: {} = {value:?} ({row})", setting.name);
                expect_ok(&case, modify(&router, level, &group, setting.name, value).await);
                let reported =
                    reported_setting(&router, level, &case, &group, setting.name)
                        .await
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: expected the group to report the parameter it set"
                            )
                        });
                assert_eq!(
                    reported.value.as_deref(),
                    Some(*value),
                    "case {case:?}: expected the group to report the submitted value, got \
                     {reported:?}"
                );
                assert_eq!(
                    reported.source.as_deref(),
                    Some(PARAMETER_SOURCE_USER),
                    "case {case:?}: expected the value to be reported as the caller's, got \
                     {reported:?}"
                );
                // The record the write was held to is the record the read publishes.
                assert_eq!(
                    reported.data_type.as_deref(),
                    Some(setting.data_type),
                    "case {case:?}: expected DataType {:?}, got {reported:?}",
                    setting.data_type
                );
                assert_eq!(
                    reported.allowed_values.as_deref(),
                    Some(setting.allowed),
                    "case {case:?}: expected AllowedValues {:?}, got {reported:?}",
                    setting.allowed
                );
            }

            // The value the group carries while each refusal below is made: the last admitted
            // one written above.
            let carried = setting
                .admitted
                .last()
                .map(|(_, value)| (*value).to_string());

            for (row, value, rejected) in setting.refused {
                let case = format!("{group_case}: {} = {value:?} ({row})", setting.name);
                let answered = expect_error(
                    &case,
                    modify(&router, level, &group, setting.name, value).await,
                    400,
                    INVALID_PARAMETER_VALUE,
                );
                let expected = refusal_message(setting, rejected);
                let message = text(&answered, "Message");
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                let stored = reported_setting(&router, level, &case, &group, setting.name)
                    .await
                    .and_then(|reported| reported.value);
                assert_eq!(
                    stored, carried,
                    "case {case:?}: a refused value must leave the group as it was, got \
                     {stored:?}"
                );
            }
        }
    }
}

/// The row the family's engine-default report carries for `name`, read through the one filter
/// that report supports.
async fn reported_engine_default(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
    name: &str,
) -> Option<Reported> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeEngineDefaultParameters",
            &[
                ("DBParameterGroupFamily", family),
                ("Filters.Filter.1.Name", "parameter-name"),
                ("Filters.Filter.1.Values.Value.1", name),
            ],
        )
        .await,
    );
    row_of(&reported(&body), name).cloned()
}

/// A family of either PostgreSQL-compatible engine publishes the audit extension's settings as
/// its own engine defaults, each with the domain a write of that parameter is held to: ONE
/// published record, so the report and the refusal can never disagree about what the parameter
/// admits.
#[tokio::test]
async fn the_published_defaults_carry_the_domain_a_write_is_held_to() {
    let router = emulator();

    for (group_case, _, family) in GROUPS {
        for setting in SETTINGS {
            let case = format!("{group_case}: {family} publishes {}", setting.name);
            let reported = reported_engine_default(&router, &case, family, setting.name)
                .await
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the family to publish the parameter")
                });
            assert_eq!(
                reported.data_type.as_deref(),
                Some(setting.data_type),
                "case {case:?}: expected DataType {:?}, got {reported:?}",
                setting.data_type
            );
            assert_eq!(
                reported.allowed_values.as_deref(),
                Some(setting.allowed),
                "case {case:?}: expected AllowedValues {:?}, got {reported:?}",
                setting.allowed
            );
            assert_eq!(
                reported.is_modifiable.as_deref(),
                Some("true"),
                "case {case:?}: expected the parameter to be modifiable, got {reported:?}"
            );
        }
    }
}
