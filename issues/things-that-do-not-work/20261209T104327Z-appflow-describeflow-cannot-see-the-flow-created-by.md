Issue-Source: trace-sweep-divergence
Issue-Trace: cp-put-integration-s3-flow
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cp-put-integration-s3-flow
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.createdAt
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.createdBy
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.description
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.destinationFlowConfigList
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.flowArn
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.flowName
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.flowStatus
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.kmsArn
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.lastUpdatedAt
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.lastUpdatedBy
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.metadataCatalogConfig
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.schemaVersion
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.sourceFlowConfig
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.tags
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.tasks
Issue-Key: appflow|DescribeFlow|2xx->4xx|$.triggerConfig
Issue-Key: appflow|DescribeFlow|2xx->4xx|status
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# AppFlow DescribeFlow cannot see the flow created by Customer Profiles PutIntegration

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFlow

## Description
1 cause.

Cause 1 of 1: a flow that Customer Profiles created on the caller's behalf is not visible to appflow DescribeFlow, which answers 404 instead of describing it.
AWS: Smithy: the Customer Profiles PutIntegration input member FlowDefinition is documented as "The configurations that control how Customer Profiles retrieves data from the source, Amazon AppFlow. Customer Profiles uses this information to create an AppFlow flow on behalf of customers." So after a successful PutIntegration carrying a FlowDefinition, the named flow exists as a real AppFlow resource in the account, and appflow DescribeFlow (POST /describe-flow, http code 200, errors InternalServerException 500 / ResourceNotFoundException 404) answers 200 with the flow's full definition: flowArn, flowName and description as given in the FlowDefinition, flowStatus (Active for a flow created and activated by the integration), schemaVersion, kmsArn (the integration's KMS key), createdAt/lastUpdatedAt/createdBy/lastUpdatedBy, metadataCatalogConfig, tasks, triggerConfig, tags, the sourceFlowConfig echoing the S3 source (connectorType S3 with its bucketName/bucketPrefix) and a destinationFlowConfigList whose single entry has connectorType CustomerProfiles with destinationConnectorProperties.CustomerProfiles {domainName, objectTypeName} pointing at the integration's domain and object type.
Emulator: 404 - DescribeFlow does not know the flow, so the entire response body is absent (flowArn, flowName, flowStatus, sourceFlowConfig, destinationFlowConfigList, tasks, triggerConfig, schemaVersion, kmsArn, metadataCatalogConfig and the created/updated metadata are all missing). The appflow and customer-profiles state are not joined: PutIntegration does not register an AppFlow flow.
Why: the cross-service contract is broken. A client that sets up an ingestion integration through Customer Profiles and then manages or monitors the generated flow through AppFlow - DescribeFlow to read its status, StartFlow/StopFlow, or reading destinationFlowConfigList to confirm which domain and object type it feeds - is told the flow does not exist, so the integration looks half-created and no flow-level operation can be performed on it.
Fix: the customer-profiles PutIntegration handler must create the AppFlow flow described by its FlowDefinition in the shared appflow state (name, description, source/destination flow configs, tasks, trigger config, kms key, schema version, Active status), and the appflow DescribeFlow handler must resolve flows from that same state.
Traces: cp-put-integration-s3-flow#task#8.

## Evidence
cp-put-integration-s3-flow#task#8 DescribeFlow: expected status 200, got 404. Expected body members all reported missing: $.flowArn, $.flowName (the flow name given to PutIntegration's FlowDefinition), $.flowStatus ('Active'), $.description (the FlowDefinition's description), $.schemaVersion (1), $.kmsArn (the integration's KMS key arn), $.createdAt/$.createdBy/$.lastUpdatedAt/$.lastUpdatedBy (shape-asserted), $.metadataCatalogConfig, $.tasks, $.triggerConfig, $.tags, $.sourceFlowConfig (connectorType 'S3' with sourceConnectorProperties.S3 {bucketName, bucketPrefix 'incoming'}) and $.destinationFlowConfigList (one entry, connectorType 'CustomerProfiles', destinationConnectorProperties.CustomerProfiles {domainName, objectTypeName} naming the integration's domain and object type).
Model basis: Smithy customerprofiles PutIntegration.FlowDefinition documentation ("Customer Profiles uses this information to create an AppFlow flow on behalf of customers"); appflow DescribeFlow http POST /describe-flow code 200 with output members flowArn/flowName/flowStatus/sourceFlowConfig/destinationFlowConfigList/tasks/triggerConfig/schemaVersion/kmsArn/metadataCatalogConfig, errors ResourceNotFoundException(404) and InternalServerException(500).
Not covered by the open issue "AppFlow error message text diverges from AWS wording" (20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording): that one is about the wording of DescribeFlow's 404 for a flow that genuinely does not exist, whereas here the flow does exist and the 404 itself is the defect.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Create a Customer Profiles domain and an object type, and an S3 source bucket.
3. Call Customer Profiles PutIntegration for that domain with a FlowDefinition naming a flow (S3 source config, CustomerProfiles destination pointing at the domain/object type, tasks and trigger config).
4. Call appflow DescribeFlow (POST /describe-flow) with that flowName: the emulator answers 404 instead of 200 with the flow's definition. Fixture cp-put-integration-s3-flow, step task#8.
