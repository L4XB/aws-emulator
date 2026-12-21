Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehubv2-catalog-get-test-template
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehubv2-catalog-get-test-template
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.actions[*]
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="availabilityZone"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="destinationRegion"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="duration"].defaultValue
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="isolatedRegion"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"].maxValues
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: 8f755591bd4460d5716ec5248f15caf38f22f572

# GetTestTemplate publishes wrong action and parameter content for service-owned templates

> _Note: this issue was identified against the code base at commit `8f755591bd4460d5716ec5248f15caf38f22f572`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTestTemplate

## Description
GetTestTemplate answers 200 for every service-owned (AWS-published) test template ARN, but the BODY it projects from the built-in catalog does not carry the content AWS publishes for those templates. Three distinct causes, each on a different catalog row, all in the same published-catalog table. The common fault: the emulator's catalog rows were written with paraphrased wording and with one SHARED parameter row re-used across templates, where AWS publishes per-template wording, per-template defaults and per-template value ceilings, and resolves an action's targeted resource type from the action itself.

This is 3 causes; all 3 must be closed.

Cause 1 of 3 - "Availability Zone: recovery" (aws-az-recovery:rtaz001); fixture resiliencehubv2-catalog-get-test-template, step task#1.
  AWS: recorded behavior only - the Smithy model describes the SHAPE of a published template (TestAction$actionId/description/resourceType, TestTemplateParameter$name/description/type/required/defaultValue/maxValues are all plain String/Integer members with no modeled values; Smithy: GetTestTemplate -> GetTestTemplateResponse$testTemplate -> TestTemplate$actions/parameters), never its CONTENT, so the published content is fixed by the recording alone. The recording shows actions[7] for FIS action id "aws:arc:start-zonal-autoshift" published with description "Shifts traffic to healthy AZs." and resourceType "AWS::ARC::ZonalShiftManagedResource", and the required parameter "availabilityZone" published with description "Choose the AZ to impair during the test."
  Emulator: the same step answers 200 with actions[7].description "Shifts traffic away from the impaired AZ for the resources ARC manages." and actions[7].resourceType "AWS::ElasticLoadBalancingV2::LoadBalancer", and with parameters[name="availabilityZone"].description "Choose the Availability Zone to impair during the test." The resourceType is the load balancer the emulator's FIS action table maps that action id to, not the zonal-shift managed resource the action actually targets.
  Why: a client renders and diffs this catalog and selects a template from it; the zonal-autoshift action is reported as acting on an ELBv2 load balancer rather than on an ARC zonal-shift managed resource, so a caller resolving which resources a test will touch (scoping IAM, pre-flight checks, UI grouping by resource type) reaches the wrong resource class entirely.
  Fix: the published-catalog table and the FIS action resource-type resolution behind it - the action row's description and the action-id -> resource-type mapping, plus the availabilityZone parameter row - not the GetTestTemplate handler, which merely projects them.
  Traces: resiliencehubv2-catalog-get-test-template#task#1.

