// SPDX-License-Identifier: CC0-1.0

//! `GetBlueprints` — which images the catalog offers for launch, and the plan
//! floor each kind of image publishes.
//!
//! Every case drives the service through the front door a client uses: `POST /`
//! with `X-Amz-Target: Lightsail_20161128.GetBlueprints` and an `awsJson1_1`
//! body, dispatched by the multi-service router. The catalog walk and the
//! plan/image helpers are the sibling suites'
//! (`published_catalog_text_and_links`, `blueprint_plan_compatibility`), reused
//! rather than copied.
//!
//! Two rules, both read off the members' own documentation
//! (`smithy_query(query="shape",shape="Blueprint")` and
//! `smithy_query(query="operation",operation="GetBlueprints")`):
//!
//! * `Blueprint$minPower` is "The minimum bundle power required to run this
//!   blueprint. `0` indicates that the blueprint runs on all instance sizes",
//!   and it is the floor of THIS image: an application stack, which installs an
//!   application, its runtime, a web server and a database beside the operating
//!   system, does not run on the plans the bare operating system runs on, so an
//!   `app` entry publishes a floor above the smallest plan where an `os` entry
//!   on the same platform publishes `0`. A recorded answer reports the
//!   Linux/Unix application stacks with the `small` (2 GB) plan's power, the
//!   Windows images with the `micro` plan's and the Windows SQL Server
//!   application images with the 4 GB plan's. A floor above `0` therefore
//!   EXCLUDES the plans below it, which is what makes it a floor.
//! * `Blueprint$isActive`: "Inactive blueprints are listed to support customers
//!   with existing instances but are not necessarily available for launch of new
//!   instances", with `GetBlueprints$includeInactive` — "A Boolean value that
//!   indicates whether to include inactive (unavailable) blueprints in the
//!   response of your request". So a release past its upstream maintenance is
//!   published INACTIVE: reported, with `isActive` false, only to a request that
//!   asks for the inactive entries, and occupying no position in the answer a
//!   request that does not ask for them gets — the answer a client reads its
//!   launch choices off.
//!
//! The cases are tables spanning what each rule generalises over — both `type`
//! values, both platforms, a floor of `0` and the three higher ones, maintained
//! and retired releases in two distribution families — plus each rule asserted
//! over whatever the published catalog holds, which is what catches a row no
//! table here writes out.

use serde_json::json;

use crate::blueprint_plan_compatibility::{image_catalog, number, plan_catalog, plans_for};
use crate::instance_lifecycle::Emulator;
use crate::published_catalog_text_and_links::{image_of, listing, text};

/// The two values of the modelled `InstancePlatform` enum
/// (`smithy_query(query="shape",shape="InstancePlatform")`), written out here
/// rather than read off the crate so this suite pins them.
const LINUX_UNIX: &str = "LINUX_UNIX";
const WINDOWS: &str = "WINDOWS";

/// The two values of the modelled `BlueprintType` enum
/// (`smithy_query(query="shape",shape="BlueprintType")`).
const TYPE_OS: &str = "os";
const TYPE_APP: &str = "app";

/// The floor an image that runs on every published plan reports: "`0` indicates
/// that the blueprint runs on all instance sizes".
const RUNS_ON_ALL_SIZES: i64 = 0;

/// The floor a Windows image publishes: the `micro` plan's power, the figure the
/// modelled `Blueprint$minPower` documentation's own example names.
const WINDOWS_FLOOR: i64 = 500;

/// The floor a Linux/Unix application stack publishes: the `small` (2 GB) plan's
/// power, which a recorded `GetBlueprints` answer reports for an
/// application-stack entry.
const APPLICATION_STACK_FLOOR: i64 = 1_000;

/// The floor the Windows SQL Server application images publish: the 4 GB plan's
/// power, above the bare Windows image's, since the image installs a database
/// engine beside the operating system.
const WINDOWS_SQL_FLOOR: i64 = 2_000;

/// One published image, as the plan-floor rule reaches it.
///
/// The rows span what the rule generalises over: an `os` image and an `app`
/// image on each platform, the floor `0` and each of the three higher floors,
/// and an application stack of each family form the catalog publishes (a
/// Bitnami-packaged stack, a hosting panel).
struct Floor {
    blueprint_id: &'static str,
    blueprint_type: &'static str,
    platform: &'static str,
    min_power: i64,
}

