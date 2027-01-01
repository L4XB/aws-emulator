// SPDX-License-Identifier: CC0-1.0

//! The ENA queue DEFAULT a network card publishes for one interface, and the card's queue POOL as
//! a STRICT ceiling on a launch — driven over the wire the service speaks (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness).
//!
//! THE RULES under test:
//!
//! 1. "The default number of the ENA queues for each interface"
//!    (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`) is a published fact of the ADAPTER of
//!    the host the instance type sits on, reported for every type at every width: on the x86 hosts
//!    whose published rows step that count with the width of the size it climbs — a queue per vCPU
//!    while the size has fewer vCPUs than the adapter hands out queues, then the adapter's shared
//!    count, then the wider count from the width where the published ladder steps it — while a host
//!    whose published rows name one count at every width reports that count however wide the size
//!    is. So a type the catalog holds no published row for is answered off the ladder of its OWN
//!    host: at one width, a family with no row and the sibling family whose row IS published on
//!    that host report the same count, and a host of the same generation whose rows do not step it
//!    reports its own.
//! 2. "The maximum number of the ENA queues" (`NetworkCardInfo$MaximumEnaQueueCount`) is the POOL
//!    one network card hands its interfaces out of, and a launch is held to it STRICTLY: the
//!    interfaces a launch places on one card may ask for exactly that many queues together, and a
//!    single queue more is refused — HTTP 400 `InvalidParameterValue`, naming the card and that
//!    total — with no instance created.
//!
//! The rows of rule 1's table differ along the width of the size (the thing the ladder
//! generalises over) and along whether the type's row is published or derived; rule 2's differ
//! along every figure it names — the pool, the count one interface may be given and so how many
//! interfaces the pool is handed to. Each figure a case is held to is read back off
//! `DescribeInstanceTypes`, the operation that publishes it. Nothing here waits on a clock.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    self, call, described_instance_type, element, elements, error_code, error_message,
    instance_type_member_number, launch_interface,
};
use super::wire::{Param, param};

/// The Region every call here is signed for: the emulator's own default Region, whose default VPC
/// and subnets a fresh account already holds. The hardware a type publishes is the same in every
/// Region, so one Region covers both rules.
const REGION: &str = "us-east-1";

/// The AMI every launch below runs from; which image an instance ran from has no bearing on the
/// queues its interfaces are given.
const AMI: &str = "ami-0123456789abcdef0";

/// EC2's code for a value a parameter cannot hold.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The network card every launch below places its interfaces on: "the default is network card
/// index 0" (`InstanceNetworkInterfaceSpecification$NetworkCardIndex`).
const CARD: i64 = 0;

/// One row of rule 1's table: the queues one interface of `instance_type` is given by default, at
/// the width its vCPUs name.
struct DefaultRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// The family on the SAME host whose published row covers this width, where there is one: the
    /// catalog holds a row for that family and NONE for `instance_type`, so the two counts are a
    /// published one and a derived one, and a derived row that drifted from the published ladder
    /// fails here rather than only where a client reads it.
    published_sibling: Option<&'static str>,
    /// `VCpuInfo$DefaultVCpus`, the width the row is about — asserted, so a row can never be read
    /// off a size other than the one it names.
    vcpus: i64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    default_queues: i64,
}

