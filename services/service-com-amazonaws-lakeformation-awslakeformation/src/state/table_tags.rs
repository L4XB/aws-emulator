// SPDX-License-Identifier: CC0-1.0

//! Direct tags on named Glue tables. The search is a catalog operation, not
//! a permission decision. Database inheritance and column tags are unsupported.

use super::{
    glue_state, requested_catalog_id, service_state, validate_resource, validate_table_members,
    DATABASE_NOT_FOUND, TABLE_NOT_FOUND,
};
use crate::ops::types::{
    ErrorDetail, LFTag, LFTagError, LFTagPair, Resource, TableResource, TaggedTable,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

type Values = BTreeMap<String, String>;
type Generation = (String, SystemTime);
type Terms = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    region: String,
    catalog: String,
    database: String,
    name: String,
}

#[derive(Debug, Default)]
pub(crate) struct Associations(BTreeMap<Key, (Generation, Values)>);

impl Associations {
    // Deleting and then re-creating a definition must never resurrect old tags.
    pub(crate) fn retain_values(&mut self, catalog: &str, key: &str, allowed: &[String]) {
        self.0.retain(|table, (_, values)| {
            if table.catalog == catalog && values.get(key).is_some_and(|v| !allowed.contains(v)) {
                values.remove(key);
            }
            !values.is_empty()
        });
    }
}

pub(crate) enum Failure {
    Invalid(String),
    Missing(&'static str),
    Unavailable,
    Unsupported,
}

fn local(catalog: Option<&str>) -> Result<String, Failure> {
    let catalog = requested_catalog_id(catalog).map_err(Failure::Invalid)?;
    if !glue_state::is_known_catalog(&catalog) {
        return Err(Failure::Unsupported);
    }
    Ok(catalog)
}

// Only take one service lock at a time. Glue owns the database id and the
// creation time of a table, both stable through ordinary table updates.
fn resolve<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: String,
    catalog: Option<&str>,
    resource: &Resource,
) -> Result<(Key, Generation), Failure> {
    validate_resource(resource).map_err(Failure::Invalid)?;
    let table = resource.table.as_ref().ok_or(Failure::Unsupported)?;
    validate_table_members(table).map_err(Failure::Invalid)?;
    let name = table
        .name
        .as_deref()
        .filter(|_| table.table_wildcard.is_none())
        .ok_or_else(|| Failure::Invalid("Specify a single named table.".into()))?;
    let catalog = local(catalog)?;
    if table.catalog_id.as_ref().is_some_and(|v| v != &catalog) {
        return Err(Failure::Invalid(
            "Table and request catalogs must agree.".into(),
        ));
    }
    let database = glue_state::fold_name(&table.database_name);
    let name = glue_state::fold_name(name);
    let glue = glue_state::service_state(engine).ok_or(Failure::Unavailable)?;
    let store = glue.lock();
    let db = store
        .database(&region, &catalog, &database)
        .ok_or(Failure::Missing(DATABASE_NOT_FOUND))?;
    let entry = db
        .tables
        .get(&name)
        .ok_or(Failure::Missing(TABLE_NOT_FOUND))?;
    Ok((
        Key {
            region,
            catalog,
            database,
            name,
        },
        (db.database_id.clone(), entry.create_time),
    ))
}

fn pairs(catalog: &str, values: &Values) -> Vec<LFTagPair> {
    values
        .iter()
        .map(|(key, value)| LFTagPair {
            catalog_id: Some(catalog.to_string()),
            tag_key: key.clone(),
            tag_values: vec![value.clone()],
        })
        .collect()
}

pub(crate) fn get<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: String,
    catalog: Option<&str>,
    resource: &Resource,
) -> Result<Option<Vec<LFTagPair>>, Failure> {
    let (key, generation) = resolve(engine, region, catalog, resource)?;
    let state = service_state(engine).ok_or(Failure::Unavailable)?;
    let store = state.lock();
    Ok(store
        .table_tags
        .0
        .get(&key)
        .filter(|(id, _)| id == &generation)
        .map(|(_, values)| pairs(&key.catalog, values)))
}

pub(crate) enum Change {
    Add,
    Remove,
}

