// SPDX-License-Identifier: CC0-1.0

//! Which hosted zone an `AliasTarget` names, and the problem a target that does
//! not lie within that zone is refused with.
//!
//! An alias "[routes] traffic to the resource" its target names, and the target
//! names that resource by the hosted zone it lives in (`HostedZoneId`) plus its
//! own name inside that zone (`DNSName`), so a target name outside the named
//! zone names no resource there and the alias routes nowhere. That is the one
//! rule this module decides, for every zone whose CONTENTS are decidable here:
//!
//! * a zone AWS PUBLISHES the id of, whose domain is published with it —
//!   `AliasTarget$HostedZoneId` states one id for every CloudFront distribution
//!   and one for every Global Accelerator accelerator, one per Region for
//!   the Amazon S3 website endpoints ("Specify the hosted zone ID for the region
//!   that you created the bucket in", with the published table beside it), and
//!   one per Region and family for the Elastic Load Balancing load balancers
//!   ("Specify the value of the hosted zone ID for the load balancer", with that
//!   service's own published table beside it);
//! * a hosted zone of the ACCOUNT's own, which this store holds the name of —
//!   "Another Route 53 resource record set in your hosted zone: Specify the
//!   hosted zone ID of your hosted zone. (An alias resource record set can't
//!   reference a resource record set in a different hosted zone.)", whose
//!   `DNSName` is then "the value of the `Name` element for a resource record
//!   set in the current hosted zone".
//!
//! A zone id read off the RESOURCE instead — an API's `regionalHostedZoneId`, an
//! interface endpoint's `HostedZoneId` — fixes no domain and names no zone of
//! this account, so there is nothing to hold a target against and every target it
//! names is accepted.
//!
//! A target that names an ADDRESS rather than a name is held against the SERVICE
//! whose resource answers there. A resource's endpoint in this emulator is
//! published as the `host:port` a client dials ([`super::alias_target_planes`]),
//! not as a name in the owning service's zone, so an address lies within a
//! published target zone exactly when the service that published it is the
//! service whose resources that zone holds — one zone id per service is what the
//! published ids are ([`published_target_zone_service`]) — and an address another
//! service published for one of ITS resources names no resource of that zone.
//! Declared under a hosted zone of the ACCOUNT instead, such an address is held
//! against the names that zone holds like any other target of it: an endpoint of
//! a service's own data plane is no record set of the account's zone.
//!
//! A target that names a NAME this emulator publishes for one of a service's
//! resources is held against that same service as well: a load balancer's name
//! lies within its Region's published Elastic Load Balancing domain where AWS's
//! own form was used, and within the zone this emulator mints its own names over
//! where the name is one of this emulator's — the publisher of the name is what
//! says whose resource it is
//! ([`super::alias_target_planes::alias_target_named_by`]). A name no service of
//! this emulator publishes, in no published domain — a name of the caller's own,
//! another provider's host — lies within no published target zone at all.
//!
//! Read from `smithy_query(query="doc",shape="AliasTarget",member="HostedZoneId")`
//! and the same query for `DNSName`.

use crate::state::{dns_name_address, name_is_in_zone, normalize_zone_id};

/// The target zones AWS publishes ONE id for, each with the domain the names of
/// the resources it holds lie in and the signing name of the service those
/// resources belong to.
///
/// `AliasTarget$HostedZoneId` spells both out — "CloudFront distribution:
/// Specify `Z2FDTNDATAQYW2`" and "Global Accelerator accelerator: Specify
/// `Z2BJ6XQ5FK7U4H`" — and `AliasTarget$DNSName` the domain each one's names lie
/// in: "the name of the associated CloudFront distribution, such as
/// `da1b2c3d4e5.cloudfront.net`", and an accelerator's own DNS name, which is a
/// label under `awsglobalaccelerator.com`. Each id names the zone of ONE
/// service's resources, which is the service named beside it (its `sigv4Name`,
/// the name this emulator records a published data-plane address under).
pub const GLOBAL_TARGET_ZONE_DOMAINS: &[(&str, &str, &str)] = &[
    ("Z2FDTNDATAQYW2", "cloudfront.net", "cloudfront"),
    (
        "Z2BJ6XQ5FK7U4H",
        "awsglobalaccelerator.com",
        "globalaccelerator",
    ),
];

/// The signing name of the service whose resources every Amazon S3 website
/// target zone holds: the website endpoints of a Region are Amazon S3's own
/// (`AliasTarget$DNSName`, "the domain name of the Amazon S3 website endpoint
/// that you created the bucket in").
const S3_WEBSITE_TARGET_ZONE_SERVICE: &str = "s3";

