// SPDX-License-Identifier: CC0-1.0

//! The UNDERLYING TABLE a configured table points at: the dataset behind a
//! `TableReference`, and which of its columns this service can resolve.
//!
//! `ConfiguredTable$allowedColumns` is "the columns of the underlying table that can be
//! used by collaborations or analysis rules", so a column named there has to be a column
//! that table HAS. Which columns it has is resolved where the referenced dataset's schema
//! lives, one arm per member of the `TableReference` union:
//!
//! * `glue` names a Data Catalog table, whose columns (the ones its storage descriptor
//!   declares, plus its partition keys, which are columns of the dataset too) are read
//!   from that catalog's own store — the same read the rows of a protected query are
//!   planned from ([`super::protected_query_run`]);
//! * `snowflake` carries the schema itself, in `SnowflakeTableReference$tableSchema`, so
//!   the columns it declares are the table's columns as this service is told them;
//! * `athena` and `databricks` name a dataset in a store this emulator holds nothing of,
//!   so its columns are unknown here and nothing can be diffed against them.
//!
//! An unknown schema is [`None`] rather than an empty column list: "this service cannot
//! say" is not "the table has no columns", and only a resolved schema can refuse anything.
//!
//! The same resolution answers what each column's TYPE is
//! ([`underlying_column_types`]) — the type a relation reports for a column is the type the
//! dataset behind it declares, read here rather than assumed.

use super::*;

/// What a column list is diffed against: the underlying table's NAME, as the reference
/// carries it, and the columns it declares.
#[derive(Debug, Clone)]
pub struct UnderlyingTable {
    /// `GlueTableReference$tableName` / `SnowflakeTableReference$tableName` — the name the
    /// refusal reports the table by.
    pub name: String,
    /// The column names the referenced dataset declares, in the order it declares them.
    pub columns: Vec<String>,
}

impl UnderlyingTable {
    /// The columns of `allowed` this table does NOT declare, each named once, in the order
    /// `allowed` names them.
    ///
    /// Column names are matched without regard to ASCII case, the way the columns of a
    /// catalog relation are matched when a query's statement is planned over it
    /// ([`super::protected_query_run`]), so a list that differs from the catalog only in
    /// case names the same columns. Each side is case-folded ONCE into a set, so the work is
    /// linear in the two lists rather than their product — the same shape as
    /// [`super::analysis_rule_columns_outside_allowed`]. An empty answer is a consistent
    /// list — "nothing to refuse".
    pub fn columns_outside(&self, allowed: &[String]) -> Vec<String> {
        let declared: HashSet<String> = self
            .columns
            .iter()
            .map(|column| column.to_ascii_lowercase())
            .collect();
        let mut outside = Vec::new();
        let mut seen = HashSet::new();
        for column in allowed {
            let folded = column.to_ascii_lowercase();
            if !declared.contains(&folded) && seen.insert(folded) {
                outside.push(column.clone());
            }
        }
        outside
    }
}

/// The underlying table `reference` points at, where this service can resolve its
/// columns, and `None` where it cannot (see the module docs).
pub fn underlying_table<Eng: Send + Sync + 'static>(
    engine: &Eng,
    reference: &TableReference,
) -> Option<UnderlyingTable> {
    match reference {
        TableReference::Glue(glue) => {
            let columns = catalog_table_columns(engine, &glue.database_name, &glue.table_name)?;
            Some(UnderlyingTable {
                name: glue.table_name.clone(),
                columns,
            })
        }
        TableReference::Snowflake(snowflake) => {
            let SnowflakeTableSchema::V1(declared) = &snowflake.table_schema;
            Some(UnderlyingTable {
                name: snowflake.table_name.clone(),
                columns: declared
                    .iter()
                    .map(|column| column.column_name.clone())
                    .collect(),
            })
        }
        // Nothing here holds the schema of an Athena or a Databricks dataset.
        TableReference::Athena(_) | TableReference::Databricks(_) => None,
    }
}