const FLOORS: &[Floor] = &[
    Floor {
        blueprint_id: "amazon_linux_2023",
        blueprint_type: TYPE_OS,
        platform: LINUX_UNIX,
        min_power: RUNS_ON_ALL_SIZES,
    },
    Floor {
        blueprint_id: "debian_12",
        blueprint_type: TYPE_OS,
        platform: LINUX_UNIX,
        min_power: RUNS_ON_ALL_SIZES,
    },
    Floor {
        blueprint_id: "windows_server_2025",
        blueprint_type: TYPE_OS,
        platform: WINDOWS,
        min_power: WINDOWS_FLOOR,
    },
    Floor {
        blueprint_id: "windows_server_2022_sql_2019_express",
        blueprint_type: TYPE_APP,
        platform: WINDOWS,
        min_power: WINDOWS_SQL_FLOOR,
    },
    Floor {
        blueprint_id: "wordpress",
        blueprint_type: TYPE_APP,
        platform: LINUX_UNIX,
        min_power: APPLICATION_STACK_FLOOR,
    },
    Floor {
        blueprint_id: "nodejs",
        blueprint_type: TYPE_APP,
        platform: LINUX_UNIX,
        min_power: APPLICATION_STACK_FLOOR,
    },
    Floor {
        blueprint_id: "gitlab",
        blueprint_type: TYPE_APP,
        platform: LINUX_UNIX,
        min_power: APPLICATION_STACK_FLOOR,
    },
    Floor {
        blueprint_id: "cpanel_whm_almalinux",
        blueprint_type: TYPE_APP,
        platform: LINUX_UNIX,
        min_power: APPLICATION_STACK_FLOOR,
    },
];

/// One published operating-system release and whether it is still offered for
/// the launch of a new instance.
///
/// SOURCE: the upstream maintenance calendars of the distributions the catalog
/// offers — Ubuntu 24.04 LTS and 22.04 LTS are maintained for all users, Ubuntu
/// 20.04 LTS and 18.04 LTS are past that period, Debian 12 and 11 are
/// maintained (Debian 11 under the project's long-term support) and Debian 10
/// has reached its end of life. The rows differ along what the rule generalises
/// over: maintained and retired releases, in two distribution families, and in
/// each family both the newest release and an older one.
struct SupportState {
    blueprint_id: &'static str,
    offered_for_launch: bool,
}

const SUPPORT_STATES: &[SupportState] = &[
    SupportState {
        blueprint_id: "ubuntu_24_04",
        offered_for_launch: true,
    },
    SupportState {
        blueprint_id: "ubuntu_22_04",
        offered_for_launch: true,
    },
    SupportState {
        blueprint_id: "ubuntu_20_04",
        offered_for_launch: false,
    },
    SupportState {
        blueprint_id: "ubuntu_18_04",
        offered_for_launch: false,
    },
    SupportState {
        blueprint_id: "debian_12",
        offered_for_launch: true,
    },
    SupportState {
        blueprint_id: "debian_11",
        offered_for_launch: true,
    },
    SupportState {
        blueprint_id: "debian_10",
        offered_for_launch: false,
    },
];

/// The images a default `GetBlueprints` walk reports: the answer a client reads
/// its launch choices off.
async fn offered_images(emulator: &Emulator) -> Vec<String> {
    listing(emulator, "GetBlueprints", "blueprints", json!({}))
        .await
        .iter()
        .map(|image| text(image, "blueprintId"))
        .collect()
}

/// RULE: `minPower` is the floor of THIS image — the floor its own entry
/// publishes, else the floor of its platform and kind: an application stack does
/// not run on the plans the bare operating system runs on, a Windows image does
/// not run on the smallest plan, and a Linux/Unix operating-system image runs on
/// all sizes.
#[tokio::test]
async fn each_published_image_reports_the_plan_floor_of_its_platform_and_kind() {
    let emulator = Emulator::new();
    let images = image_catalog(&emulator).await;

    for want in FLOORS {
        let case = want.blueprint_id;
        let reported = image_of(&images, case);
        assert_eq!(
            text(&reported, "type"),
            want.blueprint_type,
            "case {case}: expected the published type, got {reported:?}"
        );
        assert_eq!(
            text(&reported, "platform"),
            want.platform,
            "case {case}: expected the published platform, got {reported:?}"
        );
        assert_eq!(
            number(&reported, "minPower"),
            want.min_power,
            "case {case}: expected the plan floor published for a {} image on {}, got {reported:?}",
            want.blueprint_type,
            want.platform
        );
    }

    // The same rule over whatever the catalog holds: every Linux/Unix
    // application stack publishes a floor above the smallest plan (its own,
    // where it publishes a higher one), and every Linux/Unix operating-system
    // image runs on all sizes.
    let mut stacks = 0usize;
    for image in &images {
        let case = text(image, "blueprintId");
        let (platform, kind, floor) = (
            text(image, "platform"),
            text(image, "type"),
            number(image, "minPower"),
        );
        if platform != LINUX_UNIX {
            continue;
        }
        if kind == TYPE_APP {
            stacks += 1;
            assert!(
                floor >= APPLICATION_STACK_FLOOR,
                "case {case}: an application stack does not run on the plans the bare operating \
                 system runs on, so its floor is at least {APPLICATION_STACK_FLOOR}, got {floor}"
            );
        } else {
            assert_eq!(
                floor, RUNS_ON_ALL_SIZES,
                "case {case}: a Linux/Unix operating-system image runs on all instance sizes, \
                 got {floor}"
            );
        }
    }
    assert!(
        stacks > 0,
        "case the whole catalog: expected the published application stacks to be reported, got \
         {} images",
        images.len()
    );
}

