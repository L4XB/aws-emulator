// SPDX-License-Identifier: CC0-1.0

//! WHICH REGION a VPC flow log may publish to, over the wire EC2 speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE: a flow log, the resource it monitors and the destination its records are delivered to
//! are all in ONE Region — the Region the call was signed for — so a `CreateFlowLogs` whose
//! `LogDestination` ARN names another Region names a destination the delivery would have to
//! cross Regions to reach, and is refused: HTTP 400, error code `InvalidParameter`, the
//! destination the request sent and the fixed clause that says cross-Region delivery is not
//! supported. Nothing is stored, so no later `DescribeFlowLogs` reports a flow log for the
//! resource the refused call named. The SAME destination in the signed Region is served.
//!
//! The rows differ along what the rule generalises over: the destination TYPE in force (each
//! type whose ARN states a Region, and the Amazon S3 ARN form that states none), which Region
//! the ARN names, how the Firehose ARN separates its resource name, and the monitored resource
//! the call names.

use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_query::{call, element, elements, error_code, error_message};
use crate::wire::param;

/// The Region every call here is signed for, and so the one Region a destination of these flow
/// logs may live in.
const REGION: &str = "us-east-1";

/// A Region of the same partition that is NOT the one these calls are signed for.
const OTHER_REGION: &str = "eu-central-1";

/// The account every ARN below names, which is this emulator's own
/// ([`engine::mock_account_id`] is what the service answers for `ownerId`).
const ACCOUNT: &str = "000000000000";

/// The delivery role a CloudWatch Logs flow log requires: "this parameter is required if the
/// destination type is cloud-watch-logs" (`CreateFlowLogsRequest$DeliverLogsPermissionArn`).
const DELIVER_LOGS_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/flow-logs-delivery";

/// The `LogDestinationType` members, spelled as the model spells them
/// (`smithy_query(query="shape",shape="LogDestinationType")`).
const CLOUD_WATCH_LOGS: &str = "cloud-watch-logs";
const KINESIS_DATA_FIREHOSE: &str = "kinesis-data-firehose";
const S3: &str = "s3";

fn emulator() -> MultiServiceRouter {
    crate::ec2_query::emulator().0
}

