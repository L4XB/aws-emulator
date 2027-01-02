// SPDX-License-Identifier: CC0-1.0

//! WHERE THE CONTENTS OF A LAUNCHED EBS VOLUME COME FROM, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=RunInstances`, answered with XML (README.md / OPERATIONS.md "Wire protocol") —
//! through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: "the size of the volume, in GiBs. […] If you specify a snapshot, the
//! default is the snapshot size" (`EbsBlockDevice$VolumeSize`), so every Amazon EBS device a
//! launch would create has to name either a size or the snapshot it is restored from — a device
//! that names NEITHER describes a volume of no size, which Amazon EBS cannot create, and the
//! launch is refused `MissingParameter` for the parameter it left out, with nothing launched.
//!
//! The rule is asked of the devices the launch RESOLVED, not of the entries it spelled, which is
//! what the rows span: a device the mapping ADDS (held to the rule), the AMI's own ROOT device
//! (served, its size and snapshot coming from the image's own mapping), a mapping that names
//! several devices of which one is sizeless, the entries that create no volume at all (an
//! instance store volume and a suppressed device), and both ways an entry can say where its
//! contents come from. Every refusal is checked to have launched nothing, read back through
//! `DescribeInstances` — the account's own report — and the `DryRun` rows show the rule is
//! parameter validation: a probe of an unsizeable launch is refused for that rather than told it
//! would have succeeded, while a probe of a sized one reports the probe.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// An AMI id of the form EC2 issues that this account holds no image for, so every launch runs
/// under the facts of the EBS-backed Linux image this crate publishes — whose own mapping is
/// what makes the root-device rows served.
const AMI: &str = "ami-0123456789abcdef0";

/// The instance type every launch names.
const INSTANCE_TYPE: &str = "t3.micro";

/// A device the AMI does not map, so an entry for it ADDS a volume the launch creates.
const ADDED_DEVICE: &str = "/dev/sdg";

/// A second such device, for the row whose mapping names more than one.
const SECOND_ADDED_DEVICE: &str = "/dev/sdh";

/// The device the EBS-backed Linux image this crate publishes holds its ROOT volume at, read off
/// the service's own constant rather than written out here — an entry for it OVERRIDES the
/// image's own mapping rather than adding a volume.
fn root_device() -> &'static str {
    ec2::state::LINUX_ROOT_DEVICE_NAME
}

/// The code EC2 refuses a request for the parameter it left out with, and the whole sentence it
/// carries — written out here rather than imported from the service crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const MISSING_PARAMETER: &str = "MissingParameter";
const SIZE_OR_SNAPSHOT_SENTENCE: &str = "The request must contain the parameter size or snapshotId";

/// One `RunInstances` call carrying `extra` beside the image, the type and a count of one.
async fn launch(router: &MultiServiceRouter, extra: &[Param]) -> (u16, String) {
    let mut params = vec![
        param("ImageId", AMI),
        param("InstanceType", INSTANCE_TYPE),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend(extra.iter().cloned());
    call(router, REGION, "RunInstances", &params).await
}

/// The instance ids the account holds, as `DescribeInstances` reports them — what a refused
/// launch must leave exactly as it was.
async fn held_instances(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must succeed, got {status} with body {body}"
    );
    let mut ids = elements(&body, "instanceId");
    ids.sort();
    ids
}

/// The `BlockDeviceMapping.<index>` fields naming `device` with the Amazon EBS members
/// `members` carries.
fn mapping(index: usize, device: &str, members: &[(&str, &str)]) -> Vec<Param> {
    let mut params = vec![param(
        &format!("BlockDeviceMapping.{index}.DeviceName"),
        device,
    )];
    for (member, value) in members {
        params.push(param(
            &format!("BlockDeviceMapping.{index}.Ebs.{member}"),
            value,
        ));
    }
    params
}

/// Rule: an Amazon EBS device a launch ADDS that names neither a size nor a snapshot is refused
/// for the parameter it left out, and nothing is launched.
///
/// The rows differ along what the entry DOES carry beside the missing pair — nothing, the
/// volume type alone, the type with `DeleteOnTermination`, encryption — and along how many
/// devices the mapping names, so no row is the one recorded request.
#[tokio::test]
async fn an_added_device_without_a_size_or_a_snapshot_refuses_the_launch() {
    let (router, _engine) = super::ec2_query::emulator();
    let expected = SIZE_OR_SNAPSHOT_SENTENCE;

    // (the case, the mapping fields the launch carries)
    let rows: Vec<(&str, Vec<Param>)> = vec![
        (
            "an added device carrying only its volume type",
            mapping(1, ADDED_DEVICE, &[("VolumeType", "gp3")]),
        ),
        (
            "an added device carrying its type and its deletion behaviour",
            mapping(
                1,
                ADDED_DEVICE,
                &[("VolumeType", "gp3"), ("DeleteOnTermination", "true")],
            ),
        ),
        (
            "an added device asking only for encryption",
            mapping(1, ADDED_DEVICE, &[("Encrypted", "true")]),
        ),
        (
            "a sized root device beside an unsizeable added one",
            [
                mapping(1, root_device(), &[("VolumeSize", "12")]),
                mapping(2, ADDED_DEVICE, &[("VolumeType", "gp3")]),
            ]
            .concat(),
        ),
        (
            "two added devices, the second of them unsizeable",
            [
                mapping(1, ADDED_DEVICE, &[("VolumeSize", "9")]),
                mapping(2, SECOND_ADDED_DEVICE, &[("VolumeType", "gp2")]),
            ]
            .concat(),
        ),
    ];

    for (case, fields) in &rows {
        let before = held_instances(case, &router).await;
        let (status, body) = launch(&router, fields).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, MISSING_PARAMETER.to_string()),
            "case {case:?}: expected the launch refused {MISSING_PARAMETER}, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the sentence {expected:?}, got {body}"
        );
        assert_eq!(
            held_instances(case, &router).await,
            before,
            "case {case:?}: a refused launch must mint no instance"
        );
    }
}

