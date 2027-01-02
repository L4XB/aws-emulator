// SPDX-License-Identifier: CC0-1.0

//! The `AWS::IoT::Stream` row, carried in a file of its own so [`super::rows`] stays inside the
//! line bound this project holds a file to.

use super::*;

use crate::state::provisioning::iot_ota_resources;

/// AWS IoT's ARN namespace (that model's own `awsService.arnNamespace`, `iot`), and the
/// resource path a stream's ARN carries before the id it was created under
/// (`arn:aws:iot:<region>:<account>:stream/<streamId>`, which is what `CreateStream$streamArn`
/// and `StreamInfo$streamArn` report and what an `iot:DescribeStream` policy statement names a
/// stream by).
const IOT_ARN_NAMESPACE: &str = "iot";
const IOT_STREAM_PATH: &str = "stream";

/// What `Ref` returns for an `AWS::IoT::Stream`, and what `Fn::GetAtt` reads off one.
///
/// "Ref returns the stream ARN", and `Fn::GetAtt Arn` reads that same ARN: AWS IoT mints
/// NEITHER identifier on its own terms. The stream is created under the `StreamId` its own
/// declaration states — `CreateStream`, `DescribeStream`, `UpdateStream` and `DeleteStream`
/// each bind that id as their URI label — so the ARN is built around it here, exactly as that
/// service builds the `stream/<streamId>` resource path it names one by, and
/// [`iot_ota_resources`] re-points nothing: the identity is CloudFormation's own to compute,
/// and the arm that provisions the stream reads the id back out of it.
///
/// `Id` is the remaining published value — "the stream ID" — which is the name the ARN carries.
pub(super) fn iot_stream_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        IOT_ARN_NAMESPACE,
        region,
        &format!("{IOT_STREAM_PATH}/{name}"),
    );
    attributes.insert(
        iot_ota_resources::ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    attributes.insert(
        iot_ota_resources::STREAM_ID_ATTRIBUTE.to_string(),
        name.to_string(),
    );
    (arn, attributes)
}
