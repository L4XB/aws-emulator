// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SOFTWARE a published base image states it carries: the GPU
//! driver build its publication installed, and the applications the image was built with.
//!
//! Every case drives the real awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, so what is exercised is
//! the dispatch → deserialize → handle → serialize walk.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one
//! recorded request:
//!
//! * a GPU driver release is shipped as one build PER OPERATING SYSTEM, so the accelerated
//!   images of one publication do not report one version between them: every accelerated
//!   image reports the build published for the operating system it runs, every accelerated
//!   image of one publication running the same operating system reports that one build,
//!   and the Windows builds of a publication are none of its Linux builds;
//! * an application an image publishes reports each property the model gives a member of
//!   its own in THAT member, and what the image publishes about it BESIDE those members —
//!   the directory it runs in — travels in `Application$Metadata`, "additional attributes
//!   that describe the application", keyed by the attribute names the model states and
//!   carrying an entry only for an attribute the image publishes a value for;
//! * an application's launch path is the path its executable is installed to in the
//!   instance: the directory it was installed in followed by that executable, so the
//!   launchers of one installed suite share the directory their paths open with.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::images::catalog;
use crate::published_image_batches::{batch_of, name_of};
use crate::stack_fleet_lifecycle::Emulator;

/// The `PlatformType` prefix every Windows Server family reports
/// (`smithy_query(query="shape", shape="PlatformType")`: `WINDOWS`, `WINDOWS_SERVER_2016`
/// … `WINDOWS_SERVER_2025`), which is what tells a Windows image from a Linux one.
const WINDOWS_PLATFORM_PREFIX: &str = "WINDOWS";

/// The attribute names the modelled `ApplicationAttribute` enumeration states
/// (`APPLICATION_ATTRIBUTE_VALUES` in `src/ops/types/shared_types.rs`,
/// `smithy_query(query="shape", shape="ApplicationAttribute")`): the attributes
/// `UpdateApplication.AttributesToDelete` clears, which are the names an application's
/// `Metadata` map is keyed by — the directory it runs in, and the arguments it is launched
/// with.
const WORKING_DIRECTORY_ATTRIBUTE: &str = "WORKING_DIRECTORY";
const LAUNCH_PARAMETERS_ATTRIBUTE: &str = "LAUNCH_PARAMETERS";

/// How many version components NVIDIA publishes a GRID driver build with, per operating
/// system: the member's `@pattern ^[0-9]+(\.[0-9]+){1,2}$` admits two or three
/// (`smithy_query(query="shape", shape="ImageSoftwareMetadata")`).
const DRIVER_COMPONENTS: &[(&str, usize)] = &[("Windows", 2), ("Linux", 3)];

/// The release date a published name ends in, `MM-DD-YYYY` — the publication the image was
/// released in, read through the shared reading of a published name's batch
/// (`crate::published_image_batches::batch_of`).
fn publication_of(name: &str) -> String {
    let (year, month, day) = batch_of(name);
    format!("{month}-{day}-{year}")
}

/// Whether the image runs a Windows Server release, read from the platform it reports.
fn is_windows(image: &Value) -> bool {
    image["Platform"]
        .as_str()
        .unwrap_or_default()
        .starts_with(WINDOWS_PLATFORM_PREFIX)
}

/// The GRID driver version the image states, and `None` for one with no such driver
/// installed.
fn driver_of(image: &Value) -> Option<String> {
    image
        .get("ImageSoftwareMetadata")
        .and_then(|metadata| metadata["nvidiaGridDriverVersion"].as_str())
        .map(str::to_string)
}