/// The signing name of the service whose resources every Elastic Load Balancing
/// target zone holds: the names in such a zone are that service's own load
/// balancers (`AliasTarget$HostedZoneId`, "Elastic Load Balancing load balancer:
/// Specify the value of the hosted zone ID for the load balancer", whose
/// `DNSName` is then "the value that you specified for `DNSName` when you
/// created or updated the load balancer").
const ELB_TARGET_ZONE_SERVICE: &str = "elasticloadbalancing";

/// The hosted zone id AWS publishes for each Region's Amazon S3 WEBSITE
/// endpoints, paired with the Region whose endpoints that zone holds.
///
/// `AliasTarget$HostedZoneId` points at this table by name for a bucket
/// configured as a static website ("Specify the hosted zone ID for the region
/// that you created the bucket in. For more information about valid values, see
/// the table Amazon S3 Website Endpoints in the Amazon Web Services General
/// Reference"), and `AliasTarget$DNSName` at the endpoint whose domain goes with
/// it ("the domain name of the Amazon S3 website endpoint that you created the
/// bucket in, for example, `s3-website.us-east-2.amazonaws.com`"). One id per
/// Region is what makes a target checkable from the request alone: the id fixes
/// the Region, and the Region fixes the endpoint domain
/// ([`s3_website_domains`]).
///
/// SOURCE: the published *Amazon S3 Website Endpoints* table of the Amazon Web
/// Services General Reference, which that member's own documentation links.
pub const S3_WEBSITE_TARGET_ZONE_REGIONS: &[(&str, &str)] = &[
    ("Z11KHD8FBVPUYU", "af-south-1"),
    ("ZNB98KWMFR0R6", "ap-east-1"),
    ("Z2M4EHUR26P7ZW", "ap-northeast-1"),
    ("Z3W03O7B5YMIYP", "ap-northeast-2"),
    ("Z2YQB5RD63NC85", "ap-northeast-3"),
    ("Z11RGJOFQNVJUP", "ap-south-1"),
    ("Z3O0J2DXBE1FTB", "ap-southeast-1"),
    ("Z1WCIGYICN2BYD", "ap-southeast-2"),
    ("Z1QDHH18159H29", "ca-central-1"),
    ("Z5CN8UMXT92WN", "cn-north-1"),
    ("Z282HJ1KT0DH03", "cn-northwest-1"),
    ("Z21DNDUVLTQW6Q", "eu-central-1"),
    ("Z3BAZG2TWCNX0D", "eu-north-1"),
    ("Z30OZKI7KPW7MI", "eu-south-1"),
    ("Z1BKCTXD74EZPE", "eu-west-1"),
    ("Z3GKZC51ZF0DB4", "eu-west-2"),
    ("Z3R1K369G5AVDG", "eu-west-3"),
    ("Z1MPMWCPA7YB62", "me-south-1"),
    ("Z7KQH4QJS55SO", "sa-east-1"),
    ("Z3AQBSTGFYJSTF", "us-east-1"),
    ("Z2O1EMRO9K5GLX", "us-east-2"),
    ("Z2NIFVYYW2VKV1", "us-gov-east-1"),
    ("Z31GFT0UA1I2HV", "us-gov-west-1"),
    ("Z2F56UZL2M1ACD", "us-west-1"),
    ("Z3BJ6K6RIION7M", "us-west-2"),
];

/// The label an Amazon S3 website endpoint host carries, in both spellings.
const S3_WEBSITE_LABEL: &str = "s3-website";

/// The DNS suffix AWS publishes a Region's endpoints under: the China Regions
/// publish theirs under their own suffix, every other Region under
/// `amazonaws.com`.
fn endpoint_suffix(region: &str) -> &'static str {
    match region.starts_with("cn-") {
        true => "amazonaws.com.cn",
        false => "amazonaws.com",
    }
}

/// The domains a Region's Amazon S3 website endpoints lie in.
///
/// Amazon S3 publishes that surface under BOTH spellings of the endpoint label
/// — `s3-website-<Region>.<suffix>` and `s3-website.<Region>.<suffix>` (Amazon
/// S3 User Guide, *Website endpoints*; `AliasTarget$DNSName` quotes the dotted
/// one) — and both name the same endpoints of the same Region, so a target
/// written either way lies within that Region's website zone.
#[must_use]
pub fn s3_website_domains(region: &str) -> [String; 2] {
    let suffix = endpoint_suffix(region);
    [
        format!("{S3_WEBSITE_LABEL}-{region}.{suffix}"),
        format!("{S3_WEBSITE_LABEL}.{region}.{suffix}"),
    ]
}

/// The label every Elastic Load Balancing name carries ahead of its Region or its
/// suffix, from the forms that service's guides publish.
const ELB_LABEL: &str = "elb";

