// SPDX-License-Identifier: CC0-1.0

//! `AWS::IoT::Stream` and `AWS::IoT::OTAUpdate` end to end: each type is one a template may
//! DECLARE, the declaration is deployed by calling AWS IoT itself, the handles the stack
//! publishes resolve there, and deleting the stack takes both resources away.
//!
//! RULE: a resource type AWS's resource-type registry publishes is one a template may declare,
//! and a declaration of it is DEPLOYED by calling the service that owns the type — so
//! `CreateStack` never answers `Template format error: Unrecognized resource types` for one,
//! the handle the stack publishes (`Ref`) resolves in that service, every value the type
//! publishes is the one that service reported, and a value that service refuses fails the
//! RESOURCE at provisioning time rather than the submission.
//!
//! The rows differ along what the rule generalises over: whether the template NAMES each
//! resource or leaves CloudFormation to name it, the template spelling (JSON with long-form
//! intrinsics, YAML with the short-form tags), whether the declaration carries the types' own
//! `Tags`, and — for the refusal half — which precondition of the owning service the
//! declaration breaks (an Amazon S3 object that is not there, a role IAM does not hold).
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds — the CloudFormation calls over its awsQuery wire, the AWS IoT calls over that
//! service's own `restJson1` wire and the Amazon S3 calls over its REST wire — so what is
//! asserted is what a client that deploys the template and then calls those services observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized,
};

use crate::harness::{
    call, create_stack, failed_resource_reason, member, router, settled_stack_status, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value, settled_stack, ACCOUNT_ID};

/// The two resource types this suite deploys, spelled as a template spells them.
const IOT_STREAM: &str = "AWS::IoT::Stream";
const IOT_OTA_UPDATE: &str = "AWS::IoT::OTAUpdate";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no declaration of either type above may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The bucket and the object key a declared stream's file names, staged before the stack is
/// deployed: a stream's file IS the S3 object it names, and `CreateStream` refuses a file
/// pointed at an object the account's object storage holds nothing at.
const BUCKET: &str = "iot-firmware-artifacts";
const FIRMWARE_KEY: &str = "firmware/1.2.3.bin";

/// A key nothing is ever staged at, for the row whose stream names an object that is not
/// there.
const ABSENT_KEY: &str = "firmware/missing.bin";

/// The sentence AWS IoT refuses a file it cannot get the object for with, read from that
/// service's own state module so the two cannot drift.
fn denied_object_sentence() -> String {
    service_com_amazonaws_iot_awsiotservice::state::ACCESS_DENIED_STREAM_FILE_MESSAGE.to_string()
}

/// The sentence it refuses a role it cannot assume with, read the same way.
fn unassumable_role_sentence(role_arn: &str) -> String {
    service_com_amazonaws_iot_awsiotservice::state::unassumable_stream_role_message(role_arn)
}

/// Call one AWS IoT operation through the same router, on the method and URI that service's
/// model binds it to (`restJson1`): the status and the parsed answer document.
async fn iot(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://iot.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("iot.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed AWS IoT request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body().to_vec();
    (status, serde_json::from_slice(&answered).unwrap_or(Value::Null))
}

/// One path-style request to the emulator's Amazon S3 front door.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> u16 {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed Amazon S3 request");
    router.dispatch(request).await.status().as_u16()
}

/// Stage the firmware object a declared stream's file names.
async fn stage_the_firmware(router: &MultiServiceRouter) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        created == 200 || created == 409,
        "CreateBucket {BUCKET}: expected 200 or 409, got {created}"
    );
    let stored = s3(
        router,
        "PUT",
        &format!("/{BUCKET}/{FIRMWARE_KEY}"),
        b"firmware-bytes",
    )
    .await;
    assert_eq!(
        stored, 200,
        "PutObject {FIRMWARE_KEY}: expected 200, got {stored}"
    );
}