/// RULE 1: the ENA queue default one interface is given is the published ladder of the type's own
/// host, at every width of it.
///
/// The counts are the ones the published rows of these hosts carry (the EC2 User Guide's
/// "Instance types" tables, which is what
/// `NetworkCardInfo$DefaultEnaQueueCountPerInterface` reports): on the Intel Xeon 6 host a size
/// narrower than the adapter's shared count is given a queue per vCPU, the sizes from there to a
/// quarter of the host are given that shared count, and the wider sizes are given the stepped
/// count — while the AWS Graviton host of the same generation names one count at every width.
#[tokio::test]
async fn the_per_interface_ena_queue_default_is_the_ladder_of_the_types_own_host() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [DefaultRow; 9] = [
        DefaultRow {
            case: "a queue per vCPU at the narrowest width of the host",
            instance_type: "m8idn.large",
            published_sibling: Some("m8id.large"),
            vcpus: 2,
            default_queues: 2,
        },
        DefaultRow {
            case: "a queue per vCPU one width up",
            instance_type: "m8idn.xlarge",
            published_sibling: Some("m8id.xlarge"),
            vcpus: 4,
            default_queues: 4,
        },
        DefaultRow {
            case: "the width where a queue per vCPU IS the adapter's shared count",
            instance_type: "m8idn.2xlarge",
            published_sibling: Some("m8id.2xlarge"),
            vcpus: 8,
            default_queues: 8,
        },
        DefaultRow {
            case: "a width above it, held to the adapter's shared count",
            instance_type: "m8idn.4xlarge",
            published_sibling: Some("m8id.4xlarge"),
            vcpus: 16,
            default_queues: 8,
        },
        DefaultRow {
            case: "the widest size given that shared count",
            instance_type: "m8idn.8xlarge",
            published_sibling: Some("m8id.8xlarge"),
            vcpus: 32,
            default_queues: 8,
        },
        DefaultRow {
            case: "the width where the published ladder steps the count up",
            instance_type: "m8idn.12xlarge",
            published_sibling: Some("m8id.12xlarge"),
            vcpus: 48,
            default_queues: 16,
        },
        DefaultRow {
            case: "a wider size of the same step",
            instance_type: "m8idn.16xlarge",
            published_sibling: Some("m8id.16xlarge"),
            vcpus: 64,
            default_queues: 16,
        },
        DefaultRow {
            case: "the widest size of that step",
            instance_type: "m8idn.24xlarge",
            published_sibling: Some("m8id.24xlarge"),
            vcpus: 96,
            default_queues: 16,
        },
        DefaultRow {
            case: "the same width on a host whose published rows do not step the count",
            instance_type: "m8g.12xlarge",
            published_sibling: None,
            vcpus: 48,
            default_queues: 8,
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let vcpus = instance_type_member_number(case, &body, &["vCpuInfo", "defaultVCpus"]) as i64;
        assert_eq!(
            vcpus, row.vcpus,
            "case {case:?}: expected {} to report {} vCPUs, got {vcpus}",
            row.instance_type, row.vcpus
        );
        let reported = card_figure(case, &body, "defaultEnaQueueCountPerInterface");
        assert_eq!(
            reported, row.default_queues,
            "case {case:?}: expected {} to publish defaultEnaQueueCountPerInterface {}, got \
             {reported}",
            row.instance_type, row.default_queues
        );
        let Some(sibling) = row.published_sibling else {
            continue;
        };
        let published = described_instance_type(case, &router, REGION, sibling).await;
        let published = card_figure(case, &published, "defaultEnaQueueCountPerInterface");
        assert_eq!(
            reported, published,
            "case {case:?}: {} publishes defaultEnaQueueCountPerInterface {reported} where its \
             published sibling {sibling} at the same width publishes {published}",
            row.instance_type
        );
    }
}

/// The member `member` of the network card [`CARD`] of the reported instance type, read through
/// the harness's own member reader ([`instance_type_member_number`]) so this suite holds no
/// second reading of a reported structure.
///
/// `networkCards` lists one `<item>` per card and that reader answers the FIRST of them, so the
/// card's own index is asserted: a type whose host carried several cards could never be read off
/// a card other than the one the rules here are about.
fn card_figure(case: &str, body: &str, member: &str) -> i64 {
    let read = |member: &str| -> i64 {
        instance_type_member_number(case, body, &["networkInfo", "networkCards", "item", member])
            as i64
    };
    let index = read("networkCardIndex");
    assert_eq!(
        index, CARD,
        "case {case:?}: expected the first reported network card to be card {CARD}, got {index}"
    );
    read(member)
}

