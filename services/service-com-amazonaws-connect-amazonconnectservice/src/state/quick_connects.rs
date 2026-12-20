// SPDX-License-Identifier: CC0-1.0

//! The quick connects (transfer destinations) of an instance: the record `CreateQuickConnect`
//! writes, the projection `DescribeQuickConnect` reports, the fields and the page a search of
//! them works over, and the rule a configuration is held to.
//!
//! One concern, so one file. The store hangs off the instance the quick connects belong to,
//! the same way every other resource inside an instance is kept, so an instance's delete
//! drops its quick connects with it.
//!
//! A quick connect's configuration names ONE destination, and which member carries it
//! follows the `QuickConnectType` the request chose: the model documents each of the three
//! destination members as "required only if QuickConnectType is <that type>"
//! (`smithy_query(query="shape",shape="QuickConnectConfig")`), so a configuration whose type
//! does not carry its own destination describes nothing and is refused rather than stored —
//! see [`missing_destination_member`].

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    ControlPlaneTagFilter, QuickConnect, QuickConnectConfig, QuickConnectSearchCriteria,
    QuickConnectSummary, StringCondition,
};

use super::{
    criteria_admits, tag_filter_admits, tags_out, to_date_time, InstanceRecord, SearchCriteria,
    SearchableFields,
};

/// How many quick connects one instance holds before `CreateQuickConnect` refuses with the
/// modelled `LimitExceededException`. The emulator's own bound on the store, for the reason
/// [`super::INSTANCE_QUOTA`] gives; released by `DeleteQuickConnect` (and by deleting the
/// instance).
pub const QUICK_CONNECTS_PER_INSTANCE_QUOTA: usize = 1_000;

/// The `QuickConnectType` values, from the `com.amazonaws.connect#QuickConnectType` enum
/// (`smithy_query(query="shape",shape="QuickConnectType")` -> USER, QUEUE, PHONE_NUMBER,
/// FLOW), each paired with the `QuickConnectConfig` member the model documents as required
/// for it.
pub const QUICK_CONNECT_DESTINATIONS: [(&str, &str); 4] = [
    ("USER", "UserConfig"),
    ("QUEUE", "QueueConfig"),
    ("PHONE_NUMBER", "PhoneConfig"),
    ("FLOW", "FlowConfig"),
];

/// The segment a quick connect's ARN adds to its instance's own: AWS publishes a quick
/// connect as the instance's transfer destination
/// (`arn:…:instance/<InstanceId>/transfer-destination/<QuickConnectId>`).
pub const TRANSFER_DESTINATION_SEGMENT: &str = "transfer-destination";

/// The page size `SearchQuickConnects` reports when the caller sends no `MaxResults`: its
/// page-size member documents no default
/// (`smithy_query(query="doc",shape="SearchQuickConnectsRequest",member="MaxResults")` ->
/// "The maximum number of results to return per page."), so the modelled maximum of the shape
/// it targets (`MaxResult100`, range 1..100) stands in, for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as
/// one page can legally hold.
pub const SEARCH_QUICK_CONNECTS_DEFAULT_PAGE_SIZE: usize = 100;

/// The page size `ListQueueQuickConnects` reports when the caller sends no `MaxResults`: the
/// default its own page-size member documents
/// (`smithy_query(query="doc",shape="ListQueueQuickConnectsRequest",member="MaxResults")` ->
/// "The maximum number of results to return per page. The default MaxResult size is 100."),
/// which is also the maximum of the shape that member targets (`MaxResult100`, range 1..100).
pub const LIST_QUEUE_QUICK_CONNECTS_DEFAULT_PAGE_SIZE: usize = 100;

/// The `FieldName` values a quick-connect search condition is compared against, from the
/// model's own note on the criteria's leaf
/// (`smithy_query(query="doc",shape="QuickConnectSearchCriteria",member="StringCondition")` ->
/// "The currently supported values for FieldName are name, description, and resourceID."),
/// paired here with the record member each one reads
/// ([`QuickConnectRecord::searchable_fields`]).
pub const QUICK_CONNECT_SEARCH_FIELDS: [&str; 3] = ["name", "description", "resourceID"];

/// The `QuickConnectConfig` member `config` has to carry and does not, or `None` when the
/// configuration names the destination its type requires.
///
/// The type decides which member that is ([`QUICK_CONNECT_DESTINATIONS`]); a type this
/// service does not know names no member, so nothing is reported for it and the member the
/// enum admits is what the boundary already held the value to.
#[must_use]
pub fn missing_destination_member(config: &QuickConnectConfig) -> Option<&'static str> {
    let (_, member) = QUICK_CONNECT_DESTINATIONS
        .iter()
        .find(|(quick_connect_type, _)| *quick_connect_type == config.quick_connect_type)?;
    let carried = match *member {
        "UserConfig" => config.user_config.is_some(),
        "QueueConfig" => config.queue_config.is_some(),
        "PhoneConfig" => config.phone_config.is_some(),
        _ => config.flow_config.is_some(),
    };
    (!carried).then_some(*member)
}

