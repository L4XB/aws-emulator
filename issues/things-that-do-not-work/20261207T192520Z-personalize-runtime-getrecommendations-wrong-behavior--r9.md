Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 087990c502af7c0947440b1eb7857593246462fe

# A catalog row carrying two spellings of one dataset field answers a different value per reader spelling, and an ingestion overlay updates only one of them

_Filed: 2026-12-07T19:25:20Z_
_Operation: GetRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `087990c502af7c0947440b1eb7857593246462fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for a row of dataset columns: a row carries exactly one column per dataset FIELD, every row is BUILT through `columns::Row` (which replaces the value of a field written under another spelling instead of adding a second column for it), and a row that nevertheless holds two keys for one field "answers from the first in key order, so one row always answers one way". Two things in the crate break that rule, and together they make a reported metadata value and a filter decision depend on which spelling of a field the request used.

1. `columns::value_of` does NOT answer from the first key in key order: it looks the READER's own spelling up first (`columns.get(column)`), and only falls back to the key naming the same field. For a row holding both `GENRE` and `genre`, `metadataColumns: {"ITEMS":["GENRE"]}` reports the `GENRE` value while `metadataColumns: {"ITEMS":["genre"]}` reports the `genre` value, and a clause `Items.GENRE = ...` and `Items.genre = ...` read two different stored values. The invariant stated two lines above the function — and restated by `Row::holding` as "the same one [`value_of`] answers such a row from" — is therefore false for exactly the row those sentences are about (one "assembled elsewhere").

2. Such a row is assembled by this crate's own registration seam, which does not use `Row` at all: `Item::with_attribute` / `Action::with_attribute` insert straight into the `BTreeMap`, so a fitted catalog entry can hold two keys for one field. That is reachable over the wire: the Personalize control plane builds `runtime::Item.attributes` by inserting the import CSV's column names (schema spelling) and the ingestion plane's `properties` keys (the caller's own spelling) into one raw map.

The consequence is worse than an ambiguous read. `ingested::merge` overlays the live record through `Row::holding`, which indexes only the FIRST key of the field, so the overlay writes the latest put into `GENRE` and leaves the stale `genre` value in place — contradicting the overlay's own comment ("it replaces the fitted value of that field under the name the fitted catalog keys it by … rather than adding a second column for the same field") and the module's "the latest put for a column is what that column holds". A `metadataColumns` request naming the second spelling then reports a value the latest `PutItems` replaced, and a filter clause spelled that way matches on the stale value.

## Evidence

The rule, in this crate's own words — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/columns.rs:32-38`:
```
//! One row carries ONE column per field, which is what [`Row`] maintains: a value written
//! under another spelling of a field the row already holds replaces that field's value
//! instead of standing beside it as a second column for the same field. A row is BUILT
//! through [`Row`] rather than by searching the row for each write, because a record's
//! `properties` map is as wide as its caller made it: ...
```

The same file states the invariant for a row assembled elsewhere, then implements the opposite — `src/state/columns.rs:55-70`:
```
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
```
`columns.get(column)` answers from the reader's spelling whichever key order it sits in, so the two sentences at `:58-59` and `:60-62` cannot both hold, and the one the code implements is the one that makes a row answer TWO ways.

`Row::holding` repeats the (false) equivalence — `src/state/columns.rs:101-104`:
```
    /// A row that already holds `columns`, each under the key it is written with.
    ///
    /// A map that holds two keys for ONE field is indexed by the first of them in key
    /// order, the same one [`value_of`] answers such a row from.
```

The seam that assembles such a row in THIS crate, bypassing `Row` — `src/state.rs:364-368` (and identically `Action::with_attribute`, `src/state.rs:394-398`):
```
    /// The same item with one Items-dataset column set.
    pub fn with_attribute(mut self, column: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.insert(column.into(), value.into());
        self
    }
```

The overlay that then updates only one of the two keys, with the comment it breaks — `src/state/ingested.rs:608-619`:
```
            // A record's column is the value of the dataset FIELD it names, so it replaces
            // the fitted value of that field under the name the fitted catalog keys it by
            // ([`columns`]) rather than adding a second column for the same field. The
            // fitted columns are indexed once per entry, so the overlay is one indexed
            // write per record column.
            Some(record) => {
                let mut row = columns::Row::holding(attributes);
                for (name, value) in record {
                    row.set(name, value.clone());
                }
                row.into_columns()
            }
```
and the module claim it breaks — `src/state/ingested.rs:30-31`: "each entry's metadata columns, with the columns of its ingested record applied over the fitted ones (the latest put for a column is what that column holds)".

