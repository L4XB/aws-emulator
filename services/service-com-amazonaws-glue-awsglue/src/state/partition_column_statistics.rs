// SPDX-License-Identifier: CC0-1.0

//! The statistics the catalog holds for the columns of ONE PARTITION, and how a request that
//! addresses them resolves the partition they belong to.
//!
//! The statistics of a column are a record of the container that holds the data they were
//! measured over: a table keeps its own ([`super::column_statistics`]), and a partitioned
//! table keeps a set per partition, because the operations that write and read them address a
//! partition by its values before they name a column
//! (`UpdateColumnStatisticsForPartition$PartitionValues`). Everything here therefore goes
//! through the same keying, storing and reporting rules the table-level surface uses
//! ([`ColumnStatisticsByColumn`]) — only the container and the ceiling differ.

use super::*;

/// The columns a stored partition's statistics are ORDERED by in a read, in the order they
/// are declared.
///
/// A partition carries a storage descriptor of its own — "the physical location of the
/// partition" and the columns found there — so the columns IT declares are the ones its
/// statistics are reported in the order of; a partition stored without any falls back to the
/// columns of the table it belongs to, whose schema the partition's data is read under.
#[must_use]
pub fn partition_column_names(partition: &PartitionEntry, table: &TableEntry) -> Vec<String> {
    let declared: Vec<String> = partition
        .storage_descriptor
        .as_ref()
        .and_then(|descriptor| descriptor.columns.as_ref())
        .map(|columns| {
            columns
                .iter()
                .map(|column| column.name.clone())
                .collect::<Vec<String>>()
        })
        .unwrap_or_default();
    if declared.is_empty() {
        return table_column_names(table);
    }
    declared
}

/// The statistics the catalog holds for the columns a read of a PARTITION's statistics asked
/// for, and the requested columns it holds none for — the partial-success pair the read
/// answers with, built the way the table-level read's is
/// ([`requested_held_column_statistics`]).
#[must_use]
pub fn requested_partition_column_statistics(
    partition: &PartitionEntry,
    table: &TableEntry,
    requested: &[String],
) -> (Vec<ColumnStatistics>, Vec<ColumnError>) {
    requested_held_column_statistics(
        &partition.column_statistics,
        &partition_column_names(partition, table),
        requested,
    )
}

/// Store `statistics` as the statistics of the column they name on this partition, replacing
/// whatever it held for that column.
pub fn store_partition_column_statistics(
    partition: &mut PartitionEntry,
    statistics: ColumnStatistics,
) {
    hold_column_statistics(&mut partition.column_statistics, statistics);
}

/// Take the statistics the catalog holds for one column of a stored partition out of it,
/// answering `None` when it held none — in which case nothing is removed.
///
/// The partition-level counterpart of [`remove_column_statistics`], and the same resolution:
/// the column name is folded, so a delete addresses the entry a write stored however either
/// spelled the column's case.
pub fn remove_partition_column_statistics(
    partition: &mut PartitionEntry,
    column_name: &str,
) -> Option<ColumnStatistics> {
    release_column_statistics(&mut partition.column_statistics, column_name)
}

/// Whether storing statistics for this column would take the partition past
/// [`MAX_COLUMN_STATISTICS_PER_PARTITION`].
#[must_use]
pub fn partition_column_statistics_at_capacity(
    partition: &PartitionEntry,
    column_name: &str,
) -> bool {
    held_column_statistics_at_capacity(
        &partition.column_statistics,
        column_name,
        MAX_COLUMN_STATISTICS_PER_PARTITION,
    )
}

/// A call addressing one partition's statistics whose value list carries no value at all, so
/// it names no partition of any table.
///
/// RECORDED constant, and the whole message: the sentence is fixed and has no variable part —
/// it names neither the table nor the member, so one refusal of a value-less address reads
/// like every other and a client matching the text recognises the condition whatever was sent.
pub const PARTITION_VALUES_NULL_OR_EMPTY: &str = "Partition values cannot be null or empty";

/// The same address with a value list that DOES carry values, one or more of which is null or
/// carries no characters.
///
/// RECORDED constant, and the whole message: a DIFFERENT sentence from the one above — the
/// list itself was supplied, and what this one states is that one of its values is no value —
/// and it quotes neither the list nor which of its positions was empty.
pub const PARTITION_VALUE_NULL_OR_EMPTY: &str =
    "Partition value cannot be null or empty. One or more partition values is null or empty.";