/// One stored quick connect, inside its instance.
#[derive(Debug, Clone)]
pub struct QuickConnectRecord {
    /// `QuickConnectId`: this quick connect's identifier, and this record's key in the
    /// instance.
    pub id: String,
    /// `QuickConnectARN`: the instance's own ARN plus the transfer-destination segment and
    /// this identifier.
    pub arn: String,
    /// `Name`: unique within the instance, which is what makes a same-name create a
    /// duplicate.
    pub name: String,
    pub description: Option<String>,
    /// The configuration as created: the destination this quick connect transfers to.
    pub config: QuickConnectConfig,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl QuickConnectRecord {
    /// The modelled `QuickConnect` shape `DescribeQuickConnect` returns.
    #[must_use]
    pub fn to_quick_connect(&self) -> QuickConnect {
        QuickConnect {
            quick_connect_arn: Some(self.arn.clone()),
            quick_connect_id: Some(self.id.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            quick_connect_config: Some(self.config.clone()),
            tags: tags_out(&self.tags),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The modelled `QuickConnectSummary` shape a listing of quick connects returns: the
    /// identifying members of the record, plus the type its own configuration names.
    #[must_use]
    pub fn to_summary(&self) -> QuickConnectSummary {
        QuickConnectSummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            quick_connect_type: Some(self.config.quick_connect_type.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The fields a search condition names this quick connect by
    /// ([`QUICK_CONNECT_SEARCH_FIELDS`]), each paired with the value this record holds for
    /// it: its name, its description where it has one, and its own identifier.
    #[must_use]
    pub fn searchable_fields(&self) -> [(&str, Option<&str>); 3] {
        [
            (QUICK_CONNECT_SEARCH_FIELDS[0], Some(self.name.as_str())),
            (QUICK_CONNECT_SEARCH_FIELDS[1], self.description.as_deref()),
            (QUICK_CONNECT_SEARCH_FIELDS[2], Some(self.id.as_str())),
        ]
    }
}

/// The criteria `SearchQuickConnects` narrows by, read as [`super::resource_search`] reads
/// every control-plane search criteria of this service.
impl SearchCriteria for QuickConnectSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }
}

impl InstanceRecord {
    /// The id of this instance's quick connect called `name`, if it has one. A quick
    /// connect's name is unique within its instance, which is what makes a same-name create
    /// a duplicate.
    #[must_use]
    pub fn quick_connect_id_named(&self, name: &str) -> Option<&str> {
        self.quick_connects
            .values()
            .find(|quick_connect| quick_connect.name == name)
            .map(|quick_connect| quick_connect.id.as_str())
    }

    /// The ARN a quick connect of this instance carries: the instance's own ARN plus the
    /// transfer-destination segment and the quick connect's identifier.
    #[must_use]
    pub fn transfer_destination_arn(&self, quick_connect_id: &str) -> String {
        format!(
            "{}/{TRANSFER_DESTINATION_SEGMENT}/{quick_connect_id}",
            self.arn
        )
    }

    /// The quick connects `quick_connect_ids` names, as the summaries a listing of one queue's
    /// associations reports them, each paired with the identifier a page of them is cut on.
    ///
    /// A pure read of the store, walked over the instance's own records rather than over the
    /// names the queue holds: the quick connects are the INSTANCE's resources, so an identifier
    /// no record of this instance answers to — one a delete dropped, say — is named by nothing
    /// that exists and is reported by nothing. Walking the records is also what puts the answer
    /// in ascending identifier order, the order the records are kept in and the key a page
    /// cursor names ([`super::paginate`]).
    #[must_use]
    pub fn associated_quick_connects(
        &self,
        quick_connect_ids: &[String],
    ) -> Vec<(String, QuickConnectSummary)> {
        self.quick_connects
            .iter()
            .filter(|(id, _)| {
                quick_connect_ids
                    .iter()
                    .any(|associated| associated == *id)
            })
            .map(|(id, record)| (id.clone(), record.to_summary()))
            .collect()
    }

    /// Every quick connect of this instance the search `criteria` and `tag_filter` admit, each
    /// paired with the identifier a page of them is cut on and projected as the modelled shape
    /// a search reports.
    ///
    /// A pure read of the store: the page a search answers with is cut out of this by
    /// [`super::paginate`] once the guard is released, and the count it reports is how many
    /// entries this hands back. Criteria the request leaves out narrow nothing, so a search
    /// carrying neither reports every quick connect the instance holds — in ascending
    /// identifier order, the order the records are kept in and the key a page cursor names.
    #[must_use]
    pub fn searched_quick_connects(
        &self,
        criteria: Option<&QuickConnectSearchCriteria>,
        tag_filter: Option<&ControlPlaneTagFilter>,
    ) -> Vec<(String, QuickConnect)> {
        self.quick_connects
            .values()
            .filter(|record| {
                let fields = record.searchable_fields();
                let fields: SearchableFields<'_> = &fields;
                criteria.is_none_or(|criteria| criteria_admits(criteria, fields))
                    && tag_filter.is_none_or(|filter| tag_filter_admits(filter, &record.tags))
            })
            .map(|record| (record.id.clone(), record.to_quick_connect()))
            .collect()
    }
}
