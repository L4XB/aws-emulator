// SPDX-License-Identifier: CC0-1.0

//! The OBJECTS standing in a table's warehouse storage — the files a client
//! writes under the location `GetTable` reports as the table's
//! `warehouseLocation`.
//!
//! A table's warehouse location is real object storage: a client that takes
//! `warehouseLocation` (or `metadataLocation` under it) off the control plane
//! goes on to write and read the table's files there with the ordinary Amazon S3
//! object API, which is how every Iceberg engine stages a data file and how every
//! reader follows the metadata pointer. So what stands at that location is state
//! this store HOLDS, written by the write that put it there and answered by a
//! later read, rather than a location reported with nothing behind it.
//!
//! The storage belongs to the TABLE: it is named for the table's own id
//! ([`warehouse_location`]), so it comes into being with the table and goes away
//! with it, which is why the objects are held on the table's own record
//! ([`Table::warehouse_objects`]) and not in a map beside it.
//!
//! Only the objects a caller WROTE live here. The table's current Iceberg
//! metadata document is the table's own description ([`IcebergTableMetadata`]),
//! rendered from the record at the location the table is currently described by,
//! so it is never copied in here and a metadata document that moved is answered
//! for at its new location alone.
//!
//! WHICH requests reach these objects, and which of them a table bucket's
//! storage refuses, is Amazon S3's to answer: that service resolves an address
//! under a warehouse location through this store
//! ([`ComAmazonawsS3tablesS3tablebucketsState::table_by_warehouse_location`] and
//! the writer below) and decides every request against the permission the action
//! takes and the policies in force on the table and its bucket.

use super::*;

/// One object standing in a table's warehouse storage, as the write that stored
/// it left it.
///
/// The ENTITY TAG is not held: it is a digest of the bytes, so it is computed
/// from `body` by the service that answers for the object rather than stored
/// beside it, where the two could disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarehouseObject {
    /// The bytes the object holds.
    pub body: Vec<u8>,
    /// The media type it was stored under, as the write stated it.
    pub content_type: String,
    /// When the write that stored these bytes happened.
    pub written_at: SystemTime,
}

impl WarehouseObject {
    /// How many bytes of this process's memory the object itself occupies for as
    /// long as it stands: its payload and the media type beside it. The key it is
    /// held under is counted by the store, which is where the key lives.
    pub fn retained_bytes(&self) -> usize {
        self.body.len().saturating_add(self.content_type.len())
    }
}

/// What a WRITE of a warehouse object may leave behind it, as the service that
/// bounds the memory of this API states it.
///
/// A warehouse object's payload is kept verbatim in this process's memory for as
/// long as its table stands, so a caller looping on writes would otherwise grow
/// the emulator without end. The figures are the writer's, not this store's:
/// warehouse storage is reached through the ordinary object API, so what bounds
/// it is the same figure that bounds the objects of that API, rather than a
/// second number that could disagree with it. The tally those figures are
/// measured against is this store's own.
#[derive(Debug, Clone, Copy)]
pub struct WarehouseBudget {
    /// The most objects every warehouse of this store may hold together.
    pub objects: usize,
    /// The most bytes they may hold together.
    pub bytes: usize,
}

