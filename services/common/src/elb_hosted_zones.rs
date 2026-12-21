// SPDX-License-Identifier: CC0-1.0

//! The Route 53 HOSTED ZONES Elastic Load Balancing publishes per Region, which every service
//! that reports one or holds an alias target against one reads here.
//!
//! These are the load balancing service's own published identifiers — the "Elastic Load
//! Balancing endpoints and quotas" table of hosted zone ids, which a client needs in order to
//! alias a record at a load balancer — not anything derived from a request or minted per run:
//! the same Region always answers the same id, for every account and every load balancer.
//! Application Load Balancers share their Region's zone with the Classic load balancers, and
//! Network Load Balancers have one of their own.
//!
//! WHO READS IT. The load balancing control plane reports the id of the zone a load balancer of
//! its Region and family is aliased through (`LoadBalancer$CanonicalHostedZoneId`, "the ID of
//! the Amazon Route 53 hosted zone associated with the load balancer"); the Classic model reports
//! the `application` column as its own endpoint's zone, which that family shares with it; and the
//! DNS service holds an `AliasTarget` declared under one of these ids against the names that zone
//! holds — "an alias resource record set can't reference a resource record set in a different
//! hosted zone". One table serves all three, so the id one service reports is the id another
//! resolves, and a Region added here is added for every one of them at once.
//!
//! A Region this table does not carry has no published zone rather than a made-up one: an id of
//! the right shape that resolves to nothing would be worse than an absent member.

/// One Region's published hosted zones: the Region, the zone an Application Load Balancer of it
/// is aliased through — the Classic load balancers' zone too — and the zone a Network Load
/// Balancer of it is aliased through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElbHostedZones {
    /// The Region whose load balancers these zones hold.
    pub region: &'static str,
    /// The zone an Application (or Classic) load balancer of that Region is aliased through.
    pub application: &'static str,
    /// The zone a Network Load Balancer of that Region is aliased through.
    pub network: &'static str,
}

/// The published hosted zone ids, one entry per Region.
///
/// SOURCE: the *Elastic Load Balancing endpoints and quotas* table of the Amazon Web Services
/// General Reference, which `LoadBalancer$CanonicalHostedZoneId` and `AliasTarget$HostedZoneId`
/// both point a client at.
pub const ELB_HOSTED_ZONES: &[ElbHostedZones] = &[
    ElbHostedZones {
        region: "af-south-1",
        application: "Z268VQBMOI5EKX",
        network: "Z203XCE67M25HM",
    },
    ElbHostedZones {
        region: "ap-east-1",
        application: "Z3DQVH9N71FHZ0",
        network: "Z12Y7K3UBGUAD1",
    },
    ElbHostedZones {
        region: "me-south-1",
        application: "ZS929ML54UICD",
        network: "Z3QSRYVP46NYYV",
    },
    ElbHostedZones {
        region: "us-east-1",
        application: "Z35SXDOTRQ7X7K",
        network: "Z26RNL4JYFTOTI",
    },
    ElbHostedZones {
        region: "us-east-2",
        application: "Z3AADJGX6KTTL2",
        network: "ZLMOA37VPKANP",
    },
    ElbHostedZones {
        region: "us-west-1",
        application: "Z368ELLRRE2KJ0",
        network: "Z24FKFUX50B4VV",
    },
    ElbHostedZones {
        region: "us-west-2",
        application: "Z1H1FL5HABSF5",
        network: "Z18D5FSROUN65G",
    },
    ElbHostedZones {
        region: "ca-central-1",
        application: "ZQSVJUPU6J1EY",
        network: "Z2EPGBW3API2WT",
    },
    ElbHostedZones {
        region: "eu-west-1",
        application: "Z32O12XQLNTSW2",
        network: "Z2IFOLAFXWLO4F",
    },
    ElbHostedZones {
        region: "eu-west-2",
        application: "ZHURV8PSTC4K8",
        network: "ZD4D7Y8KGAS4G",
    },
    ElbHostedZones {
        region: "eu-west-3",
        application: "Z3Q77PNBQS71R4",
        network: "Z1CMS0P5QUZ6D5",
    },
    ElbHostedZones {
        region: "eu-central-1",
        application: "Z215JYRZR1TBD5",
        network: "Z3F0SRJ5LGBH90",
    },
    ElbHostedZones {
        region: "eu-north-1",
        application: "Z23TAZ6LKFMNIO",
        network: "Z1UDT6IFJ4EJM",
    },
    ElbHostedZones {
        region: "eu-south-1",
        application: "Z3ULH7SSC9OV64",
        network: "Z23146JA1KNAFP",
    },
    ElbHostedZones {
        region: "ap-south-1",
        application: "ZP97RAFLXTNZK",
        network: "ZVDDRBQ08TROA",
    },
    ElbHostedZones {
        region: "ap-northeast-1",
        application: "Z14GRHDCWA56QT",
        network: "Z31USIVHYNEOWT",
    },
    ElbHostedZones {
        region: "ap-northeast-2",
        application: "ZWKZPGTI48KDX",
        network: "ZIBE1TIR4HY56",
    },
    ElbHostedZones {
        region: "ap-northeast-3",
        application: "Z5LXEXXYQ4HTP",
        network: "Z1GWIQ4HH19I5X",
    },
    ElbHostedZones {
        region: "ap-southeast-1",
        application: "Z1LMS91P8CMLE5",
        network: "ZKVM4W9LS7TM",
    },
    ElbHostedZones {
        region: "ap-southeast-2",
        application: "Z1GM3OXH4ZPM65",
        network: "ZCT6FZBF4DROD",
    },
    ElbHostedZones {
        region: "sa-east-1",
        application: "Z2P70J7HTTTPLU",
        network: "ZTK26PT1VY4CU",
    },
];