/// The stream AWS IoT holds under `id`, or `None` where it holds none.
async fn described_stream(router: &MultiServiceRouter, id: &str) -> Option<Value> {
    let (status, document) = iot(router, "GET", &format!("/streams/{id}"), None).await;
    (status == 200)
        .then(|| document.get("streamInfo").cloned())
        .flatten()
}

/// The OTA update AWS IoT holds under `id`, or `None` where it holds none.
async fn described_ota_update(router: &MultiServiceRouter, id: &str) -> Option<Value> {
    let (status, document) = iot(router, "GET", &format!("/otaUpdates/{id}"), None).await;
    (status == 200)
        .then(|| document.get("otaUpdateInfo").cloned())
        .flatten()
}

/// The tag values AWS IoT holds for one resource, by the ARN its tagging calls address it by.
async fn resource_tags(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let encoded: String = arn
        .chars()
        .map(|character| match character {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect();
    let (_, document) = iot(router, "GET", &format!("/tags?resourceArn={encoded}"), None).await;
    document
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("Key")?.as_str()?.to_string(),
                        tag.get("Value")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The trust policy the role a stream is read under carries: AWS IoT assumes it, which is the
/// precondition `CreateStream` enforces before it establishes anything about the files.
fn streaming_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "iot.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// One deployment of the happy path: the template, and what the declaration asked for.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The stream id the declaration states, or `None` where CloudFormation names it.
    stream_id: Option<&'static str>,
    /// The update id the declaration states, or `None` where CloudFormation names it.
    update_id: Option<&'static str>,
    /// The description the stream's declaration carries, where it carries one.
    description: Option<&'static str>,
    /// The tag the declaration gives both resources, where it gives one.
    tag: Option<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "both resources named by the template, in JSON, described and tagged",
            stack: "iot-ota-named",
            template: json!({
                "Resources": {
                    "StreamRole": {
                        "Type": "AWS::IAM::Role",
                        "Properties": {
                            "RoleName": "named-streaming-role",
                            "AssumeRolePolicyDocument": streaming_trust_policy(),
                        },
                    },
                    "Device": {
                        "Type": "AWS::IoT::Thing",
                        "Properties": { "ThingName": "named-ota-sensor" },
                    },
                    "Firmware": {
                        "Type": IOT_STREAM,
                        "Properties": {
                            "StreamId": "named-firmware",
                            "Description": "firmware 1.2.3",
                            "RoleArn": {"Fn::GetAtt": ["StreamRole", "Arn"]},
                            "Files": [{
                                "FileId": 0,
                                "S3Location": {"Bucket": BUCKET, "Key": FIRMWARE_KEY},
                            }],
                            "Tags": [{"Key": "Channel", "Value": "stable"}],
                        },
                    },
                    "Rollout": {
                        "Type": IOT_OTA_UPDATE,
                        "Properties": {
                            "OtaUpdateId": "named-rollout",
                            "Description": "push firmware 1.2.3",
                            "TargetSelection": "SNAPSHOT",
                            "Protocols": ["MQTT"],
                            "Targets": [{"Fn::GetAtt": ["Device", "Arn"]}],
                            "RoleArn": {"Fn::GetAtt": ["StreamRole", "Arn"]},
                            "Files": [{
                                "FileName": "firmware.bin",
                                "FileVersion": "1.2.3",
                                "FileLocation": {
                                    "Stream": {
                                        "StreamId": {"Fn::GetAtt": ["Firmware", "Id"]},
                                        "FileId": 0,
                                    },
                                },
                            }],
                            "Tags": [{"Key": "Channel", "Value": "stable"}],
                        },
                    },
                },
                "Outputs": {
                    "StreamRef": {"Value": {"Ref": "Firmware"}},
                    "StreamArn": {"Value": {"Fn::GetAtt": ["Firmware", "Arn"]}},
                    "StreamId": {"Value": {"Fn::GetAtt": ["Firmware", "Id"]}},
                    "UpdateId": {"Value": {"Ref": "Rollout"}},
                    "UpdateArn": {"Value": {"Fn::GetAtt": ["Rollout", "Arn"]}},
                    "UpdateIdAtt": {"Value": {"Fn::GetAtt": ["Rollout", "OtaUpdateId"]}},
                    "UpdateStatus": {
                        "Value": {"Fn::GetAtt": ["Rollout", "OtaUpdateStatus"]},
                    },
                    "JobId": {"Value": {"Fn::GetAtt": ["Rollout", "AwsIotJobId"]}},
                    "JobArn": {"Value": {"Fn::GetAtt": ["Rollout", "AwsIotJobArn"]}},
                },
            })
            .to_string(),
            stream_id: Some("named-firmware"),
            update_id: Some("named-rollout"),
            description: Some("firmware 1.2.3"),
            tag: Some(("Channel", "stable")),
        },
        Row {
            case: "nothing named by the template, in YAML, undescribed and untagged",
            stack: "iotota",
            template: [
                "Resources:".to_string(),
                "  StreamRole:".to_string(),
                "    Type: AWS::IAM::Role".to_string(),
                "    Properties:".to_string(),
                "      AssumeRolePolicyDocument: >-".to_string(),
                format!("        {}", streaming_trust_policy()),
                "  Device:".to_string(),
                "    Type: AWS::IoT::Thing".to_string(),
                "  Firmware:".to_string(),
                format!("    Type: {IOT_STREAM}"),
                "    Properties:".to_string(),
                "      RoleArn: !GetAtt StreamRole.Arn".to_string(),
                "      Files:".to_string(),
                // A file id written as TEXT, which is every value a template that feeds one
                // through a parameter yields, still reaches the integer member the API models.
                "        - FileId: '1'".to_string(),
                "          S3Location:".to_string(),
                format!("            Bucket: {BUCKET}"),
                format!("            Key: {FIRMWARE_KEY}"),
                "  Rollout:".to_string(),
                format!("    Type: {IOT_OTA_UPDATE}"),
                "    Properties:".to_string(),
                "      Targets:".to_string(),
                "        - !GetAtt Device.Arn".to_string(),
                "      RoleArn: !GetAtt StreamRole.Arn".to_string(),
                "      Files:".to_string(),
                "        - FileName: firmware.bin".to_string(),
                "          FileLocation:".to_string(),
                "            Stream:".to_string(),
                "              StreamId: !GetAtt Firmware.Id".to_string(),
                "              FileId: '1'".to_string(),
                "Outputs:".to_string(),
                "  StreamRef:".to_string(),
                "    Value: !Ref Firmware".to_string(),
                "  StreamArn:".to_string(),
                "    Value: !GetAtt Firmware.Arn".to_string(),
                "  StreamId:".to_string(),
                "    Value: !GetAtt Firmware.Id".to_string(),
                "  UpdateId:".to_string(),
                "    Value: !Ref Rollout".to_string(),
                "  UpdateArn:".to_string(),
                "    Value: !GetAtt Rollout.Arn".to_string(),
                "  UpdateIdAtt:".to_string(),
                "    Value: !GetAtt Rollout.OtaUpdateId".to_string(),
                "  UpdateStatus:".to_string(),
                "    Value: !GetAtt Rollout.OtaUpdateStatus".to_string(),
                "  JobId:".to_string(),
                "    Value: !GetAtt Rollout.AwsIotJobId".to_string(),
                "  JobArn:".to_string(),
                "    Value: !GetAtt Rollout.AwsIotJobArn".to_string(),
            ]
            .join("\n"),
            stream_id: None,
            update_id: None,
            description: None,
            tag: None,
        },
    ]
}

