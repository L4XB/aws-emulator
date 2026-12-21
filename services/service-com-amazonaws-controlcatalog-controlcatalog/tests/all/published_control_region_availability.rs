// SPDX-License-Identifier: CC0-1.0

//! `GetControl`: a narrower published availability is a strict subset of the partition's.
//!
//! `control_catalog.rs` already pins each recorded row's exact list and that the catalog
//! serves more than one list; what neither it nor the release-record suites assert is the
//! RELATION between two served lists. `DeployableRegions` is "the Regions in which the
//! control is available for deployment" (`smithy_query(query="operation",
//! operation="GetControl")`), so a control is published in Regions OF the partition: a
//! control the catalog publishes a narrower availability for reports strictly fewer of them
//! and never one the partition-wide control does not report. Both lists are READ from the
//! emulator, so this compares two served values rather than a served value against a
//! constant written here.
//!
//! The harness (`Emulator`, `catalog_arn`, `strings`) is the one `control_catalog.rs`
//! already drives the service through.

use std::collections::BTreeSet;

use crate::control_catalog::{catalog_arn, strings, Emulator};

/// The opaque identifier of a control the catalog publishes partition-wide availability
/// for: the control over EC2 instance detailed monitoring, whose implementing AWS Config
/// managed rule can evaluate an instance wherever the partition offers Amazon EC2.
const PARTITION_WIDE_CONTROL: &str = "27lgd3oknluio5kzcl324kr0d";

/// Controls the catalog publishes a narrower availability for, one per recorded set, so
/// the relation is read over every narrower list the catalog serves rather than one of
/// them: the control over Amazon Cognito user pool advanced security, the Security
/// Hub-implemented control over a Redshift Serverless workgroup, and the control over an
/// Amazon Kinesis data stream's record-retention period.
const NARROWER_CONTROLS: &[&str] = &[
    "1038h7d21e6g8i10g6v3xsssi",
    "1ks6hwrtiiia8t2djn1iys62x",
    "45du52gha9l59sznumimptmcj",
];

/// The Regions a control reports as deployable, read from the service.
async fn deployable_regions(emulator: &Emulator, identifier: &str) -> Vec<String> {
    let arn = catalog_arn(identifier);
    let control = emulator
        .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
        .await;
    strings(&control["RegionConfiguration"], "DeployableRegions")
}

/// Every narrower published availability is an ordered, strict subset of the partition's.
#[tokio::test]
async fn a_narrower_availability_is_a_strict_subset_of_the_partitions() {
    let emulator = Emulator::new();

    let partition = deployable_regions(&emulator, PARTITION_WIDE_CONTROL).await;
    assert!(
        partition.len() > 1,
        "case partition: the control the catalog publishes partition-wide availability for \
         must report the partition's Regions, got {partition:?}"
    );
    let partition_set: BTreeSet<&String> = partition.iter().collect();

    for identifier in NARROWER_CONTROLS {
        let case = identifier;
        let served = deployable_regions(&emulator, identifier).await;

        let mut ordered = served.clone();
        ordered.sort();
        assert_eq!(
            ordered, served,
            "case {case}: the catalog reports a control's Regions in Region-code order, got \
             {served:?}"
        );
        assert!(
            served.len() < partition.len(),
            "case {case}: this control's availability is narrower than the partition's, so \
             it must report fewer than {} Regions, got {served:?}",
            partition.len()
        );
        for region in &served {
            assert!(
                partition_set.contains(region),
                "case {case}: {region} is not a Region of the partition the catalog \
                 publishes controls in, got {served:?}"
            );
        }
    }
}