/// Glue's own sentence for the value list a call addresses ONE partition's statistics by when
/// that list names no partition at all, or `None` for a list that names one.
///
/// Judged on the REQUEST, before the catalog, the database and the table it is taken under are
/// resolved, because what it answers is a verdict on the list the caller sent rather than on
/// what the catalog holds: a call that addresses no partition is refused as invalid input and
/// not reported as a miss of whatever the address was taken under.
///
/// Only the EMPTY list is judged here. A list carrying a value that is itself empty breaks the
/// `@length` minimum the value shape declares (`ValueString`, min 1) and so never reaches a
/// handler, which is why the sentence for that half ([`PARTITION_VALUE_NULL_OR_EMPTY`]) is
/// stated where the request boundary's own refusal is worded
/// (`crate::service::partition_statistics_address_message`).
#[must_use]
pub fn partition_statistics_address_refusal(values: &[String]) -> Option<&'static str> {
    values.is_empty().then_some(PARTITION_VALUES_NULL_OR_EMPTY)
}

/// Why a call that addresses the statistics of ONE partition could not resolve the partition
/// they belong to.
///
/// The SAME two verdicts a partition delete reaches on the value list it is given
/// ([`PartitionDeleteRefusal`]), because they are verdicts on the ADDRESS rather than on what
/// is being done at it: a value list over the aggregate ceiling addresses no partition of any
/// table, and a well-formed list the table holds no partition for addresses none of this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionStatisticsRefusal {
    /// The values are over the aggregate byte ceiling they are held to taken together
    /// ([`MAX_PARTITION_VALUES_AGGREGATE_BYTES`]), so they address no partition the catalog
    /// holds — whatever each single value's own length is. Invalid INPUT.
    ValuesOverAggregateLimit,
    /// The addressed table holds no partition at those values, so there is no partition whose
    /// statistics the call could read or write. The catalog's own miss.
    NotFound,
}

impl PartitionStatisticsRefusal {
    /// This refusal's wording, over the value list `values` the call addressed the partition by.
    ///
    /// The miss NAMES the address it could not resolve
    /// ([`partition_statistics_partition_not_found`]), which is what this surface states and
    /// what tells it from the two surfaces that word the same absence without naming anything:
    /// a partition READ ([`messages::PARTITION_NOT_FOUND`]) and a partition DELETE
    /// ([`messages::PARTITION_NOT_FOUND_ON_DELETE`]).
    #[must_use]
    pub fn message(self, values: &[String]) -> String {
        match self {
            Self::ValuesOverAggregateLimit => messages::partition_values_too_large(),
            Self::NotFound => partition_statistics_partition_not_found(values),
        }
    }
}

/// The statistics surface's own sentence for a value list the addressed table holds no
/// partition for.
///
/// RECORDED template: fixed text around ONE variable part, the values the request addressed the
/// partition by, as the bracketed comma-separated list that names a partition wherever this
/// service names one ([`catalog_events::partition_values_text`]) — a partition has no name of
/// its own, so the address IS what the refusal can name it by.
#[must_use]
pub fn partition_statistics_partition_not_found(values: &[String]) -> String {
    format!(
        "Partition {} not found",
        catalog_events::partition_values_text(values)
    )
}

/// The stored partition a statistics READ addresses, or why it resolves none.
///
/// ONE resolution, shared by the read and the write below, so both hold a partition value
/// list to the same aggregate ceiling and answer the same miss for a list the table holds no
/// partition for.
pub fn partition_statistics_target<'a>(
    table: &'a TableEntry,
    values: &[String],
) -> Result<&'a PartitionEntry, PartitionStatisticsRefusal> {
    if partition_values_over_aggregate_limit(values) {
        return Err(PartitionStatisticsRefusal::ValuesOverAggregateLimit);
    }
    // A partition is addressed by its values WITHIN its table, matched exactly as sent: a
    // partition value is table data, which the catalog's Hive case fold for database and
    // table names does not touch.
    table
        .partition(values)
        .ok_or(PartitionStatisticsRefusal::NotFound)
}

/// The stored partition a statistics WRITE addresses, for the caller to store onto.
pub fn partition_statistics_target_mut<'a>(
    table: &'a mut TableEntry,
    values: &[String],
) -> Result<&'a mut PartitionEntry, PartitionStatisticsRefusal> {
    if partition_values_over_aggregate_limit(values) {
        return Err(PartitionStatisticsRefusal::ValuesOverAggregateLimit);
    }
    table
        .partition_mut(values)
        .ok_or(PartitionStatisticsRefusal::NotFound)
}
