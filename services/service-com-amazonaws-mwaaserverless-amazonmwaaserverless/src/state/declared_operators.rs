// SPDX-License-Identifier: CC0-1.0

//! Whether the OPERATOR a task declares is one the execution environment can IMPORT.
//!
//! A workflow definition "defines the workflow structure using supported Amazon Web Services
//! operators and tasks" and carries "operator configurations that are compatible with the Amazon
//! Managed Workflows for Apache Airflow Serverless execution environment"
//! (`smithy_query(query="doc", shape="CreateWorkflowRequest", member="DefinitionS3Location")`).
//! An Apache Airflow task names its operator either by the NAME of the class alone
//! (`BashOperator`) or by the fully qualified Python import path of the class that implements it
//! (`airflow.providers.standard.operators.bash.BashOperator`), and a worker given a path IMPORTS
//! it: a path whose module no installed package provides cannot be imported at all, so the task
//! declaring it never runs and the run it belongs to fails on it.
//!
//! Nothing of that is decided at CREATION: the definition is a snapshot of an Amazon S3 object,
//! taken without resolving any class in it, which is why `CreateWorkflow` accepts a definition
//! naming an operator no environment provides. The resolution happens where the task would be
//! executed ([`super::workflow_execution`]).
//!
//! # What this module decides, and what it leaves alone
//!
//! Only a declaration written as an import PATH is resolved, because only such a declaration
//! states a module to import from; a declaration that names the operator by name states no module
//! and is reported as the operator it names ([`super::workflow_execution`] reports it) without
//! anything being resolved. A path is resolved against the PACKAGES the execution environment
//! has installed ([`PROVIDED_OPERATOR_PACKAGES`]): a path under one of them names a module that
//! package provides, and a path under none of them — another provider distribution, a module of
//! the definition author's own — is one no import can find.

/// The module paths the operator classes of the execution environment live under, as a Python
/// import path spells them.
///
/// SOURCE: the package layout of Apache Airflow itself and of the provider distributions an
/// Airflow deployment runs Amazon Web Services operators from — the core distribution's own
/// `airflow.operators`, `airflow.sensors`, `airflow.decorators` and `airflow.models` modules,
///
/// * the standard provider (`apache-airflow-providers-standard`, whose modules are
///   `airflow.providers.standard.*`), the Amazon provider
///   (`apache-airflow-providers-amazon`, `airflow.providers.amazon.aws.*`), the DuckDB provider
///   (`airflow-provider-duckdb`, `airflow.providers.duckdb.*`, whose operators run the analytics
///   engine this service's SQL tasks run on) and the common SQL provider
///   (`apache-airflow-providers-common-sql`, `airflow.providers.common.sql.*`) every SQL
///   operator derives from.
///
/// A prefix rather than a class list: a package provides every module under it, so what decides
/// an import is the package the path sits in, and a class of a provided package is importable
/// whether or not this list was written before that class existed.
pub const PROVIDED_OPERATOR_PACKAGES: &[&str] = &[
    "airflow.operators.",
    "airflow.sensors.",
    "airflow.decorators.",
    "airflow.models.",
    "airflow.providers.standard.",
    "airflow.providers.amazon.aws.",
    "airflow.providers.duckdb.",
    "airflow.providers.common.sql.",
];

/// Whether `declared` is written as a Python IMPORT PATH: more than one segment, every one of
/// them a Python identifier.
///
/// The identifier check is what keeps a declaration that merely CARRIES a dot — one written with
/// punctuation or spaces, which the modelled `GenericString` admits — from being read as a path
/// to a module: only a value whose every segment could be a Python module or class name states
/// an import at all.
#[must_use]
pub fn is_import_path(declared: &str) -> bool {
    let mut segments = declared.split('.');
    let named = segments.clone().count();
    named > 1 && segments.all(is_python_identifier)
}

/// Whether `text` could be one segment of a Python import path: a non-empty name of ASCII
/// letters, digits and underscores that does not start with a digit.
fn is_python_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
}

/// Whether the execution environment can IMPORT the operator `declared` names.
///
/// `true` for every declaration that is not an import path at all — such a declaration names the
/// operator by name and states no module, so there is nothing to import — and for a path under
/// one of the packages the environment provides ([`PROVIDED_OPERATOR_PACKAGES`]). `false` only
/// for a path under none of them, which is a module no import can find.
#[must_use]
pub fn can_import(declared: &str) -> bool {
    if !is_import_path(declared) {
        return true;
    }
    PROVIDED_OPERATOR_PACKAGES
        .iter()
        .any(|package| declared.starts_with(package))
}

