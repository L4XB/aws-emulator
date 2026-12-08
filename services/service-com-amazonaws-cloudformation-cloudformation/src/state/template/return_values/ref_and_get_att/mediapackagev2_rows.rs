// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the three NAMED AWS Elemental MediaPackage v2 types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and that file stays inside the line bound this project holds a file to.
//!
//! Each type's `Ref` returns the resource's ARN (its primary identifier) and `Fn::GetAtt` reads
//! that ARN as `Arn`. The ARN is COMPUTED rather than a stand-in: every ARN of that service is
//! the hierarchy of names the declaration states, under this account and the stack's Region
//! (`channelGroup/<group>/channel/<channel>/originEndpoint/<endpoint>`), so this is the ARN its
//! own create answers with. The read-only values that service decides — the two instants it
//! keeps for the resource, and a channel group's `EgressDomain` — are not computed here: each
//! reaches the resource off that service's own answer
//! ([`crate::state::provisioner::Provisioner::MediaPackageV2Resource`]).
//!
//! (The two POLICY types have no row: a policy is the document ON one of those resources, so its
//! identity is the names its call addresses it by
//! ([`crate::state::template::composite_identity_properties`]) and it publishes no attribute.)

use super::*;

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn mediapackagev2_return_values(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        mediapackagev2::MEDIAPACKAGEV2_SIGNING_NAME,
        region,
        &mediapackagev2_arn_path(resource_type, properties, name, scope, budget),
    );
    attributes.insert("Arn".to_string(), arn.clone());
    // The two instants that service keeps for every resource, and the egress domain it announces
    // a channel group under: each is its own and reaches the resource off its answer rather than
    // from here.
    let service_assigned: &[&str] = if resource_type == MEDIAPACKAGEV2_CHANNEL_GROUP {
        &["CreatedAt", "EgressDomain", "ModifiedAt"]
    } else {
        &["CreatedAt", "ModifiedAt"]
    };
    for attribute in service_assigned {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (arn, attributes)
}
