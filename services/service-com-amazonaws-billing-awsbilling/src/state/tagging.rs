// SPDX-License-Identifier: CC0-1.0

//! The decision every operation of this service's tagging plane takes about the
//! resource an `ResourceArn` names: whether its tags are the customer's to read
//! or change, and if not, which refusal answers the call.
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` all identify their
//! target the same way and draw the same two lines on it — a view AWS manages is
//! not taggable ([`super::BillingView::is_managed`]) and an ARN naming no stored
//! resource does not exist — so the decision lives here once
//! ([`ComAmazonawsBillingAwsbillingState::tagging_target`] and its `_mut`
//! sibling) instead of beside each of the three handlers, which cannot then
//! drift apart on which refusal applies or on what it reports.
//!
//! The DECISION is shared, the exception is not: each handler turns a
//! [`TaggingRefusal`] into the modeled error its own operation declares, the way
//! the Enterprise Support reads lift [`super::enterprise_support_read_refusal`]
//! and the charge reports lift [`super::BillingMonthRefusal`].

use super::{
    BillingView, ComAmazonawsBillingAwsbillingState, BILLING_VIEW_RESOURCE_TYPE,
    MANAGED_VIEW_NOT_TAGGABLE, RESOURCE_NOT_FOUND_MESSAGE, VALIDATION_REASON_OTHER,
};
use crate::ops::types::{
    ResourceNotFoundException, ValidationException, ValidationExceptionField,
};

/// The request member every tagging operation identifies its resource by.
pub const TAGGING_RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// Why the resource an `resourceArn` names is not one whose tags the caller may
/// read or change — carrying the payload the refusal reports, so the three
/// handlers report one ARN's refusal identically whichever of them was asked.
#[derive(Debug, Clone)]
pub enum TaggingRefusal {
    /// The ARN names a view AWS manages on the account's behalf, whose tags are
    /// the service's own: a request to refuse as invalid (HTTP 400) over the
    /// member that carried the ARN.
    Managed(ValidationException),
    /// The ARN names no stored resource.
    Absent(ResourceNotFoundException),
}

/// The sentence that refuses a removal naming no tag key at all.
///
/// FIXED for this error class: it interpolates nothing — not the ARN, not a
/// count — so the refusal reads the same for every request that carries an
/// empty list.
const EMPTY_TAG_KEY_LIST: &str = "List of tag keys can't be empty";

/// The modeled `ValidationException` payload (HTTP 400) that refuses a removal
/// whose `resourceTagKeys` list is empty.
///
/// A removal acts on the keys the request names, so a list with no keys asks
/// for nothing the operation can do: it is a defect in the REQUEST, decided
/// before the ARN is resolved or the caller is placed, which is why the handler
/// answers it first. The refusal carries no `fieldList`: it is the service's own
/// rule about the list as a whole rather than a clause the modelled-constraint
/// walk in `crate::service` states about one member's value, and the member it
/// is about is named in the sentence.
pub fn empty_tag_key_list() -> ValidationException {
    ValidationException {
        message: EMPTY_TAG_KEY_LIST.to_string(),
        reason: VALIDATION_REASON_OTHER.to_string(),
        field_list: None,
    }
}

/// The modeled `ValidationException` payload (HTTP 400) that refuses a tagging
/// call against a view AWS manages, over the member that carried the ARN.
///
/// The `reason` is the modeled `other`: this refusal is a SEMANTIC one about the
/// resource the ARN addresses — a view whose tags are the service's own — and
/// not a member that fell outside a declared constraint, which is what
/// `fieldValidationFailed` names. A client branches on `reason` to tell "fix the
/// field" from "this resource cannot be operated on", so the two cannot share
/// one value.
fn managed_view_not_taggable() -> ValidationException {
    ValidationException {
        message: MANAGED_VIEW_NOT_TAGGABLE.to_string(),
        reason: VALIDATION_REASON_OTHER.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: TAGGING_RESOURCE_ARN_MEMBER.to_string(),
            message: MANAGED_VIEW_NOT_TAGGABLE.to_string(),
        }]),
    }
}

/// The modeled `ResourceNotFoundException` payload for a tagging call against
/// an ARN no stored resource answers to.
///
/// The tagging APIs answer the FIXED sentence [`RESOURCE_NOT_FOUND_MESSAGE`]
/// here: the ARN the request carried is reported in `resourceId`, the member the
/// model has for it, and not echoed into the message. Which STATUS it is carried
/// under is the answering component's, not this payload's — see the tagging
/// plane in `crate::service`.
fn tagging_target_not_found(resource_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        resource_id: resource_arn.to_string(),
        resource_type: BILLING_VIEW_RESOURCE_TYPE.to_string(),
    }
}

/// The whole decision of the tagging plane, over whatever borrow of the stored
/// record the caller looked the ARN up with: a stored view AWS manages is
/// refused as invalid, an ARN under which nothing is stored as absent, and
/// anything else — a stored CUSTOM view — is the caller's to tag, untag and
/// read.
///
/// Generic over the borrow so the decision is stated ONCE for both the read
/// accessor and the write one, each of which takes its own single lookup:
/// `Borrow<BillingView>` is satisfied by `&BillingView` and by
/// `&mut BillingView` alike.
fn resolve_tagging_target<View: ::std::borrow::Borrow<BillingView>>(
    found: Option<View>,
    resource_arn: &str,
) -> Result<View, TaggingRefusal> {
    match found {
        Some(view) if view.borrow().is_managed() => {
            Err(TaggingRefusal::Managed(managed_view_not_taggable()))
        }
        Some(view) => Ok(view),
        None => Err(TaggingRefusal::Absent(tagging_target_not_found(
            resource_arn,
        ))),
    }
}

impl ComAmazonawsBillingAwsbillingState {
    /// The view a tagging READ may report the tags of, or the refusal that read
    /// answers instead.
    ///
    /// `billing_group_views` are the `BILLING_GROUP` views this account has,
    /// projected off Billing Conductor's store by the caller before this one was
    /// locked ([`super::billing_group_views`]): a view of that type is one of
    /// this account's views, so this plane refuses it as a MANAGED view rather
    /// than as a resource that does not exist.
    pub fn tagging_target<'views>(
        &'views self,
        resource_arn: &str,
        billing_group_views: &'views ::std::collections::BTreeMap<String, BillingView>,
    ) -> Result<&'views BillingView, TaggingRefusal> {
        resolve_tagging_target(
            self.billing_views
                .get(resource_arn)
                .or_else(|| billing_group_views.get(resource_arn)),
            resource_arn,
        )
    }

    /// The stored view a tagging WRITE may change the tags of, or the refusal
    /// that write answers instead — the same decision [`Self::tagging_target`]
    /// takes, so the direction of the call does not change which resources are
    /// taggable.
    ///
    /// A projected view is decided first and from the projection alone: no
    /// record of it is held here to hand out a mutable borrow of, and a managed
    /// view is refused before any lookup either way.
    pub fn tagging_target_mut(
        &mut self,
        resource_arn: &str,
        billing_group_views: &::std::collections::BTreeMap<String, BillingView>,
    ) -> Result<&mut BillingView, TaggingRefusal> {
        if billing_group_views.contains_key(resource_arn) {
            return Err(TaggingRefusal::Managed(managed_view_not_taggable()));
        }
        resolve_tagging_target(self.billing_views.get_mut(resource_arn), resource_arn)
    }
}
