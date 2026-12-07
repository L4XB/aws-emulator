// SPDX-License-Identifier: CC0-1.0

//! WHETHER A LAUNCH-TEMPLATE CREATE RESOLVES THE RESOURCES ITS LAUNCH PARAMETERS NAME.
//!
//! The rule under test: **`CreateLaunchTemplate` writes the set of launch parameters a client
//! gave it — "a launch template contains the parameters to launch an instance"
//! (`CreateLaunchTemplate`), and the operation binds NO error — so a parameter that merely
//! REFERENCES another resource (an image, a key pair, a security group, a placement group, a
//! subnet, a snapshot, a Capacity Reservation), or a member only a launch requires, is stored
//! as sent rather than resolved: the create answers 200 with the template on
//! `defaultVersionNumber` and `latestVersionNumber` 1, under the name the request sent, and an
//! objection to the parameters is reported on the advisory `warning` member
//! (`CreateLaunchTemplateResult$Warning`) instead of refusing the call. The resolution belongs
//! to the launch that tries to use the template.**
//!
//! A create that resolved those references would make the SAME request succeed or fail by
//! unrelated history — a template built before its AMI exists, or while an image build is
//! still running, is the normal order a client does this in — and would take every later step
//! of the workflow with it, since without an id there is no version to add, no template to
//! attach and nothing to read back.
//!
//! The rows differ along exactly what the rule generalises over: WHICH launch parameter holds
//! the reference, and whether the reference is an ID or a NAME — the top-level `ImageId`,
//! `KeyName`, `SecurityGroupIds` and `SecurityGroups`, `Placement`'s group name, a network
//! interface's own `SubnetId`, a block device mapping's snapshot and a Capacity Reservation
//! target — beside the one row whose objection is not a reference at all but a member
//! (`DeviceIndex`) that "you must specify" per interface when an instance is LAUNCHED. Every
//! row that names a reference first asks the reader that OWNS that resource whether the
//! account holds it, so the table is read against this emulator's own state rather than
//! against an assumption about it.
//!
//! What this adds to `super::launch_template_warning_keeps_the_workflow_going` (which pins the
//! served write over the forms an INSTANCE TYPE can miss the published catalog by) is the other
//! half of the same rule: the parameters that name resources, which a create does not resolve
//! at all.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{child, child_text, document, is_long_id, reported_operator};