/// Rule, the other way round: a device that DOES say where its contents come from is served,
/// and so is every entry that creates no Amazon EBS volume at all.
///
/// The rows differ along how the entry says it: a size of its own, a snapshot to restore, both
/// at once, and — for the entries that create nothing — an entry carrying no Amazon EBS member
/// at all, an instance store volume, a suppressed device, and the AMI's OWN root device named
/// with neither, whose size and snapshot come from the image's mapping rather than from the
/// request.
#[tokio::test]
async fn a_device_that_says_where_its_contents_come_from_is_served() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the case, the mapping fields the launch carries)
    let rows: Vec<(&str, Vec<Param>)> = vec![
        (
            "an added device with a size of its own",
            mapping(1, ADDED_DEVICE, &[("VolumeType", "gp3"), ("VolumeSize", "20")]),
        ),
        (
            "an added device restoring a snapshot",
            mapping(
                1,
                ADDED_DEVICE,
                &[("SnapshotId", "snap-0123456789abcdef0")],
            ),
        ),
        (
            "an added device naming both a snapshot and a size",
            mapping(
                1,
                ADDED_DEVICE,
                &[("SnapshotId", "snap-0123456789abcdef0"), ("VolumeSize", "30")],
            ),
        ),
        (
            "the AMI's own root device, named with neither",
            mapping(1, root_device(), &[("DeleteOnTermination", "true")]),
        ),
        (
            "an entry carrying no Amazon EBS member at all, which creates no volume",
            mapping(1, ADDED_DEVICE, &[]),
        ),
        (
            "an instance store volume, which is no volume of the account",
            vec![
                param("BlockDeviceMapping.1.DeviceName", ADDED_DEVICE),
                param("BlockDeviceMapping.1.VirtualName", "ephemeral0"),
            ],
        ),
        (
            "a suppressed device, which creates nothing",
            vec![
                param("BlockDeviceMapping.1.DeviceName", ADDED_DEVICE),
                param("BlockDeviceMapping.1.NoDevice", ""),
            ],
        ),
        ("no block device mapping at all", Vec::new()),
    ];

    for (case, fields) in &rows {
        let (status, body) = launch(&router, fields).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the launch served, got {status} with body {body}"
        );
        assert_eq!(
            elements(&body, "instanceId").len(),
            1,
            "case {case:?}: expected one instance reported, got {body}"
        );
    }
}

/// Rule: the pair is PARAMETER validation, so a `DryRun` of a launch whose mapping names no
/// size and no snapshot is refused for that rather than told it would have succeeded — while a
/// probe of the same mapping, sized, reports the probe and mints nothing.
#[tokio::test]
async fn a_dry_run_of_an_unsizeable_mapping_is_refused_for_the_mapping() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a dry run of an unsizeable mapping";
    let before = held_instances(case, &router).await;

    let mut fields = mapping(1, ADDED_DEVICE, &[("VolumeType", "gp3")]);
    fields.push(param("DryRun", "true"));
    let (status, body) = launch(&router, &fields).await;
    let expected = SIZE_OR_SNAPSHOT_SENTENCE;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (400, MISSING_PARAMETER.to_string(), expected.to_string()),
        "case {case:?}: expected {MISSING_PARAMETER} with {expected:?}, got {status} with body \
         {body}"
    );

    let case = "a dry run of the same mapping, sized";
    let mut fields = mapping(1, ADDED_DEVICE, &[("VolumeType", "gp3"), ("VolumeSize", "16")]);
    fields.push(param("DryRun", "true"));
    let (status, body) = launch(&router, &fields).await;
    assert_eq!(
        (status, error_code(&body)),
        (412, "DryRunOperation".to_string()),
        "case {case:?}: expected the probe reported, got {status} with body {body}"
    );

    assert_eq!(
        held_instances(case, &router).await,
        before,
        "neither probe may mint an instance"
    );
}
