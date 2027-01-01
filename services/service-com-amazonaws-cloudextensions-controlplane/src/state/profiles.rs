// SPDX-License-Identifier: CC0-1.0

//! The profiles a caller creates, the entries they own, and how both are addressed.
//!
//! A profile "represents a deployment target — the configuration context in which
//! extensions run" and "own[s] profile entries that bind specific extensions to the
//! profile's execution environment" (the `Profile` resource), so an entry lives INSIDE
//! the record of the profile that owns it: there is one place a profile and its entries
//! are read and written, and `entryCount` is the number of entries actually stored rather
//! than a counter kept beside them.
//!
//! Every profile-addressed operation takes an `Identifier`, whose pattern is the union of
//! the id and the name patterns (`^([a-z0-9]{10,63}|[a-z][a-z0-9]+([_-][a-z0-9]+)*)$`), so
//! [`ComAmazonawsCloudextensionsControlplaneState::profile`] resolves either — and so does
//! [`Profile::entry`] for an entry.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{
    ExtensionDefaults, InterfaceDefaults, InterfaceOptions, VersionPolicy,
};

use super::ComAmazonawsCloudextensionsControlplaneState;

/// A stored profile, and the entries it owns.
#[derive(Debug, Clone)]
pub struct Profile {
    /// The service-generated `Id` of the profile.
    pub id: String,
    /// The `Name` the profile was created with, unique within its region.
    pub name: String,
    /// The profile's ARN, which names the region it was created in.
    pub arn: String,
    /// "A human-readable description of this profile's purpose or target environment."
    pub description: Option<String>,
    /// "Default runtime settings for the profile entries in this profile."
    pub extension_defaults: Option<ExtensionDefaults>,
    /// The tags on the profile, by key. A tag key identifies at most one tag.
    pub tags: BTreeMap<String, String>,
    /// When the profile was created, as epoch milliseconds.
    pub created_at_millis: i64,
    /// When the profile was last updated: equal to [`Self::created_at_millis`] until the
    /// first update.
    pub updated_at_millis: i64,
    /// The entries of this profile, by entry id.
    pub entries: BTreeMap<String, ProfileEntry>,
    /// Which entry holds which name, so a name resolves to an entry and a second entry
    /// cannot take a name already in the profile ("The name of the profile entry, unique
    /// within the profile.").
    pub entry_names: BTreeMap<String, String>,
    /// Which entry references which extension, so a second entry for one extension is
    /// refused ("Each profile can have one entry per extension." — the `ProfileEntry`
    /// resource).
    pub entry_extensions: BTreeMap<String, String>,
    /// Which entry each `clientToken` already created, so a repeated token returns the
    /// entry it created rather than making a second one.
    pub entry_client_tokens: BTreeMap<String, String>,
}

/// A stored profile entry: what the CALLER gave for it, and nothing that can be read back
/// out of the catalog or the owning profile.
#[derive(Debug, Clone)]
pub struct ProfileEntry {
    /// The service-generated `Id` of the entry.
    pub id: String,
    /// The entry's name, unique within the profile.
    pub name: String,
    /// The entry's ARN, which names its profile as well as itself.
    pub arn: String,
    /// The id of the profile this entry belongs to.
    pub profile_id: String,
    /// The `ExtensionId` this entry references.
    pub extension_id: String,
    /// "Controls which extension version this entry tracks and how it adopts new
    /// releases."
    pub version_policy: Option<VersionPolicy>,
    /// The release this entry is pinned to when its policy names no selector to resolve
    /// against: the latest release at the instant the entry was created, held because the
    /// `MANUAL` update strategy means the entry does NOT adopt a later release.
    pub pinned_version: Option<String>,
    /// The settings the caller submitted, verbatim. The values in force are these merged
    /// over the extension's declared defaults, computed at read time.
    pub settings: Option<::aws_smithy_types::Document>,
    /// The caller's per-interface options, by interface id.
    pub interfaces: BTreeMap<String, InterfaceOptions>,
    /// The entry's own execution role, if it overrides the profile's default.
    pub execution_role: Option<String>,
    /// The capability paths the caller approved. The approved SPECIFICATION of each is
    /// read from the extension's declared configuration at read time.
    pub approved: BTreeSet<String>,
    /// "A human-readable description of the profile entry."
    pub description: Option<String>,
    /// The tags on the entry, by key.
    pub tags: BTreeMap<String, String>,
    /// When the entry was created, as epoch milliseconds.
    pub created_at_millis: i64,
    /// When the entry was last updated: equal to [`Self::created_at_millis`] until the
    /// first update.
    pub updated_at_millis: i64,
}