/// The Region every call of this suite is signed for. A launch template carries no Region
/// member, so the Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// A `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One `LaunchTemplateData.<member>` parameter.
fn d(member: &str, value: &str) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One row: the case, the name the template is created under, the launch parameters the create
/// sends, the value its one version has to keep, and the reader that proves the account holds
/// nothing under the reference the row names.
struct Row {
    case: &'static str,
    name: &'static str,
    data: Vec<(String, String)>,
    kept: &'static str,
    absence: Option<(&'static str, Vec<(String, String)>)>,
}

/// Every reference below is of the FORM Amazon EC2 issues for that resource, so a refusal of it
/// is "the account holds no such resource" rather than "this is not an id at all" — each is the
/// value the matching row names.
const ABSENT_IMAGE: &str = "ami-0123456789abcdef0";
const ABSENT_KEY_PAIR: &str = "a-key-pair-nothing-created";
const ABSENT_GROUP_ID: &str = "sg-0123456789abcdef0";
const ABSENT_GROUP_NAME: &str = "a-group-nothing-created";
const ABSENT_PLACEMENT_GROUP: &str = "a-placement-group-nothing-created";
const ABSENT_SUBNET: &str = "subnet-0123456789abcdef0";
const ABSENT_SNAPSHOT: &str = "snap-0123456789abcdef0";
const ABSENT_CAPACITY_RESERVATION: &str = "cr-0123456789abcdef0";

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an AMI id the account holds no image for, the template built before its image",
            name: "probe.absent-image",
            data: vec![d("ImageId", ABSENT_IMAGE)],
            kept: ABSENT_IMAGE,
            absence: Some(("DescribeImages", vec![p("ImageId.1", ABSENT_IMAGE)])),
        },
        Row {
            case: "a key pair name the account holds no key pair for",
            name: "probe.absent-key-pair",
            data: vec![d("ImageId", ABSENT_IMAGE), d("KeyName", ABSENT_KEY_PAIR)],
            kept: ABSENT_KEY_PAIR,
            absence: Some(("DescribeKeyPairs", vec![p("KeyName.1", ABSENT_KEY_PAIR)])),
        },
        Row {
            case: "a security group ID the account holds no group for",
            name: "probe.absent-group-id",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("SecurityGroupId.1", ABSENT_GROUP_ID),
            ],
            kept: ABSENT_GROUP_ID,
            absence: Some((
                "DescribeSecurityGroups",
                vec![p("GroupId.1", ABSENT_GROUP_ID)],
            )),
        },
        Row {
            // The same reference spelled as a NAME: "the names of the security groups"
            // (`RequestLaunchTemplateData$SecurityGroups`).
            case: "a security group NAME the account holds no group for",
            name: "probe.absent-group-name",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("SecurityGroup.1", ABSENT_GROUP_NAME),
            ],
            kept: ABSENT_GROUP_NAME,
            absence: Some((
                "DescribeSecurityGroups",
                vec![p("GroupName.1", ABSENT_GROUP_NAME)],
            )),
        },
        Row {
            // "The name of the placement group for the instance"
            // (`LaunchTemplatePlacementRequest$GroupName`).
            case: "a placement group the account holds none of",
            name: "probe.absent-placement-group",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("Placement.GroupName", ABSENT_PLACEMENT_GROUP),
            ],
            kept: ABSENT_PLACEMENT_GROUP,
            absence: Some((
                "DescribePlacementGroups",
                vec![p("GroupName.1", ABSENT_PLACEMENT_GROUP)],
            )),
        },
        Row {
            // A reference held one level down, inside a network interface: "the ID of the
            // subnet for the network interface"
            // (`LaunchTemplateInstanceNetworkInterfaceSpecificationRequest$SubnetId`).
            case: "a network interface naming a subnet the account holds none of",
            name: "probe.absent-subnet",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("NetworkInterface.1.DeviceIndex", "0"),
                d("NetworkInterface.1.SubnetId", ABSENT_SUBNET),
            ],
            kept: ABSENT_SUBNET,
            absence: Some(("DescribeSubnets", vec![p("SubnetId.1", ABSENT_SUBNET)])),
        },
        Row {
            // "The ID of the snapshot" (`LaunchTemplateEbsBlockDeviceRequest$SnapshotId`).
            case: "a block device mapping restoring a snapshot the account holds none of",
            name: "probe.absent-snapshot",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("BlockDeviceMapping.1.DeviceName", "/dev/sdb"),
                d("BlockDeviceMapping.1.Ebs.SnapshotId", ABSENT_SNAPSHOT),
            ],
            kept: ABSENT_SNAPSHOT,
            absence: Some(("DescribeSnapshots", vec![p("SnapshotId.1", ABSENT_SNAPSHOT)])),
        },
        Row {
            // "The ID of the Capacity Reservation in which to run the instance"
            // (`CapacityReservationTarget$CapacityReservationId`).
            case: "a Capacity Reservation target the account holds no reservation for",
            name: "probe.absent-capacity-reservation",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d(
                    "CapacityReservationSpecification.CapacityReservationTarget.\
                     CapacityReservationId",
                    ABSENT_CAPACITY_RESERVATION,
                ),
            ],
            kept: ABSENT_CAPACITY_RESERVATION,
            absence: Some((
                "DescribeCapacityReservations",
                vec![p("CapacityReservationId.1", ABSENT_CAPACITY_RESERVATION)],
            )),
        },
        Row {
            // Not a reference but a LAUNCH-time member: "each network interface is of type
            // interface, you must specify a device index. If you create a launch template that
            // includes secondary network interfaces but not a primary network interface, then
            // you must add a primary network interface as a launch parameter when you launch an
            // instance from the template"
            // (`LaunchTemplateInstanceNetworkInterfaceSpecificationRequest$DeviceIndex`) — so
            // the requirement is the launch's, and the member is not `@required` on the create.
            case: "a network interface carrying no device index at all",
            name: "probe.no-device-index",
            data: vec![
                d("ImageId", ABSENT_IMAGE),
                d("NetworkInterface.1.AssociatePublicIpAddress", "true"),
            ],
            kept: "true",
            absence: None,
        },
    ]
}

