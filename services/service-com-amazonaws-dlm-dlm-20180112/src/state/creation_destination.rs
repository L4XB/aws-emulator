// SPDX-License-Identifier: CC0-1.0

//! Where a policy may create the snapshots of the resources it targets.
//!
//! `CreateRule$Location` documents a relation between the destination a schedule
//! creates its snapshots in and the location of the resources the policy targets:
//! "Specifies the destination for snapshots created by the policy. The allowed
//! destinations depend on the location of the targeted resources. If the policy
//! targets resources in a Region, then you must create snapshots in the same
//! Region as the source resource. If the policy targets resources in a Local
//! Zone, you can create snapshots in the same Local Zone or in its parent Region.
//! If the policy targets resources on an Outpost, then you can create snapshots
//! on the same Outpost or in its parent Region."
//! (`smithy_query(query="doc", shape="CreateRule", member="Location")`).
//!
//! The member that states WHERE the targeted resources live is
//! `PolicyDetails$ResourceLocations` — "The location of the resources to backup.
//! If the source resources are located in a Region, specify `CLOUD` ... If the
//! source resources are located in a Local Zone, specify `LOCAL_ZONE` ... If the
//! source resources are located on an Outpost in your account, specify
//! `OUTPOST`" (`smithy_query(query="doc", shape="PolicyDetails",
//! member="ResourceLocations")`) — so the three bullets above pair each
//! `ResourceLocationValues` member with the `LocationValues` members a schedule
//! of such a policy may create its snapshots in ([`ALLOWED_DESTINATIONS`]).
//!
//! Nothing in the model expresses the pairing — it relates
//! `PolicyDetails$ResourceLocations` to the `CreateRule$Location` of each element
//! of `Schedules` — so it is enforced here, on EVERY schedule
//! (`@length(min: 1, max: 4)`): one policy states one location
//! (`ResourceLocationList` is `@length(min: 1, max: 1)`) and each of its
//! schedules states its own destination, so the destination refused is the one of
//! whichever schedule states a destination that location does not allow.
//!
//! What a request STATED is what is judged, the reading the sibling rule beside
//! it gives the same destination member
//! ([`super::cross_region_copy_location_violation`]): a configuration that states
//! no resource location states nothing about where its resources live for a
//! destination to be judged against, and a schedule that states no destination
//! asks for the member's documented default, `CLOUD` — the parent Region every
//! one of the three bullets allows. The in-Region location the service
//! MATERIALIZES onto a stored snapshot policy that stated none
//! ([`super::materialized_policy_details`]) is the filler a read reports rather
//! than a location the caller chose, so it is not read here as a statement
//! either — exactly as the materialized creation interval is not read as an
//! interval a request stated
//! ([`super::schedule_with_unsupported_create_interval`]).

use super::*;

/// The `ResourceLocationValues` member a policy states when the resources it
/// targets live in a Local Zone: `PolicyDetails$ResourceLocations` documents "If
/// the source resources are located in a Local Zone, specify `LOCAL_ZONE`".
pub const LOCAL_ZONE_RESOURCE_LOCATION: &str = "LOCAL_ZONE";

/// The `ResourceLocationValues` member a policy states when the resources it
/// targets live on an Outpost: "If the source resources are located on an
/// Outpost in your account, specify `OUTPOST`".
pub const OUTPOST_RESOURCE_LOCATION: &str = "OUTPOST";

/// The `LocationValues` member a schedule states to create its snapshots in the
/// same Local Zone as the source resource: `CreateRule$Location` documents "To
/// create snapshots in the same Local Zone as the source resource, specify
/// `LOCAL_ZONE`".
pub const LOCAL_ZONE_LOCATION: &str = "LOCAL_ZONE";

/// The `LocationValues` member a schedule states to create its snapshots on the
/// same Outpost as the source resource: "To create snapshots on the same Outpost
/// as the source resource, specify `OUTPOST_LOCAL`".
pub const OUTPOST_LOCAL_LOCATION: &str = "OUTPOST_LOCAL";

/// Where the resources a policy targets live, as one row of the pairing: the
/// `ResourceLocationValues` member that names the location, the `LocationValues`
/// members a schedule of such a policy may create its snapshots in, and the
/// documented sentence that says so.
struct ResourceLocation {
    stated: &'static str,
    allowed: &'static [&'static str],
    sentence: &'static str,
}