/// What a declared operator's family is called in the name it is declared by, for the one family
/// whose operators take a connection of their own: the analytics engine this service's SQL tasks
/// run on, whose provider and whose default connection are both named after it.
const ANALYTICS_OPERATOR_FAMILY: &str = "duckdb";

/// Whether the operator `declared` names belongs to the ANALYTICS family — the operators whose
/// declared statements this service runs on its own SQL engine
/// ([`super::declared_sql`]) and which take that engine's own connection by default
/// ([`super::declared_connections`]).
///
/// Read off the name the declaration carries, whether it names the class alone
/// (`DuckDBExecuteQueryOperator`) or the import path of that class, because both name the same
/// operator; compared without regard to ASCII case, the way a provider's own name is spelled in
/// either.
#[must_use]
pub fn is_analytics_operator(declared: &str) -> bool {
    declared
        .to_ascii_lowercase()
        .contains(ANALYTICS_OPERATOR_FAMILY)
}

#[cfg(test)]
mod tests {
    use super::{can_import, is_import_path};

    /// RULE: a declaration written as a Python import path is importable only where its module
    /// sits under a package the execution environment provides; a declaration that is not an
    /// import path states no module and is left alone.
    ///
    /// The rows span what the rule generalises over: the spelling of the declaration (a bare
    /// class name, a path under each provided package, a path under a package none provides, a
    /// value that merely carries a dot), and the kind of class at the end of a provided path
    /// (an operator, a sensor, one no list here names).
    #[test]
    fn only_a_path_under_a_provided_package_is_importable() {
        // (case, the declaration, whether the environment can import it).
        let rows: &[(&str, &str, bool)] = &[
            ("the operator named by its class alone", "BashOperator", true),
            ("a class name no package provides", "NotAnOperator", true),
            (
                "the standard provider's own path",
                "airflow.providers.standard.operators.bash.BashOperator",
                true,
            ),
            (
                "a class of a provided package this list does not name",
                "airflow.providers.standard.operators.smooth.SmoothOperator",
                true,
            ),
            (
                "a sensor of the standard provider",
                "airflow.providers.standard.sensors.filesystem.FileSensor",
                true,
            ),
            (
                "the Amazon provider's own path",
                "airflow.providers.amazon.aws.operators.s3.S3CreateObjectOperator",
                true,
            ),
            (
                "the DuckDB provider's own path",
                "airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator",
                true,
            ),
            (
                "the core distribution's own path",
                "airflow.operators.python.PythonOperator",
                true,
            ),
            (
                "a provider distribution the environment does not hold",
                "airflow.providers.microsoft.azure.operators.adls.ADLSCreateObjectOperator",
                false,
            ),
            (
                "a module of the definition author's own",
                "my_company.dags.operators.CustomOperator",
                false,
            ),
            (
                "a path under no package at all",
                "nonexistent.module.GhostOperator",
                false,
            ),
            // A value that is not an import path states no module, whichever words it carries.
            ("a value carrying a dot and a space", "v1.2 operator", true),
            ("a value that is only dots", "...", true),
        ];
        for (case, declared, expected) in rows {
            let answered = can_import(declared);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected can_import({declared:?}) to be {expected}, got \
                 {answered}"
            );
        }
    }

    /// RULE: only a value whose every dot-separated segment is a Python identifier is read as an
    /// import path.
    #[test]
    fn an_import_path_is_made_of_python_identifiers() {
        // (case, the value, whether it is read as an import path).
        let rows: &[(&str, &str, bool)] = &[
            ("one identifier", "BashOperator", false),
            ("two identifiers", "bash.BashOperator", true),
            ("a leading digit in a segment", "airflow.2operators.X", false),
            ("an empty segment", "airflow..X", false),
            ("a segment with a dash", "airflow.my-module.X", false),
            ("a segment with a space", "airflow.my module.X", false),
            ("underscores", "_private.module_one.Class_2", true),
        ];
        for (case, value, expected) in rows {
            let answered = is_import_path(value);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected is_import_path({value:?}) to be {expected}, got \
                 {answered}"
            );
        }
    }
}