/// One call that has to be SERVED, as the body it answered.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a launch template stores the parameters it was given, so {action} \
         answers 200, got {status} with body {body}"
    );
    body
}

/// The template a reader reports, as the members a later step resolves it by:
/// `(launchTemplateId, launchTemplateName, defaultVersionNumber, latestVersionNumber)`.
fn identity(case: &str, body: &str) -> (String, String, String, String) {
    let text = |name: &str| {
        element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
    };
    (
        text("launchTemplateId"),
        text("launchTemplateName"),
        text("defaultVersionNumber"),
        text("latestVersionNumber"),
    )
}

/// Whether the launch parameters a version reports hold `value` as the text of one of their
/// members — the parameter kept as sent, wherever in the tree the member sits.
fn version_keeps(case: &str, body: &str, value: &str) -> bool {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "launchTemplateData")
        .any(|data| {
            data.descendants()
                .any(|node| node.is_element() && node.text() == Some(value))
        })
}

/// RULE: the create of a template whose launch parameters name resources the account does not
/// hold is served, the template it minted is complete and on version 1, every later step that
/// resolves it is served, and the parameters are kept exactly as sent.
#[tokio::test]
async fn a_create_stores_the_references_its_parameters_name_without_resolving_them() {
    for row in rows() {
        let case = row.case;
        // A fresh emulator per row, so the one template each row reads back is its own create's
        // and nothing the account holds was created by a row before it.
        let (router, _engine) = super::ec2_query::emulator();

        // The row is read against this emulator's own state first: the reader that OWNS the
        // resource refuses the reference, so the create below really is storing a reference
        // that resolves to nothing.
        if let Some((reader, params)) = &row.absence {
            let (status, body) = call(&router, REGION, reader, params).await;
            let code = super::ec2_query::error_code(&body);
            assert_eq!(
                (status, code.is_empty()),
                (400, false),
                "case {case:?}: expected {reader} to refuse the reference the row names, so the \
                 account holds nothing under it, got {status} with body {body}"
            );
        }

        let mut create = vec![p("LaunchTemplateName", row.name)];
        create.extend(row.data.clone());
        let created = served(&router, case, "CreateLaunchTemplate", &create).await;

        let created_identity = identity(case, &created);
        assert!(
            is_long_id("lt", &created_identity.0),
            "case {case:?}: expected an EC2 launch-template id, got {:?} in {created}",
            created_identity.0
        );
        assert_eq!(
            (
                created_identity.1.as_str(),
                created_identity.2.as_str(),
                created_identity.3.as_str(),
            ),
            (row.name, "1", "1"),
            "case {case:?}: expected the name the request sent and the one version the create \
             minted, got {created_identity:?} in {created}"
        );
        // "The principal that created the launch template" (`LaunchTemplate$CreatedBy`), read
        // from the one place that answers it rather than spelled out here.
        let created_by = element(&created, "createdBy");
        assert_eq!(
            created_by.as_deref(),
            Some(::service_common::caller_principal::ambient_user_arn().as_str()),
            "case {case:?}: expected the calling principal in createdBy, got {created_by:?} in \
             {created}"
        );
        // Nothing asked for a managing service provider, so the operator answers that no
        // provider manages this template rather than saying nothing about it.
        let operator = reported_operator(case, &created);
        assert_eq!(
            operator,
            (Some("false".to_string()), None),
            "case {case:?}: expected the operator of an unmanaged template to answer \
             (managed, principal) (Some(\"false\"), None), got {operator:?} in {created}"
        );

        // THE LATER STEPS, every one of which a refusal at the create would have taken down:
        // the template resolves by the name the client asked for and by the id it was given.
        let by_name = served(
            &router,
            case,
            "DescribeLaunchTemplates",
            &[p("LaunchTemplateName.1", row.name)],
        )
        .await;
        assert_eq!(
            identity(case, &by_name),
            created_identity,
            "case {case:?}: expected the reader to report the template the create made, got \
             {by_name}"
        );
        let by_id = served(
            &router,
            case,
            "DescribeLaunchTemplates",
            &[p("LaunchTemplateId.1", &created_identity.0)],
        )
        .await;
        assert_eq!(
            identity(case, &by_id),
            created_identity,
            "case {case:?}: expected the same template by id, got {by_id}"
        );

        // Its one version, whose launch parameters are the ones the request carried: the
        // reference is stored as sent, never resolved away or dropped.
        let versions = served(
            &router,
            case,
            "DescribeLaunchTemplateVersions",
            &[p("LaunchTemplateId", &created_identity.0)],
        )
        .await;
        let parsed = document(case, &versions);
        let numbers: Vec<String> = parsed
            .descendants()
            .filter(|node| node.is_element() && child(*node, "versionNumber").is_some())
            .map(|node| child_text(node, "versionNumber").unwrap_or_default())
            .collect();
        assert_eq!(
            numbers,
            vec!["1".to_string()],
            "case {case:?}: expected the one version the create minted, got {numbers:?} in \
             {versions}"
        );
        assert!(
            version_keeps(case, &versions, row.kept),
            "case {case:?}: expected the stored version to keep {:?} as sent, got {versions}",
            row.kept
        );

        // The teardown a workflow makes: the delete resolves the template by name and reports
        // the template it removed.
        let deleted = served(
            &router,
            case,
            "DeleteLaunchTemplate",
            &[p("LaunchTemplateName", row.name)],
        )
        .await;
        assert_eq!(
            identity(case, &deleted),
            created_identity,
            "case {case:?}: expected the delete to report the template it removed, got {deleted}"
        );
    }
}

