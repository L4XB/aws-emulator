// SPDX-License-Identifier: CC0-1.0

//! The domain layouts a domain holds: the layout `CreateDomainLayout` persisted, the
//! version its create minted, and the sentences every operation addressing one words its
//! refusals with.
//!
//! A domain layout is a resource OF its domain, identified by the
//! (`DomainName`, `LayoutDefinitionName`) pair — the name is the `@httpLabel` of every
//! domain-layout operation — so the records live on [`super::Domain`] and are dropped with
//! it.
//!
//! `IsDefault` is stored exactly as the request sent it, per layout: the member is "If set
//! to true for a layout, this layout will be used by default to view data. If set to
//! false, then the layout will not be used by default, but it can be used to view data by
//! explicitly selecting it in the console"
//! (`smithy_query(query="doc", shape="CreateDomainLayoutRequest", member="IsDefault")`), a
//! property of the layout it was sent for and of no other, so a write naming one layout
//! never rewrites what another layout reports.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::ops::types::LayoutItem;

/// Emulator resource guard, NOT an AWS quota: the most domain layouts this emulator stores
/// for one domain. Set well above any realistic emulator workload, and checked before the
/// insert so repeated `CreateDomainLayout` calls cannot grow the store without bound.
pub const MAX_DOMAIN_LAYOUTS_PER_DOMAIN: usize = 1_000;

/// The `Version` a created layout carries: `Version` is "The version used to create
/// layout"
/// (`smithy_query(query="doc", shape="CreateDomainLayoutResponse", member="Version")`) —
/// the version of the layout definition the service creates a layout AT, not a count of
/// the edits made to it — so it is minted by the create and an edit of the layout leaves
/// it where the create put it.
pub const LAYOUT_VERSION: &str = "0";

/// One stored domain layout: the layout and the labels a write persisted, the version its
/// create minted, and the instants it was created and last edited at.
#[derive(Debug, Clone)]
pub struct StoredDomainLayout {
    /// `LayoutDefinitionName`, as stored (also this record's key in
    /// [`super::Domain::domain_layouts`]).
    pub name: String,
    /// `Description`, as stored. The member is required of a create, so every stored
    /// layout carries one.
    pub description: String,
    /// `DisplayName`, as stored. Required of a create for the same reason.
    pub display_name: String,
    /// `IsDefault`, as the write that set it sent it — a property of THIS layout, so
    /// nothing done to another layout of the same domain moves it.
    pub is_default: bool,
    /// `LayoutType`, as stored.
    pub layout_type: String,
    /// `Layout`, as stored: "A customizable layout that can be used to view data under a
    /// Customer Profiles domain". It is caller-authored content, so it is persisted as the
    /// request stated it and reported back unchanged.
    pub layout: String,
    /// `Version`, as the create that stored this layout minted it
    /// ([`LAYOUT_VERSION`]): a property of the create, so an edit leaves it alone and every
    /// read reports the version the layout was created at.
    pub version: String,
    /// `Tags`, as stored. Only a create carries them: no domain-layout operation of this
    /// surface takes a tag map for an existing layout.
    pub tags: Option<HashMap<String, String>>,
    /// `CreatedAt`: generated once, when the layout was created, and never recomputed.
    pub created_at: SystemTime,
    /// `LastUpdatedAt`: the instant the layout was most recently edited, which is the
    /// instant it was created until an edit lands ([`super::edited_at`]).
    pub last_updated_at: SystemTime,
}

impl StoredDomainLayout {
    /// Stamp this layout as a landed edit leaves it: the instant the edit is reported to
    /// have happened at ([`super::edited_at`], so two edits inside one reported second
    /// still read in order). `Version` is not touched — it is the version the layout was
    /// CREATED at ([`LAYOUT_VERSION`]).
    pub fn edited(&mut self, now: SystemTime) {
        self.last_updated_at = super::edited_at(self.last_updated_at, now);
    }

    /// `Tags` as a domain-layout projection reports it: the tag map this layout carries,
    /// PRESENT and empty for a layout that carries none, exactly as
    /// [`super::Domain::reported_tags`] reports a domain's.
    pub fn reported_tags(&self) -> Option<HashMap<String, String>> {
        Some(self.tags.clone().unwrap_or_default())
    }

    /// This layout as one item of a listing: every member of the stored record a summary
    /// carries, so a listing and a read cannot disagree about one layout. `Layout` itself
    /// is not among them — `LayoutItem` declares no such member.
    pub fn item(&self) -> LayoutItem {
        LayoutItem {
            layout_definition_name: self.name.clone(),
            description: self.description.clone(),
            display_name: self.display_name.clone(),
            is_default: self.is_default,
            layout_type: self.layout_type.clone(),
            tags: self.reported_tags(),
            created_at: super::to_date_time(self.created_at),
            last_updated_at: super::to_date_time(self.last_updated_at),
        }
    }
}

/// The `ResourceNotFoundException` message for a domain layout a domain does not hold, as
/// the service words that refusal: the resource kind as the API spells it and "is not
/// found", whose only variable part is the `LayoutDefinitionName` the request's URI label
/// carried. The domain is the one the request addressed, so it is not restated — the form
/// [`super::segment_definition_not_found`] and [`super::intent_definition_not_found`] take
/// for the other resources addressed under a domain by a second label. Shared by every
/// operation addressing one layout, so the same absent name reads the same whichever of
/// them was called.
pub fn domain_layout_not_found(layout_definition_name: &str) -> String {
    format!("DomainLayout {layout_definition_name} is not found")
}

/// The `ResourceNotFoundException` message the DOMAIN-LAYOUT operations word an absent
/// domain with: the operations bound under `/domains/{DomainName}/layouts` report that
/// absence in the sentence this service's domain-scoped operations share
/// ([`super::domain_not_found`]), whose only variable part is the `DomainName` the
/// request's URI label carried.
pub fn domain_layout_domain_not_found(domain_name: &str) -> String {
    super::domain_not_found(domain_name)
}

/// The `BadRequestException` message for a layout name the domain already holds: the
/// create addresses the layout by name, so a name already taken names an existing layout
/// and is never overwritten — the sentence this service words an already-existing resource
/// with ([`super::segment_definition_exists`]), with the name the request's
/// `{LayoutDefinitionName}` label carried as its only variable part.
pub fn domain_layout_exists(layout_definition_name: &str) -> String {
    format!("Layout with name {layout_definition_name} already exists")
}

/// The `BadRequestException` message the EDIT of a layout words an absent layout with: the
/// service answers an `UpdateDomainLayout` naming a layout that was never created as an
/// INVALID REQUEST rather than as an absent resource, so the refusal is worded as the
/// counterpart of [`domain_layout_exists`] — a name that names no layout cannot be edited —
/// with the name the request's `{LayoutDefinitionName}` label carried as its only variable
/// part. The READ of one layout reports that same absence as an absent resource
/// ([`domain_layout_not_found`]).
pub fn domain_layout_does_not_exist(layout_definition_name: &str) -> String {
    format!("Layout with name {layout_definition_name} doesn't exist")
}