/// The TYPE the dataset behind `reference` declares for each of its columns, keyed by the
/// column's name folded to lowercase.
///
/// `Column$type` is "the type of the column" of the relation a configured table
/// contributes, and that type is a property of the dataset the table points at, not of the
/// Clean Rooms request: it is therefore read where that dataset's schema lives, the same
/// one arm per `TableReference` member [`underlying_table`] resolves the column NAMES
/// through — the Data Catalog's own store for a `glue` reference (the type each of its
/// columns, and each of its partition keys, declares), `SnowflakeTableReference$tableSchema`
/// for a `snowflake` one, and nothing for an `athena` or `databricks` dataset this emulator
/// holds no schema of.
///
/// Names are folded the way the columns of a catalog relation are matched everywhere else
/// here (see [`UnderlyingTable::columns_outside`]), so an allowed column that differs from
/// the dataset's spelling only in case still reads as the column it names. A column the
/// dataset declares no type for is absent from the map rather than carrying a type nothing
/// declared.
pub fn underlying_column_types<Eng: Send + Sync + 'static>(
    engine: &Eng,
    reference: &TableReference,
) -> HashMap<String, String> {
    let declared: Vec<(String, String)> = match reference {
        TableReference::Glue(glue) => {
            catalog_table_column_types(engine, &glue.database_name, &glue.table_name)
                .unwrap_or_default()
        }
        TableReference::Snowflake(snowflake) => {
            let SnowflakeTableSchema::V1(columns) = &snowflake.table_schema;
            columns
                .iter()
                .map(|column| (column.column_name.clone(), column.column_type.clone()))
                .collect()
        }
        // Nothing here holds the schema of an Athena or a Databricks dataset.
        TableReference::Athena(_) | TableReference::Databricks(_) => Vec::new(),
    };
    declared
        .into_iter()
        .filter(|(_, column_type)| !column_type.trim().is_empty())
        .map(|(name, column_type)| (name.to_ascii_lowercase(), column_type))
        .collect()
}