impl Profile {
    /// How many entries this profile holds: `entryCount`, "The number of entries in this
    /// profile", DERIVED from the entries themselves so it cannot drift from them.
    pub fn entry_count(&self) -> i32 {
        i32::try_from(self.entries.len()).unwrap_or(i32::MAX)
    }

    /// The entry `identifier` names — its id, or its name — or `None` when this profile
    /// holds no such entry.
    pub fn entry(&self, identifier: &str) -> Option<&ProfileEntry> {
        self.entries.get(identifier).or_else(|| {
            self.entry_names
                .get(identifier)
                .and_then(|id| self.entries.get(id))
        })
    }

    /// [`Self::entry`], for a caller about to write to the entry.
    pub fn entry_mut(&mut self, identifier: &str) -> Option<&mut ProfileEntry> {
        let id = match self.entries.contains_key(identifier) {
            true => identifier.to_string(),
            false => self.entry_names.get(identifier)?.clone(),
        };
        self.entries.get_mut(&id)
    }

    /// The entries of this profile in entry-id order, starting at `start` (inclusive) when
    /// a page resumes there — the order every `ListProfileEntries` page of this profile
    /// walks.
    pub fn entries_from<'profile>(
        &'profile self,
        start: Option<&str>,
    ) -> impl Iterator<Item = &'profile ProfileEntry> + 'profile {
        // Owned before the iterator is built, so what it yields borrows the PROFILE and
        // nothing of this call's arguments.
        let start = start.unwrap_or_default().to_string();
        self.entries.range(start..).map(|(_, entry)| entry)
    }

    /// The entry `name` names in this profile, resolved through the NAME index only: what
    /// the uniqueness check of a create asks, since the `Name` and `Id` patterns overlap
    /// and a name must not be reported as taken because some other entry's id reads like
    /// it.
    pub fn entry_by_name(&self, name: &str) -> Option<&ProfileEntry> {
        self.entry_names
            .get(name)
            .and_then(|id| self.entries.get(id))
    }

    /// The entry this profile already holds for the extension `extension_id`, if any:
    /// what makes a second entry for one extension a conflict.
    pub fn entry_for_extension(&self, extension_id: &str) -> Option<&ProfileEntry> {
        self.entry_extensions
            .get(extension_id)
            .and_then(|id| self.entries.get(id))
    }

    /// The entry a `clientToken` already created in this profile, if any.
    pub fn entry_for_client_token(&self, client_token: &str) -> Option<&ProfileEntry> {
        self.entry_client_tokens
            .get(client_token)
            .and_then(|id| self.entries.get(id))
    }

    /// Store `entry` in this profile, with the name and extension indexes that address
    /// it, and record the `client_token` that created it.
    ///
    /// The ONE place an entry is inserted, so no caller can store one the indexes do not
    /// know about.
    pub fn insert_entry(&mut self, entry: ProfileEntry, client_token: Option<String>) {
        self.entry_names.insert(entry.name.clone(), entry.id.clone());
        self.entry_extensions
            .insert(entry.extension_id.clone(), entry.id.clone());
        if let Some(token) = client_token {
            self.entry_client_tokens.insert(token, entry.id.clone());
        }
        self.entries.insert(entry.id.clone(), entry);
    }

    /// Remove the entry `id` and everything that addressed it, and answer it. The ONE
    /// place an entry is removed, for the same reason [`Self::insert_entry`] is the one
    /// place it is stored.
    pub fn remove_entry(&mut self, id: &str) -> Option<ProfileEntry> {
        let entry = self.entries.remove(id)?;
        self.entry_names.remove(&entry.name);
        self.entry_extensions.remove(&entry.extension_id);
        self.entry_client_tokens
            .retain(|_, created| created != &entry.id);
        Some(entry)
    }

    /// Apply `update` to the entry `identifier` names and answer the stored record it
    /// leaves, or `None` when this profile holds no such entry.
    ///
    /// The ONE place an entry is updated: a new name is written to the record AND to the
    /// name index together, so the entry is reachable under the name this call set and
    /// under no other. A new name another entry of the profile already holds is a CONFLICT,
    /// refused by the caller before it gets here.
    ///
    /// `now_millis` becomes `updatedAt` — "When the profile entry was last updated" — for an
    /// update that CARRIES a mutable member, whatever value it gives it; one that carries
    /// none changes nothing, including the timestamp.
    pub fn update_entry(
        &mut self,
        identifier: &str,
        update: ProfileEntryUpdate,
        now_millis: i64,
    ) -> Option<&ProfileEntry> {
        let id = match self.entries.contains_key(identifier) {
            true => identifier.to_string(),
            false => self.entry_names.get(identifier)?.clone(),
        };
        let held = self.entries.get(&id)?.name.clone();
        if update.changes_nothing() {
            return self.entries.get(&id);
        }
        // The index first, while nothing else borrows the profile: the name the entry held
        // names no entry once another one replaces it.
        if let Some(name) = update.name.as_deref() {
            if name != held {
                self.entry_names.remove(&held);
                self.entry_names.insert(name.to_string(), id.clone());
            }
        }
        let entry = self.entries.get_mut(&id)?;
        if let Some(name) = update.name {
            entry.name = name;
        }
        if let Some(description) = update.description {
            // "An empty string removes the description."
            entry.description = Some(description).filter(|value| !value.is_empty());
        }
        if let Some(role) = update.execution_role {
            // "An empty string removes the entry's role, so the profile's default applies."
            entry.execution_role = Some(role).filter(|value| !value.is_empty());
        }
        if let Some(policy) = update.version_policy {
            entry.version_policy = Some(policy);
            // The pin belongs to the policy that produced it: a policy that re-resolves on
            // every read leaves none behind.
            entry.pinned_version = update.pinned_version;
        }
        if let Some(settings) = update.settings {
            entry.settings = settings;
        }
        if let Some(interfaces) = update.interfaces {
            entry.interfaces = interfaces;
        }
        if let Some(approved) = update.approved {
            entry.approved = approved;
        }
        entry.updated_at_millis = now_millis;
        self.entries.get(&id)
    }
}