/// One VPC of the account, through EC2's own `CreateVpc`: a flow log monitors a resource this
/// account holds. `octet` picks the row's own address range, so no two rows share one.
async fn given_vpc(router: &MultiServiceRouter, case: &str, octet: u8) -> String {
    let cidr_block = format!("10.{octet}.0.0/16");
    let (status, body) = call(
        router,
        REGION,
        "CreateVpc",
        &[param("CidrBlock", &cidr_block)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc({cidr_block}) must answer 200, got {status} with body {body}"
    );
    element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no vpcId: {body}"))
}

/// The flow log ids `DescribeFlowLogs` reports for the monitored resource `resource_id`.
async fn described_for_resource(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeFlowLogs",
        &[
            param("Filter.1.Name", "resource-id"),
            param("Filter.1.Value.1", resource_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFlowLogs must answer 200, got {status} with body {body}"
    );
    elements(&body, "flowLogId")
}

/// A `CreateFlowLogs` for `vpc_id` publishing to `log_destination` under
/// `log_destination_type`.
fn create_params(
    vpc_id: &str,
    log_destination_type: &str,
    log_destination: &str,
) -> Vec<(String, String)> {
    let mut params = vec![
        param("ResourceType", "VPC"),
        param("ResourceId.1", vpc_id),
        param("TrafficType", "ALL"),
        param("LogDestinationType", log_destination_type),
        param("LogDestination", log_destination),
    ];
    if log_destination_type == CLOUD_WATCH_LOGS {
        params.push(param("DeliverLogsPermissionArn", DELIVER_LOGS_ROLE_ARN));
    }
    params
}

/// How EC2 names the destination of each type in the refusal of a `LogDestination`: the
/// Kinesis Data Firehose path names the service as its documentation spells it and the modelled
/// member the value arrived in, and every other type names the `LogDestinationType` token the
/// request asked for.
fn expected_message(log_destination_type: &str, log_destination: &str) -> String {
    let named = if log_destination_type == KINESIS_DATA_FIREHOSE {
        format!("Invalid Kinesis Data Firehose LogDestination {log_destination}")
    } else {
        format!("Invalid {log_destination_type} destination {log_destination}")
    };
    format!("{named}. Cross-region delivery not supported.")
}

/// A destination ARN in another Region is refused, whichever destination type names it and
/// however that type's ARN spells its resource — and nothing is stored for the resource the
/// refused call named.
#[tokio::test]
async fn a_destination_in_another_region_is_refused_and_stores_nothing() {
    // (case, the destination type, the ARN it carries)
    let rows: [(&str, &str, String); 4] = [
        (
            "a Firehose delivery stream in another Region",
            KINESIS_DATA_FIREHOSE,
            format!("arn:aws:firehose:{OTHER_REGION}:{ACCOUNT}:deliverystream:flow-logs"),
        ),
        (
            "a Firehose delivery stream in another Region, named after a slash",
            KINESIS_DATA_FIREHOSE,
            format!("arn:aws:firehose:{OTHER_REGION}:{ACCOUNT}:deliverystream/flow-logs"),
        ),
        (
            "a CloudWatch Logs log group in another Region",
            CLOUD_WATCH_LOGS,
            format!("arn:aws:logs:{OTHER_REGION}:{ACCOUNT}:log-group:/aws/vpc/flow-logs"),
        ),
        (
            "a CloudWatch Logs log group in a third Region",
            CLOUD_WATCH_LOGS,
            format!("arn:aws:logs:us-west-2:{ACCOUNT}:log-group:/aws/vpc/flow-logs"),
        ),
    ];

    for (index, (case, log_destination_type, log_destination)) in rows.iter().enumerate() {
        let router = emulator();
        let vpc_id = given_vpc(&router, case, u8::try_from(index).unwrap_or_default() + 10).await;
        let (status, body) = call(
            &router,
            REGION,
            "CreateFlowLogs",
            &create_params(&vpc_id, log_destination_type, log_destination),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameter",
            "case {case:?}: expected InvalidParameter, got body {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message(log_destination_type, log_destination),
            "case {case:?}: expected the cross-Region refusal, got body {body}"
        );
        let stored = described_for_resource(&router, case, &vpc_id).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused CreateFlowLogs must store nothing, got {stored:?}"
        );
    }
}

/// The same destinations IN the signed Region are served, and so is the Amazon S3 ARN form,
/// which states no Region at all — so the refusal is about the Region the ARN names and not
/// about the member carrying an ARN.
#[tokio::test]
async fn a_destination_in_the_signed_region_or_naming_none_is_served() {
    // (case, the destination type, the ARN it carries)
    let rows: [(&str, &str, String); 3] = [
        (
            "a Firehose delivery stream in the signed Region",
            KINESIS_DATA_FIREHOSE,
            format!("arn:aws:firehose:{REGION}:{ACCOUNT}:deliverystream:flow-logs"),
        ),
        (
            "a CloudWatch Logs log group in the signed Region",
            CLOUD_WATCH_LOGS,
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:/aws/vpc/flow-logs"),
        ),
        (
            "an Amazon S3 bucket, whose ARN names no Region",
            S3,
            "arn:aws:s3:::flow-log-delivery-bucket/vpc/".to_string(),
        ),
    ];

    for (index, (case, log_destination_type, log_destination)) in rows.iter().enumerate() {
        let router = emulator();
        let vpc_id = given_vpc(&router, case, u8::try_from(index).unwrap_or_default() + 40).await;
        let (status, body) = call(
            &router,
            REGION,
            "CreateFlowLogs",
            &create_params(&vpc_id, log_destination_type, log_destination),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let stored = described_for_resource(&router, case, &vpc_id).await;
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: expected the one flow log the call created, got {stored:?}"
        );
    }
}
