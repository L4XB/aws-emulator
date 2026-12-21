// SPDX-License-Identifier: CC0-1.0

//! The DATABASE USERS one data WAREHOUSE holds, which every database of it
//! answers for.
//!
//! A database user is a principal of the warehouse and not of one of its
//! databases: the admin account comes with the warehouse itself
//! (`CreateCluster$MasterUsername`, "the user name associated with the admin
//! user account for the cluster"), and a connection presenting a credential
//! `GetClusterCredentials$AutoCreate` minted "creates a database user with the
//! name specified for the user named in DbUser if one does not exist" against
//! the warehouse the credential was minted for. So the same set of users
//! decides every connection to the warehouse, whichever of its databases the
//! connection opens, and the catalog of users each of those databases reports
//! is that one set.
//!
//! This is where the warehouse's set is held. Each database keeps its own copy
//! of it in its catalogue of principals
//! ([`super::database_principals::Principals`]), because that catalogue is what
//! the database's own `PG_USER` view is materialised from and what a statement's
//! privileges are decided against — so a database OPENED now is given the users
//! the warehouse already holds, and a user the warehouse records reaches every
//! database of it that this emulator holds open.

use super::*;

/// One database user of a warehouse.
///
/// Held in the order the users were created, so every database of the warehouse
/// numbers them the same way: a database's catalog reports `usesysid` in
/// creation order ([`database_principals::FIRST_DATABASE_USER_ID`]), and two
/// databases replaying one order agree about which identifier a user carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarehouseUser {
    /// The name the warehouse created the user under.
    pub name: String,
    /// Whether it is the warehouse's SUPERUSER, which the admin account is.
    pub superuser: bool,
}

