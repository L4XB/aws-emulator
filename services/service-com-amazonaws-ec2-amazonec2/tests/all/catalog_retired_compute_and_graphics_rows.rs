// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for facts AWS publishes PER FAMILY and PER TYPE rather
//! than deriving from a type's name: which families its "Previous generation instances" page
//! lists, which sizes of a family are offered Nitro Enclaves, and the per-size column of an
//! accelerated family.
//!
//! The rules under test:
//!
//! 1. `InstanceTypeInfo$CurrentGeneration` ("indicates whether the instance type is current
//!    generation") is read off AWS's published list of the families that are NOT, so every size
//!    of a listed family reports `false` whatever the generation number in its name — and that
//!    listing is a fact of its own: a Dedicated Host still runs a listed family at the sizes
//!    AWS's list of the instance types offered on one names, so `DedicatedHostsSupported` does
//!    not follow from the generation listing.
//! 2. `InstanceTypeInfo$NitroEnclavesSupport` is published per SIZE: an enclave is carved out of
//!    the instance's own vCPUs by the Nitro hypervisor, so a size with too few of them and a bare
//!    metal size with no hypervisor under it report `unsupported`, while every size between them
//!    of a family AWS offers enclaves on reports `supported`.
//! 3. The per-size column of an accelerated family is that family's own published row: how many
//!    interfaces a size takes and how many addresses each of them holds, the core counts the size
//!    can be configured with, whether it carries an Elastic Fabric Adapter (and so which
//!    interface kinds its card lists), whether a Dedicated Host runs it, how many EBS volumes it
//!    holds attached, the network figures its card sustains and reaches, and the boot modes a
//!    bare metal size offers. None of them is a function of the size multiplier in the name: two
//!    steps of one ladder do not stand in the ratio of their sizes, and the widest VIRTUALIZED
//!    size reports less of several of them than the step below it.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness. The rows of each table differ along what its rule generalises over: the family and
//! its processor (AMD, Graviton2, Graviton3, Intel, NVIDIA-accelerated), the place of a size on
//! its ladder (the narrowest, a middle step, the widest virtualized one, the bare metal one),
//! and whether the family is listed as previous generation at all. Each table carries types the
//! issue behind this suite did not name beside the ones it did.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for: the published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first (and, for every type here, only) network card.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// Rule 1: every size of a family AWS's "Previous generation instances" page lists reports
/// `currentGeneration` false, and a family it does not list reports true — while whether a
/// Dedicated Host runs the type is a separate published fact that a listed family can still
/// report `true` for.
#[tokio::test]
async fn the_published_previous_generation_listing_decides_current_generation() {
    let (router, _engine) = ec2_query::emulator();

    // `(case, the type, currentGeneration, dedicatedHostsSupported)`. The sizes span each
    // ladder — the narrowest, a middle step, the widest virtualized one and the bare metal one —
    // and the families span the processors the listing reaches.
    let rows: [(&str, &str, &str, &str); 21] = [
        (
            "the narrowest size of the retired AMD compute family",
            "c5a.large",
            "false",
            // The family is offered on no Dedicated Host at all, which is its own published fact
            // and not a consequence of the generation listing.
            "false",
        ),
        (
            "a middle size of that ladder",
            "c5a.4xlarge",
            "false",
            "false",
        ),
        (
            "the widest size of that ladder",
            "c5a.24xlarge",
            "false",
            "false",
        ),
        (
            "the narrowest size of the next AMD compute generation, also listed",
            "c6a.large",
            "false",
            "true",
        ),
        (
            "a middle size of that ladder",
            "c6a.12xlarge",
            "false",
            "true",
        ),
        (
            "the bare metal size of that ladder",
            "c6a.metal",
            "false",
            "true",
        ),
        (
            "the narrowest size of the Graviton2 compute family",
            "c6g.medium",
            "false",
            "true",
        ),
        (
            "the bare metal size of that family",
            "c6g.metal",
            "false",
            "true",
        ),
        (
            "a size of its sibling with local NVMe devices",
            "c6gd.4xlarge",
            "false",
            "true",
        ),
        (
            "a size of the Ice Lake compute family",
            "c6i.8xlarge",
            "false",
            "true",
        ),
        (
            "the bare metal size of that family",
            "c6i.metal",
            "false",
            "true",
        ),
        (
            "a size of the Graviton3 compute family",
            "c7g.2xlarge",
            "false",
            "true",
        ),
        (
            "a size of its sibling with local NVMe devices",
            "c7gd.8xlarge",
            "false",
            "true",
        ),
        (
            "the network optimized Graviton3 family, which the page does NOT list",
            "c7gn.4xlarge",
            "true",
            "true",
        ),
        (
            "a newer Graviton compute family, which the page does not list either",
            "c8g.8xlarge",
            "true",
            "true",
        ),
        (
            "an accelerated family the page does not list",
            "g4dn.12xlarge",
            "true",
            "true",
        ),
        (
            "the narrowest size of the retired AMD memory optimized family",
            "r6a.large",
            "false",
            "true",
        ),
        (
            "the widest virtualized size of that ladder",
            "r6a.48xlarge",
            "false",
            "true",
        ),
        (
            "the bare metal size of that ladder",
            "r6a.metal",
            "false",
            "true",
        ),
        (
            "the narrow size of the retired training family",
            "trn1.2xlarge",
            "false",
            "true",
        ),
        (
            "the size of it that holds a whole accelerated host",
            "trn1.32xlarge",
            "false",
            "true",
        ),
    ];

    for (case, instance_type, current_generation, dedicated_hosts) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("currentGeneration", current_generation),
            ("dedicatedHostsSupported", dedicated_hosts),
        ] {
            let reported = required_instance_type_member(case, &body, &[member]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {reported:?}"
            );
        }
    }

    // The other half of the same rule: a listed family's HARDWARE facts are its row's own too, so
    // the volumes of a previous generation type can still be encrypted — the generation answer is
    // not read for that either.
    for (case, instance_type) in [
        ("a listed AMD memory optimized size", "r6a.4xlarge"),
        ("a listed training size", "trn1.2xlarge"),
        ("the whole accelerated host of that family", "trn1.32xlarge"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "encryptionSupport"]);
        assert_eq!(
            reported, "supported",
            "case {case:?}: expected {instance_type} to keep its published EBS encryption answer, \
             got {reported:?}"
        );
    }
}