/// The changes one update asks of a profile: each member is `Some` exactly when the
/// request carried it, since "Only provided fields are changed; omitted fields remain
/// unchanged" (`UpdateProfile`).
///
/// [`ComAmazonawsCloudextensionsControlplaneState::update_profile`] applies it; the
/// uniqueness of a new [`Self::name`] is the caller's to refuse first, because that is a
/// conflict with another profile rather than something to store.
#[derive(Debug, Default, Clone)]
pub struct ProfileUpdate {
    /// "The new name of the profile", or `None` to keep the one it holds.
    pub name: Option<String>,
    /// The new description, as the request wrote it: the EMPTY string removes the stored
    /// one ("An empty string removes the description."), and `None` keeps it.
    pub description: Option<String>,
    /// The defaults the request carries, applied member by member over the stored ones.
    pub extension_defaults: Option<ExtensionDefaults>,
}

impl ProfileUpdate {
    /// Whether this update carries no mutable member at all, so there is nothing for it to
    /// change about the profile it addresses.
    pub fn changes_nothing(&self) -> bool {
        self.name.is_none() && self.description.is_none() && self.extension_defaults.is_none()
    }
}

/// `provided` applied over `stored`, member by member.
///
/// A member the request carries replaces the stored one, a member it omits keeps it, and a
/// clearable string it carries EMPTY removes it ("On update, an empty string removes the
/// default role." — `ExtensionDefaults$executionRole`), which is what makes omission mean
/// "unchanged" rather than "removed" at every level of the structure. What the request
/// carries for ONE interface type replaces the defaults the profile holds for that type
/// ([`merged_interface_defaults`]).
pub fn merged_extension_defaults(
    stored: Option<ExtensionDefaults>,
    provided: ExtensionDefaults,
) -> Option<ExtensionDefaults> {
    let stored = stored.unwrap_or_default();
    normalized_extension_defaults(Some(ExtensionDefaults {
        execution_role: match provided.execution_role {
            Some(role) => Some(role),
            None => stored.execution_role,
        },
        interface_defaults: match provided.interface_defaults {
            Some(provided) => Some(merged_interface_defaults(
                stored.interface_defaults,
                provided,
            )),
            None => stored.interface_defaults,
        },
    }))
}

