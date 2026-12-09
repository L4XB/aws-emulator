Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected
Issue-Key: appflow__cloudformation|CreateStack|ValidationError
Issue-Commit: 03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34

# cloudformation__appflow: AWS::AppFlow::Connector is not a registered resource type — CreateStack refuses every custom-connector template with "Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 cause.

Cause 1 of 1: the emulator's CloudFormation template parser does not know the resource type `AWS::AppFlow::Connector`, so CreateStack rejects the template at validation time and no stack is ever created.

AWS: recorded behavior only for the CloudFormation side (resource types are not part of any Smithy model). AWS CloudFormation registers `AWS::AppFlow::Connector` as a first-class resource type, so a template declaring it with properties ConnectorLabel, ConnectorProvisioningType ("LAMBDA"), ConnectorProvisioningConfig.Lambda.LambdaArn and Description is accepted: CreateStack answers 200 with a StackId, the stack settles CREATE_COMPLETE, `Ref` of the resource resolves to the connector label and `Fn::GetAtt <logical>.ConnectorArn` resolves to arn:<partition>:appflow:<region>:<account>:connector/<connectorLabel>. Provisioning the resource is an appflow RegisterConnector call (Smithy appflow: RegisterConnector POST /register-connector code 200, input connectorLabel/description/connectorProvisioningType/connectorProvisioningConfig, output connectorArn), so after CREATE_COMPLETE the connector is readable through appflow DescribeConnector (POST /describe-connector, code 200) and listed by ListConnectors (POST /list-connectors, paginated on nextToken); an in-place template update re-registers the same label without changing its ARN, and the stack delete calls UnregisterConnector (POST /unregister-connector, code 200) so DescribeConnector afterwards answers ResourceNotFoundException (404). AWS's "Template format error: Unrecognized resource types: [...]" ValidationError exists, but it is reserved for a type CloudFormation genuinely does not support — the fixed text "Template format error: Unrecognized resource types: " followed by the bracketed list of the offending type names from the request — and `AWS::AppFlow::Connector` is not such a type.

Emulator: CreateStack answers 400 ValidationError with message "Template format error: Unrecognized resource types: [AWS::AppFlow::Connector]". The call never reaches stack creation, so no resource is provisioned, no stack events exist, and both checks die on their very first request.

Why: a client that deploys AppFlow custom connectors as infrastructure-as-code (the normal way a LAMBDA-provisioned connector is registered) cannot deploy at all. Every downstream behavior — the connector appearing in ListConnectors, DescribeConnector reporting the label/description/provisioning config and the values the connector Lambda answers (connectorOwner, connectorName, connectorVersion, connectorModes, supportedApiVersions), Ref/GetAtt outputs, in-place update keeping the same connector ARN, and the stack delete unregistering the connector — is unreachable. The failure is also mis-diagnosing: the client is told its template is malformed when the template is valid AWS.

Fix: the CloudFormation service's template resource-type registry must recognize `AWS::AppFlow::Connector`, and a provisioning handler for it must be added that calls the appflow connector registry on create/update/delete (RegisterConnector / re-register in place / UnregisterConnector), publishes the connector label as the resource's physical id for `Ref` and the connector ARN for `Fn::GetAtt ConnectorArn`.

Note: this is the same class of defect as the open issues "cloudformation__gamelift: AWS::GameLift::ContainerFleet is not a registered resource type" (20261204T061658Z-...) and "cloudformation__iotsecuretunneling: AWS::IoTSecureTunneling::Tunnel is not a registered resource type" (20261209T081459Z-...), but neither of those covers the AppFlow type or an AppFlow provisioning handler.

Traces: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete, appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected.

## Evidence
Both appflow__cloudformation checks error on their first CreateStack:

  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::AppFlow::Connector]

Expected: HTTP 200 with a StackId, the stack settling CREATE_COMPLETE.
Actual: HTTP 400, Code=ValidationError, Message="Template format error: Unrecognized resource types: [AWS::AppFlow::Connector]". In that message "Template format error: Unrecognized resource types: " is AWS's fixed text and the bracketed list is taken from the request's resource types — the defect is that the emulator puts AWS::AppFlow::Connector in that list at all, not the wording.

The refused template (from the checks) declares AWS::IAM::Role + AWS::Lambda::Function + AWS::Lambda::Permission (all accepted) and then:
  "Connector": {"Type": "AWS::AppFlow::Connector", "DependsOn": ["AppFlowInvoke","ConnectorFn"],
    "Properties": {"ConnectorLabel": <label>, "ConnectorProvisioningType": "LAMBDA",
      "ConnectorProvisioningConfig": {"Lambda": {"LambdaArn": {"Fn::GetAtt": ["ConnectorFn","Arn"]}}},
      "Description": <description>}}
with Outputs Ref=<logical> and Fn::GetAtt [<logical>, "ConnectorArn"].

Assertions never reached because of the refusal (they state the AWS contract):
- stack_outputs ConnectorRef == the ConnectorLabel; ConnectorArn == arn:<partition>:appflow:<region>:<account>:connector/<label>
- appflow ListConnectors lists one entry for the label with connectorType 'CustomConnector' and the connectorVersion/connectorDescription the Lambda and template supply
- appflow DescribeConnector(connectorType='CustomConnector', connectorLabel=<label>) returns connectorType 'CUSTOMCONNECTOR', connectorLabel, connectorDescription, connectorProvisioningType 'LAMBDA', connectorProvisioningConfig {'lambda': {'lambdaArn': <fn arn>}}, plus connectorOwner/connectorName/connectorVersion/connectorModes/supportedApiVersions from the connector Lambda
- an UpdateStack of the same template settles UPDATE_COMPLETE and keeps the same ConnectorRef/ConnectorArn and registeredAt
- after DeleteStack, DescribeConnector refuses ResourceNotFoundException and UnregisterConnector refuses ResourceNotFoundException

Model basis: Smithy appflow RegisterConnector (POST /register-connector, 200, output connectorArn pattern ^arn:aws:.*:.*:[0-9]+:), DescribeConnector (POST /describe-connector, 200, errors ResourceNotFoundException 404 / ValidationException 400), UnregisterConnector (POST /unregister-connector, 200, errors ConflictException 409 / ResourceNotFoundException 404), ListConnectors (POST /list-connectors, 200, paginated nextToken).

## Steps to Reproduce
1. Boot the emulator and run the behavioral suite.
2. Call cloudformation CreateStack with a template whose Resources contain an entry of Type "AWS::AppFlow::Connector" (ConnectorLabel, ConnectorProvisioningType "LAMBDA", ConnectorProvisioningConfig.Lambda.LambdaArn pointing at a deployed AWS::Lambda::Function, Description) and Capabilities=["CAPABILITY_IAM"].
3. Observe the call is refused 400 ValidationError "Template format error: Unrecognized resource types: [AWS::AppFlow::Connector]" instead of returning a StackId.
4. Replay checks appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete and appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected to confirm the fix.
