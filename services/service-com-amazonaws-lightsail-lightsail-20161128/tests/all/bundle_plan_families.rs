// SPDX-License-Identifier: CC0-1.0

//! `GetBundles` — the plan FAMILIES the published instance-plan catalog reports.
//!
//! Every wire case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handler and the awsJson error envelope are all exercised rather than bypassed.
//!
//! The rule under test: the catalog is published family by family, and a page
//! reports EVERY plan of every family it publishes — every size the family sells,
//! in every column the plan table prices it in — so a plan of one family carries
//! that family's own id token, hardware profile and price, not the figures of its
//! namesake in another family, and a size is a separate plan in each family and
//! column that sells it. A client enumerating plans therefore sees every published
//! size of every family on every platform it is sold on, and a plan it names from
//! one of them resolves for a create.
//!
//! The cases are tables spanning what the rule generalises over: every size of the
//! memory-optimized family the catalog publishes (from its smallest to its
//! largest), both of the columns it is sold in, both families at each size they
//! share, the columns a family is NOT published in, and a create from a plan of
//! each column.
//!
//! The HTTP harness, the paged walk and the state poll are the ones
//! `instance_lifecycle.rs` already has.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::instance_lifecycle::{wait_for_state, Emulator};

/// The two values of the modelled `InstancePlatform` enum
/// (`smithy_query(query="shape",shape="InstancePlatform")`), one per column of the
/// plan table this family is sold in.
const LINUX_UNIX: &str = "LINUX_UNIX";
const WINDOWS: &str = "WINDOWS";

/// The token every bundle id of the memory-optimized family opens with, and the
/// generation its ids carry — written out here rather than read off the crate, so
/// this suite pins the id form.
///
/// SOURCE: the memory-optimized bundle ids a recorded `GetBundles` answer reports
/// (`m_large_1_0`, `m_xlarge_1_0`, `m_2xlarge_1_0`, …, and the Windows column's
/// `m_large_win_1_0` and up).
const MEMORY_PREFIX: &str = "m";
const MEMORY_GENERATION: &str = "1_0";

/// The token a Windows plan id carries between its size and its generation.
const WINDOWS_TOKEN: &str = "win";

/// The generation the general-purpose family's ids carry.
const GENERAL_PURPOSE_GENERATION: &str = "3_0";

/// One published size of the memory-optimized plan family, with the monthly price
/// of that size in each column the plan table prices it in.
///
/// SOURCE: the Lightsail instance-plan table's memory-optimized plans, reported by
/// a recorded `GetBundles` answer: the `m_large_1_0` row in full — 2 vCPUs, 16 GB
/// of RAM, a 160 GB SSD, 5,120 GB of monthly transfer, power 3,000, $74 a month,
/// one public IPv4 address, `LINUX_UNIX`, active — the `m_xlarge_1_0` row's 4
/// vCPUs, 32 GB, 320 GB, power 4,000, 6,144 GB and $144, and the hardware of the
/// sizes above them (`m_2xlarge_1_0` at 8 vCPUs, 64 GB, a 640 GB SSD, 7,168 GB and
/// power 5,000, through `m_16xlarge_1_0` at 64 vCPUs, 512 GB, the table's 1,280 GB
/// SSD and power 8,000), together with the Windows column of the same sizes. The
/// monthly figures are the ones `crate::state`'s catalog publishes for each
/// column.
struct MemoryPlan {
    size: &'static str,
    name: &'static str,
    cpu_count: i64,
    ram_size_in_gb: f64,
    disk_size_in_gb: i64,
    transfer_per_month_in_gb: i64,
    power: i64,
    /// The monthly price of this size in the dual-stack Linux/Unix column.
    price: f64,
    /// The monthly price of this size in the dual-stack Windows column.
    windows_price: f64,
}