/// RULE: a floor above `0` excludes the plans below it, which is what makes it a
/// floor — so an image that publishes one is launchable on FEWER of the plans
/// sold on its platform than an image that runs on all sizes.
///
/// That a published floor names at least one plan a caller can select is the
/// sibling suite's rule (`blueprint_plan_compatibility`), asserted there over
/// the whole catalog rather than again here.
#[tokio::test]
async fn a_floor_above_zero_excludes_the_plans_below_it() {
    let emulator = Emulator::new();
    let images = image_catalog(&emulator).await;
    let plans = plan_catalog(&emulator).await;

    let mut with_a_floor = 0usize;
    let mut on_all_sizes = 0usize;
    for image in &images {
        let case = text(image, "blueprintId");
        let platform = text(image, "platform");
        let floor = number(image, "minPower");
        if floor == RUNS_ON_ALL_SIZES {
            on_all_sizes += 1;
            continue;
        }
        with_a_floor += 1;
        let sold = plans_for(&plans, &platform, RUNS_ON_ALL_SIZES);
        let meeting = plans_for(&plans, &platform, floor);
        assert!(
            meeting.len() < sold.len(),
            "case {case}: a floor of {floor} must exclude the plans below it, but all {} plans \
             sold on {platform} meet it",
            sold.len()
        );
        let excluded: Vec<&String> = sold
            .iter()
            .filter(|id| !meeting.iter().any(|kept| kept == *id))
            .collect();
        assert!(
            !excluded.is_empty() && !meeting.is_empty(),
            "case {case}: a floor of {floor} selects the plans at or above it and excludes the \
             rest, got {} of the {} plans sold on {platform}",
            meeting.len(),
            sold.len()
        );
    }
    // Both kinds of floor are published, so neither branch above is vacuous.
    assert!(
        with_a_floor > 0 && on_all_sizes > 0,
        "case the whole catalog: expected images that publish a floor and images that run on all \
         sizes, got {with_a_floor} with a floor and {on_all_sizes} on all sizes"
    );
}

/// RULE: the default answer reports the images offered for launch. A release
/// past its upstream maintenance is published inactive, so it is absent from
/// that answer and reported — with `isActive` false — only when
/// `includeInactive` asks for it.
#[tokio::test]
async fn a_release_past_its_upstream_maintenance_is_published_inactive() {
    let emulator = Emulator::new();
    let offered = offered_images(&emulator).await;
    let published = image_catalog(&emulator).await;

    for want in SUPPORT_STATES {
        let case = want.blueprint_id;
        let reported = image_of(&published, case);
        assert_eq!(
            reported["isActive"].as_bool(),
            Some(want.offered_for_launch),
            "case {case}: expected isActive {}, got {reported:?}",
            want.offered_for_launch
        );
        assert_eq!(
            offered.iter().any(|id| id == case),
            want.offered_for_launch,
            "case {case}: expected the default answer to {} this release, got the ids {offered:?}",
            if want.offered_for_launch {
                "report"
            } else {
                "withhold"
            }
        );
    }

    // The same rule over whatever the catalog holds: a retired release stays
    // published for the instances still running it, and no retired release is
    // offered for launch.
    let retired: Vec<String> = published
        .iter()
        .filter(|image| image["isActive"].as_bool() == Some(false))
        .map(|image| text(image, "blueprintId"))
        .collect();
    assert!(
        !retired.is_empty(),
        "case the whole catalog: expected the retired releases to stay published for the \
         instances still running them, got {} images",
        published.len()
    );
    for id in &retired {
        assert!(
            !offered.iter().any(|offered_id| offered_id == id),
            "case {id}: a retired release is not offered for launch, got the ids {offered:?}"
        );
    }
}
