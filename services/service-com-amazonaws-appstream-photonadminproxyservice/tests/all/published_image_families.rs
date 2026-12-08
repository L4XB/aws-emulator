// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH images the published catalog carries: the rows AWS publishes
//! per operating-system family and per instance-family variant.
//!
//! Every case drives the real awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, so what is exercised is
//! the dispatch → deserialize → handle → serialize walk.
//!
//! The rule under test, asserted over a TABLE of families rather than over one recorded
//! request: AWS publishes its base-image catalog PER FAMILY and, within a family, per
//! instance-family variant, each with its OWN set of release dates — a family's accelerated
//! image appears from the publication AWS first shipped that accelerator in, and a family
//! that publishes no accelerated image publishes none — so
//!
//! * a read naming the images one family publishes is ANSWERED with one image per name,
//!   each carrying that family's platform;
//! * a name of the published form that the family does NOT publish — an accelerator it has
//!   no accelerated image of, or a day another family publishes on and it does not — is
//!   refused, because the catalog is the published inventory and not the cross product of a
//!   date list with the families;
//! * the whole-catalog read reports exactly the union of the families' published rows.
//!
//! The table below is the published inventory, written with AWS's own base-image naming
//! (`AppStream-[Graphics-<accelerator>-]<operating system>-<MM-DD-YYYY>`) and, for the
//! sample image, the name AWS publishes that one under. Its source is the catalog in
//! `src/state/images.rs` (`PublishedOs::general_releases`,
//! `PublishedOs::accelerated_releases` and `PublishedOs::sample_releases`), stated here as
//! the dates a published NAME carries so a row names what a client asks for.

use std::collections::BTreeSet;

use serde_json::json;

use crate::images::{catalog, published_image_arn, reported_names, walk};
use crate::refusal_messages::{not_found_sentence, refusal};
use crate::stack_fleet_lifecycle::Emulator;

/// The word AWS's refusal sentences use for an image.
const IMAGE_KIND: &str = "image";

/// The status this service serves a refused request over, whatever the refused shape's own
/// `@httpError` trait states (`crate::state::modelled_error_status`).
const REFUSAL_STATUS: u16 = 400;

/// The wire code a refusal for a resource this account holds nothing under carries.
const NOT_FOUND_CODE: &str =
    service_com_amazonaws_appstream_photonadminproxyservice::state::RESOURCE_NOT_FOUND_CODE;

/// The name AWS publishes its sample image under, which carries neither the `AppStream-`
/// head nor an operating-system token (`SAMPLE_IMAGE_NAME` in `src/state/images.rs`).
const SAMPLE_IMAGE_NAME: &str = "Amazon-AppStream2-Sample-Image";

/// Every accelerator the catalog publishes an accelerated image of, for some family
/// (`GRAPHICS_ACCELERATORS` in `src/state/images.rs`).
const ACCELERATORS: &[&str] = &["G4dn", "G5", "G6", "G7", "NV"];

/// One operating-system family of the published catalog: the platform its images report,
/// the token their names carry, and the days AWS publishes each of its images on.
struct Family {
    platform: &'static str,
    token: &'static str,
    /// The days AWS publishes this family's sample image on.
    sample: &'static [&'static str],
    /// The days AWS publishes this family's general-purpose image on.
    general: &'static [&'static str],
    /// The days AWS publishes each of this family's accelerated images on, per accelerator.
    accelerated: &'static [(&'static str, &'static [&'static str])],
}

/// The days the Linux families publish their general-purpose, `G4dn` and `G5` images on.
const LINUX: &[&str] = &[
    "05-30-2025",
    "09-05-2025",
    "11-10-2025",
    "02-18-2026",
    "04-16-2026",
    "08-31-2026",
];

/// The same for their `G6` image, which AWS first shipped in a later publication.
const LINUX_G6: &[&str] = &[
    "07-28-2025",
    "09-05-2025",
    "11-10-2025",
    "02-18-2026",
    "04-16-2026",
    "08-31-2026",
];

/// The one publication each of the newest accelerators has been shipped in so far.
const NEWEST: &[&str] = &["08-31-2026"];
const VENDOR: &[&str] = &["09-22-2026"];

/// The accelerated releases every Linux family is published with.
const LINUX_ACCELERATED: &[(&str, &[&str])] = &[
    ("G4dn", LINUX),
    ("G5", LINUX),
    ("G6", LINUX_G6),
    ("G7", NEWEST),
    ("NV", VENDOR),
];