/// Every size the catalog publishes for the family, smallest first — the rows
/// differ along what the rule generalises over: the size (and so the vCPU count,
/// RAM, SSD, transfer, power and the price of each column), including the size at
/// which the family's vCPU count starts doubling, the size at which its SSD column
/// stops growing and the size at which its transfer allowance caps.
const MEMORY_PLANS: &[MemoryPlan] = &[
    MemoryPlan {
        size: "large",
        name: "Large",
        cpu_count: 2,
        ram_size_in_gb: 16.0,
        disk_size_in_gb: 160,
        transfer_per_month_in_gb: 5_120,
        power: 3_000,
        price: 74.0,
        windows_price: 104.0,
    },
    MemoryPlan {
        size: "xlarge",
        name: "Xlarge",
        cpu_count: 4,
        ram_size_in_gb: 32.0,
        disk_size_in_gb: 320,
        transfer_per_month_in_gb: 6_144,
        power: 4_000,
        price: 144.0,
        windows_price: 184.0,
    },
    MemoryPlan {
        size: "2xlarge",
        name: "2Xlarge",
        cpu_count: 8,
        ram_size_in_gb: 64.0,
        disk_size_in_gb: 640,
        transfer_per_month_in_gb: 7_168,
        power: 5_000,
        price: 284.0,
        windows_price: 364.0,
    },
    MemoryPlan {
        size: "4xlarge",
        name: "4Xlarge",
        cpu_count: 16,
        ram_size_in_gb: 128.0,
        disk_size_in_gb: 1_280,
        transfer_per_month_in_gb: 8_192,
        power: 6_000,
        price: 564.0,
        windows_price: 754.0,
    },
    MemoryPlan {
        size: "8xlarge",
        name: "8Xlarge",
        cpu_count: 32,
        ram_size_in_gb: 256.0,
        disk_size_in_gb: 1_280,
        transfer_per_month_in_gb: 9_216,
        power: 7_000,
        price: 1_124.0,
        windows_price: 1_494.0,
    },
    MemoryPlan {
        size: "12xlarge",
        name: "12Xlarge",
        cpu_count: 48,
        ram_size_in_gb: 384.0,
        disk_size_in_gb: 1_280,
        transfer_per_month_in_gb: 10_240,
        power: 7_500,
        price: 1_684.0,
        windows_price: 2_244.0,
    },
    MemoryPlan {
        size: "16xlarge",
        name: "16Xlarge",
        cpu_count: 64,
        ram_size_in_gb: 512.0,
        disk_size_in_gb: 1_280,
        transfer_per_month_in_gb: 10_240,
        power: 8_000,
        price: 2_244.0,
        windows_price: 2_984.0,
    },
];

impl MemoryPlan {
    /// The id this plan is published under in the dual-stack Linux/Unix column:
    /// the family's token, the size, then the family's generation.
    fn bundle_id(&self) -> String {
        format!("{MEMORY_PREFIX}_{}_{MEMORY_GENERATION}", self.size)
    }

    /// The id this plan is published under in the dual-stack Windows column: the
    /// Linux/Unix id with the platform token between its size and its generation.
    fn windows_bundle_id(&self) -> String {
        format!(
            "{MEMORY_PREFIX}_{}_{WINDOWS_TOKEN}_{MEMORY_GENERATION}",
            self.size
        )
    }

    /// The id the general-purpose plan of the same size is published under.
    fn general_purpose_bundle_id(&self) -> String {
        format!("{}_{GENERAL_PURPOSE_GENERATION}", self.size)
    }

