// SPDX-License-Identifier: CC0-1.0

//! Matching a dataset COLUMN a reader names to the key a row of columns holds it under.
//!
//! A row this plane reads is keyed by the names its sources wrote. Where the fitted
//! catalog or an ingested record itself derived a column, that is the dataset FIELD's own
//! spelling (`GENRE`, `EVENT_VALUE`), which is also how a filter expression and a
//! `metadataColumns` entry name it. Where the value came from a record's or an event's
//! `properties`, it is whatever spelling the caller's key used — and the ingestion plane
//! accepted that key precisely BECAUSE it names a field of the dataset's schema: a
//! `properties` key and a schema field name are two spellings of ONE name, differing only
//! in case and in the word separators between the words ("The keys use camel case names
//! that match the fields in the schema", which the ingestion store states on every
//! `properties` member it takes).
//!
//! So every reader here asks a row for a FIELD and not for a string: a clause's
//! `Items.<COLUMN>` / `Interactions.<COLUMN>`, a requested `metadataColumns` entry and the
//! `PredictedItem$metadata` map each name a dataset field, and each is matched against a
//! row's keys through that correspondence rather than by exact string equality. A value
//! the ingestion plane stored under the camel case the model documents for a `properties`
//! key is therefore read by a clause spelling the same field the way a schema does, and a
//! property naming a field the row already derived is the same column rather than a second
//! one.
//!
//! The correspondence is not re-derived here: it is the ingestion store's own published
//! answer to "are these two names the same dataset field?"
//! ([`ingestion::names_same_field`]), the same one its records were admitted by — so the
//! two planes can never disagree about which field a key names.
//!
//! # What one name match costs
//!
//! One row carries ONE column per field, which is what [`Row`] maintains: a value written
//! under another spelling of a field the row already holds replaces that field's value
//! instead of standing beside it as a second column for the same field. A row is BUILT
//! through [`Row`] rather than by searching the row for each write, because a record's
//! `properties` map is as wide as its caller made it: the row carries an index from each
//! field to the key it is held under, so filling a row costs one indexed lookup per
//! property however many columns the row already holds.
//!
//! Reading one field out of a finished row ([`value_of`]) is a map lookup when the row
//! holds the field under the very name the reader used — the case the fitted catalog and
//! every derived column take — and otherwise walks the keys of THAT ONE row once,
//! comparing names as character streams without allocating. So a read is bounded by the
//! width of a single row and never by the catalog, and no comparison allocates.

use std::collections::{BTreeMap, BTreeSet};

use ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;

/// Whether `column` and `other` name ONE dataset field.
pub fn names_same_column(column: &str, other: &str) -> bool {
    ingestion::names_same_field(column, other)
}

/// The value a row holds for the dataset field `column`, under whichever spelling the row
/// keys that field by — `None` when the row holds no value for the field at all.
///
/// The reader's own spelling is looked up first, so a row that holds the field under
/// exactly that name answers from it; otherwise the key naming the same field answers. A
/// row holding several keys for one field answers from the first in key order, so one row
/// always answers one way — [`Row`] keeps every row this crate builds to one key per
/// field, so that is reachable only for a row assembled elsewhere.
pub fn value_of<'a>(columns: &'a BTreeMap<String, String>, column: &str) -> Option<&'a String> {
    columns.get(column).or_else(|| {
        columns
            .iter()
            .find(|(name, _)| names_same_column(name, column))
            .map(|(_, value)| value)
    })
}

/// Whether any of `held` names the dataset field `column`: what a reader naming a column
/// asks of the column names a catalog carries.
pub fn is_among<'a>(held: impl IntoIterator<Item = &'a str>, column: &str) -> bool {
    held.into_iter()
        .any(|name| names_same_column(name, column))
}

/// Whether `fields` — a snapshot of the fields a row held ([`Row::fields`]) — holds the
/// one the name `column` names.
pub fn among_fields(fields: &BTreeSet<String>, column: &str) -> bool {
    fields.contains(&field_name(column))
}

/// A row of columns under construction, indexed by the FIELD each of its keys names.
///
/// Every write goes through [`set`](Self::set), which is what keeps a row to one column
/// per field whatever spellings its sources wrote, and what makes filling a row cost an
/// indexed lookup per value rather than a search of the row.
#[derive(Debug, Clone, Default)]
pub struct Row {
    /// The columns themselves, each under the key it is written with — what every reader
    /// of a finished row holds.
    columns: BTreeMap<String, String>,
    /// The key each field is held under, by the field's one normal form
    /// ([`field_name`]).
    keys: BTreeMap<String, String>,
}

impl Row {
    /// A row that already holds `columns`, each under the key it is written with.
    ///
    /// A map that holds two keys for ONE field is indexed by the first of them in key
    /// order, the same one [`value_of`] answers such a row from.
    pub fn holding(columns: BTreeMap<String, String>) -> Self {
        let mut keys: BTreeMap<String, String> = BTreeMap::new();
        for key in columns.keys() {
            keys.entry(field_name(key)).or_insert_with(|| key.clone());
        }
        Self { columns, keys }
    }

    /// The fields the row holds RIGHT NOW, each as the one normal form both spellings of
    /// its name fold to: the snapshot a caller takes before merging a record's
    /// `properties`, to screen them against what the row itself derived.
    pub fn fields(&self) -> BTreeSet<String> {
        self.keys.keys().cloned().collect()
    }

    /// Give the dataset field `column` the value `value`.
    ///
    /// The key the row already holds that field under is KEPT, so the row never grows a
    /// second column for one field: a value written under one spelling replaces the value
    /// stored under another, and the surviving key is the one established first — the
    /// dataset column name a fitted catalog entry was fitted with, where the row has one.
    pub fn set(&mut self, column: &str, value: String) {
        let key = self
            .keys
            .entry(field_name(column))
            .or_insert_with(|| column.to_string());
        self.columns.insert(key.clone(), value);
    }

    /// The row's columns, as every reader of a row holds them.
    pub fn into_columns(self) -> BTreeMap<String, String> {
        self.columns
    }
}

/// The ONE normal form both spellings of a field name fold to — the characters
/// [`names_same_column`] compares, without the word separators and with the case folded —
/// which is what a row is indexed by.
fn field_name(column: &str) -> String {
    ingestion::field_characters(column).collect()
}
