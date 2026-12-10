// SPDX-License-Identifier: CC0-1.0

//! The tag plane of this service's state: how a tagging call's `resourceArn`
//! names ONE Macie resource, and the tag set of that resource such a call
//! edits.
//!
//! Macie keeps a resource's tags ON the resource rather than in a directory of
//! its own: `CreateCustomDataIdentifier`, `CreateFindingsFilter`,
//! `CreateAllowList`, `CreateClassificationJob` and `CreateMember` each store
//! the `tags` their request carried on the record they mint, and that record is
//! what the resource's own read reports them from (`GetCustomDataIdentifier`,
//! `GetFindingsFilter`, `GetAllowList`, `DescribeClassificationJob`,
//! `GetMember`). A tagging call therefore resolves its ARN to the record that
//! HOLDS the tags and edits that one set, which is what keeps the call and
//! every reader of those tags from ever disagreeing about them.
//!
//! The ARN itself is read by the tree's ONE ARN parse
//! ([`::service_common::arn`]): what this module adds is which of this
//! service's resources an ARN of its own namespace names.

use std::collections::BTreeMap;

use super::allow_lists::ALLOW_LIST_RESOURCE_TYPE;
use super::classification_jobs::CLASSIFICATION_JOB_RESOURCE_TYPE;
use super::{
    ComAmazonawsMacie2Macie2State, ARN_SERVICE, CUSTOM_DATA_IDENTIFIER_RESOURCE_TYPE,
    FINDINGS_FILTER_RESOURCE_TYPE, MEMBER_RESOURCE_TYPE,
};

/// The query-string parameter `UntagResource` carries the keys to remove in:
/// the `httpQuery` name of its `tagKeys` member
/// (`smithy_query(query="operation",operation="UntagResource")`).
pub const TAG_KEYS_PARAMETER: &str = "tagKeys";

/// How the service refuses a request that carries nothing for a required
/// query-string parameter: its REST front door names the parameter the request
/// is missing, in brackets, and states nothing else. The variable part is the
/// parameter's own name.
pub fn missing_parameter_message(parameter: &str) -> String {
    format!("[{parameter}]")
}

impl ComAmazonawsMacie2Macie2State {
    /// The tag set of the Macie resource `arn` names in `region`, for a write,
    /// or `None` when the ARN names no resource this store holds there.
    ///
    /// Every resource type Macie mints an ARN for is resolved through the SAME
    /// accessor the operations of that resource read and write it through, so a
    /// tagging call reaches a record on exactly the terms its own operations do:
    /// a soft-deleted custom data identifier still has a tag set, because its
    /// read still reports one, and a record of another region has none here,
    /// because a Macie resource belongs to the region it was created in.
    ///
    /// The ARN is read by [`::service_common::arn::parse_of`], so an ARN of
    /// another vendor, or one that is no ARN at all, names nothing here; the
    /// partition and the account id are not consulted, because this emulator
    /// holds one of each and an ARN naming another addresses no resource it
    /// holds either way.
    pub fn resource_tags_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        let addressed = ::service_common::arn::parse_of(arn, ARN_SERVICE)?;
        // A request addresses the region it is signed for, and an ARN names the
        // region its resource lives in: an ARN from another region names nothing
        // this endpoint can change.
        if addressed.region != region {
            return None;
        }
        let resource_type = addressed.resource_type();
        // The id of a resource of THAT type, read in both forms AWS writes a
        // resource field in.
        let id = ::service_common::arn::resource_id_of_type(arn, resource_type)?;
        match resource_type {
            CUSTOM_DATA_IDENTIFIER_RESOURCE_TYPE => {
                self.identifier_mut(region, id).map(|held| &mut held.tags)
            }
            FINDINGS_FILTER_RESOURCE_TYPE => self
                .findings_filter_mut(region, id)
                .map(|held| &mut held.tags),
            ALLOW_LIST_RESOURCE_TYPE => self.allow_list_mut(region, id).map(|held| &mut held.tags),
            CLASSIFICATION_JOB_RESOURCE_TYPE => self.job_mut(region, id).map(|held| &mut held.tags),
            MEMBER_RESOURCE_TYPE => self.member_mut(region, id).map(|held| &mut held.tags),
            // Every other resource type is one this service mints no ARN for, so
            // no record of this store carries tags under it.
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::missing_parameter_message;

    /// The refusal a missing query-string parameter earns names that parameter
    /// and nothing else.
    #[test]
    fn a_missing_parameter_is_named_in_brackets() {
        for case in ["tagKeys", "nextToken"] {
            let actual = missing_parameter_message(case);
            assert_eq!(
                actual,
                format!("[{case}]"),
                "case {case:?}: expected the parameter named in brackets, got {actual:?}"
            );
        }
    }
}