    /// Both columns this size is published in: the id, the platform and the
    /// monthly price of each.
    fn columns(&self) -> [(String, &'static str, f64); 2] {
        [
            (self.bundle_id(), LINUX_UNIX, self.price),
            (self.windows_bundle_id(), WINDOWS, self.windows_price),
        ]
    }
}

/// Whether a reported dollar figure is `expected`, to the cent.
fn is_price(reported: Option<f64>, expected: f64) -> bool {
    reported.is_some_and(|price| (price - expected).abs() < 0.005)
}

/// Whether a reported GB figure is `expected`, to a hundredth of a GB.
fn is_gb(reported: Option<f64>, expected: f64) -> bool {
    reported.is_some_and(|size| (size - expected).abs() < 0.01)
}

/// One page of the plan catalog: the page's bundles and its `nextPageToken`.
async fn page(emulator: &Emulator, request: Value) -> (Vec<Value>, Option<String>) {
    let case = request.clone();
    let body = emulator.ok("GetBundles", request).await;
    let bundles = body["bundles"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a bundles array, got {body:?}"))
        .clone();
    (bundles, body["nextPageToken"].as_str().map(str::to_string))
}

/// Every bundle the paged walk from `request` reports, in page order.
async fn walk(emulator: &Emulator, request: Value) -> Vec<Value> {
    let mut bundles = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut body = request.clone();
        if let Some(token) = &token {
            body["pageToken"] = json!(token);
        }
        let (reported, next) = page(emulator, body).await;
        bundles.extend(reported);
        pages += 1;
        assert!(
            pages < 100,
            "case {request:?}: the walk did not terminate after {pages} pages"
        );
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    bundles
}

/// The reported plan whose id is `bundle_id`, or `None`.
fn plan_of(bundles: &[Value], bundle_id: &str) -> Option<Value> {
    bundles
        .iter()
        .find(|bundle| bundle["bundleId"].as_str() == Some(bundle_id))
        .cloned()
}

/// RULE: a page reports every family the catalog publishes, every size of each
/// family and every column of the plan table that prices the size — each row with
/// its own family's figures and its own column's platform and price. So the whole
/// memory-optimized family is reported beside the general-purpose one rather than
/// stopping at its smallest sizes or at its Linux/Unix column.
#[tokio::test]
async fn the_catalog_reports_every_plan_of_the_memory_optimized_family() {
    let emulator = Emulator::new();

    // Rows: the default slice and the one that includes retired plans. Neither
    // hides a published family, size or column.
    for request in [json!({}), json!({"includeInactive": true})] {
        let bundles = walk(&emulator, request.clone()).await;
        let reported: Vec<String> = bundles
            .iter()
            .filter_map(|bundle| bundle["bundleId"].as_str().map(str::to_string))
            .collect();

        for want in MEMORY_PLANS {
            for (bundle_id, platform, price) in want.columns() {
                let case = bundle_id.clone();
                let found = plan_of(&bundles, &bundle_id).unwrap_or_else(|| {
                    panic!(
                        "case {case} with {request:?}: expected the catalog to publish this plan, \
                         got {reported:?}"
                    )
                });

                for (member, expected, got) in [
                    ("cpuCount", want.cpu_count, found["cpuCount"].as_i64()),
                    (
                        "diskSizeInGb",
                        want.disk_size_in_gb,
                        found["diskSizeInGb"].as_i64(),
                    ),
                    (
                        "transferPerMonthInGb",
                        want.transfer_per_month_in_gb,
                        found["transferPerMonthInGb"].as_i64(),
                    ),
                    ("power", want.power, found["power"].as_i64()),
                    (
                        "publicIpv4AddressCount",
                        1,
                        found["publicIpv4AddressCount"].as_i64(),
                    ),
                ] {
                    assert_eq!(
                        got,
                        Some(expected),
                        "case {case}: expected {member} {expected}, got {got:?}"
                    );
                }
                assert!(
                    is_gb(found["ramSizeInGb"].as_f64(), want.ram_size_in_gb),
                    "case {case}: expected {} GB of RAM, got {:?}",
                    want.ram_size_in_gb,
                    found["ramSizeInGb"]
                );
                assert!(
                    is_price(found["price"].as_f64(), price),
                    "case {case}: expected this column's monthly price {price}, got {:?}",
                    found["price"]
                );
                assert_eq!(
                    found["instanceType"].as_str(),
                    Some(want.size),
                    "case {case}: expected the size token as instanceType, got {found:?}"
                );
                assert_eq!(
                    found["name"].as_str(),
                    Some(want.name),
                    "case {case}: expected the friendly name {:?}, got {found:?}",
                    want.name
                );
                assert_eq!(
                    found["supportedPlatforms"],
                    json!([platform]),
                    "case {case}: expected exactly the platform this column is sold on, got \
                     {found:?}"
                );
                assert_eq!(
                    found["isActive"].as_bool(),
                    Some(true),
                    "case {case}: expected a plan the family still sells, got {found:?}"
                );
            }
        }

        // Adding a family hides none of the other: the general-purpose plans are
        // still all reported, and no id is reported twice.
        for want in MEMORY_PLANS {
            let case = want.general_purpose_bundle_id();
            assert!(
                reported.contains(&case),
                "case {case}: the general-purpose family must still be reported whole, got \
                 {reported:?}"
            );
        }
        let unique: BTreeSet<&String> = reported.iter().collect();
        assert_eq!(
            unique.len(),
            reported.len(),
            "case {request:?}: a plan was reported twice, got {reported:?}"
        );
    }

    // The published catalog is answered WHOLE in one page, with no next page
    // token: every family is reported in the first page a default request gets,
    // never left for a page the recorded answer does not announce.
    let (first_page, next) = page(&emulator, json!({})).await;
    assert_eq!(
        next, None,
        "case the default page: the published catalog is answered whole, got {next:?}"
    );
    for want in MEMORY_PLANS {
        for (bundle_id, _, _) in want.columns() {
            let case = bundle_id.clone();
            assert!(
                plan_of(&first_page, &bundle_id).is_some(),
                "case {case}: expected it in the one page the catalog is answered in, got {} plans",
                first_page.len()
            );
        }
    }
}

/// RULE: a client filtering the catalog by platform finds every size a family
/// sells on that platform — the Windows column is published for the whole family,
/// so "which plans run a Windows image" is answered by the catalog rather than
/// coming back empty.
#[tokio::test]
async fn the_catalog_reports_a_windows_plan_for_every_size_of_the_family() {
    let emulator = Emulator::new();
    let bundles = walk(&emulator, json!({})).await;

    let windows_ids: BTreeSet<String> = bundles
        .iter()
        .filter(|bundle| bundle["supportedPlatforms"] == json!([WINDOWS]))
        .filter_map(|bundle| bundle["bundleId"].as_str().map(str::to_string))
        .collect();
    assert!(
        !windows_ids.is_empty(),
        "case supportedPlatforms contains WINDOWS: expected the catalog to publish Windows plans"
    );

    for want in MEMORY_PLANS {
        let case = want.windows_bundle_id();
        assert!(
            windows_ids.contains(&case),
            "case {case}: a client filtering for WINDOWS plans must find this size, got \
             {windows_ids:?}"
        );
        // And the Windows row is its own bundle, not the Linux/Unix row relabelled:
        // the two carry different ids and different monthly prices.
        let linux = plan_of(&bundles, &want.bundle_id())
            .unwrap_or_else(|| panic!("case {case}: expected the Linux/Unix row of the size"));
        let windows = plan_of(&bundles, &case)
            .unwrap_or_else(|| panic!("case {case}: just found among the Windows plans"));
        assert!(
            is_price(windows["price"].as_f64(), want.windows_price)
                && is_price(linux["price"].as_f64(), want.price),
            "case {case}: expected the two columns' own prices {} and {}, got {:?} and {:?}",
            want.price,
            want.windows_price,
            linux["price"],
            windows["price"]
        );
        for member in [
            "cpuCount",
            "ramSizeInGb",
            "transferPerMonthInGb",
            "instanceType",
            "name",
        ] {
            assert_eq!(
                linux[member], windows[member],
                "case {case}: the two columns of a size share the size's {member}, got {linux:?} \
                 against {windows:?}"
            );
        }
    }
}

/// RULE: a plan of one family is not its namesake in another — at a size two
/// families share, each reports its own family's hardware and price.
#[tokio::test]
async fn a_plan_of_a_family_carries_that_family_s_profile_not_its_namesake_s() {
    let emulator = Emulator::new();
    let bundles = walk(&emulator, json!({"includeInactive": true})).await;

    for want in MEMORY_PLANS {
        let case = want.bundle_id();
        let general_purpose_id = want.general_purpose_bundle_id();
        let memory = plan_of(&bundles, &case)
            .unwrap_or_else(|| panic!("case {case}: expected the memory-optimized plan"));
        let general_purpose = plan_of(&bundles, &general_purpose_id).unwrap_or_else(|| {
            panic!("case {case}: expected the general-purpose plan {general_purpose_id}")
        });

        // The two are different plans with different ids, and the memory-optimized
        // one carries twice the RAM at the same compute and storage.
        assert_ne!(
            case, general_purpose_id,
            "case {case}: the two families' plans of a size are different bundles"
        );
        let general_purpose_ram = general_purpose["ramSizeInGb"].as_f64().unwrap_or_default();
        assert!(
            is_gb(memory["ramSizeInGb"].as_f64(), general_purpose_ram * 2.0),
            "case {case}: expected twice the {general_purpose_id} plan's {general_purpose_ram} GB, \
             got {:?}",
            memory["ramSizeInGb"]
        );
        for member in [
            "cpuCount",
            "diskSizeInGb",
            "transferPerMonthInGb",
            "power",
            "instanceType",
            "name",
        ] {
            assert_eq!(
                memory[member], general_purpose[member],
                "case {case}: the two families share the size's {member}, got {memory:?} against \
                 {general_purpose:?}"
            );
        }

        // And the plan costs more than its general-purpose namesake: the RAM it
        // adds is what the family charges for, so the two columns cannot be the
        // same price.
        let general_purpose_price = general_purpose["price"].as_f64().unwrap_or_default();
        let memory_price = memory["price"].as_f64().unwrap_or_default();
        assert!(
            memory_price > general_purpose_price,
            "case {case}: the plan carries more RAM than {general_purpose_id}, so it costs more \
             than {general_purpose_price}, got {memory_price}"
        );
    }
}

/// RULE: a family is reported in the columns the plan table prices it in and in no
/// other — the memory-optimized family is sold with a public IPv4 address on both
/// platforms, so each of its sizes is reported once on Linux/Unix and once on
/// Windows, and no IPv6-only row of it is published.
#[tokio::test]
async fn the_family_is_reported_in_every_column_the_plan_table_prices_it_in() {
    let emulator = Emulator::new();
    let bundles = walk(&emulator, json!({"includeInactive": true})).await;

    let family_ids: Vec<String> = bundles
        .iter()
        .filter_map(|bundle| bundle["bundleId"].as_str())
        .filter(|id| id.starts_with(&format!("{MEMORY_PREFIX}_")))
        .map(str::to_string)
        .collect();

    // The row set is exactly the published sizes in the published columns, in the
    // catalog's own order: every size of the Linux/Unix column first, then every
    // size of the Windows column.
    let want: Vec<String> = MEMORY_PLANS
        .iter()
        .map(MemoryPlan::bundle_id)
        .chain(MEMORY_PLANS.iter().map(MemoryPlan::windows_bundle_id))
        .collect();
    assert_eq!(
        family_ids, want,
        "case the whole catalog: expected one row per published size per published column, in the \
         catalog's own order, got {family_ids:?}"
    );

    for id in &family_ids {
        // The addressing column this family is not sold in publishes no row of it:
        // a plan priced like a column that is sold would announce one the service
        // does not sell.
        assert!(
            !id.contains("_ipv6_"),
            "case {id}: the plan table prices this family in no IPv6-only column, so no such plan \
             may be reported"
        );
        let reported = plan_of(&bundles, id).unwrap_or_else(|| panic!("case {id}: just reported"));
        assert_eq!(
            reported["publicIpv4AddressCount"].as_i64(),
            Some(1),
            "case {id}: a plan of this family includes the one public IPv4 address, got {reported:?}"
        );
    }
}

/// RULE: a plan the catalog reports can be created from, and the instance then
/// reports that plan's own hardware — so every size and column of the family
/// resolves for a create and not only in the listing.
#[tokio::test]
async fn an_instance_created_on_a_plan_of_the_family_reports_that_plan_s_hardware() {
    let emulator = Emulator::new();
    let bundles = walk(&emulator, json!({})).await;

    // Rows: a size the recorded answer prices in full, a larger size above it, and
    // the Windows column of a size — each paired with a blueprint of the platform
    // its column is sold on, the pairing `Bundle$supportedPlatforms` documents
    // ("You can only launch a WINDOWS bundle on a blueprint that supports the
    // WINDOWS platform. LINUX_UNIX blueprints require a LINUX_UNIX bundle").
    let rows = [
        ("large", LINUX_UNIX, "amazon_linux_2023"),
        ("4xlarge", LINUX_UNIX, "ubuntu_22_04"),
        ("8xlarge", WINDOWS, "windows_server_2022"),
    ];

    for (index, (size, platform, blueprint_id)) in rows.iter().enumerate() {
        let want = MEMORY_PLANS
            .iter()
            .find(|plan| plan.size == *size)
            .unwrap_or_else(|| panic!("case {size}: the family publishes this size"));
        let bundle_id = if *platform == WINDOWS {
            want.windows_bundle_id()
        } else {
            want.bundle_id()
        };
        let case = bundle_id.clone();
        let reported = plan_of(&bundles, &bundle_id)
            .unwrap_or_else(|| panic!("case {case}: expected the catalog to report it"));

        let name = format!("memory-plan-reader-{index}");
        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": blueprint_id,
                    "bundleId": bundle_id,
                }),
            )
            .await;
        let instance = emulator
            .ok("GetInstance", json!({"instanceName": name}))
            .await["instance"]
            .clone();