/// RULE, over the WRITE that adds to a template rather than minting one: a new version of the
/// same parameters is served too, so a client that creates a template up front and corrects it
/// later is never blocked by a reference that resolves to nothing at the time of the write.
#[tokio::test]
async fn a_new_version_of_such_a_template_is_served_as_well() {
    let case = "a second version naming the same unresolvable references";
    let (router, _engine) = super::ec2_query::emulator();
    let name = "probe.version-two";

    let created = served(
        &router,
        case,
        "CreateLaunchTemplate",
        &[p("LaunchTemplateName", name), d("ImageId", ABSENT_IMAGE)],
    )
    .await;
    let launch_template_id = identity(case, &created).0;

    let added = served(
        &router,
        case,
        "CreateLaunchTemplateVersion",
        &[
            p("LaunchTemplateName", name),
            d("ImageId", ABSENT_IMAGE),
            d("KeyName", ABSENT_KEY_PAIR),
            d("SecurityGroupId.1", ABSENT_GROUP_ID),
        ],
    )
    .await;
    assert_eq!(
        element(&added, "versionNumber").as_deref(),
        Some("2"),
        "case {case:?}: expected the write to mint version 2, got {added}"
    );

    // Both versions are readable, and each keeps the parameters its own write carried.
    let versions = served(
        &router,
        case,
        "DescribeLaunchTemplateVersions",
        &[p("LaunchTemplateId", &launch_template_id)],
    )
    .await;
    for kept in [ABSENT_IMAGE, ABSENT_KEY_PAIR, ABSENT_GROUP_ID] {
        assert!(
            version_keeps(case, &versions, kept),
            "case {case:?}: expected the stored versions to keep {kept:?} as sent, got {versions}"
        );
    }
}