/// The domains a Region's Elastic Load Balancing load balancers lie in.
///
/// The service publishes a load balancer's name over the Region it was created
/// in, in the order that family's guide spells: an Application (or Classic) load
/// balancer's name sits under `<Region>.elb.<suffix>`
/// (`my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`) and a Network or
/// Gateway Load Balancer's under `elb.<Region>.<suffix>`
/// (`my-network-load-balancer-1234567890abcdef.elb.us-west-2.amazonaws.com`).
/// Both are the same Region's load balancers, so a target written either way lies
/// within that Region's published zone.
#[must_use]
pub fn elb_published_name_domains(region: &str) -> [String; 2] {
    let suffix = endpoint_suffix(region);
    [
        format!("{region}.{ELB_LABEL}.{suffix}"),
        format!("{ELB_LABEL}.{region}.{suffix}"),
    ]
}

/// The domains the zone `zone_id` holds the names of its resources in, or an
/// empty list for an id AWS publishes no zone for — which there is nothing to
/// hold a target against.
///
/// The id is compared without regard to case, like every other hosted zone id
/// this service resolves.
#[must_use]
pub fn published_target_zone_domains(zone_id: &str) -> Vec<String> {
    if let Some((_, domain, _)) = GLOBAL_TARGET_ZONE_DOMAINS
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(zone_id))
    {
        return vec![(*domain).to_string()];
    }
    if let Some(region) = ::service_common::elb_hosted_zones::elb_hosted_zone_region(zone_id) {
        return elb_published_name_domains(region).to_vec();
    }
    S3_WEBSITE_TARGET_ZONE_REGIONS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(zone_id))
        .map(|(_, region)| s3_website_domains(region).to_vec())
        .unwrap_or_default()
}

/// The signing name of the service whose own resources the zone `zone_id` holds,
/// or `None` for an id AWS publishes no zone for — one read off a resource among
/// them, which names no one service's zone.
///
/// Each published id belongs to one service: the fixed ids to CloudFront and to
/// Global Accelerator, and every id of the per-Region table to Amazon S3. That is
/// what lets an alias target naming an ADDRESS this emulator published be held
/// against the zone it was declared under ([`alias_target_zone_problem`]).
///
/// The id is compared without regard to case, like every other hosted zone id
/// this service resolves.
#[must_use]
pub fn published_target_zone_service(zone_id: &str) -> Option<&'static str> {
    if let Some((_, _, service)) = GLOBAL_TARGET_ZONE_DOMAINS
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(zone_id))
    {
        return Some(service);
    }
    if ::service_common::elb_hosted_zones::names_an_elb_hosted_zone(zone_id) {
        return Some(ELB_TARGET_ZONE_SERVICE);
    }
    S3_WEBSITE_TARGET_ZONE_REGIONS
        .iter()
        .any(|(id, _)| id.eq_ignore_ascii_case(zone_id))
        .then_some(S3_WEBSITE_TARGET_ZONE_SERVICE)
}

/// The problem a change that writes such an alias is refused with.
///
/// REQUEST-DERIVED: the sentence names the target, the record type and the zone
/// the change asked for, and nothing else.
fn target_not_in_zone(target: &str, rr_type: &str, zone_id: &str) -> String {
    format!(
        "Tried to create an alias that targets {target}, type {rr_type} in zone {zone_id}, but \
         the alias target name does not lie within the target zone"
    )
}

/// The problem a change that writes an alias to a name the target zone does NOT
/// HOLD a record set of the alias's own type at is refused with.
///
/// An alias into a hosted zone whose contents this store holds routes to a
/// record set in that zone — `AliasTarget$DNSName` for such a target is "the
/// value of the `Name` element for a resource record set in the current hosted
/// zone" — so a target naming no such record set routes nowhere, and a record
/// set of ANOTHER type at that name is not the one the alias answers from: an
/// alias answers a query for its own type from the target's record set of that
/// same type.
///
/// REQUEST-DERIVED: the sentence names the target, the record type and the zone
/// the change asked for, and nothing else.
#[must_use]
pub fn alias_target_not_found(target: &str, rr_type: &str, zone_id: &str) -> String {
    format!(
        "Tried to create an alias that targets {target}, type {rr_type} in zone {}, but that \
         target was not found",
        normalize_zone_id(zone_id)
    )
}