/// The defaults as they are STORED: a clearable member carried empty holds no value.
///
/// Applied by every write of a profile's defaults, so neither a create nor an update can
/// store a role that the `RoleArn` every output reports it as is not (len 20..1011). A
/// structure the request carries stays a member of the record even when it sets nothing
/// inside it: an empty modelled structure is a present value, not an absent one.
pub fn normalized_extension_defaults(
    defaults: Option<ExtensionDefaults>,
) -> Option<ExtensionDefaults> {
    let mut defaults = defaults?;
    defaults.execution_role = defaults.execution_role.filter(|role| !role.is_empty());
    Some(defaults)
}

/// [`merged_extension_defaults`] for the interface defaults inside it.
///
/// The defaults for ONE interface type are replaced WHOLE by the ones the request carries for
/// that type — "Default options for the interfaces of the extensions in this profile, by
/// interface type" (`ExtensionDefaults$interfaceDefaults`): what the request carries for the
/// http type is what the profile then holds for it, so an update carrying those defaults with
/// no authentication chosen inside them (a union carried with no member, which states no
/// choice — [`crate::service`]'s front) leaves the profile with no http authentication of its
/// own, and every read of it reports the service's own instead. A type the request does not
/// carry keeps the defaults the profile holds for it.
fn merged_interface_defaults(
    stored: Option<InterfaceDefaults>,
    provided: InterfaceDefaults,
) -> InterfaceDefaults {
    let stored = stored.unwrap_or_default();
    InterfaceDefaults {
        http: match provided.http {
            Some(provided) => Some(provided),
            None => stored.http,
        },
    }
}

/// The changes one update asks of a profile ENTRY: each member is `Some` exactly when the
/// request carried it, since "Only provided fields are changed; omitted fields remain
/// unchanged" (`UpdateProfileEntry`).
///
/// [`Profile::update_entry`] applies it. What the request ASKS is judged before it gets
/// here — the release its version policy selects, the settings the patch leaves, the
/// capabilities the release admits ([`super::entry_rules`]) and the uniqueness of a new
/// [`Self::name`], which is a conflict with another entry rather than something to store.
#[derive(Debug, Default, Clone)]
pub struct ProfileEntryUpdate {
    /// "A new name for the entry, unique within the profile", or `None` to keep the one it
    /// holds.
    pub name: Option<String>,
    /// The new description, as the request wrote it: the EMPTY string removes the stored
    /// one ("An empty string removes the description."), and `None` keeps it.
    pub description: Option<String>,
    /// The new execution role, as the request wrote it: the EMPTY string removes the
    /// entry's own role, "so the profile's default applies", and `None` keeps it.
    pub execution_role: Option<String>,
    /// The version policy the request carries, which replaces the stored one whole —
    /// "Controls which extension version this entry tracks and how it adopts new releases"
    /// is one decision, not a set of independently held members.
    pub version_policy: Option<VersionPolicy>,
    /// The release the new [`Self::version_policy`] pins the entry to, applied with it:
    /// `None` for a policy that re-resolves on every read ([`ProfileEntry::pinned_version`]).
    pub pinned_version: Option<String>,
    /// The settings the entry stores after the request's merge patch was applied to the
    /// ones it held: `Some(None)` for a patch that removed every one of them, and `None`
    /// for a request that carried no patch.
    pub settings: Option<Option<::aws_smithy_types::Document>>,
    /// The per-interface options the request carries, which replace the stored ones.
    pub interfaces: Option<BTreeMap<String, InterfaceOptions>>,
    /// "The complete list of capability paths to approve, replacing the entry's current
    /// approvals. A capability left out of the list is no longer approved."
    pub approved: Option<BTreeSet<String>>,
}

