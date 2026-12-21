// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_eks_awswesleyfrontend::ComAmazonawsEksAwswesleyfrontendState;
use std::time::{Duration, UNIX_EPOCH};

const DRIVER: &str = "aws-ebs-csi-driver";

#[test]
fn pinned_builds_are_scoped_to_the_fixture() {
    let store = ComAmazonawsEksAwswesleyfrontendState::default();
    let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    for version in ["v1.62.0-eksbuild.1", "v1.63.0-eksbuild.1"] {
        let (_, build) = store.published_addon_build(DRIVER, version, now).unwrap();
        assert_eq!(build.compute_types, ["ec2"]);
        assert!(build.supports("1.35"));
        assert!(!build.supports("1.34"));
        assert!(!build.supports("1.36"));
        assert!(store
            .published_addon_build("coredns", version, now)
            .is_none());
    }
}

#[test]
fn existing_history_remains_and_unlisted_rebuild_is_refused() {
    let store = ComAmazonawsEksAwswesleyfrontendState::default();
    let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    assert!(store
        .published_addon_build(DRIVER, "v1.31.0-eksbuild.1", now)
        .is_some());
    assert!(store
        .published_addon_build(DRIVER, "v1.63.0-eksbuild.2", now)
        .is_none());
}