/// The zones `region` publishes, or `None` for a Region [`ELB_HOSTED_ZONES`] does not carry.
///
/// A Region is named in lower case wherever one is written, and is compared as written.
#[must_use]
pub fn elb_hosted_zones(region: &str) -> Option<&'static ElbHostedZones> {
    ELB_HOSTED_ZONES.iter().find(|entry| entry.region == region)
}

/// Whether `zone_id` is one of the hosted zones Elastic Load Balancing publishes — the zones
/// whose contents are that service's own load balancers, in any Region and of either family.
///
/// A hosted zone id is compared without regard to case, like every other one this emulator
/// resolves.
#[must_use]
pub fn names_an_elb_hosted_zone(zone_id: &str) -> bool {
    elb_hosted_zone_region(zone_id).is_some()
}

/// The Region whose load balancers the hosted zone `zone_id` holds, or `None` for an id
/// Elastic Load Balancing publishes no zone under.
///
/// The Region is what fixes the DOMAIN the names in that zone lie in, since the service
/// publishes a load balancer's name over the Region it was created in.
///
/// A hosted zone id is compared without regard to case, like every other one this emulator
/// resolves.
#[must_use]
pub fn elb_hosted_zone_region(zone_id: &str) -> Option<&'static str> {
    let zone_id = zone_id.trim();
    ELB_HOSTED_ZONES
        .iter()
        .find(|entry| {
            entry.application.eq_ignore_ascii_case(zone_id)
                || entry.network.eq_ignore_ascii_case(zone_id)
        })
        .map(|entry| entry.region)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every Region's published ids are read back by name, the two columns of one Region
    /// are different zones, no id is shared by two Regions, and an id this table does not carry
    /// names no zone of the load balancing service.
    ///
    /// The rows span what the reading generalises over: the Regions at both ends of the table, a
    /// Region in the middle, the two columns, an id in another case, a padded id, and values that
    /// are no published id at all.
    #[test]
    fn every_published_zone_is_read_back_and_nothing_else_is() {
        let mut seen: Vec<&str> = Vec::new();
        for entry in ELB_HOSTED_ZONES {
            assert_ne!(
                entry.application, entry.network,
                "case {:?}: expected the two families to be aliased through different zones",
                entry.region
            );
            for id in [entry.application, entry.network] {
                assert!(
                    !seen.contains(&id),
                    "case {:?}: expected the zone {id:?} to belong to one Region and family only",
                    entry.region
                );
                seen.push(id);
                assert!(
                    names_an_elb_hosted_zone(id),
                    "case {:?}: expected {id:?} to name a published zone",
                    entry.region
                );
                assert!(
                    names_an_elb_hosted_zone(&id.to_ascii_lowercase()),
                    "case {:?}: expected {id:?} to be read without regard to case",
                    entry.region
                );
                assert!(
                    names_an_elb_hosted_zone(&format!(" {id} ")),
                    "case {:?}: expected {id:?} to be read with surrounding space",
                    entry.region
                );
                let region = elb_hosted_zone_region(id);
                assert_eq!(
                    region,
                    Some(entry.region),
                    "case {:?}: expected the zone {id:?} to name its own Region, got {region:?}",
                    entry.region
                );
            }
            let read = elb_hosted_zones(entry.region);
            assert_eq!(
                read,
                Some(entry),
                "case {:?}: expected the Region's own entry, got {read:?}",
                entry.region
            );
        }
        // Values that name no zone of this service: another service's published target zone,
        // an id of the right shape that nothing publishes, a Region, and nothing at all.
        for value in ["Z2FDTNDATAQYW2", "Z3AQBSTGFYJSTF", "ZZZZZZZZZZZZZZ", "us-west-2", ""] {
            assert!(
                !names_an_elb_hosted_zone(value),
                "case {value:?}: expected no published load balancing zone"
            );
            assert!(
                elb_hosted_zone_region(value).is_none(),
                "case {value:?}: expected no Region for a zone this service does not publish"
            );
        }
        for region in ["xx-south-9", "US-WEST-2", ""] {
            assert!(
                elb_hosted_zones(region).is_none(),
                "case {region:?}: expected no published zones for a Region the table has not"
            );
        }
    }
}