impl ComAmazonawsRedshiftdataRedshiftdataState {
    /// Record that the warehouse `target` holds the database user `name`, and
    /// answer with a handle on every database of it this emulator holds open —
    /// the databases whose own catalogue of users the caller must then tell,
    /// with this store's lock RELEASED
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::warehouse_handles`]).
    ///
    /// Asking again for a user the warehouse already holds changes nothing, and
    /// a name differing only in case names the user already held: a database
    /// user is matched without regard to case
    /// ([`database_principals::Principals::holds_user`]).
    ///
    /// Best effort at the bound, as the warehouse's catalogue of DATABASES is
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::hold_databases`]): once
    /// this emulator holds [`MAX_WAREHOUSE_USERS`] of them across every
    /// warehouse, a further name is not recorded and no database is told about
    /// it.
    pub(crate) fn hold_warehouse_user(
        &mut self,
        target: &ConnectionTarget,
        name: &str,
        superuser: bool,
    ) -> Vec<DatabaseHandle> {
        if !self.record_warehouse_user(target, name, superuser) {
            return Vec::new();
        }
        self.warehouse_handles(target)
            .into_iter()
            .map(|(_database, handle)| handle)
            .collect()
    }

    /// Record the user, and nothing else, answering whether the warehouse holds
    /// it now: what
    /// [`ComAmazonawsRedshiftdataRedshiftdataState::hold_warehouse_user`] does
    /// before it answers with the databases to tell.
    ///
    /// Called on its own by a statement of the USER family, which is carried out
    /// where the warehouse's records live and so already holds this store's
    /// lock: the database that statement RAN on has recorded the account in its
    /// own catalogue of principals already, and a database of the warehouse this
    /// emulator opens from here on is given it as it opens
    /// ([`seed_users`]). Nothing is locked here, because a database may never be
    /// locked with this store's lock held.
    pub(crate) fn record_warehouse_user(
        &mut self,
        target: &ConnectionTarget,
        name: &str,
        superuser: bool,
    ) -> bool {
        if name.is_empty() {
            return false;
        }
        if self.held_users_count() >= MAX_WAREHOUSE_USERS
            && !self.holds_warehouse_user(target, name)
        {
            return false;
        }
        let held = self.warehouse_users.entry(target.key()).or_default();
        if !held.iter().any(|user| user.name.eq_ignore_ascii_case(name)) {
            held.push(WarehouseUser {
                name: name.to_string(),
                superuser,
            });
        }
        true
    }

    /// Change the user `name` the warehouse `target` holds as an `ALTER USER`
    /// changed it: its superuser flag, its name, or both.
    ///
    /// A warehouse holding no user of that name records nothing: the statement
    /// was carried out against the database's own catalogue, which is what
    /// refuses one naming an account it does not hold.
    pub(crate) fn alter_warehouse_user(
        &mut self,
        target: &ConnectionTarget,
        name: &str,
        superuser: Option<bool>,
        renamed: Option<&str>,
    ) {
        let Some(held) = self.warehouse_users.get_mut(&target.key()) else {
            return;
        };
        let Some(user) = held
            .iter_mut()
            .find(|user| user.name.eq_ignore_ascii_case(name))
        else {
            return;
        };
        if let Some(superuser) = superuser {
            user.superuser = superuser;
        }
        if let Some(renamed) = renamed {
            user.name = renamed.to_string();
        }
    }

    /// Forget the user `name` of the warehouse `target`, which a `DROP USER`
    /// dropped.
    pub(crate) fn forget_warehouse_user(&mut self, target: &ConnectionTarget, name: &str) {
        let Some(held) = self.warehouse_users.get_mut(&target.key()) else {
            return;
        };
        held.retain(|user| !user.name.eq_ignore_ascii_case(name));
        if held.is_empty() {
            self.warehouse_users.remove(&target.key());
        }
    }

    /// The database users the warehouse `target` holds, in the order they were
    /// created.
    pub(crate) fn held_warehouse_users(&self, target: &ConnectionTarget) -> Vec<WarehouseUser> {
        self.warehouse_users
            .get(&target.key())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether `target` already holds a user that `name` names.
    fn holds_warehouse_user(&self, target: &ConnectionTarget, name: &str) -> bool {
        self.warehouse_users
            .get(&target.key())
            .is_some_and(|held| held.iter().any(|user| user.name.eq_ignore_ascii_case(name)))
    }

    /// How many users this emulator holds across every warehouse — what
    /// [`MAX_WAREHOUSE_USERS`] bounds, so a caller creating warehouses cannot
    /// make the emulator hold names without limit.
    fn held_users_count(&self) -> usize {
        self.warehouse_users.values().map(Vec::len).sum()
    }

    /// The warehouse `target` now holds exactly the users its databases
    /// `restored` hold: what a RESTORE leaves, which replaces the warehouse's
    /// databases wholesale
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::install_databases`]) and so
    /// replaces the users they carried with it.
    pub(crate) fn hold_restored_warehouse_users(
        &mut self,
        target: &ConnectionTarget,
        restored: &[(String, Database)],
    ) {
        let mut held: Vec<WarehouseUser> = Vec::new();
        for (_database, engine) in restored {
            for user in engine.principals.users() {
                if held.len() >= MAX_WAREHOUSE_USERS {
                    break;
                }
                if !held
                    .iter()
                    .any(|known| known.name.eq_ignore_ascii_case(&user.name))
                {
                    held.push(WarehouseUser {
                        name: user.name.clone(),
                        superuser: user.superuser,
                    });
                }
            }
        }
        if held.is_empty() {
            self.warehouse_users.remove(&target.key());
        } else {
            self.warehouse_users.insert(target.key(), held);
        }
    }
}

/// Write the warehouse's users `users` into the catalogue of principals of the
/// database `database`, which is what that database's own catalog of users
/// reports.
///
/// Called for a database as it is OPENED, while nothing else can reach it: a
/// database of a warehouse holds the warehouse's users from the moment it
/// exists, whether its warehouse was created with it or a statement created it
/// later.
pub(crate) fn seed_users(database: &mut Database, users: &[WarehouseUser]) {
    for user in users {
        database.principals.record_user(&user.name, user.superuser);
    }
}

/// How many database users this emulator holds across every warehouse.
///
/// One warehouse's catalogue of users is bounded by
/// [`database_principals::MAX_DATABASE_USERS`]; this bounds the names the store
/// keeps for the warehouses together, for the same reason every other map this
/// service grows on request is bounded.
pub(crate) const MAX_WAREHOUSE_USERS: usize = database_principals::MAX_DATABASE_USERS;