/// Why the alias target `(target, zone_id)` does not lie within the hosted zone
/// it names, or `None` when it does — and `None` as well for an id that names no
/// zone whose contents are known here, which there is nothing to hold a target
/// against (see this module's own documentation).
///
/// `zone_in_store` is the NAME of the hosted zone this store holds under
/// `zone_id`, when it holds one: such a zone holds exactly the names inside it,
/// so that is the domain its targets are held against.
///
/// A resource's endpoint in THIS emulator is published as the address a client
/// dials rather than as a name in the owning service's zone — the `host:port` the
/// service that opened the data plane reported, or a name it announces that
/// address under — so a target this emulator ANSWERS AT is held against the
/// SERVICE that published it instead of against a domain: `target_served_by` is
/// the signing name of the service answering there
/// ([`super::alias_target_planes`]), and the target lies within the named zone
/// exactly when that service is the one whose resources the zone holds
/// ([`published_target_zone_service`]). Such a target declared under a hosted zone
/// of this ACCOUNT is held against the names THAT zone holds, like every other
/// target of a zone whose contents this store knows: a service's own endpoint is
/// no record set of the account's zone. An ADDRESS no service of this emulator
/// published, and one declared under a zone id that names neither one service's
/// zone nor a zone of this account, are both accepted: there is nothing to hold
/// them against.
///
/// A target naming a NAME rather than an address is held against the same
/// service wherever the zone it was declared under holds ONE service's resources
/// and that service publishes its names in a zone of this emulator's own rather
/// than in a domain AWS fixes — Elastic Load Balancing's zones are those, since a
/// load balancer's name is minted over the zone this emulator may announce a name
/// in. `target_named_by` is the signing name of the service whose own published
/// names cover the target ([`super::alias_target_planes::alias_target_named_by`]),
/// and the target lies within the named zone exactly when that service is the
/// zone's own AND the name carries the Region that zone holds the resources of
/// ([`names_the_zones_region`]) — so a name no service of this emulator publishes,
/// and one it published for another Region, lie within none of them.
#[must_use]
pub fn alias_target_zone_problem(
    target: &str,
    rr_type: &str,
    zone_id: &str,
    zone_in_store: Option<&str>,
    target_served_by: Option<&str>,
    target_named_by: Option<&str>,
) -> Option<String> {
    let zone_id = normalize_zone_id(zone_id);
    // A target this emulator ANSWERS AT is a resource of the service answering
    // there, so against a zone AWS publishes the id of — one service's resources
    // apiece — it is judged by that service and not by a domain.
    if let (Some(served_by), Some(zone_service)) =
        (target_served_by, published_target_zone_service(zone_id))
    {
        return (!served_by.eq_ignore_ascii_case(zone_service))
            .then(|| target_not_in_zone(target, rr_type, zone_id));
    }
    if target_served_by.is_none() && dns_name_address(target).is_some() {
        // An address this emulator published nothing at: no service to hold it
        // against, so it is accepted whatever zone it was declared under.
        return None;
    }
    // Every other target is held against the names the declared zone holds — a
    // hosted zone of this ACCOUNT holds exactly the names inside it, so an
    // endpoint this emulator answers a service's own resource at is no target of
    // such a zone.
    let domains = match zone_in_store {
        Some(zone_name) => vec![zone_name.to_string()],
        None => published_target_zone_domains(zone_id),
    };
    let zone_service = published_target_zone_service(zone_id);
    // An id that names no zone whose contents are known here — one read off the
    // resource — fixes no domain and names no service's resources, so there is
    // nothing to hold the target against and the alias is accepted whatever it
    // names.
    if domains.is_empty() && zone_service.is_none() {
        return None;
    }
    // The target lies within the zone if it lies within a domain AWS publishes
    // the zone's names in, or if it IS a name this emulator published for a
    // resource of the service whose zone this is, in the REGION that zone holds —
    // the names of a service whose resources this emulator mints names for are in
    // a zone of its own rather than in the domain AWS fixes.
    let within = domains
        .iter()
        .any(|domain| name_is_in_zone(target, domain))
        || (target_named_by.is_some_and(|named| {
            zone_service.is_some_and(|zone_service| named.eq_ignore_ascii_case(zone_service))
        }) && names_the_zones_region(target, zone_id));
    (!within).then(|| target_not_in_zone(target, rr_type, zone_id))
}

/// Whether `target` carries the REGION whose resources the zone `zone_id` holds, for a zone
/// published one per Region — and `true` for an id that fixes no Region, which there is no
/// Region to hold a target against.
///
/// A service publishes a resource's name over the Region the resource was created in, so the
/// Region travels as one LABEL of that name: a name carrying another Region's label is a resource
/// of another Region, which the zone asked about does not hold ("an alias resource record set
/// can't reference a resource record set in a different hosted zone").
fn names_the_zones_region(target: &str, zone_id: &str) -> bool {
    let Some(region) = ::service_common::elb_hosted_zones::elb_hosted_zone_region(zone_id) else {
        return true;
    };
    target
        .split('.')
        .any(|label| label.eq_ignore_ascii_case(region))
}