/// The `(column name, declared type)` pairs the Data Catalog table
/// `database_name`.`table_name` holds — its storage descriptor's columns followed by its
/// partition keys, which are columns of the dataset too — read from the catalog's own
/// store, and `None` when the catalog holds no such table.
///
/// A catalog column whose type the catalog itself leaves absent carries the empty string
/// here, which [`underlying_column_types`] drops: the catalog declared no type for it.
fn catalog_table_column_types<Eng: Send + Sync + 'static>(
    engine: &Eng,
    database_name: &str,
    table_name: &str,
) -> Option<Vec<(String, String)>> {
    let catalog = ::service_com_amazonaws_glue_awsglue::state::service_state(engine)?;
    // What the catalog holds for this table is read under ITS guard only, and nothing of
    // this service's store is touched while that guard is held.
    let held = {
        let store = catalog.lock();
        store
            .database_in_any_region(caller_account_id(), database_name)
            .and_then(|database| {
                database
                    .tables
                    .get(&::service_com_amazonaws_glue_awsglue::state::fold_name(
                        table_name,
                    ))
            })
            .cloned()
    }?;
    Some(
        held.storage_descriptor
            .as_ref()
            .and_then(|storage| storage.columns.clone())
            .unwrap_or_default()
            .into_iter()
            .chain(held.partition_keys.clone().unwrap_or_default())
            .map(|column| (column.name, column.r#type.unwrap_or_default()))
            .collect(),
    )
}

/// The columns the Data Catalog table `database_name`.`table_name` declares, read from the
/// catalog's own store, and `None` when the catalog holds no such table or the table
/// declares no column at all — neither of which says a column does not exist.
///
/// The same ONE read of the catalog [`catalog_table_column_types`] makes, taken for the
/// column NAMES: a column is a name and a type the catalog holds together, so neither is
/// read out of a second lookup that could disagree with the first.
fn catalog_table_columns<Eng: Send + Sync + 'static>(
    engine: &Eng,
    database_name: &str,
    table_name: &str,
) -> Option<Vec<String>> {
    let columns: Vec<String> = catalog_table_column_types(engine, database_name, table_name)?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    (!columns.is_empty()).then_some(columns)
}

/// What the service says when a configured table's `allowedColumns` would name columns the
/// underlying table does not have.
///
/// The sentence states which columns of the list the table does not have and the remedy.
/// Its two variable parts are the underlying table's name ([`UnderlyingTable::name`]) and
/// the offending column names, as the request spelled them, rendered bracketed and comma
/// separated ([`UnderlyingTable::columns_outside`]).
pub fn allowed_columns_outside_underlying_table_message(
    table_name: &str,
    columns: &[String],
) -> String {
    format!(
        "The following columns in the allowedColumns list do not exist in the underlying \
         table {table_name}: [{}]. Review the schema and try again.",
        columns.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// The Data Catalog database the table below lives in.
    const DATABASE: &str = "underlying_columns_db";

    /// The catalog table the configured tables below reference, and the columns it declares:
    /// one spelled in mixed case, because a Data Catalog column name is not constrained to
    /// one case and a column list naming it in another case names the same column.
    const CATALOG_TABLE: &str = "purchases";
    const DECLARED_COLUMNS: [(&str, &str); 2] =
        [("customer_id", "bigint"), ("Segment", "string")];

    /// The partition key that table declares: "the partition keys for the dataset underlying
    /// this schema" are columns of the dataset, so `allowedColumns` may name them.
    const PARTITION_KEY: &str = "event_day";

    /// Register [`CATALOG_TABLE`] in the Data Catalog, through Glue's own writes.
    async fn given_catalog_table(emulator: &Emulator) {
        let (status, answered) = emulator
            .glue(
                "CreateDatabase",
                json!({ "DatabaseInput": { "Name": DATABASE } }),
            )
            .await;
        assert_eq!(status, 200, "setup: CreateDatabase answered {answered}");
        let columns: Vec<Value> = DECLARED_COLUMNS
            .iter()
            .map(|(name, column_type)| json!({ "Name": name, "Type": column_type }))
            .collect();
        let (status, answered) = emulator
            .glue(
                "CreateTable",
                json!({
                    "DatabaseName": DATABASE,
                    "TableInput": {
                        "Name": CATALOG_TABLE,
                        "TableType": "EXTERNAL_TABLE",
                        "StorageDescriptor": { "Columns": columns },
                        "PartitionKeys": [{ "Name": PARTITION_KEY, "Type": "string" }],
                    },
                }),
            )
            .await;
        assert_eq!(status, 200, "setup: CreateTable answered {answered}");
    }

    /// A `CreateConfiguredTable` body over the catalog table `table`, allowing `columns`.
    fn create_body(name: &str, table: &str, columns: &[&str]) -> Value {
        json!({
            "name": name,
            "tableReference": { "glue": { "tableName": table, "databaseName": DATABASE } },
            "allowedColumns": columns,
            "analysisMethod": "DIRECT_QUERY",
        })
    }

    /// The refusal a list naming columns the catalog table does not declare earns.
    fn assert_refusal(case: &str, status: u16, body: &Value, absent: &[&str]) {
        assert_eq!(
            status, 400,
            "case {case:?}: a list naming columns the catalog table does not declare is \
             refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        let absent: Vec<String> = absent.iter().map(|column| (*column).to_string()).collect();
        assert_eq!(
            error_message(body),
            super::allowed_columns_outside_underlying_table_message(CATALOG_TABLE, &absent),
            "case {case:?}: expected the absent-column sentence, got {body}"
        );
        assert_eq!(
            body["reason"].as_str(),
            Some(crate::state::VALIDATION_REASON_INVALID_CONFIGURATION),
            "case {case:?}: expected reason INVALID_CONFIGURATION, got {body}"
        );
    }

    /// RULE: `ConfiguredTable$allowedColumns` are "the columns of the underlying table that
    /// can be used by collaborations or analysis rules", so every column the list names has
    /// to be a column the referenced dataset HAS. For a `glue` reference that dataset is a
    /// Data Catalog table, and its columns are the ones Glue's own store holds for it — the
    /// columns its storage descriptor declares and its partition keys, which are columns of
    /// the dataset too. A create, or an update, whose list names a column that table does
    /// not declare is refused with the modelled 400 naming the table and those columns, and
    /// persists nothing; a list naming only columns it declares is accepted, whatever case
    /// each is spelled in.
    #[tokio::test]
    async fn allowed_columns_are_judged_against_the_catalog_table_the_reference_names() {
        let case = "catalog-judged allowed columns";
        let emulator = Emulator::new();
        given_catalog_table(&emulator).await;

        // Every column the catalog table holds — the declared ones in the case the list may
        // spell them in, and its partition key — is a column the list may name.
        let accepted = ["customer_id", "segment", PARTITION_KEY];
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(create_body("catalog_table", CATALOG_TABLE, &accepted)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateConfiguredTable 200, got {status} with {created}"
        );
        assert_eq!(
            created["configuredTable"]["allowedColumns"],
            json!(accepted),
            "case {case:?}: the create must persist the list it carried, got {created}"
        );
        let id = at(&created, "/configuredTable/id").to_string();

        // An update naming a column the catalog table does not declare is refused, and
        // writes nothing: the read still serves the stored list.
        let (status, refused) = emulator
            .cleanrooms(
                "PATCH",
                &format!("/configuredTables/{id}"),
                Some(json!({ "allowedColumns": ["customer_id", "loyalty_tier"] })),
            )
            .await;
        assert_refusal(case, status, &refused, &["loyalty_tier"]);
        let (status, read) = emulator
            .cleanrooms("GET", &format!("/configuredTables/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetConfiguredTable 200, got {status} with {read}"
        );
        assert_eq!(
            read["configuredTable"]["allowedColumns"],
            json!(accepted),
            "case {case:?}: a refused update must leave the stored list alone, got {read}"
        );

        // An update that narrows the list to columns the table declares is applied.
        let narrowed = ["segment"];
        let (status, updated) = emulator
            .cleanrooms(
                "PATCH",
                &format!("/configuredTables/{id}"),
                Some(json!({ "allowedColumns": narrowed })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateConfiguredTable 200, got {status} with {updated}"
        );
        let (status, read) = emulator
            .cleanrooms("GET", &format!("/configuredTables/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetConfiguredTable 200, got {status} with {read}"
        );
        assert_eq!(
            read["configuredTable"]["allowedColumns"],
            json!(narrowed),
            "case {case:?}: the read must report the list the update carried, got {read}"
        );

        // A create naming columns the table does not declare is refused the same way, and
        // persists nothing: the configured table it would have minted is not there to read.
        let (status, refused) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(create_body(
                    "absent_columns",
                    CATALOG_TABLE,
                    &["loyalty_tier", "segment", "lifetime_value"],
                )),
            )
            .await;
        assert_refusal(case, status, &refused, &["loyalty_tier", "lifetime_value"]);
        assert!(
            refused.get("configuredTable").is_none(),
            "case {case:?}: a refused create answers with no configured table, got {refused}"
        );
    }

    /// RULE: a reference naming a table the catalog does not hold refuses nothing —
    /// "unknown" is not "absent", and only a resolved schema can refuse a column.
    #[tokio::test]
    async fn a_reference_to_a_table_the_catalog_does_not_hold_refuses_no_column() {
        let case = "no catalog entry";
        let emulator = Emulator::new();
        given_catalog_table(&emulator).await;

        let allowed = ["loyalty_tier", "lifetime_value"];
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(create_body("absent_table", "no_such_table", &allowed)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateConfiguredTable 200, got {status} with {created}"
        );
        assert_eq!(
            created["configuredTable"]["allowedColumns"],
            json!(allowed),
            "case {case:?}: the create must persist the list it carried, got {created}"
        );
    }
}