impl ProfileEntryUpdate {
    /// Whether this update carries no mutable member at all, so there is nothing for it to
    /// change about the entry it addresses — the pin is not one of them: it is applied with
    /// the policy that produced it and means nothing without it.
    pub fn changes_nothing(&self) -> bool {
        self.name.is_none()
            && self.description.is_none()
            && self.execution_role.is_none()
            && self.version_policy.is_none()
            && self.settings.is_none()
            && self.interfaces.is_none()
            && self.approved.is_none()
    }
}

/// The profiles of ONE region, with the indexes that address them.
#[derive(Debug, Default)]
pub struct RegionalProfiles {
    /// The profiles, by id — the order every `ListProfiles` page of this region walks.
    profiles: BTreeMap<String, Profile>,
    /// Which profile holds which name, so a name resolves to a profile and a second
    /// profile cannot take a name already in use ("The profile name must be unique within
    /// the account." — `CreateProfile`).
    names: BTreeMap<String, String>,
    /// Which profile each `clientToken` already created.
    client_tokens: BTreeMap<String, String>,
}

impl RegionalProfiles {
    /// The id of the profile `identifier` names here: an `Identifier` is the union of the
    /// id and the name patterns, so it is either an id this region holds or the id its
    /// name index holds for that name. `None` when the region holds no such profile.
    ///
    /// The one place that resolution is written for a caller about to WRITE, which must
    /// hold the id rather than a borrow of the record.
    fn id_for(&self, identifier: &str) -> Option<String> {
        match self.profiles.contains_key(identifier) {
            true => Some(identifier.to_string()),
            false => self.names.get(identifier).cloned(),
        }
    }
}

impl ComAmazonawsCloudextensionsControlplaneState {
    /// The profile `identifier` names in `region` — its id, or its name — or `None` when
    /// that region holds no such profile.
    pub fn profile(&self, region: &str, identifier: &str) -> Option<&Profile> {
        let regional = self.regions.get(region)?;
        regional.profiles.get(identifier).or_else(|| {
            regional
                .names
                .get(identifier)
                .and_then(|id| regional.profiles.get(id))
        })
    }

    /// The profile `name` names in `region`, resolved through the NAME index only: what
    /// `CreateProfile`'s uniqueness check asks, since the `Name` and `Id` patterns overlap
    /// and a name must not be reported as taken because some other profile's id reads like
    /// it.
    pub fn profile_by_name(&self, region: &str, name: &str) -> Option<&Profile> {
        let regional = self.regions.get(region)?;
        regional
            .names
            .get(name)
            .and_then(|id| regional.profiles.get(id))
    }

    /// [`Self::profile`], for a caller about to write to the profile.
    pub fn profile_mut(&mut self, region: &str, identifier: &str) -> Option<&mut Profile> {
        let regional = self.regions.get_mut(region)?;
        let id = regional.id_for(identifier)?;
        regional.profiles.get_mut(&id)
    }

    /// The profile a `clientToken` already created in `region`, if any: "A unique,
    /// case-sensitive identifier that you provide to ensure the request is processed at
    /// most once." The token is scoped to the region its profile lives in, like the
    /// profile itself.
    pub fn profile_for_client_token(&self, region: &str, client_token: &str) -> Option<&Profile> {
        let regional = self.regions.get(region)?;
        regional
            .client_tokens
            .get(client_token)
            .and_then(|id| regional.profiles.get(id))
    }

