Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehubv2-catalog-get-test-template
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehubv2-catalog-get-test-template
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.actions[*]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="availabilityZone"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="availabilityZone"].required
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="duration"].defaultValue
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="duration"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="region"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"].maxValues
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="region"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="destinationRegion"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="isolatedRegion"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="impairedRegion"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="recoveryRegion"]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="regionSwitchPlan"]
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: 0ce43f3add2f0bcbdf9a5ad490bf1193417232c4

# resiliencehubv2 GetTestTemplate serves a placeholder test-template catalog

> _Note: this issue was identified against the code base at commit `0ce43f3add2f0bcbdf9a5ad490bf1193417232c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTestTemplate

## Description
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout found FOUR net-new causes, all on GetTestTemplate reads of the SERVICE-OWNED test-template catalog. Every cluster reported stub_path="" and owned_by=[]: no unimplemented operation blocks them and no open issue carries their replay keys. (The one open resiliencehubv2 issue, "resiliencehubv2 TagResource empty response omits the Content-Length header", 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length.md, is about empty-response framing on TagResource and says nothing about the template catalog.)

Shared fault: the emulator returns HTTP 200 for each catalog template, but the `testTemplate` body is projected from a PLACEHOLDER catalog. Each published template is given a single invented fault action instead of the action list AWS publishes for it (and two different templates are even given the SAME one-element action list), and each template's `parameters` schema is re-worded, missing members and missing the `defaultValue`/`maxValues`/`required` facets AWS publishes. The status, the ARN shape and the envelope are correct in all four steps — only the catalog CONTENT diverges. Because the same catalog rows are what CreateTest/UpdateTest validate a test's parameter map against, the divergence is not cosmetic: it changes which parameter names are accepted, which are required, and what a test defaults to.

=== Cause 1 of 4: the "Availability Zone: recovery" template is served with one invented action instead of the published action list, and a re-worded parameter schema ===
AWS: Smithy GetTestTemplate (GET /v2/get-test-template, input testTemplateArn -> ServiceOwnedArn @httpQuery @required @length min 31 @pattern ^arn:...$, optional testTemplateVersion @pattern ^[1-9][0-9]{0,9}$; output testTemplate -> TestTemplate @required; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). TestTemplate$actions -> TestActionList of TestAction { actionId @required, description, resourceType @required, ... }; TestTemplate$parameters -> TestTemplateParameterList of TestTemplateParameter { name @required, description, type @required (STRING|STRING_LIST|INTEGER), required @required, defaultValue, maxValues }. The CONTENT of a service-owned row is recorded behavior only: the recording shows AWS answering the Availability Zone recovery template with a MULTI-action list, in order - aws:ec2:stop-instances (AWS::EC2::Instance), aws:ec2:api-insufficient-instance-capacity-error (AWS::IAM::Role), aws:ec2:asg-insufficient-instance-capacity-error (AWS::AutoScaling::AutoScalingGroup), aws:network:disrupt-connectivity (AWS::EC2::Subnet), aws:rds:failover-db-cluster (AWS::RDS::DBCluster), aws:elasticache:replicationgroup-interrupt-az-power (AWS::ElastiCache::ReplicationGroup), aws:ebs:pause-volume-io (AWS::EC2::Volume), aws:arc:start-zonal-autoshift ... - each with the published description of what that FIS action does, plus a parameter schema whose availabilityZone carries its published description and required flag and whose duration carries a defaultValue and its published description.
Emulator: answers 200 with exactly ONE action, aws:az:power-interruption / AWS::EC2::Subnet / "Interrupts power to the subnets in the targeted Availability Zone.", so actions[0] is a different action and actions[1..] are absent entirely; the parameter entries differ in description text, in availabilityZone.required and in duration.defaultValue (absent).
Why: a client that reads this template to see which faults a test will inject, to render the blast radius, or to decide whether a resource type is in scope, is shown one synthetic power-interruption action instead of the eight-action AZ impairment AWS runs - it under-reports what the test does to EC2, EBS, RDS, ElastiCache and ARC resources. A client that configures a test from the schema loses duration's default and sees availabilityZone's requiredness inverted, so a request AWS accepts (or rejects) is rejected (or accepted) here.
Fix: the service-owned catalog data, not the handler: the AZ_RECOVERY_ACTIONS and AZ_RECOVERY_PARAMETERS tables the catalog row points at, which the read projects through crate::state::to_test_template. The GetTestTemplate handler's resolution order and its 404 paths are correct and must not change.
Traces: resiliencehubv2-catalog-get-test-template#task#1.

=== Cause 2 of 4: the "Dependency validation" template's parameter schema is re-worded and drops maxValues and defaultValue ===
AWS: same operation and the same TestTemplateParameter shape as Cause 1 (defaultValue and maxValues are modelled members of it). Recorded behavior: AWS publishes region with the description "Choose a Region in your service to validate dependencies during the test.", dependencies with "DNS domain names to block. Auto-populated from dependency discovery if enabled." and maxValues 40, and duration with defaultValue "30" and the description "Duration of the impairment in minutes." The description strings are fixed service-owned catalog text (the ARNs carry the `aws` account segment, so no per-run value appears in them); the numeric facets 40 and "30" are the published ceiling and default of the template, not values of one run.
Emulator: answers 200, but re-words every description ("The Region whose dependencies the test impairs.", "The dependencies of the service to impair during the test.", "The number of minutes the test impairs the dependencies for.") and omits dependencies.maxValues and duration.defaultValue altogether.
Why: a console or SDK caller rendering the catalog shows text AWS does not publish, and a caller that builds a request from the schema has no ceiling on how many dependencies may be named (AWS caps the member at 40) and no default duration, so it either sends an over-long list AWS would refuse or omits a duration the emulator then treats as unset.
Fix: the DEPENDENCY_VALIDATION_PARAMETERS table in the catalog data - restore the published wording verbatim and populate max_values for dependencies and the default value for duration (the TestTemplateParameterSpec row currently sets max_values: None and has no default field at all, so the spec struct needs the default_value facet to be representable).
Traces: resiliencehubv2-catalog-get-test-template#task#2.

=== Cause 3 of 4: the "Multi-Region: isolation" template is served with one action and a two-parameter schema instead of the published nine actions and its own parameters ===
AWS: same operation/shape as Cause 1. Recorded behavior: AWS answers this template with nine actions, in order - aws:network:transit-gateway-disrupt-cross-region-connectivity (AWS::EC2::TransitGateway), aws:network:route-table-disrupt-cross-region-connectivity (AWS::EC2::Subnet), aws:network:disrupt-vpc-endpoint (AWS::EC2::VPCEndpoint), aws:s3:bucket-pause-replication (AWS::S3::Bucket), aws:dynamodb:global-table-pause-replication (AWS::DynamoDB::GlobalTable), aws:memorydb:multi-region-cluster-pause-replication (AWS::MemoryDB::MultiRegionCluster), aws:ssm:send-command (AWS::EC2::Instance), aws:ecs:task-network-packet-loss (AWS::ECS::Task), ... - and with a parameter schema that includes destinationRegion, isolatedRegion and dependencies beside region and duration (duration again carrying its published defaultValue and description).
Emulator: answers 200 with the single invented action aws:network:route-table-disrupt-cross-region-connectivity / AWS::EC2::Subnet / "Disrupts connectivity from the targeted subnets to another Region." and with only the generic region+duration pair, so destinationRegion, isolatedRegion and dependencies are absent and duration has no defaultValue.
Why: the isolation test's whole point is which cross-Region replication and connectivity paths get cut; a client is shown one subnet route-table action and cannot see that S3, DynamoDB, MemoryDB and VPC-endpoint replication are paused. Worse, a client that configures the test cannot supply destinationRegion or isolatedRegion at all - the emulator's CreateTest validates against this same schema, so the parameter names AWS requires are rejected as unknown.
Fix: the catalog row for this template must stop sharing CROSS_REGION_CONNECTIVITY_ACTIONS / REGION_AND_DURATION_PARAMETERS with the recovery row and carry its own published action list and parameter schema.
Traces: resiliencehubv2-catalog-get-test-template#task#3.

=== Cause 4 of 4: the "Multi-Region: recovery" template is served with the wrong (shared) action list and none of its own parameters ===
AWS: same operation/shape as Cause 1. Recorded behavior: AWS answers this template with the actions aws:ssm:send-command (AWS::EC2::Instance, "Drops traffic from EC2 instances to the selected dependencies."), aws:ecs:task-network-packet-loss (AWS::ECS::Task) and aws:eks:pod-network-packet-loss (AWS::EKS::Pod), and with a parameter schema of impairedRegion (required, maxValues 1, "Choose the Region to impair during the test."), recoveryRegion (required, maxValues 1, "Choose the Region to recover during the test."), regionSwitchPlan (not required, maxValues 1, "Choose a Region Switch Plan from ARC to execute during the test.") and dependencies, plus duration's published defaultValue and description.
Emulator: answers 200 with the same single aws:network:route-table-disrupt-cross-region-connectivity / AWS::EC2::Subnet action it serves for the isolation template - so actions[0] is wrong and is additionally reported as `extra` - and with only region+duration: impairedRegion, recoveryRegion, regionSwitchPlan and dependencies are all missing.
Why: the two Multi-Region templates are indistinguishable to a client, which defeats selecting between isolation and recovery; and a recovery test cannot be configured at all, because the two REQUIRED parameters AWS publishes (impairedRegion, recoveryRegion) and the optional ARC regionSwitchPlan do not exist in the emulator's schema, so a correct CreateTest request is refused while one naming the emulator's generic `region` is accepted.
Fix: give this catalog row its own published action list and parameter schema instead of reusing the isolation row's, in the same catalog data tables.
Traces: resiliencehubv2-catalog-get-test-template#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score 90.6%, 16 fixtures replayed, 159 steps: 144 passed, 15 mismatched, 0 errored, 0 blocked, 4 divergence clusters). ALL four clusters are fixture resiliencehubv2-catalog-get-test-template, operation GetTestTemplate, verdict mismatch, expected_status 200 / actual_status 200 (the status AGREES everywhere - the divergence is the response body), stub_path="", owned_by=[], affected_count=1 each.

Cause 1 - step task#1, divergence_key `service=resiliencehubv2|GetTestTemplate|status=200->200|keys=$.testTemplate.actions[0..7],$.testTemplate.parameters[...]`:
  $.testTemplate.actions[0]: expected {actionId: 'aws:ec2:stop-instances', description: 'Stops instances in the impaired AZ and restarts them 5 minutes before the end.', resourceType: 'AWS::EC2::Instance'}; got {actionId: 'aws:az:power-interruption', description: 'Interrupts power to the subnets in the targeted Availability Zone.', resourceType: 'AWS::EC2::Subnet'}
  $.testTemplate.actions[1]: expected aws:ec2:api-insufficient-instance-capacity-error / 'Blocks new instance launches in the impaired AZ.' / AWS::IAM::Role; got None
  $.testTemplate.actions[2]: expected aws:ec2:asg-insufficient-instance-capacity-error / 'Prevents Auto Scaling from provisioning capacity in the AZ.' / AWS::AutoScaling::AutoScalingGroup; got None
  $.testTemplate.actions[3]: expected aws:network:disrupt-connectivity / 'Blocks traffic entering and leaving the subnet, and blocks access to S3 Express One Zone directory buckets if present.' / AWS::EC2::Subnet; got None
  $.testTemplate.actions[4]: expected aws:rds:failover-db-cluster / 'Fails over the cluster if the writer is in the impaired AZ.' / AWS::RDS::DBCluster; got None
  $.testTemplate.actions[5]: expected aws:elasticache:replicationgroup-interrupt-az-power / 'Terminates cache nodes in the impaired AZ without replacement for the duration.' / AWS::ElastiCache::ReplicationGroup; got None
  $.testTemplate.actions[6]: expected aws:ebs:pause-volume-io / 'Pauses I/O on half of the durable EBS volumes, at least one, in the impaired AZ during the recovery phase, after instances restart.' / AWS::EC2::Volume; got None
  $.testTemplate.actions[7]: expected aws:arc:start-zonal-autoshift...; got None
  plus parameters[name="availabilityZone"].description, .required, parameters[name="duration"].defaultValue, .description and parameters[name="region"] in the cluster's key list.

Cause 2 - step task#2:
  $.testTemplate.parameters[name="region"].description: value_mismatch - expected 'Choose a Region in your service to validate dependencies during the test.', got 'The Region whose dependencies the test impairs.'
  $.testTemplate.parameters[name="dependencies"].description: value_mismatch - expected 'DNS domain names to block. Auto-populated from dependency discovery if enabled.', got 'The dependencies of the service to impair during the test.'
  $.testTemplate.parameters[name="dependencies"].maxValues: missing - expected 40, got None
  $.testTemplate.parameters[name="duration"].defaultValue: missing - expected '30', got None
  $.testTemplate.parameters[name="duration"].description: value_mismatch - expected 'Duration of the impairment in minutes.', got 'The number of minutes the test impairs the dependencies for.'

Cause 3 - step task#3:
  $.testTemplate.actions[0]: expected aws:network:transit-gateway-disrupt-cross-region-connectivity / 'Blocks cross-Region traffic via Transit Gateway peering to the destination Region.' / AWS::EC2::TransitGateway; got aws:network:route-table-disrupt-cross-region-connectivity / 'Disrupts connectivity from the targeted subnets to another Region.' / AWS::EC2::Subnet
  $.testTemplate.actions[1..8]: expected aws:network:route-table-disrupt-cross-region-connectivity (AWS::EC2::Subnet), aws:network:disrupt-vpc-endpoint (AWS::EC2::VPCEndpoint), aws:s3:bucket-pause-replication (AWS::S3::Bucket), aws:dynamodb:global-table-pause-replication (AWS::DynamoDB::GlobalTable), aws:memorydb:multi-region-cluster-pause-replication (AWS::MemoryDB::MultiRegionCluster), aws:ssm:send-command (AWS::EC2::Instance), aws:ecs:task-network-packet-loss (AWS::ECS::Task), ...; got None for every one
  key list also names parameters[name="dependencies"], [name="destinationRegion"], [name="isolatedRegion"], [name="region"] and parameters[name="duration"].defaultValue/.description.

Cause 4 - step task#4:
  $.testTemplate.actions[0]: expected aws:ssm:send-command / 'Drops traffic from EC2 instances to the selected dependencies.' / AWS::EC2::Instance; got aws:network:route-table-disrupt-cross-region-connectivity / 'Disrupts connectivity from the targeted subnets to another Region.' / AWS::EC2::Subnet (reported both as a value mismatch at [0] and as `extra`)
  $.testTemplate.actions[1]: expected aws:ecs:task-network-packet-loss / AWS::ECS::Task; got None
  $.testTemplate.actions[2]: expected aws:eks:pod-network-packet-loss / AWS::EKS::Pod; got None
  $.testTemplate.parameters[name="impairedRegion"]: missing - expected {description: 'Choose the Region to impair during the test.', maxValues: 1, name: 'impairedRegion', required: true, type: 'STRING'}, got None
  $.testTemplate.parameters[name="recoveryRegion"]: missing - expected {description: 'Choose the Region to recover during the test.', maxValues: 1, name: 'recoveryRegion', required: true, type: 'STRING'}, got None
  $.testTemplate.parameters[name="regionSwitchPlan"]: missing - expected {description: 'Choose a Region Switch Plan from ARC to execute during the test.', maxValues: 1, name: 'regionSwitchPlan', required: false, type: 'STRING'}, got None
  $.testTemplate.parameters[name="dependencies"]: missing; parameters[name="region"] and parameters[name="duration"].defaultValue/.description also in the key list.

Model evidence (services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json, service NGRHServiceCore, sdkId resiliencehubv2, protocol restJson1):
- GetTestTemplate: GET /v2/get-test-template, 200; input {testTemplateArn: ServiceOwnedArn @httpQuery @required @length min 31 @pattern ^arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):...$, testTemplateVersion: TestTemplateVersionId @httpQuery @pattern ^[1-9][0-9]{0,9}$}; output {testTemplate: TestTemplate @required}; errors AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400); readonly.
- TestTemplate members include parameters -> TestTemplateParameterList and actions -> TestActionList.
- TestAction {actionId: String @required, description: String, resourceType: String @required, actionName, parameters, startAfter} - so description and resourceType are modelled, serializable members and their absence/mismatch is a body defect, not a framing one.
- TestTemplateParameter {name @required, description, type: ParameterType @required (STRING|STRING_LIST|INTEGER), required: Boolean @required, defaultValue: String, maxValues: Integer} - defaultValue and maxValues ARE modelled members, so omitting them is dropping modelled data, not an unmodelled extra.

Code citations (the catalog data the read projects from):
- services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/state.rs:1243-1289 - TEST_TEMPLATE_CATALOG, the four service-owned rows.
- state.rs:1178-1182 - AZ_RECOVERY_ACTIONS, a ONE-element list (Cause 1).
- state.rs:1187-1191 - CROSS_REGION_CONNECTIVITY_ACTIONS, a ONE-element list SHARED by the isolation row (state.rs:1274) and the recovery row (state.rs:1285) (Causes 3 and 4).
- state.rs:1124-1139 - REGION_AND_DURATION_PARAMETERS, the generic two-parameter schema shared by both Multi-Region rows (Causes 3 and 4).
- state.rs:1147-1171 - DEPENDENCY_VALIDATION_PARAMETERS, with max_values: None on dependencies and no default for duration (Cause 2).
- state.rs:~1080-1115 - AZ_RECOVERY_PARAMETERS (Cause 1).
- services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/ops/get_test_template.rs:145-212 - the handler; it resolves custom templates then crate::state::catalog_template and projects through crate::state::to_test_template. Its control flow matches AWS and is NOT the defect.

No per-run value is part of any of these requirements: the template ARNs' Region segment, createdAt/updatedAt timestamps and request ids differ every run. The requirements are the action ids, their resource types and published descriptions, and the parameter names, types, required flags, maxValues and defaultValue of each published template.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 and inspect fixture resiliencehubv2-catalog-get-test-template, steps task#1, task#2, task#3 and task#4.
3. Directly: GET /v2/list-test-templates to obtain the four service-owned template ARNs (arn:aws:<resiliencehub-ns>:<region>:aws:test-template/aws-az-recovery:rtaz001, .../aws-dependency-validation:rtdep001, .../aws-multi-region-isolation:rtmr001, .../aws-multi-region-recovery:rtmr002).
4. For each ARN, GET /v2/get-test-template?testTemplateArn=<arn> and compare the response's testTemplate.actions and testTemplate.parameters with the recorded AWS response for that template.
   - aws-az-recovery:rtaz001 returns one action (aws:az:power-interruption) where AWS returns the eight-action AZ impairment list.
   - aws-dependency-validation:rtdep001 returns re-worded parameter descriptions and no dependencies.maxValues / duration.defaultValue.
   - aws-multi-region-isolation:rtmr001 and aws-multi-region-recovery:rtmr002 return the SAME single action and the SAME region+duration parameter pair, so the two templates are indistinguishable; neither carries impairedRegion/recoveryRegion/regionSwitchPlan or destinationRegion/isolatedRegion/dependencies.
5. Knock-on check: POST /v2/create-test naming aws-multi-region-recovery:rtmr002 with the parameter map AWS requires ({"impairedRegion": ..., "recoveryRegion": ...}) - the emulator refuses those names because it validates against the same placeholder schema, while a map naming only the generic `region` is accepted.
