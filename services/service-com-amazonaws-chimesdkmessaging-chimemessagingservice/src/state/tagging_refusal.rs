// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal a tagging call earns for an ARN of THIS service that names no resource
//! it holds, read in both directions.
//!
//! The family's three generic tagging routes (`GET /tags?arn=…`,
//! `POST /tags?operation=tag-resource`, `POST /tags?operation=untag-resource`) are bound by
//! five of the six Chime SDK services, and a tagging request names no service: for the two
//! writes the resource ARN travels in the request BODY. So whichever member a client's
//! request reached serves it, for every member's resource, and that member cannot read a
//! sibling's store. Two readers of this one refusal follow from that:
//!
//! * FORWARDS — the three tagging handlers of this crate, which refuse an ARN of a resource
//!   type this service mints when this store holds nothing under it;
//! * BACKWARDS — this service's own deletes, which PUBLISH that same refusal in the family's
//!   shared ARN-keyed directory ([`::service_common::chime_tags::ChimeTagDirectory::withdraw`])
//!   for the ARN they have just stopped holding, so a sibling serving the next tagging call
//!   named by that ARN answers the owner's refusal instead of reporting a deleted resource as
//!   a live, untagged one.
//!
//! Stating it once is what keeps the two directions from drifting: the refusal a sibling
//! serves for one of this service's deleted ARNs is the refusal this service serves for it,
//! `Code` — the member a client branches on — included.

use ::service_common::chime_tags::{Withdrawal, WithdrawnClass};

/// The `Code` a tagging call's refusal of an ARN this service holds no resource under
/// carries.
///
/// The three tagging operations of this model declare no 404 shape at all
/// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`),
/// so the absence is reported through the modelled `BadRequestException` (HTTP 400) and it is
/// this `Code` that tells a client which 400 it is.
pub const ABSENT_TAGGED_RESOURCE_CODE: &str = "NotFound";

/// The `Message` that refusal carries.
///
/// It names no resource KIND because these routes are served by one member for every
/// member's resource, so the kind behind an ARN a tagging call names is not this service's
/// to state; the ARN itself is echoed, which is the only part of the request the refusal is
/// about.
#[must_use]
pub fn absent_tagged_resource_message(resource_arn: &str) -> String {
    format!("resource {resource_arn} does not exist")
}

/// What a delete of `resource_arn` records in the family's shared directory: the class, the
/// `Code` and the wording THIS service answers a tagging call naming that ARN with, now that
/// it holds no resource under it.
///
/// The class is the one its `Code` and sentence belong to — the family's
/// `BadRequestException` — and the member that happens to serve the call maps that class onto
/// the shape its OWN model declares for it, carrying the `Code` and the sentence through
/// unchanged.
#[must_use]
pub fn withdrawal_for(resource_arn: &str) -> Withdrawal {
    Withdrawal::new(
        WithdrawnClass::InvalidRequest,
        ABSENT_TAGGED_RESOURCE_CODE,
        absent_tagged_resource_message(resource_arn),
    )
}