/// RULE: both types are ones a template may declare, each declaration is deployed by calling
/// AWS IoT itself, the handles the stack publishes resolve there, and deleting the stack takes
/// both resources away.
#[tokio::test]
async fn the_declared_stream_and_ota_update_are_created_in_the_owning_service() {
    for row in rows() {
        let case = row.case;
        let router = router();
        stage_the_firmware(&router).await;

        let (status, body) =
            create_stack(&router, row.stack, &row.template, &acknowledging_iam(&[])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {case:?}: a published resource type must never be refused as unrecognized, \
             got {body}"
        );

        let settled = settled_stack(&router, case, row.stack).await;
        assert!(
            settled.contains("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete, got {settled}"
        );

        // The ids the stack PUBLISHES are the ones AWS IoT answers to: a stream's `Ref` is the
        // ARN AWS IoT names it by, with the id that ARN carries beside it.
        let stream_id = output_value(&settled, "StreamId")
            .unwrap_or_else(|| panic!("case {case:?}: no StreamId output in {settled}"));
        let stream_ref = output_value(&settled, "StreamRef")
            .unwrap_or_else(|| panic!("case {case:?}: no StreamRef output in {settled}"));
        let update_id = output_value(&settled, "UpdateId")
            .unwrap_or_else(|| panic!("case {case:?}: no UpdateId output in {settled}"));
        assert_eq!(
            Some(stream_ref.clone()),
            output_value(&settled, "StreamArn"),
            "case {case:?}: expected the stream's Ref to be the ARN it publishes, got {settled}"
        );
        if let Some(declared) = row.stream_id {
            assert_eq!(
                stream_id, declared,
                "case {case:?}: expected the declared stream id, got {stream_id:?}"
            );
        }
        if let Some(declared) = row.update_id {
            assert_eq!(
                update_id, declared,
                "case {case:?}: expected the declared update id, got {update_id:?}"
            );
        }

        let stream = described_stream(&router, &stream_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: AWS IoT holds no stream {stream_id:?}"));
        assert_eq!(
            stream.get("streamId").and_then(Value::as_str),
            Some(stream_id.as_str()),
            "case {case:?}: expected the stream to answer under the published id, got {stream}"
        );
        assert_eq!(
            stream
                .get("files")
                .and_then(Value::as_array)
                .and_then(|files| files.first())
                .and_then(|file| file.get("s3Location"))
                .and_then(|location| location.get("key"))
                .and_then(Value::as_str),
            Some(FIRMWARE_KEY),
            "case {case:?}: expected the declared file to have reached AWS IoT, got {stream}"
        );
        assert_eq!(
            stream.get("description").and_then(Value::as_str),
            row.description,
            "case {case:?}: expected the declared description to have reached AWS IoT, got \
             {stream}"
        );

        let update = described_ota_update(&router, &update_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: AWS IoT holds no update {update_id:?}"));
        assert_eq!(
            update.get("otaUpdateId").and_then(Value::as_str),
            Some(update_id.as_str()),
            "case {case:?}: expected the update to answer under the published id, got {update}"
        );
        // The update's own file names the STREAM the stack deployed beside it, which is what
        // ties the two declarations together.
        assert_eq!(
            update
                .get("otaUpdateFiles")
                .and_then(Value::as_array)
                .and_then(|files| files.first())
                .and_then(|file| file.get("fileLocation"))
                .and_then(|location| location.get("stream"))
                .and_then(|stream| stream.get("streamId"))
                .and_then(Value::as_str),
            Some(stream_id.as_str()),
            "case {case:?}: expected the update's file to name the deployed stream, got {update}"
        );

        // The ARNs the stack publishes are the ones AWS IoT minted — read back off its own
        // records rather than compared against a literal.
        let stream_arn = stream
            .get("streamArn")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            output_value(&settled, "StreamArn"),
            stream_arn,
            "case {case:?}: expected the published stream Arn to be the one AWS IoT minted, \
             got {settled}"
        );
        let update_arn = update
            .get("otaUpdateArn")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            output_value(&settled, "UpdateArn"),
            update_arn,
            "case {case:?}: expected the published update Arn to be the one AWS IoT minted, \
             got {settled}"
        );
        assert!(
            update_arn
                .as_deref()
                .is_some_and(|arn| arn.starts_with(&format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:"))),
            "case {case:?}: expected the minted ARN to be an AWS IoT ARN of this account, got \
             {update_arn:?}"
        );

        // The update really DEPLOYED: the job it published is one AWS IoT's own job plane
        // answers for, and every value the type publishes is the one that service reported.
        let job_id = output_value(&settled, "JobId")
            .unwrap_or_else(|| panic!("case {case:?}: no JobId output in {settled}"));
        let (job_status, job) = iot(&router, "GET", &format!("/jobs/{job_id}"), None).await;
        assert_eq!(
            job_status, 200,
            "case {case:?}: expected AWS IoT to hold the job the update deployed, got \
             {job_status} with {job}"
        );
        // Every `Fn::GetAtt` the type publishes, against the member AWS IoT reports it under:
        // a published value nothing filled in would reach a client as an output with no value
        // at all.
        for (output, member) in [
            ("UpdateArn", "otaUpdateArn"),
            ("UpdateIdAtt", "otaUpdateId"),
            ("UpdateStatus", "otaUpdateStatus"),
            ("JobId", "awsIotJobId"),
            ("JobArn", "awsIotJobArn"),
        ] {
            assert_eq!(
                output_value(&settled, output),
                update.get(member).and_then(Value::as_str).map(str::to_string),
                "case {case:?}: expected the published {output} to be the {member} AWS IoT \
                 reported, got {settled}"
            );
        }

        // The tags the declaration gave the stream reached the stream in AWS IoT, and no key
        // in AWS's reserved namespace reached either resource — "Do not use the `aws:` prefix
        // ... it is reserved for AWS use", which no public call of that service writes. (The
        // tag set of an OTA UPDATE is that service's own to keep: its create takes the list
        // this arm hands it and reports no tag back, so nothing is asserted of what it holds.)
        let held = resource_tags(&router, &stream_arn.clone().unwrap_or_default()).await;
        if let Some((key, value)) = row.tag {
            assert!(
                held.iter()
                    .any(|(held_key, held_value)| held_key == key && held_value == value),
                "case {case:?}: expected the declared tag on the stream, got {held:?}"
            );
        }
        for (resource, arn) in [("stream", &stream_arn), ("update", &update_arn)] {
            let held = resource_tags(&router, arn.as_deref().unwrap_or_default()).await;
            assert!(
                !held.iter().any(|(held_key, _)| held_key.starts_with("aws:")),
                "case {case:?}: no reserved tag key may reach the {resource}, got {held:?}"
            );
        }

        // Deleting the stack takes both away in the owning service.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
        );
        let deleted = settled_stack(&router, case, row.stack).await;
        assert!(
            deleted.is_empty() || deleted.contains("DELETE_COMPLETE"),
            "case {case:?}: expected the stack to be deleted, got {deleted:?}"
        );
        assert!(
            described_stream(&router, &stream_id).await.is_none(),
            "case {case:?}: expected AWS IoT to hold no stream {stream_id:?} after the delete"
        );
        assert!(
            described_ota_update(&router, &update_id).await.is_none(),
            "case {case:?}: expected AWS IoT to hold no update {update_id:?} after the delete"
        );
    }
}

/// One deployment whose stream breaks a precondition the OWNING service enforces.
struct Refused {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The sentence AWS IoT refuses it with, which the resource's own failure must quote.
    sentence: String,
}

/// The template for a refused row: one role and one stream, the stream's file and role as the
/// row states them.
fn refused_template(role_name: &str, key: &str, role_arn: Option<&str>) -> String {
    let role_reference = match role_arn {
        Some(arn) => json!(arn),
        None => json!({"Fn::GetAtt": ["StreamRole", "Arn"]}),
    };
    json!({
        "Resources": {
            "StreamRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name,
                    "AssumeRolePolicyDocument": streaming_trust_policy(),
                },
            },
            "Firmware": {
                "Type": IOT_STREAM,
                "Properties": {
                    "StreamId": "refused-firmware",
                    "RoleArn": role_reference,
                    "Files": [{
                        "FileId": 0,
                        "S3Location": {"Bucket": BUCKET, "Key": key},
                    }],
                },
            },
        },
    })
    .to_string()
}

