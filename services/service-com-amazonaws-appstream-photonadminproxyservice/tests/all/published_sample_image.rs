// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SAMPLE image the published catalog carries — the one published
//! image whose purpose is to ship pre-installed applications.
//!
//! Every case drives the real awsJson1_1 front door through the shared
//! [`Emulator`](crate::stack_fleet_lifecycle::Emulator) harness, so what is exercised is
//! the dispatch → deserialize → handle → serialize walk.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one
//! recorded request:
//!
//! * an image publishes the applications it was built with: every publication of the sample
//!   image reports its application catalog, each entry stating the name a session launches
//!   it by, the path to its executable in the instance, that it is enabled and a time-limited
//!   URL its icon is fetched from — and an operating-system base image, which ships none,
//!   reports an empty list;
//! * a published application states only what an image publishes about it: it is no
//!   `Application` resource of the account, so it carries no ARN, app block or description,
//!   and what the image publishes about it beside its members — the directory it runs in —
//!   travels in `Metadata`, the "additional attributes that describe the application",
//!   keyed by the attribute names the model states;
//! * the applications are the image's own, so every form of the read — unfiltered, by name,
//!   by ARN, by visibility — reports the same ones, in every Region;
//! * `ImageBuilderSupported` tells a client which published images an image builder can be
//!   launched from: the operating-system base images, and not the sample image, which is
//!   published ready to stream what it already carries;
//! * every published image is displayed under the name AWS publishes it by, the sample
//!   image's publications included, and the sample image states the description the catalog
//!   publishes for it rather than one rendered from an operating system.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::applications::assert_icon_url;
use crate::images::{
    catalog, describe, is_sample_image, published_image_arn, reported_names,
};
use crate::stack_fleet_lifecycle::Emulator;

/// The bucket the catalog publishes the sample image's application icons in
/// (`SAMPLE_IMAGE_ASSET_BUCKET` in `src/state/images.rs`).
const ICON_BUCKET: &str = "appstream2-sample-image-assets";

/// The description AWS publishes for the sample image (`SAMPLE_IMAGE_DESCRIPTION` in
/// `src/state/images.rs`).
const SAMPLE_IMAGE_DESCRIPTION: &str = "SampleApp Image";

/// The members an image publishes about an application it ships: the modelled `Application`
/// members a published application carries (`smithy_query(query="shape",
/// shape="Application")` — `Name`, `LaunchPath`, `Enabled`, `Metadata` and `IconURL`), and
/// none of the members an account's own `Application` resource adds.
const PUBLISHED_MEMBERS: &[&str] = &["Enabled", "IconURL", "LaunchPath", "Metadata", "Name"];

/// The `ApplicationAttribute` name of the working directory
/// (`APPLICATION_ATTRIBUTE_VALUES` in `src/ops/types/shared_types.rs`,
/// `smithy_query(query="shape", shape="ApplicationAttribute")`), the key a published
/// application's `Metadata` carries the directory it runs in under.
const WORKING_DIRECTORY_ATTRIBUTE: &str = "WORKING_DIRECTORY";

/// The other `ApplicationAttribute` the model declares. The catalog publishes no launch
/// arguments for the applications the sample image ships, so their attribute map carries no
/// entry for it — the map follows the attributes the image publishes rather than standing
/// on its own.
const LAUNCH_PARAMETERS_ATTRIBUTE: &str = "LAUNCH_PARAMETERS";

/// One application the sample image publishes.
#[derive(Debug, Clone, Copy)]
struct PublishedApplication {
    /// The `Name` the application is published and launched under.
    name: &'static str,
    /// The directory it is installed in on the instance: the head of its `LaunchPath`.
    install_directory: &'static str,
    /// The executable its `LaunchPath` ends in.
    executable: &'static str,
    /// The icon object the catalog publishes for it, under [`ICON_BUCKET`].
    icon_key: &'static str,
}

impl PublishedApplication {
    /// "The path to the application executable in the instance" (`Application$LaunchPath`).
    fn launch_path(&self) -> String {
        format!("{}\\{}", self.install_directory, self.executable)
    }