pub(crate) fn change<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: String,
    catalog: Option<&str>,
    resource: &Resource,
    tags: Vec<LFTagPair>,
    change: Change,
) -> Result<Vec<LFTagError>, Failure> {
    let (key, generation) = resolve(engine, region, catalog, resource)?;
    let mut keys = BTreeSet::new();
    for tag in &tags {
        if tag.tag_values.len() != 1
            || !keys.insert(&tag.tag_key)
            || tag.catalog_id.as_ref().is_some_and(|c| c != &key.catalog)
        {
            return Err(Failure::Invalid(
                "Specify one local value per distinct LF-Tag key.".into(),
            ));
        }
    }
    let state = service_state(engine).ok_or(Failure::Unavailable)?;
    let mut store = state.lock();
    let mut values = store
        .table_tags
        .0
        .get(&key)
        .filter(|(id, _)| id == &generation)
        .map(|(_, values)| values.clone())
        .unwrap_or_default();
    let mut failures = Vec::new();
    for tag in tags {
        let value = &tag.tag_values[0];
        let defined = store
            .lf_tags
            .get(&key.catalog)
            .and_then(|d| d.get(&tag.tag_key))
            .is_some_and(|def| def.tag_values.contains(value));
        if !defined {
            failures.push(LFTagError {
                lf_tag: Some(tag),
                error: Some(ErrorDetail {
                    error_code: Some("EntityNotFoundException".into()),
                    error_message: Some("Unknown LF-Tag key or value.".into()),
                }),
            });
            continue;
        }
        match change {
            Change::Add => {
                values.insert(tag.tag_key, value.clone());
            }
            Change::Remove if values.get(&tag.tag_key) == Some(value) => {
                values.remove(&tag.tag_key);
            }
            Change::Remove => {}
        }
    }
    if values.len() > 50 {
        return Err(Failure::Invalid("Too many LF-Tags on this table.".into()));
    }
    if values.is_empty() {
        store.table_tags.0.remove(&key);
    } else {
        if store.table_tags.0.len() >= 10_000 && !store.table_tags.0.contains_key(&key) {
            return Err(Failure::Unavailable);
        }
        store.table_tags.0.insert(key, (generation, values));
    }
    Ok(failures)
}

pub(crate) struct Page {
    pub tables: Vec<TaggedTable>,
    pub next: Option<String>,
}

pub(crate) fn search<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: String,
    catalog: Option<&str>,
    expression: Vec<LFTag>,
    max: Option<i32>,
    token: Option<String>,
) -> Result<Page, Failure> {
    let catalog = local(catalog)?;
    let mut terms = Terms::new();
    for term in expression {
        if term.tag_values.is_empty()
            || terms
                .insert(term.tag_key, term.tag_values.into_iter().collect())
                .is_some()
        {
            return Err(Failure::Invalid(
                "Specify distinct keys with at least one value each.".into(),
            ));
        }
    }
    if terms.is_empty() {
        return Err(Failure::Invalid("An LF-Tag expression is required.".into()));
    }
    let limit = max.unwrap_or(100).clamp(1, 100) as usize;
    let scope = serde_json::json!(["lf-table-v1", region, catalog, terms]);
    let cursor = if let Some(token) = token {
        let (_, db, table): (serde_json::Value, String, String) = hex::decode(token)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|(s, _, _)| s == &scope)
            .ok_or_else(|| Failure::Invalid("Invalid table search continuation token.".into()))?;
        Some((db, table))
    } else {
        None
    };

    // Snapshot only the identities of potentially matching rows. Never hold
    // a Lake Formation lock while resolving a Glue object or vice versa.
    let state = service_state(engine).ok_or(Failure::Unavailable)?;
    let matches = |values: &Values| {
        terms
            .iter()
            .all(|(k, accepted)| values.get(k).is_some_and(|v| accepted.contains(v)))
    };
    let candidates: Vec<_> = state
        .lock()
        .table_tags
        .0
        .iter()
        .filter(|(k, (_, v))| {
            k.catalog == catalog
                && k.region == region
                && cursor
                    .as_ref()
                    .is_none_or(|(db, table)| (&k.database, &k.name) > (db, table))
                && matches(v)
        })
        .map(|(k, (id, _))| (k.clone(), id.clone()))
        .collect();
    let glue = glue_state::service_state(engine).ok_or(Failure::Unavailable)?;
    let live: Vec<_> = {
        let store = glue.lock();
        candidates
            .into_iter()
            .filter(|(k, (db_id, created))| {
                store
                    .database(&region, &catalog, &k.database)
                    .filter(|db| &db.database_id == db_id)
                    .and_then(|db| db.tables.get(&k.name))
                    .is_some_and(|t| t.create_time == *created)
            })
            .collect()
    };
    let store = state.lock();
    let mut found = live.into_iter().filter_map(|(k, id)| {
        let (current, values) = store.table_tags.0.get(&k)?;
        (current == &id && matches(values)).then_some((k, values))
    });
    let mut tables = Vec::new();
    let mut next = None;
    for (k, values) in found.by_ref().take(limit) {
        if tables.len() + 1 == limit {
            next = Some(hex::encode(
                serde_json::to_vec(&(&scope, &k.database, &k.name))
                    .map_err(|_| Failure::Unavailable)?,
            ));
        }
        tables.push(TaggedTable {
            table: Some(TableResource {
                catalog_id: Some(catalog.clone()),
                database_name: k.database,
                name: Some(k.name),
                table_wildcard: None,
            }),
            lf_tags_on_table: Some(pairs(&catalog, values)),
            lf_tag_on_database: None,
            lf_tags_on_columns: None,
        });
    }
    if found.next().is_none() {
        next = None;
    }
    Ok(Page { tables, next })
}