/// Every `ResourceLocationValues` member (`smithy_query(query="shape",
/// shape="ResourceLocationValues")`: `CLOUD | OUTPOST | LOCAL_ZONE`), each with
/// the `LocationValues` members a schedule of a policy stating it may create its
/// snapshots in (`smithy_query(query="shape", shape="LocationValues")`:
/// `CLOUD | OUTPOST_LOCAL | LOCAL_ZONE`).
///
/// The three rows are the three bullets of `CreateRule$Location`, read with the
/// sentence `PolicyDetails$ResourceLocations` gives each of its own values:
/// resources in a Region (`CLOUD`) must have their snapshots created in the same
/// Region, resources in a Local Zone may use the same Local Zone or its parent
/// Region, and resources on an Outpost may use the same Outpost or its parent
/// Region. That parent Region is the in-Region destination
/// [`CLOUD_LOCATION`](super::CLOUD_LOCATION), which is why every row carries it.
///
/// A location outside this table is one no bullet speaks about, so a
/// configuration stating it is held to no pairing here.
const ALLOWED_DESTINATIONS: [ResourceLocation; 3] = [
    ResourceLocation {
        stated: CLOUD_LOCATION,
        allowed: &[CLOUD_LOCATION],
        sentence: "If the policy targets resources in a Region, then you must create snapshots in \
                   the same Region as the source resource.",
    },
    ResourceLocation {
        stated: LOCAL_ZONE_RESOURCE_LOCATION,
        allowed: &[LOCAL_ZONE_LOCATION, CLOUD_LOCATION],
        sentence: "If the policy targets resources in a Local Zone, you can create snapshots in \
                   the same Local Zone or in its parent Region.",
    },
    ResourceLocation {
        stated: OUTPOST_RESOURCE_LOCATION,
        allowed: &[OUTPOST_LOCAL_LOCATION, CLOUD_LOCATION],
        sentence: "If the policy targets resources on an Outpost, then you can create snapshots \
                   on the same Outpost or in its parent Region.",
    },
];

/// Why a schedule may not create its snapshots where it states them, given where
/// the policy states the resources it targets live, or `None` when every schedule
/// states a destination that location allows — and when the configuration states
/// no resource location, or no schedule states a destination, since then nothing
/// was stated for the pairing to be read off.
///
/// Both write paths run it, after the rules that judge WHICH configuration
/// members the policy they write may state at all
/// ([`WrittenConfiguration::policy_type_violation`]): both members are
/// documented for custom policies alone, so a policy that may state neither is
/// refused for the member itself — the parameter the caller has to remove — and
/// only a policy that may state both has a pairing for these sentences to be
/// asked about. It runs before the first write, so no stored policy carries a
/// configuration the sentences rule out and no read reports one.
pub fn creation_destination_violation(
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    let details = details?;
    let location = stated_resource_location(details.resource_locations.as_deref()?)?;
    details
        .schedules
        .as_ref()?
        .iter()
        .enumerate()
        .find_map(|(position, schedule)| {
            let destination = schedule.create_rule.as_ref()?.location.as_deref()?;
            if location.allowed.contains(&destination) {
                return None;
            }
            let label = schedule_label(position, schedule);
            Some(destination_refused_for_resource_location(
                &label,
                destination,
                location,
            ))
        })
}

/// Where `resource_locations` says the targeted resources live, as the row of
/// [`ALLOWED_DESTINATIONS`] for it, or `None` when it states no location that
/// table speaks about.
///
/// `ResourceLocationList` is `@length(min: 1, max: 1)`, so a configuration
/// states ONE location; the list is read for the location it names rather than
/// by position, so a widened list would hold a stated destination to the first
/// documented location it names.
fn stated_resource_location(resource_locations: &[String]) -> Option<&'static ResourceLocation> {
    ALLOWED_DESTINATIONS.iter().find(|location| {
        resource_locations
            .iter()
            .any(|stated| stated == location.stated)
    })
}

/// The `InvalidRequestException` for a schedule that creates its snapshots
/// somewhere the location of the targeted resources does not allow. The message
/// is built from the request: it names the member that states the destination,
/// the schedule carrying it and the destination itself, then the member that
/// states where the resources live beside the value stated for it, and the
/// documented sentence that rules the pairing out.
fn destination_refused_for_resource_location(
    label: &str,
    destination: &str,
    location: &ResourceLocation,
) -> InvalidRequestException {
    invalid_request(format!(
        "The parameter CreateRule.Location in schedule {{{label}}} was {destination}. The \
         parameter {} was {}. {}",
        policy_details_member(RESOURCE_LOCATIONS_MEMBER),
        location.stated,
        location.sentence
    ))
}