The readers that reach `value_of` from the handler — `src/ops/get_recommendations.rs:433`:
```
                    metadata: registry::metadata_for(&item.attributes, metadata_columns.as_deref()),
```
(`metadata_for` reads `columns::value_of`, `src/state.rs:1242`) and the filter path `src/ops/get_recommendations.rs:377-384` → `scoring::ranked` → `src/state/filter.rs:1297-1300`:
```
fn holds_for(clause: &BoundClause, columns: &BTreeMap<String, String>) -> bool {
    let Some(stored) = super::columns::value_of(columns, &clause.column) else {
        return false;
    };
```
`get_personalized_ranking.rs:387` and `get_action_recommendations.rs:278-286` read the same two helpers.

Reachability of a two-spelling fitted row over the wire — the control plane fills `runtime::Item.attributes` from two differently-spelled sources with plain `insert`: `services/service-com-amazonaws-personalize-amazonpersonalize/src/state/training.rs:233-239` inserts the import CSV's column names (`entry.attributes.insert(name.clone(), value.clone());`) and `:161-166` inserts the ingested record's caller-spelled `properties` keys into the SAME map (`for (name, value) in properties_of(record) { entry.attributes.insert(name, value); }`), where `properties_of` keeps the caller's key verbatim (`services/service-com-amazonaws-personalize-amazonpersonalize/src/state/ingested.rs:60-62` → `columns_of`, `:70-74`, `(name.clone(), rendered)`); the result is handed straight to `runtime::Item { attributes: entry.attributes }` at `training.rs:208-212`.

Test coverage: `tests/all/dataset_field_spellings.rs` and `tests/all/absent_attribute_columns.rs` pin the spelling correspondence for rows this crate builds through `Row` (one key per field), and `tests/all/stored_attribute_whitespace.rs` pins the stored-side comparison; no suite registers a catalog entry carrying TWO spellings of one field, which is why the invariant at `columns.rs:60-62` is unpinned.

## Steps to Reproduce

1. Register an ACTIVE `USER_PERSONALIZATION` campaign whose fitted Items catalog holds one entry carrying two spellings of one dataset field — e.g. `Item::new("i-1", 1.0).with_attribute("GENRE", "drama").with_attribute("genre", "comedy")` (`src/state.rs:365-368` inserts both keys, because this seam does not go through `columns::Row`). Over the wire the same row is produced by importing an Items CSV with a `GENRE` column and `PutItems`-ing the same item with `properties = {"genre": ...}`, which the control plane merges into one raw map (`.../personalize/src/state/training.rs:161-166` and `:233-239`).
2. POST `/recommendations` with that `campaignArn`, `userId: "user-1"`, `numResults: 10` and `metadataColumns: {"ITEMS": ["GENRE"]}`. Observe `metadata` = `{"GENRE":"drama"}`.
3. Repeat with `metadataColumns: {"ITEMS": ["genre"]}`. Observe `metadata` = `{"genre":"comedy"}` — the same row answered a second way, although `src/state/columns.rs:60-62` states "one row always answers one way" and `:103-104` states it is "the first of them in key order" (`GENRE`).
4. Do the same with a filter: `INCLUDE ItemID WHERE Items.genre IN ("comedy")` keeps the item while `INCLUDE ItemID WHERE Items.GENRE IN ("comedy")` drops it, both reading one row through `src/state/filter.rs:1298`.
5. For the stale-value half: fit the campaign to a dataset group, then `PutItems` the same item with `properties = {"genre": "thriller"}` AFTER `fitted_at`. `merge` indexes the fitted row by its first key (`GENRE`) and writes the put there (`src/state/ingested.rs:613-618`), leaving `genre = "comedy"`. Request `metadataColumns: {"ITEMS": ["GENRE"]}` → `"thriller"`; request `{"ITEMS": ["genre"]}` → `"comedy"`, a value the latest put replaced, contradicting `src/state/ingested.rs:30-31` and the overlay comment at `:608-610`.