/// RULE 2: the pool a card publishes is a STRICT ceiling on what a launch's interfaces may ask it
/// for — the set that asks for exactly the pool is launched and reports the counts it asked for,
/// and ONE queue more is refused with the card's own total, creating nothing.
///
/// The rows are three types whose published figures differ, so each is held to its own card: the
/// interfaces the pool is handed to at the count one of them may be given, plus — for the refusal —
/// a further interface asking for a single queue, which is the smallest set of queues that can
/// take a card past its pool at all.
#[tokio::test]
async fn a_launch_one_queue_past_the_cards_pool_is_refused_and_creates_nothing() {
    for instance_type in ["m8i.4xlarge", "m8idn.4xlarge", "m8id.12xlarge"] {
        let case = format!("{instance_type}: the card's queue pool as a strict ceiling");
        let (router, _engine) = ec2_query::emulator();
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let pool = card_figure(&case, &body, "maximumEnaQueueCount");
        let per_interface = card_figure(&case, &body, "maximumEnaQueueCountPerInterface");
        let interfaces_on_card = card_figure(&case, &body, "maximumNetworkInterfaces");
        // The interfaces the card's whole pool is handed to at the count one of them may be given,
        // and the one beyond them the refusal is about.
        let fits = pool / per_interface;
        assert_eq!(
            fits * per_interface,
            pool,
            "case {case:?}: the pool {pool} must be the queues of whole interfaces of \
             {per_interface}"
        );
        assert!(
            fits >= 1 && fits < interfaces_on_card,
            "case {case:?}: the {fits} interfaces the pool is handed to must leave room for one \
             more within the {interfaces_on_card} the card holds"
        );
        let subnet = default_subnet(&case, &router).await;
        let past_the_pool = format!(
            "The sum of ENA queue counts for all interfaces on network card {CARD} exceeds the \
             maximum allowed value of {pool}"
        );

        // ONE queue past the pool: the smallest overrun there is, refused for the parameter with
        // the card and its total named.
        let case_past = format!("{case}, one queue past it");
        let fits_interfaces = usize::try_from(fits).expect("a handful of interfaces");
        let mut asked: Vec<i64> = vec![per_interface; fits_interfaces];
        asked.push(1);
        let (status, refused) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_params(instance_type, &subnet, &asked),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case_past:?}: expected a launch asking for {} of the card's {pool} queues to \
             be refused, got {status} with body {refused}",
            pool + 1
        );
        let (code, message) = (error_code(&refused), error_message(&refused));
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER_VALUE, past_the_pool.as_str()),
            "case {case_past:?}: expected ({INVALID_PARAMETER_VALUE}, {past_the_pool:?}), got \
             ({code:?}, {message:?})"
        );
        // Nothing was created: neither the refusal nor the account holds an instance.
        assert!(
            element(&refused, "instanceId").is_none(),
            "case {case_past:?}: the refused launch reported an instance: {refused}"
        );
        let (status, described) = call(&router, REGION, "DescribeInstances", &[]).await;
        assert_eq!(
            status, 200,
            "case {case_past:?}: expected HTTP 200 from DescribeInstances, got {status} with body \
             {described}"
        );
        let held = elements(&described, "instanceId");
        assert!(
            held.is_empty(),
            "case {case_past:?}: the refused launch left {} instance(s) behind: {held:?}",
            held.len()
        );

        // And the same set WITHOUT that interface asks for exactly the pool: served, with the
        // counts it asked for written on the attachments it was given.
        let case_at = format!("{case}, at it");
        let asked: Vec<i64> = vec![per_interface; fits_interfaces];
        let (status, served) = call(
            &router,
            REGION,
            "RunInstances",
            &launch_params(instance_type, &subnet, &asked),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case_at:?}: expected a launch asking for exactly the card's {pool} queues to \
             be served, got {status} with body {served}"
        );
        let written: Vec<i64> = elements(&served, "enaQueueCount")
            .iter()
            .filter_map(|text| text.parse().ok())
            .collect();
        assert_eq!(
            written, asked,
            "case {case_at:?}: expected the reservation's interfaces to carry the queue counts \
             {asked:?}, got {written:?}"
        );
    }
}

/// The launch parameters of one case: an interface per entry of `asked`, each at a device index of
/// its own on the card [`CARD`], in `subnet_id`, asking for that entry's ENA queue count.
fn launch_params(instance_type: &str, subnet_id: &str, asked: &[i64]) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", AMI),
        param("InstanceType", instance_type),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    for (position, queues) in asked.iter().enumerate() {
        let device_index = position.to_string();
        let card = CARD.to_string();
        let queues = queues.to_string();
        params.extend(launch_interface(
            position + 1,
            &[
                ("DeviceIndex", device_index.as_str()),
                ("NetworkCardIndex", card.as_str()),
                ("SubnetId", subnet_id),
                ("EnaQueueCount", queues.as_str()),
            ],
        ));
    }
    params
}

/// The account's first default subnet, over the wire: a fresh account holds one per zone, so a
/// launch that names its own interfaces has a network to place them in.
async fn default_subnet(case: &str, router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeSubnets",
        &ec2_query::filters(&[("default-for-az", &["true"])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeSubnets, got {status} with body {body}"
    );
    element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: a fresh account has a default subnet per zone"))
}
