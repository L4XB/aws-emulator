// SPDX-License-Identifier: CC0-1.0

//! What a stack whose `AWS::EC2::Subnet` Amazon EC2 refused reports on that resource's
//! `CREATE_FAILED` event, end to end over the awsQuery wire.
//!
//! RULE under test: **a resource provider reports a refused call as the exception the SDK
//! CLIENT IT HOLDS raised, so the diagnostic's shape belongs to the provider rather than to
//! the service it called; the provider of this type holds a client that words the BARE
//! comma-separated envelope — `(Service: <name>, Status Code: <status>, Request ID: <id>)`,
//! the called service's name, the status it answered and that call's own id, with no error
//! code, no proxy and no attempt count — whichever call of that type was refused and whatever
//! code the service answered it under.**
//!
//! Why it matters: a client, a runbook and the deploy tooling that prints a rolled-back stack
//! all parse this reason to attribute the failure — which service refused, with what status,
//! under which request id. An envelope of another generation's shape (semicolon-separated,
//! carrying an `Error Code:` segment and a trailing `Proxy:` one) matches none of those
//! parsers, so the failure cannot be attributed at all.
//!
//! The rows differ along what the rule generalises over: WHICH refusal of the type the
//! declaration earns — a block outside the VPC the subnet is created in, a block overlapping a
//! subnet the same stack already created, a VPC that service does not hold, a block that is no
//! CIDR block at all and a zone the Region does not have — and so the error CODE Amazon EC2
//! answered and the `HandlerErrorCode` class each of those codes falls in. The reason's quoted
//! message carries that service's own sentence in every row, which is the half of the reason
//! that is the SERVICE's rather than the provider's.
//!
//! The LAUNCH TEMPLATE's and the VPC's providers are not among the rows: they hold a client of
//! another generation and word the semicolon-separated shape, which
//! `ec2_refused_resource_sdk_diagnostic.rs` pins — and the SECURITY GROUP's counts its SDK's
//! attempts after the same envelope this one ends with, which
//! `security_group_description_deferred_to_ec2.rs` pins.

use crate::harness::{assert_sdk_diagnostic, failed_resource_reason, quoted_and_class, REGION};
use crate::stack_lifecycle::{create_stack, router};

/// The SDK's own name for Amazon EC2, as the exception a provider's client raises states it.
/// Source: `state::provisioning::sdk_diagnostics::SDK_SERVICE_NAMES`.
const EC2_SERVICE: &str = "Ec2";

/// The HTTP status Amazon EC2 answers a refused request with: `ec2Query` carries every
/// client-side refusal at 400.
const REFUSED_STATUS: u16 = 400;

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The logical id of the subnet each row's stack expects to fail.
const REFUSED_SUBNET: &str = "Bad";

/// The `HandlerErrorCode` classes these codes fall in — values of the model's own
/// `HandlerErrorCode` enum (`smithy_query(query="shape", shape="HandlerErrorCode")`).
const INVALID_REQUEST: &str = "InvalidRequest";
const NOT_FOUND: &str = "NotFound";
const RESOURCE_CONFLICT: &str = "ResourceConflict";

/// A VPC id of the form Amazon EC2 mints (`vpc-` plus 17 hexadecimal characters) that no VPC
/// of the account answers to, so a declaration naming it names a VPC that service does not
/// hold.
const ABSENT_VPC_ID: &str = "vpc-0123456789abcdef0";

/// A block outside the one a row's VPC is created with (`10.83.0.0/16`): a subnet has to sit
/// inside the block of the VPC that holds it, so this is a block that service will not place.
const BLOCK_OUTSIDE_THE_VPC: &str = "10.84.4.0/24";

/// A block inside that VPC, which one subnet of a row's stack takes and the next one asks for
/// again.
const TAKEN_BLOCK: &str = "10.83.4.0/24";

/// A value that is no CIDR block at all, which that service refuses on the parameter.
const UNREADABLE_BLOCK: &str = "not-a-cidr-block";

/// A zone name of the form Amazon EC2 reports, in a Region other than the one the stack is
/// created in — so the Region the subnet is created in does not have it.
const ZONE_OF_ANOTHER_REGION: &str = "eu-west-1a";

/// One row: the stack to deploy, and what the refused subnet's reason must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The error code Amazon EC2 answered, which is what decides the reported class.
    code: &'static str,
    /// The `HandlerErrorCode` class that code falls in.
    class: &'static str,
    /// A fragment of the owning service's own sentence the quoted message must carry: the
    /// value the declaration sent, which is what that service names in its wording.
    carrying: &'static str,
}

/// A subnet whose declared block lies outside the block of the VPC it is created in.
const OUTSIDE_THE_VPC_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.83.0.0/16"}},
    "Bad":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.84.4.0/24"}}}}"#;

/// A subnet asking for a block a subnet the same stack created already holds — ordered by
/// `DependsOn`, so the second create is the one that meets the first subnet's block.
const OVERLAPPING_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.83.0.0/16"}},
    "Good":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.83.4.0/24"}},
    "Bad":{"Type":"AWS::EC2::Subnet","DependsOn":"Good","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.83.4.0/24"}}}}"#;