/// A role ARN of this account that IAM holds no role under, for the row whose stream names
/// one: the ARN is well formed, so what refuses the create is IAM's own answer about it.
fn absent_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/no-such-streaming-role")
}

fn refused_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "a file naming an object the object store holds nothing at",
            stack: "iot-ota-absent-object",
            template: refused_template("absent-object-role", ABSENT_KEY, None),
            sentence: denied_object_sentence(),
        },
        Refused {
            case: "a role IAM holds no record of",
            stack: "iot-ota-absent-role",
            template: refused_template("absent-role-role", FIRMWARE_KEY, Some(&absent_role_arn())),
            sentence: unassumable_role_sentence(&absent_role_arn()),
        },
    ]
}

/// RULE: a value the owning service refuses fails the RESOURCE at provisioning time — the
/// submission is accepted, the stack rolls back carrying that service's own sentence, and
/// nothing is left behind — rather than being refused as a template format error.
#[tokio::test]
async fn a_stream_the_owning_service_refuses_rolls_the_stack_back() {
    for row in refused_rows() {
        let case = row.case;
        let router = router();
        stage_the_firmware(&router).await;

        let (status, body) =
            create_stack(&router, row.stack, &row.template, &acknowledging_iam(&[])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be ACCEPTED, got {status} with {body}"
        );
        assert!(
            body.contains("<StackId>"),
            "case {case:?}: expected a stack id in the accepted answer, got {body}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {settled:?}"
        );

        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            "Firmware",
            "CREATE_FAILED",
        )
        .await;
        assert!(
            reason.contains(&row.sentence),
            "case {case:?}: expected the failure to quote {:?}, got {reason:?}",
            row.sentence
        );
        assert!(
            !reason.contains("Unrecognized resource types"),
            "case {case:?}: a provisioning refusal must never be a template format error, got \
             {reason:?}"
        );
        assert!(
            described_stream(&router, "refused-firmware").await.is_none(),
            "case {case:?}: expected AWS IoT to hold no stream after the rollback"
        );
    }
}

