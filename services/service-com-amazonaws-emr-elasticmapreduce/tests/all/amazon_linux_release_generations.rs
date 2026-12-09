// SPDX-License-Identifier: CC0-1.0

//! Which Amazon Linux releases one Amazon EMR release offers: `DescribeReleaseLabel`'s
//! `AvailableOSReleases`, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.DescribeReleaseLabel` and an `awsJson1_1` body — through
//! the harness `tests/all/supported_instance_types.rs` owns, and reads the answer through
//! the reader `tests/all/release_inventory_lookups.rs` owns, which is also where the
//! ordering of one answer is asserted.
//!
//! THE RULE under test here: `AvailableOSReleases` is "the list of available Amazon Linux
//! release versions for an Amazon EMR release"
//! (`DescribeReleaseLabelOutput$AvailableOSReleases` doc), so it is the releases the Amazon
//! Linux generation the REQUESTED Amazon EMR release is built on has published — a list of
//! releases that grows as the generation publishes, whose first entry is therefore the
//! release the generation publishes NOW and not one from an older reading of it. Each label
//! carries the release-note form the member documents: "formatted as shown in Amazon Linux 2
//! Release Notes. For example, 2.0.20220218.1".
//!
//! The recorded case is one row of the tables below.

use crate::release_inventory_lookups::os_releases;
use crate::step_and_cluster_read_projections::release_date_and_revision;
use crate::supported_instance_types::Emr;

/// One row of the published-release table: an Amazon Linux release the generation an Amazon
/// EMR release is built on has published, and so one that release offers.
struct Offered {
    release: &'static str,
    os_release: &'static str,
}

/// Releases the catalog offers, one row per published Amazon Linux release.
///
/// SOURCE: the release notes of each Amazon Linux generation, whose labels
/// `OSRelease$Label` documents the form of ("as shown in Amazon Linux 2 Release Notes. For
/// example, 2.0.20220218.1"), read for the generation the Amazon EMR Release Guide builds
/// each Amazon EMR release on — Amazon Linux 2 for 5.30.0 through 6.x, Amazon Linux 2023 for
/// the 7.x series and later.
///
/// Rows differ along what the rule generalises over: the generation, the era within it (a
/// release of the generation's early years and one of the releases it published most
/// recently), the family the Amazon EMR release is labelled by (the
/// `emr-<major>.<minor>.<patch>` series, a pre-GA label, the Spark family) and whether the
/// revision a label ends in is the first one of its day.
const OFFERED: &[Offered] = &[
    Offered { release: "emr-6.15.0", os_release: "2.0.20251121.0" },
    Offered { release: "emr-6.15.0", os_release: "2.0.20230320.0" },
    Offered { release: "emr-5.30.0", os_release: "2.0.20240306.2" },
    Offered { release: "emr-5.36.2", os_release: "2.0.20260515.0" },
    // A pre-GA label names a release of the series, and so the same generation.
    Offered { release: "emr-6.0.0-beta", os_release: "2.0.20241217.0" },
    Offered { release: "emr-7.0.0", os_release: "2023.6.20241010.0" },
    Offered { release: "emr-7.9.0", os_release: "2023.5.20240722.0" },
    // The Spark family is labelled with a prefix of its own and is built on the generation
    // its version falls in.
    Offered { release: "emr-spark-8.0.0", os_release: "2023.3.20240219.0" },
];

/// THE RULE: a release offers the Amazon Linux releases its own generation has published,
/// across that generation's history and up to its recent ones.
#[tokio::test]
async fn a_release_offers_the_releases_its_amazon_linux_generation_published() {
    let emr = Emr::new();
    for Offered { release, os_release } in OFFERED {
        let case = format!("{release}/{os_release}");
        let offered = os_releases(&emr, release).await;
        assert!(
            offered.iter().any(|label| label == os_release),
            "case {case:?}: expected {os_release} among the {} offered releases, got {offered:?}",
            offered.len()
        );
    }
}

/// The Amazon EMR releases the Amazon Linux 2 generation serves, and the build date of a
/// release that generation published RECENTLY.
///
/// SOURCE: a release of the generation the service reports among the newest entries of
/// `AvailableOSReleases` — the stretch a client reads off the top to pin "the current Amazon
/// Linux release for this Amazon EMR release". A case asserts it as a FLOOR on the FIRST
/// entry, so what it refuses is an answer whose newest release is an older reading of the
/// generation than the releases it has published; a generation that publishes further
/// releases only moves the answer further past the floor, so the floor stays as written.
const RECENT_BUILD_DATE: u32 = 20251121;

/// Releases of the generation whose answers must all lead with its current release, spanning
/// the series' first release built on Amazon Linux 2, a release well inside the 6.x series
/// and a pre-GA label.
const AMAZON_LINUX_2_RELEASES: &[&str] = &["emr-5.30.0", "emr-6.15.0", "emr-6.0.0-beta"];

/// THE RULE where a client reads it: the first entry is the Amazon Linux release the
/// generation publishes now, so pinning the head of the answer pins a release the service
/// really offers rather than one it stopped tracking.
#[tokio::test]
async fn the_newest_offered_release_is_the_one_its_generation_publishes_now() {
    let emr = Emr::new();
    for release in AMAZON_LINUX_2_RELEASES {
        let offered = os_releases(&emr, release).await;
        let newest = offered
            .first()
            .unwrap_or_else(|| panic!("case {release:?}: expected an offered release, got none"));
        assert!(
            newest.starts_with("2.0."),
            "case {release:?}: expected an Amazon Linux 2 label first, got {newest:?}"
        );
        let (build_date, _) = release_date_and_revision(release, newest);
        assert!(
            build_date >= RECENT_BUILD_DATE,
            "case {release:?}: expected the newest offered release to be built {RECENT_BUILD_DATE} \
             or later, got {newest:?} among {} offered releases",
            offered.len()
        );
    }
}