        assert_eq!(
            instance["bundleId"].as_str(),
            Some(bundle_id.as_str()),
            "case {case}: the instance must report the plan it was created on, got {instance:?}"
        );
        assert_eq!(
            instance["hardware"]["cpuCount"], reported["cpuCount"],
            "case {case}: expected the plan's vCPU count, got {instance:?}"
        );
        assert!(
            is_gb(
                instance["hardware"]["ramSizeInGb"].as_f64(),
                want.ram_size_in_gb
            ),
            "case {case}: expected the plan's {} GB of RAM, got {instance:?}",
            want.ram_size_in_gb
        );
        assert_eq!(
            instance["hardware"]["disks"][0]["sizeInGb"], reported["diskSizeInGb"],
            "case {case}: expected the plan's SSD as the system disk, got {instance:?}"
        );
        assert_eq!(
            instance["networking"]["monthlyTransfer"]["gbPerMonthAllocated"],
            reported["transferPerMonthInGb"],
            "case {case}: expected the plan's monthly transfer, got {instance:?}"
        );
    }
}

/// RULE: the "newer-generation equivalent" of a plan is a plan of the SAME family
/// and the SAME column — `auto` on an instance running a memory-optimized plan
/// leaves it on that family, never on the same-named general-purpose plan, whose
/// hardware is not the one the instance was sized for.
#[tokio::test]
async fn the_generation_equivalent_of_a_plan_stays_in_its_own_family() {
    let emulator = Emulator::new();

    // Rows: a Linux/Unix plan of the family and a Windows one, so the equivalent is
    // pinned for each column the family is sold in.
    let rows = [
        ("memory-plan-auto-linux", "large", LINUX_UNIX, "amazon_linux_2023"),
        ("memory-plan-auto-windows", "large", WINDOWS, "windows_server_2022"),
    ];

    for (name, size, platform, blueprint_id) in rows {
        let want = MEMORY_PLANS
            .iter()
            .find(|plan| plan.size == size)
            .unwrap_or_else(|| panic!("case {size}: the family publishes this size"));
        let bundle_id = if platform == WINDOWS {
            want.windows_bundle_id()
        } else {
            want.bundle_id()
        };
        let case = bundle_id.clone();

        emulator
            .ok(
                "CreateInstances",
                json!({
                    "instanceNames": [name],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": blueprint_id,
                    "bundleId": bundle_id,
                }),
            )
            .await;
        wait_for_state(&emulator, name, "running").await;
        emulator
            .ok("StopInstance", json!({"instanceName": name}))
            .await;
        wait_for_state(&emulator, name, "stopped").await;

        emulator
            .ok(
                "StartInstance",
                json!({"instanceName": name, "attributeUpdates": {"bundleId": "auto"}}),
            )
            .await;

        let instance = emulator
            .ok("GetInstance", json!({"instanceName": name}))
            .await["instance"]
            .clone();
        assert_eq!(
            instance["bundleId"].as_str(),
            Some(bundle_id.as_str()),
            "case auto on {case}: expected the equivalent plan of its own family and column, got \
             {instance:?}"
        );
        assert!(
            is_gb(
                instance["hardware"]["ramSizeInGb"].as_f64(),
                want.ram_size_in_gb
            ),
            "case auto on {case}: expected the family's {} GB of RAM, got {instance:?}",
            want.ram_size_in_gb
        );
    }
}