/// RULE: the `Template format error: Unrecognized resource types: [<types>]` refusal is
/// reserved for a type the registry does NOT publish — both types this suite deploys are
/// published, and a near miss of either is not.
#[tokio::test]
async fn the_unrecognized_refusal_is_reserved_for_a_type_the_registry_does_not_publish() {
    for resource_type in [IOT_STREAM, IOT_OTA_UPDATE] {
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "type {resource_type:?}: expected the registry to publish it, it does not"
        );
    }

    // Each near miss is spelled the way a template could spell it and AWS does not publish:
    // another resource of the same namespace, a lower-cased type, and a plural.
    let cases: &[(&str, &str)] = &[
        ("another resource of the namespace", "AWS::IoT::StreamNope"),
        ("a lower-cased type", "aws::iot::stream"),
        ("a plural", "AWS::IoT::OTAUpdates"),
    ];
    for (case, spelled) in cases {
        assert!(
            !is_recognized(spelled),
            "case {case:?}: expected {spelled:?} to be unrecognized, it is recognized"
        );
        let router = router();
        let template = json!({
            "Resources": { "Thing": { "Type": spelled, "Properties": {} } },
        })
        .to_string();
        let (status, body) = create_stack(&router, "iot-ota-unknown", &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from CreateStack, got {status} with {body}"
        );
        let expected = format!("{UNRECOGNIZED_PREFIX}{spelled}]");
        assert!(
            body.contains(&expected),
            "case {case:?}: expected the refusal {expected:?}, got {body}"
        );
    }
}