/// What a write of a warehouse object did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarehouseWrite {
    /// The object stands at the key, and whatever stood there before it does not.
    Stored,
    /// The location names no table of this store, so there is no storage to write
    /// into: nothing was written.
    NoSuchStorage,
    /// Storing it would take the warehouses past the budget the writer bounds this
    /// process's memory by: nothing was written.
    BudgetReached,
}

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// The table whose files stand under `warehouse_location`, for a caller that
    /// is about to change what stands there.
    ///
    /// The mutable half of
    /// [`Self::table_by_warehouse_location`], resolved the same way: a warehouse
    /// location is named for one table's id, so it resolves to that table and to
    /// no other.
    pub fn table_by_warehouse_location_mut(
        &mut self,
        warehouse_location: &str,
    ) -> Option<&mut Table> {
        let table_arn = self
            .tables_by_arn
            .keys()
            .find(|table_arn| {
                self.table_by_arn(table_arn)
                    .is_some_and(|table| table.warehouse_location == warehouse_location)
            })?
            .clone();
        self.table_by_arn_mut(&table_arn)
    }

    /// How many objects stand in every warehouse of this store together — the
    /// count [`WarehouseBudget::objects`] bounds.
    pub fn warehouse_objects_held(&self) -> usize {
        self.tables()
            .map(|table| table.warehouse_objects.len())
            .sum()
    }

    /// How many bytes of this process's memory those objects occupy together: each
    /// object's own bytes ([`WarehouseObject::retained_bytes`]) and the key it is
    /// held under — the figure [`WarehouseBudget::bytes`] bounds.
    pub fn warehouse_retained_bytes(&self) -> usize {
        self.tables()
            .flat_map(|table| table.warehouse_objects.iter())
            .fold(0usize, |held, (key, object)| {
                held.saturating_add(key.len())
                    .saturating_add(object.retained_bytes())
            })
    }

    /// Every resident table, in bucket, namespace then table order.
    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        self.namespaces()
            .flat_map(|namespace| namespace.tables.values())
    }

    /// Store `object` at `key` under `warehouse_location`, replacing whatever
    /// stood at that key before — an object write names the whole object, so the
    /// bytes a later read answers are this write's and none of the previous
    /// write's.
    ///
    /// The write is BOUNDED before it is made, and measured under this one guard
    /// so what the bound was read against is what the write lands in: a write that
    /// would take the warehouses past `budget` stores nothing
    /// ([`WarehouseWrite::BudgetReached`]), and one that only replaces an object
    /// already standing there is measured with that object's bytes given up, since
    /// they go with it.
    ///
    /// A location naming no table of this store is storage that is not there at
    /// all ([`WarehouseWrite::NoSuchStorage`]): nothing is written for it, and the
    /// caller answers about the absence rather than reporting a write it did not
    /// make.
    pub fn put_warehouse_object(
        &mut self,
        warehouse_location: &str,
        key: &str,
        object: WarehouseObject,
        budget: WarehouseBudget,
    ) -> WarehouseWrite {
        if self
            .table_by_warehouse_location(warehouse_location)
            .is_none()
        {
            return WarehouseWrite::NoSuchStorage;
        }
        // What this write GIVES UP: the object it replaces at the same key, whose
        // bytes stop being held the moment this one is stored.
        let replaced = self
            .warehouse_object(warehouse_location, key)
            .map(|held| key.len().saturating_add(held.retained_bytes()));
        if replaced.is_none() && self.warehouse_objects_held() >= budget.objects {
            return WarehouseWrite::BudgetReached;
        }
        let would_hold = self
            .warehouse_retained_bytes()
            .saturating_sub(replaced.unwrap_or_default())
            .saturating_add(key.len())
            .saturating_add(object.retained_bytes());
        if would_hold > budget.bytes {
            return WarehouseWrite::BudgetReached;
        }
        match self.table_by_warehouse_location_mut(warehouse_location) {
            Some(table) => {
                table.warehouse_objects.insert(key.to_string(), object);
                WarehouseWrite::Stored
            }
            None => WarehouseWrite::NoSuchStorage,
        }
    }

    /// The object standing at `key` under `warehouse_location`, and `None` for a
    /// location naming no table of this store or a key nothing has written.
    pub fn warehouse_object(
        &self,
        warehouse_location: &str,
        key: &str,
    ) -> Option<&WarehouseObject> {
        self.table_by_warehouse_location(warehouse_location)?
            .warehouse_objects
            .get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store holding one table, and the warehouse location its files stand
    /// under.
    fn store_with_a_table() -> (ComAmazonawsS3tablesS3tablebucketsState, String) {
        let mut store = ComAmazonawsS3tablesS3tablebucketsState::default();
        let now = SystemTime::now();
        let bucket_arn = store
            .ensure_service_managed_namespace("us-east-1", "warehouse-bounds", "ns", now)
            .expect("the table bucket and its namespace are created");
        let table_arn = store
            .create_migration_table(
                &bucket_arn,
                "ns",
                "files",
                None,
                None,
                BTreeMap::new(),
                now,
            )
            .expect("the namespace was just created");
        let location = store
            .table_by_arn(&table_arn)
            .expect("the table was just created")
            .warehouse_location
            .clone();
        (store, location)
    }

    /// An object of `bytes` payload bytes.
    fn object(bytes: usize) -> WarehouseObject {
        WarehouseObject {
            body: vec![0u8; bytes],
            content_type: String::new(),
            written_at: SystemTime::now(),
        }
    }

    /// RULE: a write that would take the warehouses past the budget it is bounded
    /// by stores nothing, whichever half of the budget it would pass, and a write
    /// inside both is stored.
    #[test]
    fn a_write_past_its_budget_stores_nothing() {
        // (case, budget, the payload of the one write, what it does, what stands after)
        let rows: &[(&str, WarehouseBudget, usize, WarehouseWrite, bool)] = &[
            (
                "inside both halves of the budget",
                WarehouseBudget {
                    objects: 4,
                    bytes: 4096,
                },
                16,
                WarehouseWrite::Stored,
                true,
            ),
            (
                "a payload past the byte budget",
                WarehouseBudget {
                    objects: 4,
                    bytes: 8,
                },
                16,
                WarehouseWrite::BudgetReached,
                false,
            ),
            (
                "exactly the byte budget, key included",
                WarehouseBudget {
                    objects: 4,
                    bytes: 16 + KEY.len(),
                },
                16,
                WarehouseWrite::Stored,
                true,
            ),
            (
                "one byte past it",
                WarehouseBudget {
                    objects: 4,
                    bytes: 16 + KEY.len() - 1,
                },
                16,
                WarehouseWrite::BudgetReached,
                false,
            ),
            (
                "no room for another object at all",
                WarehouseBudget {
                    objects: 0,
                    bytes: 4096,
                },
                0,
                WarehouseWrite::BudgetReached,
                false,
            ),
        ];
        const KEY: &str = "data/part-0";
        for (case, budget, payload, expected, stands) in rows {
            let (mut store, location) = store_with_a_table();
            let wrote = store.put_warehouse_object(&location, KEY, object(*payload), *budget);
            assert_eq!(
                wrote, *expected,
                "case {case:?}: expected {expected:?}, got {wrote:?}"
            );
            assert_eq!(
                store.warehouse_object(&location, KEY).is_some(),
                *stands,
                "case {case:?}: expected the object to stand == {stands}, got {actual:?}",
                actual = store.warehouse_object(&location, KEY).map(|held| held.body.len())
            );
        }
    }

    /// RULE: a write that REPLACES an object gives up that object's bytes, so it
    /// is measured against a budget the two together would pass — and the store
    /// holds one object afterwards, not two.
    #[test]
    fn a_replacement_is_measured_with_the_bytes_it_gives_up() {
        let (mut store, location) = store_with_a_table();
        let key = "data/part-0";
        let budget = WarehouseBudget {
            objects: 1,
            bytes: 64 + key.len(),
        };
        for round in ["the first write", "the write that replaces it"] {
            let wrote = store.put_warehouse_object(&location, key, object(64), budget);
            assert_eq!(
                wrote,
                WarehouseWrite::Stored,
                "case {round:?}: expected the write to be stored, got {wrote:?}"
            );
            assert_eq!(
                store.warehouse_objects_held(),
                1,
                "case {round:?}: expected one object held, got {held}",
                held = store.warehouse_objects_held()
            );
        }
        // A SECOND key does not: it adds to both halves rather than replacing.
        let wrote = store.put_warehouse_object(&location, "data/part-1", object(64), budget);
        assert_eq!(
            wrote,
            WarehouseWrite::BudgetReached,
            "case \"a second key\": expected the budget to refuse it, got {wrote:?}"
        );
    }

    /// RULE: a location naming no table of this store is storage that is not
    /// there, so nothing is written for it.
    #[test]
    fn a_location_naming_no_table_stores_nothing() {
        let (mut store, _) = store_with_a_table();
        let budget = WarehouseBudget {
            objects: 4,
            bytes: 4096,
        };
        let wrote = store.put_warehouse_object(
            "s3://11111111-2222-3333-4444-555555555555--table-s3",
            "data/part-0",
            object(16),
            budget,
        );
        assert_eq!(
            wrote,
            WarehouseWrite::NoSuchStorage,
            "case \"a warehouse of no table\": expected nothing written, got {wrote:?}"
        );
        assert_eq!(
            store.warehouse_objects_held(),
            0,
            "case \"a warehouse of no table\": expected the store to hold nothing, got {held}",
            held = store.warehouse_objects_held()
        );
    }
}