    /// The profiles of `region` in id order, starting at `start` (inclusive) when a page
    /// resumes there.
    pub fn profiles_from<'store>(
        &'store self,
        region: &str,
        start: Option<&str>,
    ) -> impl Iterator<Item = &'store Profile> + 'store {
        // Owned before the iterator is built, so what it yields borrows the STORE and
        // nothing of this call's arguments.
        let start = start.unwrap_or_default().to_string();
        self.regions
            .get(region)
            .into_iter()
            .flat_map(move |regional| {
                regional
                    .profiles
                    .range(start.clone()..)
                    .map(|(_, profile)| profile)
            })
    }

    /// How many profiles this store holds across every region: what [`super::MAX_PROFILES`]
    /// is measured against, so the whole store stays bounded however many regions a caller
    /// signs for.
    pub fn profile_count(&self) -> usize {
        self.regions
            .values()
            .map(|regional| regional.profiles.len())
            .sum()
    }

    /// Store `profile` in `region`, with the name index that addresses it, and record the
    /// `client_token` that created it. The ONE place a profile is inserted.
    pub fn insert_profile(
        &mut self,
        region: &str,
        profile: Profile,
        client_token: Option<String>,
    ) {
        let regional = self.regions.entry(region.to_string()).or_default();
        regional
            .names
            .insert(profile.name.clone(), profile.id.clone());
        if let Some(token) = client_token {
            regional.client_tokens.insert(token, profile.id.clone());
        }
        regional.profiles.insert(profile.id.clone(), profile);
    }

    /// Apply `update` to the profile `identifier` names in `region` and answer the stored
    /// record it leaves, or `None` when that region holds no such profile.
    ///
    /// The ONE place a profile is updated: a new name is written to the record AND to the
    /// name index together, so the profile is reachable under the name this call set and
    /// under no other. A new name another profile of the region already holds is a
    /// CONFLICT, refused by the caller before it gets here.
    ///
    /// `now_millis` becomes `updatedAt` — "When the profile was last updated" — for an
    /// update that CARRIES a mutable member, whatever value it gives it; one that carries
    /// none changes nothing, including the timestamp.
    pub fn update_profile(
        &mut self,
        region: &str,
        identifier: &str,
        update: ProfileUpdate,
        now_millis: i64,
    ) -> Option<&Profile> {
        let regional = self.regions.get_mut(region)?;
        let id = regional.id_for(identifier)?;
        let held = regional.profiles.get(&id)?.name.clone();
        if update.changes_nothing() {
            return regional.profiles.get(&id);
        }
        // The index first, while nothing else borrows the region: the name the profile
        // held names no profile once another one replaces it.
        if let Some(name) = update.name.as_deref() {
            if name != held {
                regional.names.remove(&held);
                regional.names.insert(name.to_string(), id.clone());
            }
        }
        let profile = regional.profiles.get_mut(&id)?;
        if let Some(name) = update.name {
            profile.name = name;
        }
        if let Some(description) = update.description {
            // "An empty string removes the description."
            profile.description = Some(description).filter(|value| !value.is_empty());
        }
        if let Some(provided) = update.extension_defaults {
            profile.extension_defaults =
                merged_extension_defaults(profile.extension_defaults.take(), provided);
        }
        profile.updated_at_millis = now_millis;
        regional.profiles.get(&id)
    }

    /// Remove the profile `identifier` names in `region`, with the entries it owns and
    /// everything that addressed it, and answer it.
    ///
    /// A region left holding no profiles keeps no bucket, so the store holds nothing for a
    /// region whose last profile is gone.
    pub fn remove_profile(&mut self, region: &str, identifier: &str) -> Option<Profile> {
        let regional = self.regions.get_mut(region)?;
        let id = regional.id_for(identifier)?;
        let profile = regional.profiles.remove(&id)?;
        regional.names.remove(&profile.name);
        regional.client_tokens.retain(|_, created| created != &id);
        if regional.profiles.is_empty() {
            self.regions.remove(region);
        }
        Some(profile)
    }
}
