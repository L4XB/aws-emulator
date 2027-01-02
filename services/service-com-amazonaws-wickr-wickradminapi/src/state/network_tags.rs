// SPDX-License-Identifier: CC0-1.0

//! The TAG SET of a network: how an ARN naming one is resolved, and the form a read of the
//! set reports it in.
//!
//! `NetworkResource` is taggable and its ARN template is `network/{networkId}`
//! (`smithy_query(query="shape",shape="NetworkResource")`), so the operations that read and
//! change a network's tags name the network by its whole ARN rather than by its id.
//! Resolving that ARN against the ARN the record itself reports is what makes the
//! partition, the region and the account in it count: an ARN other than the one this
//! endpoint minted for a network of this account names no resource here, however well it
//! matches the `NetworkResourceArn` pattern.

use super::*;

/// The most tags one network may hold.
///
/// `NetworkTags` is "a map of tag keys and values associated with a Wickr network" and
/// carries `@length(max: 50)` (`smithy_query(query="shape",shape="NetworkTags")`), so 50 is
/// the size the model gives that map — the bound on what a caller may put on one network,
/// and what stops a sequence of writes from growing the set without end. Every entry of the
/// set is one a caller named, the service setting none of its own, so the whole set is what
/// this bounds.
pub const NETWORK_TAGS_MAX: usize = 50;

/// The member a refusal of a submitted tag map names in `ErrorDetail$field`.
pub const NETWORK_TAGS_FIELD: &str = "tags";

/// Why a `tags` map was refused: the network would hold more tags than it may. FIXED but
/// for the bound itself, which is the model's: the reason names neither a key the request
/// carried nor how many the network already held.
pub fn network_tags_full_reason() -> String {
    format!("a network may carry at most {NETWORK_TAGS_MAX} tags")
}

impl NetworkRecord {
    /// Add or replace `requested` in this network's tag set, answering `false` and writing
    /// NOTHING when the set would then carry more tags than [`NETWORK_TAGS_MAX`] allows.
    ///
    /// The bound is taken on the MERGED set rather than on the request, because a request
    /// naming a key the network already holds replaces it instead of growing the set: what
    /// is bounded is what the store ends up holding.
    pub fn apply_tags(
        &mut self,
        requested: ::std::collections::HashMap<String, String>,
    ) -> bool {
        let mut merged = self.tags.clone();
        merged.extend(requested);
        if merged.len() > NETWORK_TAGS_MAX {
            return false;
        }
        self.tags = merged;
        true
    }
}

impl ComAmazonawsWickrWickradminapiState {
    /// The network whose own ARN is `arn`, or `None` when this store holds no such network.
    ///
    /// Reporting only — a lookup, never a write.
    pub fn network_by_arn(&self, arn: &str) -> Option<&NetworkRecord> {
        self.networks
            .values()
            .find(|record| record.network_arn == arn)
    }

    /// The same network, for a write that changes it.
    pub fn network_by_arn_mut(&mut self, arn: &str) -> Option<&mut NetworkRecord> {
        self.networks
            .values_mut()
            .find(|record| record.network_arn == arn)
    }
}

/// `tags` as the modelled `NetworkTags` map a read of a network's TAG SET answers with.
///
/// The store keys a network's tags in order so two reads of one network cannot disagree
/// about the set; `NetworkTags` is a map, so the order the wire carries the entries in is
/// the codec's and no part of the set.
///
/// This is the set the TAG surface reports: the pairs a caller put on the network and
/// nothing else. A read of the NETWORK ITSELF reports that set plus the service's own
/// entry for the resource ([`network_record_tags`]).
pub fn network_tags_view(
    tags: &BTreeMap<String, String>,
) -> ::std::collections::HashMap<String, String> {
    tags.iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The key the service's OWN entry in a network record's tag map carries.
///
/// FIXED text; the value is the network's own ARN, composed from the partition, Region and
/// account the request is served for and the network's id — never a literal.
pub const NETWORK_TAG_RESOURCE_ARN: &str = "resourceArn";

/// The tag map a read of the NETWORK reports: the pairs a caller put on it, plus the
/// service's own [`NETWORK_TAG_RESOURCE_ARN`] entry naming that network, which the record
/// carries whether or not anything tagged it.
///
/// RECORDED behaviour: the model says nothing about which keys the service itself sets, and
/// a network record comes back over the wire carrying that entry with the same value the
/// record reports as `networkArn`. It is the NETWORK's projection — `GetNetwork` and
/// `ListNetworks`, which report the resource — and not the tag surface's, whose readers and
/// writers deal in the caller's own pairs ([`network_tags_view`]).
///
/// A caller that put a pair under that key keeps it: what the record reports for a key is
/// the caller's value where the caller set one, and the network's ARN where nobody did, so
/// nothing a caller stored is overwritten by the projection.
pub fn network_record_tags(record: &NetworkRecord) -> BTreeMap<String, String> {
    let mut reported = record.tags.clone();
    reported
        .entry(NETWORK_TAG_RESOURCE_ARN.to_string())
        .or_insert_with(|| record.network_arn.clone());
    reported
}
