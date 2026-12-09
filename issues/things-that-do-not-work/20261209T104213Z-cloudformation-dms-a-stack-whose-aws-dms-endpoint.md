Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dms.deploy-dms-endpoint-unsupported-engine-name-rejected-and-rolled-back
Issue-Key: cloudformation__dms|DescribeEndpoints|ResourceNotFoundFault
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# cloudformation__dms: a stack whose AWS::DMS::Endpoint reaches CREATE_COMPLETE leaves DMS holding no such endpoint — DescribeEndpoints on the endpoint-id refuses ResourceNotFoundFault

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause.

Cause 1 of 1: an AWS::DMS::Endpoint resource that CloudFormation reports as successfully created is not observable in DMS. Failing check: cloudformation__dms.deploy-dms-endpoint-unsupported-engine-name-rejected-and-rolled-back.

AWS: CreateStack on a template whose only resource is AWS::DMS::Endpoint with a supported EngineName (here "mysql", with EndpointIdentifier/EndpointType/ServerName/Port/Username/Password) provisions a real DMS endpoint before the stack reaches CREATE_COMPLETE, and the resource's Ref is that endpoint's EndpointArn. After CREATE_COMPLETE the endpoint is therefore readable through the DMS control plane: DescribeEndpoints with Filters=[{Name:'endpoint-id', Values:[<EndpointIdentifier>]}] returns exactly one Endpoints row whose EndpointArn equals the stack output and whose EngineName is the requested engine (Smithy, DMS: DescribeEndpoints input Filters/MaxRecords/Marker, output Endpoints+Marker, sole modelled error ResourceNotFoundFault — client, HTTP 400). ResourceNotFoundFault with message "No Endpoints found matching provided filters" is AWS's answer when NO endpoint matches the filter — the recording uses exactly that pair as the expected answer for an endpoint that was rolled back — so it is the wrong answer for an endpoint a completed stack created. The fixed text of that message is the whole sentence "No Endpoints found matching provided filters"; it carries no variable part.

Emulator: the control stack reaches CREATE_COMPLETE (the check's status assertion passes), but the very next read — DescribeEndpoints filtered on the endpoint-id the template named — refuses with ResourceNotFoundFault "No Endpoints found matching provided filters". So CloudFormation reported a created DMS endpoint that the DMS state does not contain. Hypothesis: the AWS::DMS::Endpoint resource provider either never performs the DMS CreateEndpoint transition (it stabilizes the resource without projecting it into DMS state) or it creates the endpoint under an identifier other than the template's, so the endpoint-id filter matches nothing.

Why: a client that deploys DMS through CloudFormation gets a stack that claims success while the migration endpoint it depends on does not exist. Every downstream consumer — a replication task referencing the endpoint ARN, TestConnection, a DescribeEndpoints read to confirm the deployment, or a second stack importing the Ref — fails against a stack whose status says the resource is live, and the stack status cannot distinguish a real deployment failure from a successful one. It also erases the negative half of this behavior: a present and an absent endpoint are indistinguishable, so a rollback can no longer be confirmed to have removed anything.

Fix: the AWS::DMS::Endpoint resource provider in the CloudFormation service crate's resource-type registry — its create path must perform the DMS CreateEndpoint state transition with the template's EndpointIdentifier/EndpointType/EngineName and connection properties, and only then report CREATE_COMPLETE with the created EndpointArn as the resource's Ref/PhysicalResourceId. If the endpoint is in fact created under a different identifier, the alternative site is the endpoint-id filter matching in the DMS DescribeEndpoints handler.

Traces: cloudformation__dms.deploy-dms-endpoint-unsupported-engine-name-rejected-and-rolled-back. Its later steps (the unsupported-engine stack must end ROLLBACK_COMPLETE with no early-validation rows, the Endpoint CREATE_FAILED reason must be the handler reason 'Invalid engine name: mysqlish (Service: DatabaseMigration, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode InvalidRequest, and DescribeEndpoints on the rolled-back endpoint-id must refuse ResourceNotFoundFault) were never reached, so re-replay the whole check after the fix.

## Evidence
Expected (AWS): after the control stack reaches CREATE_COMPLETE, dms DescribeEndpoints(Filters=[{Name:'endpoint-id', Values:[<template EndpointIdentifier>]}]) returns HTTP 200 with exactly one Endpoints row, EngineName='mysql' and EndpointArn equal to the stack's EndpointRef output.

Actual (emulator): the stack reaches CREATE_COMPLETE, then the same DescribeEndpoints call is refused HTTP 400 ResourceNotFoundFault with message "No Endpoints found matching provided filters" — the answer AWS gives only when no endpoint matches.

Replay output of cloudformation__dms.deploy-dms-endpoint-unsupported-engine-name-rejected-and-rolled-back:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ResourceNotFoundFault: An error occurred (ResourceNotFoundFault) when calling the DescribeEndpoints operation: No Endpoints found matching provided filters

The refusal propagates from the check's positive control (the mysql endpoint read after CREATE_COMPLETE), not from its negative assertion, which expects that same code/message only for the rolled-back endpoint-id.

## Steps to Reproduce
1. CreateStack with a template whose single resource is {"Type":"AWS::DMS::Endpoint","Properties":{"EndpointIdentifier":<unique id>,"EndpointType":"source","EngineName":"mysql","ServerName":"catalog-db.example.com","Port":3306,"Username":"reader","Password":{"Ref":"DbPassword"}}}, a NoEcho String parameter DbPassword, and an Output EndpointRef = {"Ref":"Endpoint"}; pass a DbPassword parameter value.
2. Poll DescribeStacks until the stack status is terminal — it reaches CREATE_COMPLETE.
3. Call dms DescribeEndpoints(Filters=[{"Name":"endpoint-id","Values":[<the EndpointIdentifier from step 1>]}]).
4. Expected: one Endpoints row, EngineName 'mysql', EndpointArn equal to the stack's EndpointRef output. Actual: HTTP 400 ResourceNotFoundFault 'No Endpoints found matching provided filters' — DMS holds no endpoint for the completed stack.