#[tokio::test]
async fn a_publication_installs_one_driver_build_per_operating_system() {
    let emulator = Emulator::in_region("us-west-2");

    // Rows: every image of the catalog that states a GRID driver, grouped by the
    // publication it was released in and the operating system it runs. A driver release is
    // built per operating system, so one publication states one version per operating
    // system — and the images of one publication that run different operating systems do
    // not state one version between them.
    let mut per_publication: BTreeMap<String, BTreeMap<&str, BTreeMap<String, Vec<String>>>> =
        BTreeMap::new();
    for image in catalog(&emulator).await {
        let name = name_of(&image);
        let Some(version) = driver_of(&image) else {
            continue;
        };
        let kind = match is_windows(&image) {
            true => "Windows",
            false => "Linux",
        };
        per_publication
            .entry(publication_of(&name))
            .or_default()
            .entry(kind)
            .or_default()
            .entry(version)
            .or_default()
            .push(name);
    }
    assert!(
        !per_publication.is_empty(),
        "case \"the published catalog\": the publications that install a GRID driver state \
         its version, got none"
    );

    let mut publications_of_both_kinds = 0_usize;
    for (publication, per_kind) in &per_publication {
        for (kind, versions) in per_kind {
            let components = DRIVER_COMPONENTS
                .iter()
                .find(|(named, _)| named == kind)
                .map(|(_, components)| *components)
                .unwrap_or_else(|| panic!("case {kind:?}: this suite states every kind"));
            assert_eq!(
                versions.len(),
                1,
                "case {publication:?} {kind}: a publication installs ONE driver build per \
                 operating system, got {versions:?}"
            );
            for version in versions.keys() {
                let fields: Vec<&str> = version.split('.').collect();
                assert_eq!(
                    fields.len(),
                    components,
                    "case {publication:?} {kind}: a {kind} GRID driver build is published \
                     with {components} version components, got {version:?}"
                );
                assert!(
                    fields
                        .iter()
                        .all(|field| !field.is_empty()
                            && field.chars().all(|digit| digit.is_ascii_digit())),
                    "case {publication:?} {kind}: expected a driver version of the modelled \
                     form, got {version:?}"
                );
            }
        }

        let windows: BTreeSet<&String> = per_kind
            .get("Windows")
            .map(|versions| versions.keys().collect())
            .unwrap_or_default();
        let linux: BTreeSet<&String> = per_kind
            .get("Linux")
            .map(|versions| versions.keys().collect())
            .unwrap_or_default();
        if windows.is_empty() || linux.is_empty() {
            continue;
        }
        publications_of_both_kinds += 1;
        assert!(
            windows.is_disjoint(&linux),
            "case {publication:?}: the Windows build of a driver release is not its Linux \
             build, got {windows:?} and {linux:?}"
        );
    }
    assert!(
        publications_of_both_kinds > 0,
        "case \"the published catalog\": a publication that installs a driver publishes \
         accelerated images of both kinds of operating system, got {per_publication:?}"
    );
}

#[tokio::test]
async fn a_published_application_states_its_attributes_in_the_map_keyed_by_their_names() {
    let emulator = Emulator::in_region("eu-west-1");

    // Rows: every application every published image of the catalog ships. What the image
    // publishes about an application beside its modelled members is an entry of the map of
    // the attributes that describe it, keyed by the attribute's own name — and the launch
    // path is the executable's own path in the instance.
    let mut applications = 0_usize;
    let mut directories: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for image in catalog(&emulator).await {
        let name = name_of(&image);
        let published = image["Applications"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {name:?}: Applications is a list, got {image}"));
        for application in published {
            applications += 1;
            let launched = application["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {name:?}: an application states a Name, got \
                                           {application}"))
                .to_string();
            let case = format!("{name} {launched}");

            let launch_path = application["LaunchPath"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an application states the path to \
                                           its executable, got {application}"))
                .to_string();
            let (directory, executable) = launch_path.rsplit_once('\\').unwrap_or_else(|| {
                panic!("case {case:?}: a launch path names the directory the executable was \
                        installed in, got {launch_path:?}")
            });
            assert!(
                !directory.is_empty() && executable.ends_with(".exe"),
                "case {case:?}: a launch path is the executable's own path in the instance, \
                 got {launch_path:?}"
            );
            // The application runs out of the installation its launch path opens with, and
            // that is what the attribute map states about where it runs.
            assert_eq!(
                application["Metadata"][WORKING_DIRECTORY_ATTRIBUTE].as_str(),
                Some(directory),
                "case {case:?}: expected the working directory {directory:?} among the \
                 attributes that describe it, got {application}"
            );
            // The map follows the attributes the image publishes: the catalog publishes no
            // launch arguments, so it carries no entry for them.
            assert_eq!(
                application["Metadata"][LAUNCH_PARAMETERS_ATTRIBUTE],
                Value::Null,
                "case {case:?}: an attribute the image publishes no value for is no entry of \
                 the map, got {application}"
            );
            directories
                .entry(directory.to_string())
                .or_default()
                .insert(executable.to_string());
        }
    }
    assert!(
        applications > 0,
        "case \"the published catalog\": the catalog publishes an image that ships \
         applications, got none"
    );
    // The launchers of ONE installed suite are installed together, so more than one of the
    // published applications opens with the same directory while others have their own.
    let shared = directories
        .values()
        .filter(|executables| executables.len() > 1)
        .count();
    assert!(
        shared > 0 && directories.len() > 1,
        "case \"the published applications\": the launchers of one installed suite share \
         their directory, got {directories:?}"
    );
}