    /// The "additional attributes that describe the application" the image publishes about
    /// it: the directory it runs in, which is the one its executable was installed to.
    fn metadata(&self) -> Value {
        json!({ WORKING_DIRECTORY_ATTRIBUTE: self.install_directory })
    }
}

/// The directory the office suite's launchers are installed in, shared by every one of
/// them because they are one installation (`OFFICE_SUITE_DIRECTORY` in
/// `src/state/images.rs`).
const OFFICE_SUITE_DIRECTORY: &str = r"C:\Program Files (x86)\OpenOffice 4\program";

/// The launcher the office suite itself is started by, the row its document launchers
/// follow in the published order.
const SUITE_LAUNCHER: &str = "soffice";

/// The applications the sample image publishes, as the published table in
/// `src/state/images.rs` (`SAMPLE_IMAGE_APPLICATIONS`) states them: a browser, a text
/// editor, a development environment and the office suite's own launchers.
const PUBLISHED_APPLICATIONS: &[PublishedApplication] = &[
    PublishedApplication {
        name: "firefox",
        install_directory: r"C:\Program Files (x86)\Mozilla Firefox",
        executable: "firefox.exe",
        icon_key: "icons/firefox.png",
    },
    PublishedApplication {
        name: "notepad++",
        install_directory: r"C:\Program Files\Notepad++",
        executable: "notepad++.exe",
        icon_key: "icons/notepad-plus-plus.png",
    },
    PublishedApplication {
        name: "eclipse",
        install_directory: r"C:\Program Files\eclipse",
        executable: "eclipse.exe",
        icon_key: "icons/eclipse.png",
    },
    PublishedApplication {
        name: SUITE_LAUNCHER,
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "soffice.exe",
        icon_key: "icons/openoffice.png",
    },
    PublishedApplication {
        name: "scalc",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "scalc.exe",
        icon_key: "icons/openoffice-calc.png",
    },
    PublishedApplication {
        name: "sdraw",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "sdraw.exe",
        icon_key: "icons/openoffice-draw.png",
    },
    PublishedApplication {
        name: "simpress",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "simpress.exe",
        icon_key: "icons/openoffice-impress.png",
    },
    PublishedApplication {
        name: "smath",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "smath.exe",
        icon_key: "icons/openoffice-math.png",
    },
    PublishedApplication {
        name: "sweb",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "sweb.exe",
        icon_key: "icons/openoffice-web.png",
    },
    PublishedApplication {
        name: "swriter",
        install_directory: OFFICE_SUITE_DIRECTORY,
        executable: "swriter.exe",
        icon_key: "icons/openoffice-writer.png",
    },
];