Cause 2 of 3 - "Multi-Region: isolation" (aws-multi-region-isolation:rtmr001); fixture resiliencehubv2-catalog-get-test-template, step task#3.
  AWS: recorded behavior only (same modeling note as Cause 1). The recording publishes this template's cross-Region actions with wording that names the capability rather than "the targeted ...": actions[1] aws:network:route-table-disrupt-cross-region-connectivity as "Blocks cross-Region traffic from subnets to the destination Region.", actions[2] aws:network:disrupt-vpc-endpoint as "Blocks traffic to cross-Region VPC endpoints to the destination Region.", actions[3] aws:s3:bucket-pause-replication as "Pauses S3 cross-Region replication to the destination Region.", actions[4] aws:dynamodb:global-table-pause-replication as "Pauses DynamoDB global table replication.", actions[5] aws:memorydb:multi-region-cluster-pause-replication as "Pauses MemoryDB multi-Region cluster replication." It also publishes a DIFFERENT "duration" defaultValue and different "dependencies"/"destinationRegion"/"isolatedRegion" descriptions for THIS template than the emulator serves.
  Emulator: answers 200 with the paraphrased per-action wording ("Blocks cross-Region traffic from the targeted subnets to the destination Region.", "Blocks traffic to the targeted VPC endpoints in the destination Region.", "Pauses replication of the targeted buckets to the destination Region.", "Pauses replication of the targeted global tables to the destination Region.", "Pauses replication of the targeted multi-Region clusters to the destination Region."), and with the SHARED duration/dependencies rows - so parameters[name="duration"].defaultValue, parameters[name="dependencies"].description, parameters[name="destinationRegion"].description and parameters[name="isolatedRegion"].description all diverge on this template. duration does NOT diverge on the AZ-recovery template (Cause 1), which is the evidence that the default is per-template in AWS and must not come from one shared constant.
  Why: the five diverging action descriptions are what a client shows an operator before they authorise a fault injection against a production Multi-Region service, and the duration default is the value a client pre-fills a CreateTest request with - a caller that accepts the offered default submits a run of the wrong length.
  Fix: the published-catalog table - give the Multi-Region isolation row its own action descriptions and its own duration/dependencies/destinationRegion/isolatedRegion parameter rows instead of referencing the crate-wide shared parameter and shared dependency-traffic action constants.
  Traces: resiliencehubv2-catalog-get-test-template#task#3.

Cause 3 of 3 - "Multi-Region: recovery" (aws-multi-region-recovery:rtmr002); fixture resiliencehubv2-catalog-get-test-template, step task#4.
  AWS: recorded behavior only (same modeling note as Cause 1). The recording publishes this template's "dependencies" parameter with description "DNS domain names for critical dependencies. Defaults to 1 hard dependency if dependency discovery is enabled." and maxValues 20.
  Emulator: answers 200 with parameters[name="dependencies"].description "DNS domain names to block. Auto-populated from dependency discovery if enabled." and parameters[name="dependencies"].maxValues 40 - the single shared dependencies row, whose ceiling is double the published one.
  Why: maxValues is not cosmetic - it is the per-template ceiling a client enforces on a dependencies value list before calling CreateTest/UpdateTest, and the ceiling the service itself holds a test's parameter map to. Serving 40 where AWS publishes 20 makes the emulator accept a 21..40-element dependencies list that AWS refuses, so a client is validated against a limit that does not exist in production.
  Fix: the published-catalog table and the parameter-value validation that reads maxValues from it - give this template its own dependencies row (description and maxValues 20) rather than sharing one across all templates.
  Traces: resiliencehubv2-catalog-get-test-template#task#4.

Not covered by any open issue: the only other open resiliencehubv2 issue is "resiliencehubv2 TagResource empty response omits the Content-Length header", which is a different operation and a header defect.

## Evidence
Replay of trace set simparity-wire-aws-v1: 159 steps, 145 passed, 14 mismatched, score 91.2%. All three divergence clusters below are verdict=mismatch, expected_status 200 / actual_status 200, service=resiliencehubv2, operation=GetTestTemplate, fixture resiliencehubv2-catalog-get-test-template, stub_path empty and owned_by empty (neither already filed).

Cause 1 - step task#1:
  $.testTemplate.actions[7]: expected {'actionId': 'aws:arc:start-zonal-autoshift', 'description': 'Shifts traffic to healthy AZs.', 'resourceType': 'AWS::ARC::ZonalShiftManagedResource'}
                             got      {'actionId': 'aws:arc:start-zonal-autoshift', 'description': 'Shifts traffic away from the impaired AZ for the resources ARC manages.', 'resourceType': 'AWS::ElasticLoadBalancingV2::LoadBalancer'}
  $.testTemplate.parameters[name="availabilityZone"].description: expected 'Choose the AZ to impair during the test.', got 'Choose the Availability Zone to impair during the test.'