/// The days the Windows Server families publish their `G4dn` and `G5` images on — not the
/// days the Linux families publish on.
const WINDOWS: &[&str] = &[
    "02-11-2025",
    "05-30-2025",
    "11-10-2025",
    "04-16-2026",
    "08-03-2026",
];

/// The same for their general-purpose image, which one publication more carries, and for
/// the `G6` image of the family that publishes one.
const WINDOWS_GENERAL: &[&str] = &[
    "02-11-2025",
    "05-30-2025",
    "11-10-2025",
    "04-16-2026",
    "08-03-2026",
    "08-31-2026",
];
const WINDOWS_G6: &[&str] = &[
    "06-11-2025",
    "07-28-2025",
    "11-10-2025",
    "04-16-2026",
    "08-03-2026",
];

/// The accelerated releases of the two older Windows Server families, which publish the two
/// oldest accelerators only.
const WINDOWS_TWO: &[(&str, &[&str])] = &[("G4dn", WINDOWS), ("G5", WINDOWS)];

/// The accelerated releases of the Windows Server family that publishes every accelerator.
const WINDOWS_ALL: &[(&str, &[&str])] = &[
    ("G4dn", WINDOWS),
    ("G5", WINDOWS),
    ("G6", WINDOWS_G6),
    ("G7", NEWEST),
    ("NV", VENDOR),
];

/// The publications the newest Windows Server release's images are published in.
const NEWEST_WINDOWS: &[&str] = &["12-18-2025"];
const NEWEST_WINDOWS_GENERAL: &[&str] = &["12-18-2025", "08-31-2026"];
const NEWEST_WINDOWS_ACCELERATED: &[(&str, &[&str])] = &[
    ("G4dn", NEWEST_WINDOWS),
    ("G5", NEWEST_WINDOWS),
    ("G6", NEWEST_WINDOWS),
    ("G7", NEWEST),
    ("NV", VENDOR),
];

/// The published inventory: one row per family the catalog carries. The rows differ along
/// what the rule generalises over — the platform, how many accelerated variants the family
/// publishes (five, two, none), how many publications each variant carries (six, five, one),
/// whether its general-purpose image carries a publication its accelerated ones do not, and
/// whether the family also publishes the sample image.
const FAMILIES: &[Family] = &[
    Family {
        platform: "AMAZON_LINUX2",
        token: "AmazonLinux2",
        sample: &[],
        general: LINUX,
        accelerated: LINUX_ACCELERATED,
    },
    Family {
        platform: "RHEL8",
        token: "RHEL8",
        sample: &[],
        general: LINUX,
        accelerated: LINUX_ACCELERATED,
    },
    Family {
        platform: "ROCKY_LINUX8",
        token: "RockyLinux8",
        sample: &[],
        general: LINUX,
        accelerated: LINUX_ACCELERATED,
    },
    Family {
        platform: "UBUNTU_PRO_2404",
        token: "UbuntuPro2404",
        sample: &[],
        general: LINUX,
        accelerated: &[],
    },
    Family {
        platform: "WINDOWS_SERVER_2016",
        token: "WinServer2016",
        sample: &[],
        general: WINDOWS,
        accelerated: WINDOWS_TWO,
    },
    Family {
        platform: "WINDOWS_SERVER_2019",
        token: "WinServer2019",
        sample: &["03-11-2023", "06-17-2024"],
        general: WINDOWS_GENERAL,
        accelerated: WINDOWS_TWO,
    },
    Family {
        platform: "WINDOWS_SERVER_2022",
        token: "WinServer2022",
        sample: &[],
        general: WINDOWS_GENERAL,
        accelerated: WINDOWS_ALL,
    },
    Family {
        platform: "WINDOWS_SERVER_2025",
        token: "WinServer2025",
        sample: &[],
        general: NEWEST_WINDOWS_GENERAL,
        accelerated: NEWEST_WINDOWS_ACCELERATED,
    },
];

impl Family {
    /// Every name AWS publishes of this family, sorted the way the read reports them.
    fn published_names(&self) -> Vec<String> {
        let mut names: BTreeSet<String> = BTreeSet::new();
        for date in self.sample {
            names.insert(format!("{SAMPLE_IMAGE_NAME}-{date}"));
        }
        for date in self.general {
            names.insert(format!("AppStream-{}-{date}", self.token));
        }
        for (accelerator, dates) in self.accelerated {
            for date in *dates {
                names.insert(format!(
                    "AppStream-Graphics-{accelerator}-{}-{date}",
                    self.token
                ));
            }
        }
        names.into_iter().collect()
    }