/// The whole catalog of one Region, keyed by image name.
async fn by_name(emulator: &Emulator) -> BTreeMap<String, Value> {
    catalog(emulator)
        .await
        .into_iter()
        .map(|image| {
            let name = image["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("every image states a Name, got {image}"))
                .to_string();
            (name, image)
        })
        .collect()
}

/// Every publication of the sample image the catalog carries, oldest name first.
async fn sample_publications(emulator: &Emulator) -> Vec<(String, Value)> {
    let publications: Vec<(String, Value)> = by_name(emulator)
        .await
        .into_iter()
        .filter(|(name, _)| is_sample_image(name))
        .collect();
    assert!(
        publications.len() >= 2,
        "case \"the published catalog\": AWS publishes the sample image more than once, so \
         more than one publication of it must be in the catalog, got {:?}",
        publications
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<String>>()
    );
    publications
}

/// The applications one reported image carries.
fn applications(case: &str, image: &Value) -> Vec<Value> {
    image["Applications"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: Applications is a list on every image, got {image}"))
}

/// Assert the reported applications of one sample-image row are the ones the catalog
/// publishes, each stating what an image publishes about an application it ships.
fn assert_published_applications(case: &str, image: &Value) {
    let reported = applications(case, image);
    assert_eq!(
        reported.len(),
        PUBLISHED_APPLICATIONS.len(),
        "case {case:?}: expected the {} published applications, got {reported:?}",
        PUBLISHED_APPLICATIONS.len()
    );

    for (published, application) in PUBLISHED_APPLICATIONS.iter().zip(reported.iter()) {
        let case = format!("{case} {}", published.name);
        let rows: Vec<(&str, Value)> = vec![
            ("Name", json!(published.name)),
            ("LaunchPath", json!(published.launch_path())),
            // `Application$Enabled` is false only for an application a problem took out of
            // service, so every application the image ships is enabled.
            ("Enabled", json!(true)),
            // "Additional attributes that describe the application": what the image
            // publishes about it beside the members above, which is the directory it runs
            // in, keyed by the attribute name the model states.
            ("Metadata", published.metadata()),
        ];
        for (member, expected) in rows {
            assert_eq!(
                application[member], expected,
                "case {case:?}: expected {member} {expected}, got {application}"
            );
        }
        // The icon is fetched from a time-limited URL minted per read that leads back to
        // this emulator and addresses the published icon object.
        assert_icon_url(&case, application, ICON_BUCKET, published.icon_key);

        // The attribute map follows the attributes the image publishes: the directory the
        // application runs in is one of them, and the launch arguments the catalog publishes
        // none of are no entry of it.
        assert_eq!(
            application["Metadata"][WORKING_DIRECTORY_ATTRIBUTE].as_str(),
            Some(published.install_directory),
            "case {case:?}: expected the published working directory {:?}, got {application}",
            published.install_directory
        );
        assert_eq!(
            application["Metadata"][LAUNCH_PARAMETERS_ATTRIBUTE],
            Value::Null,
            "case {case:?}: the catalog publishes no launch arguments, so the map carries \
             no entry for them, got {application}"
        );

        let members: BTreeSet<String> = application
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: an application is an object, got {application}"))
            .keys()
            .cloned()
            .collect();
        let expected: BTreeSet<String> = PUBLISHED_MEMBERS.iter().map(|m| (*m).to_string()).collect();
        assert_eq!(
            members, expected,
            "case {case:?}: a published application states exactly what the image publishes \
             about it, got {members:?}"
        );
    }
}

#[tokio::test]
async fn the_sample_image_publishes_the_applications_it_ships() {
    // Rows: the Region the request is signed for. The published catalog is the same in
    // every Region, so every Region's read reports the same applications.
    for region in ["us-west-2", "eu-west-1"] {
        let emulator = Emulator::in_region(region);
        for (name, image) in sample_publications(&emulator).await {
            assert_published_applications(&format!("{region} {name}"), &image);
        }
    }
}

#[tokio::test]
async fn the_office_suite_s_launchers_are_published_together_and_in_name_order() {
    // Rows: the Region the request is signed for, and within each of them every publication
    // of the sample image. The launchers of ONE installed suite are published as one run of
    // the application list — the suite's own launcher first and its document launchers after
    // it in the order their names sort in — so a client that reads the catalog by position
    // finds the suite's applications where the catalog publishes them.
    for region in ["us-west-2", "us-east-1"] {
        let emulator = Emulator::in_region(region);
        for (name, image) in sample_publications(&emulator).await {
            let case = format!("{region} {name}");
            let reported = applications(&case, &image);
            let suite: Vec<(usize, String)> = reported
                .iter()
                .enumerate()
                .filter(|(_, application)| {
                    application["Metadata"][WORKING_DIRECTORY_ATTRIBUTE].as_str()
                        == Some(OFFICE_SUITE_DIRECTORY)
                })
                .map(|(index, application)| {
                    (
                        index,
                        application["Name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect();
            assert!(
                suite.len() > 2,
                "case {case:?}: the sample image ships the suite's launchers, got {suite:?}"
            );
            assert!(
                suite
                    .windows(2)
                    .all(|pair| pair[1].0 == pair[0].0 + 1),
                "case {case:?}: one installation is published as one run of the list, \
                 got {suite:?}"
            );
            let names: Vec<String> = suite.into_iter().map(|(_, name)| name).collect();
            assert_eq!(
                names.first().map(String::as_str),
                Some(SUITE_LAUNCHER),
                "case {case:?}: the suite's own launcher opens its run, got {names:?}"
            );
            let mut sorted: Vec<String> = names[1..].to_vec();
            sorted.sort();
            assert_eq!(
                names[1..],
                sorted[..],
                "case {case:?}: the document launchers follow in the order their names sort \
                 in, got {names:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_operating_system_base_image_publishes_no_applications() {
    let emulator = Emulator::in_region("us-west-2");

    // Rows: every published image that is not the sample image. An image publishes the
    // applications it was built with, and an operating-system base image ships none — which
    // it states with an EMPTY list rather than by leaving the member out.
    let mut base_images = 0_usize;
    for (name, image) in by_name(&emulator).await {
        if is_sample_image(&name) {
            continue;
        }
        base_images += 1;
        assert_eq!(
            image["Applications"],
            json!([]),
            "case {name:?}: expected Applications [], got {image}"
        );
    }
    assert!(
        base_images > 0,
        "case \"the published catalog\": the catalog publishes operating-system base images, \
         got none"
    );
}

#[tokio::test]
async fn the_sample_image_states_what_it_publishes_rather_than_a_base_image_s_facts() {
    let emulator = Emulator::in_region("us-west-2");
    let catalog = by_name(&emulator).await;

    // Rows: every published image, grouped into the sample image's publications and the
    // operating-system base images. An image builder is launched from a base image and
    // built up from there, so `ImageBuilderSupported` is what tells the two apart; every
    // published image is displayed under the name AWS publishes it by, and what the sample
    // image states about itself is the catalog's own description of it rather than the
    // launch sentence a base image carries.
    let mut descriptions: BTreeSet<String> = BTreeSet::new();
    let mut sample_publications = 0_usize;
    for (name, image) in &catalog {
        let sample = is_sample_image(name);
        assert_eq!(
            image["ImageBuilderSupported"].as_bool(),
            Some(!sample),
            "case {name:?}: expected ImageBuilderSupported {}, got {image}",
            !sample
        );
        assert_eq!(
            image["DisplayName"].as_str(),
            Some(name.as_str()),
            "case {name:?}: a published image is displayed under the name it is published \
             by, got {image}"
        );
        let description = image["Description"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: every image states a Description, got {image}"))
            .to_string();
        if !sample {
            assert_ne!(
                description, SAMPLE_IMAGE_DESCRIPTION,
                "case {name:?}: a base image carries its own launch sentence, got {image}"
            );
            continue;
        }
        sample_publications += 1;
        assert_eq!(
            description, SAMPLE_IMAGE_DESCRIPTION,
            "case {name:?}: expected the published description {SAMPLE_IMAGE_DESCRIPTION:?}, \
             got {image}"
        );
        descriptions.insert(description);
    }
    assert!(
        sample_publications > 1,
        "case \"the published catalog\": more than one publication of the sample image is \
         published, got {sample_publications}"
    );
    assert_eq!(
        descriptions.len(),
        1,
        "case \"the sample image\": every publication of it states the one published \
         description, got {descriptions:?}"
    );
}

#[tokio::test]
async fn every_form_of_the_read_reports_the_sample_image_s_applications() {
    let region = "ap-southeast-2";
    let emulator = Emulator::in_region(region);
    let (name, _) = sample_publications(&emulator)
        .await
        .first()
        .cloned()
        .expect("the catalog publishes the sample image");

    // Rows: the forms of this read that can address one image — by name, by the ARN the
    // catalog reports, and by the visibility the published image carries. The applications
    // are the record's, so every form reports them.
    let rows: Vec<(String, Value)> = vec![
        (format!("Names [{name:?}]"), json!({ "Names": [name.clone()] })),
        (
            format!("Arns [{name:?}]"),
            json!({ "Arns": [published_image_arn(region, &name)] }),
        ),
        (
            format!("Names [{name:?}] of PUBLIC"),
            json!({ "Names": [name.clone()], "Type": "PUBLIC" }),
        ),
    ];
    for (case, request) in rows {
        let (images, _) = describe(&emulator, &case, request).await;
        assert_eq!(
            reported_names(&images),
            vec![name.clone()],
            "case {case:?}: expected exactly the sample image, got {images:?}"
        );
        assert_published_applications(&case, &images[0]);
    }
}