Cause 2 - step task#3 (diverging keys per the cluster: $.testTemplate.actions[1..5], parameters[name="dependencies"].description, parameters[name="destinationRegion"].description, parameters[name="duration"].defaultValue, parameters[name="isolatedRegion"].description):
  actions[1] aws:network:route-table-disrupt-cross-region-connectivity: expected 'Blocks cross-Region traffic from subnets to the destination Region.', got 'Blocks cross-Region traffic from the targeted subnets to the destination Region.'
  actions[2] aws:network:disrupt-vpc-endpoint: expected 'Blocks traffic to cross-Region VPC endpoints to the destination Region.', got 'Blocks traffic to the targeted VPC endpoints in the destination Region.'
  actions[3] aws:s3:bucket-pause-replication: expected 'Pauses S3 cross-Region replication to the destination Region.', got 'Pauses replication of the targeted buckets to the destination Region.'
  actions[4] aws:dynamodb:global-table-pause-replication: expected 'Pauses DynamoDB global table replication.', got 'Pauses replication of the targeted global tables to the destination Region.'
  actions[5] aws:memorydb:multi-region-cluster-pause-replication: expected 'Pauses MemoryDB multi-Region cluster replication.', got 'Pauses replication of the targeted multi-Region clusters to the destination Region.'
  (the cluster's detail string is truncated at actions[5]; the remaining diverging members are the four parameter keys named in its divergence_key, including parameters[name="duration"].defaultValue, which the emulator serves as '30' from the shared duration row)

Cause 3 - step task#4:
  $.testTemplate.parameters[name="dependencies"].description: expected 'DNS domain names for critical dependencies. Defaults to 1 hard dependency if dependency discovery is enabled.', got 'DNS domain names to block. Auto-populated from dependency discovery if enabled.'
  $.testTemplate.parameters[name="dependencies"].maxValues: expected 20, got 40

Source of the served content (for the fixer, not a patch):
  services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/state/test_template_catalog.rs:286 TEST_TEMPLATE_CATALOG rows
  :198-201 aws:arc:start-zonal-autoshift description (Cause 1)
  :61-68 AVAILABILITY_ZONE parameter row (Cause 1)
  :229-261 MULTI_REGION_ISOLATION_ACTIONS (Cause 2)
  :34-41 DURATION shared parameter row (Cause 2)
  :48-56 DEPENDENCIES shared parameter row, max_values 40 (Causes 2 and 3)
  resourceType is NOT stored on the row: it is resolved per action id by state::fis_action_resource_type from FIS_ACTION_CATALOG (Cause 1)
  Projection path: src/ops/get_test_template.rs:187-211 -> state::catalog_template / state::to_test_template

Step task#2 ("Dependency validation" template) PASSED in the same fixture, so the handler, routing and serializer are correct and only the catalog content diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture resiliencehubv2-catalog-get-test-template from trace set simparity-wire-aws-v1.
2. Cause 1 - step task#1: GET /v2/get-test-template?testTemplateArn=<service-owned ARN for aws-az-recovery:rtaz001>. Response is 200; read $.testTemplate.actions[7] and $.testTemplate.parameters[name="availabilityZone"].description and compare to the recorded published content.
3. Cause 2 - step task#3: GET /v2/get-test-template?testTemplateArn=<service-owned ARN for aws-multi-region-isolation:rtmr001>. Response is 200; compare $.testTemplate.actions[1] through actions[5] descriptions and the dependencies/destinationRegion/isolatedRegion descriptions and duration defaultValue.
4. Cause 3 - step task#4: GET /v2/get-test-template?testTemplateArn=<service-owned ARN for aws-multi-region-recovery:rtmr002>. Response is 200; compare $.testTemplate.parameters[name="dependencies"].description and .maxValues (served 40, published 20).
5. Re-replay all three steps plus task#2 (which currently passes and must keep passing) after the fix.