/// Rule 2: Nitro Enclaves are published per size — `unsupported` where there are too few vCPUs
/// to carve an enclave out of and on a bare metal size with no hypervisor to carve it, and
/// `supported` on every size between them of a family AWS offers them on.
#[tokio::test]
async fn nitro_enclaves_are_published_per_size_of_the_family() {
    let (router, _engine) = ec2_query::emulator();

    // `(case, the type, nitroEnclavesSupport)`: every size of the network optimized Graviton3
    // ladder, so the two ends and the whole middle are covered, plus two controls.
    let rows: [(&str, &str, &str); 11] = [
        (
            "the one-vCPU size, with nothing to carve an enclave out of",
            "c7gn.medium",
            "unsupported",
        ),
        ("the step above it", "c7gn.large", "supported"),
        ("the next step", "c7gn.xlarge", "supported"),
        ("a middle size", "c7gn.2xlarge", "supported"),
        (
            "the first size carrying a dedicated network share",
            "c7gn.4xlarge",
            "supported",
        ),
        ("a wider size", "c7gn.8xlarge", "supported"),
        ("a wider size still", "c7gn.12xlarge", "supported"),
        (
            "the widest virtualized size",
            "c7gn.16xlarge",
            "supported",
        ),
        (
            "the bare metal size, with no hypervisor to carve one",
            "c7gn.metal",
            "unsupported",
        ),
        (
            "a burstable size, which the hypervisor does not carve one out of",
            "t4g.2xlarge",
            "unsupported",
        ),
        (
            "a Graviton3 compute size beside it, which is offered one",
            "c7g.2xlarge",
            "supported",
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, &["nitroEnclavesSupport"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to report nitroEnclavesSupport \
             {expected:?}, got {reported:?}"
        );
    }
}

/// One row of the accelerated family's per-size table.
struct GraphicsRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$MaximumNetworkInterfaces`, which each interface holds
    /// `$Ipv4AddressesPerInterface` private addresses on — and, the type supporting IPv6, that
    /// many IPv6 addresses too.
    interfaces: &'static str,
    addresses_per_interface: &'static str,
    /// The core counts `VCpuInfo$ValidCores` publishes for the size.
    valid_cores: &'static [&'static str],
    /// `NetworkInfo$EfaSupported`, which also decides the interface kinds the card lists.
    efa: bool,
    /// `InstanceTypeInfo$DedicatedHostsSupported`.
    dedicated_hosts: &'static str,
    /// What one card sustains and what it reaches, in Gbps.
    baseline_gbps: f64,
    peak_gbps: f64,
}

/// Rule 3: each size of the accelerated family serves the column its OWN published row carries.
#[tokio::test]
async fn an_accelerated_family_serves_its_own_published_row_per_size() {
    let (router, _engine) = ec2_query::emulator();

    /// The counts a size whose cores are enabled two at a time publishes, up to `cores`.
    fn even_counts(cores: usize) -> &'static [&'static str] {
        const ALL: [&str; 24] = [
            "2", "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30",
            "32", "34", "36", "38", "40", "42", "44", "46", "48",
        ];
        &ALL[..cores / 2]
    }

    let rows: [GraphicsRow; 7] = [
        GraphicsRow {
            case: "the narrowest size, with two cores it takes together",
            instance_type: "g4dn.xlarge",
            interfaces: "3",
            addresses_per_interface: "10",
            valid_cores: even_counts(2),
            efa: false,
            dedicated_hosts: "false",
            baseline_gbps: 5.0,
            peak_gbps: 25.0,
        },
        GraphicsRow {
            case: "the step above it, which takes the same interfaces",
            instance_type: "g4dn.2xlarge",
            interfaces: "3",
            addresses_per_interface: "10",
            valid_cores: even_counts(4),
            efa: false,
            dedicated_hosts: "false",
            baseline_gbps: 10.0,
            peak_gbps: 25.0,
        },
        GraphicsRow {
            case: "the widest size that still bursts above its baseline",
            instance_type: "g4dn.4xlarge",
            interfaces: "3",
            addresses_per_interface: "10",
            valid_cores: even_counts(8),
            efa: false,
            dedicated_hosts: "false",
            baseline_gbps: 20.0,
            peak_gbps: 25.0,
        },
        GraphicsRow {
            case: "the first size with a dedicated share, which carries an adapter",
            instance_type: "g4dn.8xlarge",
            interfaces: "4",
            addresses_per_interface: "15",
            valid_cores: even_counts(16),
            efa: true,
            dedicated_hosts: "false",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
        },
        GraphicsRow {
            case: "the size holding a quarter of the host's accelerators",
            instance_type: "g4dn.12xlarge",
            interfaces: "8",
            addresses_per_interface: "30",
            valid_cores: even_counts(24),
            efa: true,
            // A Dedicated Host runs the family at this size, so the wider size below reports
            // LESS of this column than this one does.
            dedicated_hosts: "true",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
        },
        GraphicsRow {
            case: "the widest virtualized size, which carries ONE accelerator",
            instance_type: "g4dn.16xlarge",
            interfaces: "4",
            addresses_per_interface: "15",
            valid_cores: even_counts(32),
            efa: false,
            dedicated_hosts: "false",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
        },
        GraphicsRow {
            case: "the bare metal size, which holds the host entire",
            instance_type: "g4dn.metal",
            interfaces: "15",
            addresses_per_interface: "50",
            // A bare metal size has no hypervisor to disable a core, so every count up to its
            // own is published rather than the even ones alone.
            valid_cores: &[],
            efa: false,
            dedicated_hosts: "true",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
        },
    ];

    for row in rows {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;

        for (path, expected) in [
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.addresses_per_interface,
            ),
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.addresses_per_interface,
            ),
            (
                vec!["networkInfo", "networkCards", "item", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (vec!["dedicatedHostsSupported"], row.dedicated_hosts),
            (
                vec!["networkInfo", "efaSupported"],
                if row.efa { "true" } else { "false" },
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
                 {reported:?}"
            );
        }

        // An Elastic Fabric Adapter is reported as a count AND as the interface kinds the card
        // takes, so the two cannot disagree: a size offered one lists the EFA kinds beside the
        // plain interface, and a size offered none lists the plain interface alone.
        let efa_count = reported_instance_type_member(case, &body, &["networkInfo", "efaInfo", "maximumEfaInterfaces"]);
        assert_eq!(
            efa_count.is_some(),
            row.efa,
            "case {case:?}: expected {instance_type} to report an efaInfo: {}, got {efa_count:?}",
            row.efa
        );
        let kinds = reported_instance_type_list(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        );
        assert_eq!(
            kinds.len() > 1,
            row.efa,
            "case {case:?}: expected {instance_type} to list the adapter's interface kinds \
             beside the plain one: {}, got {kinds:?}",
            row.efa
        );

        // The core counts: the even ones up to the size's own where its cores are enabled two at
        // a time, and every count on the bare metal size, which has no hypervisor to disable one.
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let default = required_instance_type_member(case, &body, &["vCpuInfo", "defaultCores"]);
        if row.valid_cores.is_empty() {
            let cores: usize = default.parse().unwrap_or_default();
            assert_eq!(
                reported.len(),
                cores,
                "case {case:?}: expected the bare metal size {instance_type} to publish every \
                 one of its {cores} core counts, got {reported:?}"
            );
        } else {
            assert_eq!(
                reported, row.valid_cores,
                "case {case:?}: expected {instance_type} to publish validCores {:?}, got \
                 {reported:?}",
                row.valid_cores
            );
        }
        assert!(
            reported.contains(&default),
            "case {case:?}: expected the published counts {reported:?} of {instance_type} to \
             carry its default {default:?}"
        );

        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let actual = instance_type_member_number(case, &body, &card(member));
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {instance_type} to report {member} \
                 {expected}, got {actual}"
            );
        }
    }

    // A bare metal size of this family boots in the legacy BIOS mode alone: UEFI is presented by
    // a hypervisor, which a bare metal instance has none of. Its EBS volumes are the volumes
    // "Instance volume limits" publishes for a bare metal instance, which is MORE than a
    // virtualized size of the family holds: a virtualized size shares one attachment pool with
    // its interfaces and its local devices, while the bare metal size's devices are the host's
    // own hardware.
    let case = "the bare metal size of the accelerated family";
    let body = described_instance_type(case, &router, REGION, "g4dn.metal").await;
    let modes = reported_instance_type_list(case, &body, &["supportedBootModes"]);
    assert_eq!(
        modes,
        vec!["legacy-bios".to_string()],
        "case {case:?}: expected g4dn.metal to publish the legacy BIOS boot mode alone, got \
         {modes:?}"
    );
    let whole_host = instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
    assert!(
        (whole_host - 31.0).abs() < FIGURE_TOLERANCE,
        "case {case:?}: expected g4dn.metal to hold 31 EBS volumes attached, got {whole_host}"
    );
    for instance_type in ["g4dn.xlarge", "g4dn.4xlarge", "g4dn.16xlarge"] {
        let case = format!("the shared attachment pool of {instance_type}");
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let shared =
            instance_type_member_number(&case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert!(
            shared < whole_host,
            "case {case:?}: expected {instance_type} to hold fewer than the {whole_host} EBS \
             volumes the bare metal size does, got {shared}"
        );
    }
}
