// SPDX-License-Identifier: CC0-1.0

//! Which Regions a MultiAvailabilityZone policy may copy its snapshots to.
//!
//! `CrossRegionCopyConfiguration$Destinations` documents two rules about the
//! list itself: "The destination Regions for the snapshot copies, specified as a
//! list of `CrossRegionCopyTarget`. You can specify up to 3 destinations. You can
//! specify each Region only once, and you can't specify the Region in which the
//! policy is created." (`smithy_query(query="doc",
//! shape="CrossRegionCopyConfiguration", member="Destinations")`).
//!
//! The ceiling is modelled — `CrossRegionCopyDestinationList` is
//! `@length(min: 1, max: 3)` (`smithy_query(query="shape",
//! shape="CrossRegionCopyDestinationList")`) — and the other two sentences are
//! not: the list carries no `uniqueItems`, and no trait can relate a destination
//! to the Region the request was signed for. So both are enforced here, on
//! whichever of the two places a request stated the configuration in
//! ([`super::MultiAvailabilityZoneOnlyRequest`] judges WHICH of them a policy
//! may use), before the first write, so no stored configuration repeats a Region
//! or names its own and no read reports one.
//!
//! The Region "in which the policy is created" is the Region the request belongs
//! to ([`super::request_region`]), which is the Region the policy lives in: a
//! create mints it there and an update addresses a policy of that Region alone.
//! The rules are about the destinations a request STATED, each by the
//! `CrossRegionCopyTarget$TargetRegion` it names; a target that names no Region
//! states no destination for either sentence to be asked about.

use super::*;

/// The wire name of the `CrossRegionCopyConfiguration` member that carries the
/// destination Regions, which is how a refusal names it.
const DESTINATIONS_MEMBER: &str = "Destinations";

/// The wire name of the `CrossRegionCopyTarget` member that names a destination
/// Region, which is how a refusal names the element at fault.
const TARGET_REGION_MEMBER: &str = "TargetRegion";

/// Where ONE request states the cross-Region copy settings of the
/// MultiAvailabilityZone policy it writes, beside the Region that policy lives
/// in.
#[derive(Debug, Clone, Copy)]
pub struct CrossRegionCopyDestinations<'request> {
    /// The Region the request belongs to, which is the Region the policy it
    /// writes is created in.
    pub region: &'request str,
    /// The configuration the request BODY states, if any.
    pub body: Option<&'request CrossRegionCopyConfiguration>,
    /// The configuration structure the request carries, which is the other place
    /// the settings may be stated in.
    pub details: Option<&'request PolicyDetails>,
}

impl CrossRegionCopyDestinations<'_> {
    /// Why Amazon Data Lifecycle Manager refuses the destination list this
    /// request states, or `None` when every destination it states names a
    /// Region other than the policy's own, and names it once.
    ///
    /// A request may state the configuration in the request body or inside
    /// `PolicyDetails` — stating it in both at once is refused before this
    /// ([`MultiAvailabilityZoneOnlyRequest::violation`]) — so at most one of the
    /// two is judged here, and the refusal names the member by the place the
    /// caller stated it in.
    pub fn violation(&self) -> Option<InvalidRequestException> {
        let in_details = self
            .details
            .and_then(|details| details.cross_region_copy_configuration.as_ref());
        let (configuration, member) = match (self.body, in_details) {
            (Some(configuration), _) => (
                configuration,
                member_path(CROSS_REGION_COPY_CONFIGURATION_MEMBER, DESTINATIONS_MEMBER),
            ),
            (None, Some(configuration)) => (
                configuration,
                member_path(
                    &policy_details_member(CROSS_REGION_COPY_CONFIGURATION_MEMBER),
                    DESTINATIONS_MEMBER,
                ),
            ),
            (None, None) => return None,
        };
        self.destinations_violation(configuration, &member)
    }

    /// The same, for the one configuration a request stated, named by `member`.
    ///
    /// The list is walked in the order the request states it and the FIRST
    /// destination either sentence rules out is the one refused, so a caller is
    /// told which element to correct; a destination that is both the policy's own
    /// Region and a repeat is refused for naming the policy's Region, the
    /// sentence it breaks on its own.
    fn destinations_violation(
        &self,
        configuration: &CrossRegionCopyConfiguration,
        member: &str,
    ) -> Option<InvalidRequestException> {
        let destinations = configuration.destinations.as_ref()?;
        let mut named: Vec<&str> = Vec::new();
        for (position, destination) in destinations.iter().enumerate() {
            let Some(region) = destination.target_region.as_deref() else {
                continue;
            };
            let element = target_region_path(member, position);
            if region == self.region {
                return Some(destination_is_the_policys_own_region(&element, region));
            }
            if named.contains(&region) {
                return Some(destination_named_twice(&element, region));
            }
            named.push(region);
        }
        None
    }
}

/// The parameter name of the `TargetRegion` of the destination at `position` of
/// `member`, spelled as every other refused nested parameter is
/// ([`collection_element`], [`member_path`]), so a caller can tell which element
/// of which list to correct.
fn target_region_path(member: &str, position: usize) -> String {
    member_path(
        &collection_element(member, &element_key(position)),
        TARGET_REGION_MEMBER,
    )
}

/// The `InvalidRequestException` for a destination naming the Region the policy
/// is created in. Built from the request: the element that names it, the Region
/// itself, then the documented sentence that rules it out.
fn destination_is_the_policys_own_region(element: &str, region: &str) -> InvalidRequestException {
    invalid_request(format!(
        "The parameter {element} was {region}. You can't specify the Region in which the policy \
         is created."
    ))
}

/// The `InvalidRequestException` for a destination list naming one Region more
/// than once, worded from the request the same way.
fn destination_named_twice(element: &str, region: &str) -> InvalidRequestException {
    invalid_request(format!(
        "The parameter {element} was {region}. You can specify each Region only once."
    ))
}