/// A subnet in a VPC Amazon EC2 holds nothing for: the declaration names a resource that is
/// not there.
const ABSENT_VPC_TEMPLATE: &str = r#"{"Resources":{
    "Bad":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":"vpc-0123456789abcdef0","CidrBlock":"10.0.1.0/24"}}}}"#;

/// A subnet whose declared block is no CIDR block at all, which that service refuses on the
/// parameter rather than on the range.
const UNREADABLE_BLOCK_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.83.0.0/16"}},
    "Bad":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"not-a-cidr-block"}}}}"#;

/// A subnet placed in an Availability Zone the Region the stack is created in does not have.
const ABSENT_ZONE_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.83.0.0/16"}},
    "Bad":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.83.4.0/24",
      "AvailabilityZone":"eu-west-1a"}}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "a subnet whose block lies outside the VPC it is created in",
        stack: "ec2-subnet-envelope-outside-vpc",
        template: OUTSIDE_THE_VPC_TEMPLATE,
        code: "InvalidSubnet.Range",
        class: INVALID_REQUEST,
        carrying: BLOCK_OUTSIDE_THE_VPC,
    },
    Row {
        case: "a subnet asking for a block another subnet of the VPC already holds",
        stack: "ec2-subnet-envelope-overlapping",
        template: OVERLAPPING_TEMPLATE,
        code: "InvalidSubnet.Conflict",
        class: RESOURCE_CONFLICT,
        carrying: TAKEN_BLOCK,
    },
    Row {
        case: "a subnet in a VPC the service does not hold",
        stack: "ec2-subnet-envelope-absent-vpc",
        template: ABSENT_VPC_TEMPLATE,
        code: "InvalidVpcID.NotFound",
        class: NOT_FOUND,
        carrying: ABSENT_VPC_ID,
    },
    Row {
        case: "a subnet whose declared block is no CIDR block at all",
        stack: "ec2-subnet-envelope-unreadable-block",
        template: UNREADABLE_BLOCK_TEMPLATE,
        code: "InvalidParameterValue",
        class: INVALID_REQUEST,
        carrying: UNREADABLE_BLOCK,
    },
    Row {
        case: "a subnet in a zone the Region does not have",
        stack: "ec2-subnet-envelope-absent-zone",
        template: ABSENT_ZONE_TEMPLATE,
        code: "InvalidParameterValue",
        class: INVALID_REQUEST,
        carrying: ZONE_OF_ANOTHER_REGION,
    },
];

/// The segments an envelope of ANOTHER generation's shape carries, which this one states none
/// of: the error code the call was refused with, the proxy it was made through and the
/// attempts the SDK made at it.
const FOREIGN_SEGMENTS: [&str; 3] = ["Error Code:", "Proxy:", "SDK Attempt Count:"];

/// Deploy one row's stack and answer the quoted provider message and the reported class of
/// its refused subnet.
async fn refusal_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> (String, String) {
    let (status_code, created) = create_stack(router, row.stack, row.template, &[]).await;
    assert_eq!(
        status_code, 200,
        "case {:?}: CreateStack must answer 200, got {status_code} {created}",
        row.case
    );
    let reason = failed_resource_reason(
        row.case,
        router,
        REGION,
        row.stack,
        REFUSED_SUBNET,
        CREATE_FAILED,
    )
    .await;
    quoted_and_class(row.case, &reason)
}

/// The id of the call the envelope states, read back out of the quoted message.
fn stated_request_id(case: &str, quoted: &str) -> String {
    quoted
        .rsplit_once("Request ID: ")
        .and_then(|(_, rest)| rest.strip_suffix(")"))
        .unwrap_or_else(|| panic!("case {case:?}: expected the id of the call, got {quoted:?}"))
        .to_string()
}

#[tokio::test]
async fn a_refused_subnet_reports_the_bare_relayed_envelope() {
    let mut ids = Vec::new();
    for row in ROWS {
        let router = router();
        let (quoted, class) = refusal_of(&router, row).await;
        assert!(
            quoted.contains(row.carrying),
            "case {:?}: expected the owning service's own sentence carrying {:?}, got {quoted:?}",
            row.case,
            row.carrying
        );
        for segment in FOREIGN_SEGMENTS {
            assert!(
                !quoted.contains(segment),
                "case {:?}: expected no {segment:?} segment in the envelope, got {quoted:?}",
                row.case
            );
        }
        assert_sdk_diagnostic(row.case, &quoted, EC2_SERVICE, REFUSED_STATUS);
        assert_eq!(
            class, row.class,
            "case {:?}: expected the class {:?} of the code {:?}, got {class:?}",
            row.case, row.class, row.code
        );
        ids.push((row.case, stated_request_id(row.case, &quoted)));
    }
    // The id in the envelope identifies the refused CALL, so no two of them are the same id:
    // an id frozen into the wording would identify nothing.
    for (position, (case, id)) in ids.iter().enumerate() {
        assert!(
            !ids[..position].iter().any(|(_, seen)| seen == id),
            "case {case:?}: expected each refused call's own Request ID, got {ids:?}"
        );
    }
}
