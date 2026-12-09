Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch.deploy-anomaly-detector-metric-characteristics-replacement-leaves-no-detector cloudformation__cloudwatch.deploy-dashboard-empty-tag-value-rejected
Issue-Key: cloudformation__cloudwatch.deploy-anomaly-detector-metric-characteristics-replacement-leaves-no-detector|_physical_id#11|AssertionError|assert re.match(r"^Band-[A-Za-z0-9]{8,}$", pid), (
Issue-Key: cloudformation__cloudwatch.deploy-dashboard-empty-tag-value-rejected|run#7|AssertionError|assert status == "ROLLBACK_COMPLETE", f"an empty tag Value ended {status!r}"
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudformation__cloudwatch: 2 net-new causes — an AnomalyDetector's physical resource id is the generic '<stack>-<logical>-<digits>' name, and a Dashboard with an empty tag Value reaches CREATE_COMPLETE instead of failing the stack

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the CloudFormation handlers for AWS::CloudWatch resource types. Each is independent; re-replay the check id listed with it.

Cause 1 of 2: the PhysicalResourceId CloudFormation assigns an AWS::CloudWatch::AnomalyDetector falls through to the emulator's generic generated-name template.
AWS:      Recorded behavior only (a resource's physical id is not expressed in the Smithy API model; DescribeStackResource returns StackResourceDetail.PhysicalResourceId as an unconstrained string). For an AnomalyDetector, CloudFormation mints an id made of the resource's own LOGICAL id plus a random suffix it generates — `<LogicalId>-<suffix>`, the suffix being at least 8 alphanumeric characters. It is NOT qualified by the stack name. A replacing update (here, changing MetricCharacteristics) mints a NEW such id, which is how a caller detects that the resource was replaced rather than updated in place.
Emulator: DescribeStackResource reports an id that is not of that shape — the recorded run returned a 51-character value, consistent with the generic `<stack-name>-<LogicalId>-<12 digits>` template the emulator uses for every resource. Open issue 20261109T183935Z-cloudformation-cloudwatch-2-net-new-causes-four-aws.md records the SAME generic-name fallthrough for the detector's Ref value under a different check; it does not carry this check's replay key, and this one reaches the defect through DescribeStackResource on a stack whose detector is then replaced.
Why:      the physical id is the handle a caller uses to reach the resource outside the stack and the only signal that a replacement happened. A stack-qualified generated name is not an anomaly-detector id, so it cannot be used against DescribeAnomalyDetectors/DeleteAnomalyDetector, and because the whole scenario stops here nothing downstream is verified: that a MetricCharacteristics change is predicted as a replacement in a change set, that the replacement leaves CloudWatch with no detector for the metric, and that the stack delete logs no DELETE_FAILED for the resource.
Fix:      the AWS::CloudWatch::AnomalyDetector CloudFormation resource handler's physical-id minting — it must generate `<LogicalId>-<random suffix>` instead of deferring to the generic '<stack>-<logical>-<n>' name generator, and mint a fresh one on a replacing update.
Traces:   cloudformation__cloudwatch.deploy-anomaly-detector-metric-characteristics-replacement-leaves-no-detector.

Cause 2 of 2: a template whose AWS::CloudWatch::Dashboard carries a tag with an empty Value is accepted and deployed.
AWS:      Recorded behavior only. Note that the CloudWatch API itself permits an empty tag value — Smithy (cloudwatch 2010-08-01): Tag.Value targets TagValue with @length(min 0, max 256) — so the refusal is CloudFormation's own tag validation on the resource's Tags property, not the CloudWatch service's. The recording shows CloudFormation refusing it BEFORE provisioning: the stack settles ROLLBACK_COMPLETE, the stack events contain exactly one CREATE_FAILED and it is at the STACK level (LogicalResourceId = the stack name), the Dashboard logical resource produces no events at all, and CloudWatch never holds the dashboard — GetDashboard answers code `ResourceNotFound` with the message `Dashboard <dashboard name> does not exist` (fixed text `Dashboard ` + the requested name + ` does not exist`). The same template with a one-character tag Value deploys to CREATE_COMPLETE and the dashboard carries that tag.
Emulator: the stack with the empty tag Value reaches CREATE_COMPLETE — the tag is never validated, no CREATE_FAILED is recorded and the dashboard is provisioned.
Why:      a template with a malformed tag silently deploys instead of failing fast, so a resource enters the account carrying a tag AWS would have rejected. Tag-driven cost allocation, access control and inventory then disagree between the emulator and AWS, and the rollback path a customer depends on to keep a half-tagged estate from being created is never taken.
Fix:      the CloudFormation template/resource tag validation for AWS::CloudWatch::Dashboard (the Tags property), which must fail the stack at the stack level before the resource handler is invoked, and the rollback that follows it.
Traces:   cloudformation__cloudwatch.deploy-dashboard-empty-tag-value-rejected.

## Evidence
Cause 1 — cloudformation__cloudwatch.deploy-anomaly-detector-metric-characteristics-replacement-leaves-no-detector [mismatch]
expected: DescribeStackResource(LogicalResourceId='Band').StackResourceDetail.PhysicalResourceId matching ^Band-[A-Za-z0-9]{8,}$
actual:   AssertionError: the detector's physical id is not Band-<suffix>: 51 chars
(The check masks the value and reports only its length; 51 characters matches the '<stack-name>-Band-<12 digits>' generic template. The stack itself reached CREATE_COMPLETE and the StackId was a well-formed CloudFormation ARN, so only the physical id diverges.)

Cause 2 — cloudformation__cloudwatch.deploy-dashboard-empty-tag-value-rejected [mismatch]
expected: the stack settles ROLLBACK_COMPLETE, with exactly one CREATE_FAILED event at the stack level, no events for the 'Board' Dashboard resource, and GetDashboard answering ('ResourceNotFound', 'Dashboard <name> does not exist').
actual:   AssertionError: an empty tag Value ended 'CREATE_COMPLETE'

## Steps to Reproduce
Cause 1: CreateStack with a template containing one AWS::CloudWatch::AnomalyDetector under logical id 'Band' (SingleMetricAnomalyDetector with MetricCharacteristics PeriodicSpikes=false). After CREATE_COMPLETE, call DescribeStackResource(StackName=<stack id>, LogicalResourceId='Band') and compare PhysicalResourceId against '<LogicalId>-<random suffix>' ('Band-' plus 8 or more alphanumeric characters). Then UpdateStack with PeriodicSpikes=true and confirm the id changes to a new value of the same shape.
Cause 2: CreateStack with a template containing one AWS::CloudWatch::Dashboard whose Properties include Tags: [{Key: 'stage', Value: ''}]. Observe that the stack reaches CREATE_COMPLETE and the dashboard is created, where AWS fails the stack (one stack-level CREATE_FAILED, no events for the Dashboard resource) and rolls back to ROLLBACK_COMPLETE with GetDashboard answering ResourceNotFound. Re-deploy the same template with Value 'b' to confirm the accepting path still works and the tag is readable via ListTagsForResource on the dashboard ARN.