    /// The days this family publishes any image on.
    fn published_dates(&self) -> BTreeSet<&'static str> {
        self.sample
            .iter()
            .chain(self.general)
            .chain(self.accelerated.iter().flat_map(|(_, dates)| *dates))
            .copied()
            .collect()
    }
}

#[tokio::test]
async fn every_family_is_answered_with_exactly_the_images_aws_publishes_of_it() {
    let region = "us-west-2";
    let emulator = Emulator::in_region(region);

    // Rows: every family of the published inventory, addressed by the whole set of names
    // AWS publishes of it — the read a client makes when it wants one platform's images.
    for family in FAMILIES {
        let expected = family.published_names();
        let case = format!("the {} images by name", family.platform);
        let images = walk(&emulator, &case, json!({ "Names": expected.clone() })).await;
        assert_eq!(
            reported_names(&images),
            expected,
            "case {case:?}: expected one image per published name, got {:?}",
            reported_names(&images)
        );
        for image in &images {
            assert_eq!(
                image["Platform"].as_str(),
                Some(family.platform),
                "case {case:?}: expected the family's platform, got {image}"
            );
            assert_eq!(
                image["Visibility"].as_str(),
                Some("PUBLIC"),
                "case {case:?}: an AWS-published image is public, got {image}"
            );
            assert_eq!(
                image["State"].as_str(),
                Some("AVAILABLE"),
                "case {case:?}: a published image can be launched from, got {image}"
            );
        }

        // The same set addressed by the ARNs the catalog reports, so neither form of the
        // read is answered from a different inventory.
        let arns: Vec<String> = expected
            .iter()
            .map(|name| published_image_arn(region, name))
            .collect();
        let case = format!("the {} images by ARN", family.platform);
        let images = walk(&emulator, &case, json!({ "Arns": arns })).await;
        assert_eq!(
            reported_names(&images),
            expected,
            "case {case:?}: expected one image per published ARN, got {:?}",
            reported_names(&images)
        );
    }
}

#[tokio::test]
async fn a_name_a_family_does_not_publish_is_not_in_the_catalog() {
    let emulator = Emulator::in_region("us-west-2");

    // Rows: per family, two names of exactly the published form that AWS does not publish
    // for it — an accelerator the family publishes no accelerated image of, and a day
    // ANOTHER family publishes on while this one does not. Neither is in the catalog, so
    // the read is refused rather than answered with a row a cross product would have
    // produced.
    let every_date: BTreeSet<&str> = FAMILIES
        .iter()
        .flat_map(|family| family.published_dates())
        .collect();
    let mut rows: Vec<(String, String)> = Vec::new();
    for family in FAMILIES {
        let dates = family.published_dates();
        let own = dates
            .iter()
            .next()
            .copied()
            .unwrap_or_else(|| panic!("case {:?}: a family publishes images", family.platform));

        if let Some(absent) = ACCELERATORS
            .iter()
            .find(|accelerator| {
                !family
                    .accelerated
                    .iter()
                    .any(|(published, _)| published == *accelerator)
            })
        {
            rows.push((
                format!("{} has no {absent} image", family.platform),
                format!("AppStream-Graphics-{absent}-{}-{own}", family.token),
            ));
        }

        if let Some(elsewhere) = every_date.iter().find(|date| !dates.contains(**date)) {
            rows.push((
                format!("{} does not publish on {elsewhere}", family.platform),
                format!("AppStream-{}-{elsewhere}", family.token),
            ));
        }
    }
    assert!(
        rows.len() > FAMILIES.len(),
        "case \"the inventory\": every family must have a name it does not publish, got \
         {rows:?}"
    );

    for (case, name) in rows {
        let message = refusal(
            &emulator,
            &case,
            "DescribeImages",
            json!({ "Names": [name.clone()] }),
            REFUSAL_STATUS,
            NOT_FOUND_CODE,
        )
        .await;
        let expected = not_found_sentence(IMAGE_KIND, &name);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_whole_catalog_is_the_union_of_the_families_published_rows() {
    let emulator = Emulator::in_region("eu-west-1");
    let enumerated: BTreeSet<String> = reported_names(&catalog(&emulator).await)
        .into_iter()
        .collect();
    let published: BTreeSet<String> = FAMILIES
        .iter()
        .flat_map(Family::published_names)
        .collect();
    assert_eq!(
        enumerated, published,
        "case \"the whole catalog\": expected exactly the published inventory, got \
         {enumerated:?}"
    );
}
