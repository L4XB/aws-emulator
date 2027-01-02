Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__iot__s3.cfn-iot-ota-update-create-and-delete-with-stack
Issue-Key: cloudformation__iam__iot__s3.cfn-iot-ota-update-create-and-delete-with-stack|stack_outputs#32|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.iot#AWSIotService com.amazonaws.s3#AmazonS3
Issue-Commit: 994cd7e2b6637fa8212fa5d8aa16475fd2d082da

# CloudFormation DescribeStacks emits a stack Output with no OutputValue for an AWS::IoT::OTAUpdate Ref/GetAtt

> _Note: this issue was identified against the code base at commit `994cd7e2b6637fa8212fa5d8aa16475fd2d082da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: DescribeStacks answers a CREATE_COMPLETE stack with Outputs entries that carry OutputKey but no OutputValue member at all, for outputs whose Value is {"Ref": "<AWS::IoT::OTAUpdate logical id>"} and {"Fn::GetAtt": ["<AWS::IoT::OTAUpdate logical id>", "OtaUpdateArn"]}. Failing check id: cloudformation__iam__iot__s3.cfn-iot-ota-update-create-and-delete-with-stack.

AWS: Smithy (com.amazonaws.cloudformation#Output) models the output structure with OutputKey ("The key associated with the output") and OutputValue ("The value associated with the output"); AWS reports both members for every output a stack in CREATE_COMPLETE declares and whose Condition holds. For AWS::IoT::OTAUpdate, Ref resolves to the OTA update's ARN and Fn::GetAtt "OtaUpdateArn" resolves to that same ARN — the value IoT's ListOTAUpdates reports as otaUpdates[].otaUpdateArn for the otaUpdateId the template created. This is also the contract the emulator's own handler documents (services/service-com-amazonaws-cloudformation-cloudformation/src/ops/describe_stacks.rs, header comment: "one `Output` per declared output whose `Condition` holds, each with its `OutputValue` as CreateStack/UpdateStack evaluated it").

Emulator: the stack is created and DescribeStacks reports StackStatus CREATE_COMPLETE (the check's status assertion passes), but the Outputs list it then returns contains at least one entry with no OutputValue key, so a client reading o["OutputValue"] over Stacks[0].Outputs fails with KeyError: 'OutputValue' (replay: check_cloudformation__iam__iot__s3_cfn_iot_ota_update_create_and_delete_with_stack.py line 112, stack_outputs -> `return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}`). Hypothesis: the intrinsic evaluation for the AWS::IoT::OTAUpdate resource type produces no Ref/OtaUpdateArn value, and the serializer then drops the absent OutputValue member instead of the stack failing to deploy.

Why: a client that reads a stack's outputs — the normal way CDK, the CLI (`describe-stacks --query 'Stacks[0].Outputs'`) and any deploy script hand a created resource's identifier to the next step — gets an output row it cannot read at all. Against AWS the same stack yields the OTA update ARN, which the caller then matches against IoT's ListOTAUpdates/GetOTAUpdate; against the emulator the read raises instead of returning a value, so the whole post-deploy flow (and any downstream delete keyed on that ARN) is unreachable even though the stack claims CREATE_COMPLETE.

Fix: the CloudFormation intrinsic/attribute resolution for AWS::IoT::OTAUpdate (Ref and the OtaUpdateArn attribute) and the stack-output recording it feeds, plus the DescribeStacks output serializer in services/service-com-amazonaws-cloudformation-cloudformation/src/ops/describe_stacks.rs — an Output must never be serialized without its OutputValue, and a stack whose declared output cannot be evaluated must not settle in CREATE_COMPLETE.

Traces: cloudformation__iam__iot__s3.cfn-iot-ota-update-create-and-delete-with-stack (the only non-deferred, non-owned failing check in this sweep).

## Evidence
Expected (AWS): DescribeStacks(StackName=<stack id>) -> Stacks[0].Outputs == [{OutputKey: "OtaRef", OutputValue: <ota update ARN>}, {OutputKey: "OtaArn", OutputValue: <same ota update ARN>}], both matching iot.ListOTAUpdates()[otaUpdates][?otaUpdateId==<ota id>].otaUpdateArn. Each Output carries OutputKey AND OutputValue (Smithy com.amazonaws.cloudformation#Output).

Actual (emulator): StackStatus is CREATE_COMPLETE, but at least one Outputs entry has no OutputValue member. Replay detail:
  File "check_cloudformation__iam__iot__s3_cfn_iot_ota_update_create_and_delete_with_stack.py", line 289, in run
    outputs = stack_outputs(cfn, stack_id)
  File "check_cloudformation__iam__iot__s3_cfn_iot_ota_update_create_and_delete_with_stack.py", line 112, in stack_outputs
    return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'

## Steps to Reproduce
1. Create an S3 bucket with a firmware object, an IAM role trusted by iot.amazonaws.com with the OTA update managed policy plus s3:GetObject and iot:DeleteJob/iot:CancelJob/iot:TagResource, and an IoT stream (iot.CreateStream) over that object.
2. CreateStack with a template declaring an AWS::IoT::Thing and an AWS::IoT::OTAUpdate (OtaUpdateId, Targets=[Fn::GetAtt Thing.Arn], Protocols=["MQTT"], Files=[{FileName: fw.bin, FileLocation: {Stream: {StreamId: <stream>, FileId: 0}}}], RoleArn=<role>), and Outputs {"OtaRef": {"Value": {"Ref": "OtaUpdate"}}, "OtaArn": {"Value": {"Fn::GetAtt": ["OtaUpdate", "OtaUpdateArn"]}}}.
3. Wait for CREATE_COMPLETE, then call DescribeStacks(StackName=<stack id>) and read Stacks[0].Outputs.
4. Observe an Outputs entry without an OutputValue member (client raises KeyError: 'OutputValue'); AWS returns both outputs set to the OTA update ARN that iot.ListOTAUpdates reports.
