Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kafka.create-replicator-tags-without-tag-resource-permission-denied
Issue-Key: iam__kafka.create-replicator-tags-without-tag-resource-permission-denied|run#27|AssertionError|assert denied == expected, f"tagged request: expected {expected!r}, got {denied!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kafka#Kafka
Issue-Commit: dd731f52fa96cc4c66227a518b90407c87980019

# CreateReplicator never authorizes kafka:TagResource for a tagged request: a caller without it reaches request validation instead of being refused AccessDeniedException

> _Note: this issue was identified against the code base at commit `dd731f52fa96cc4c66227a518b90407c87980019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplicator

## Description
ONE net-new root cause, grounded in one failing behavioral check of this run. The check is not marked ALREADY FILED (no scaffold stub) and not OWNED by an open issue.

Cause 1 of 1: a CreateReplicator request that carries Tags is not authorized against kafka:TagResource, so a principal holding only kafka:CreateReplicator passes authorization and is answered by the operation's own request validation.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models CreateReplicator with an optional Tags map and with ForbiddenException/UnauthorizedException in its error set; the tag-on-create permission requirement is documented at https://docs.aws.amazon.com/msk/latest/developerguide/msk-replicator-create-iam-perms.html — tagging a replicator at create time additionally requires kafka:TagResource on the replicator resource. Recorded behavior: when the request carries Tags and the caller's identity-based policy does not allow kafka:TagResource, the call is refused with error code AccessDeniedException and the message 'User: <caller-principal-arn> is not authorized to perform: kafka:TagResource on resource: <replicator-resource-arn> because no identity-based policy allows the kafka:TagResource action'. Fixed text: 'User: ', ' is not authorized to perform: kafka:TagResource on resource: ', ' because no identity-based policy allows the kafka:TagResource action'. Variable parts taken from the request/state: the caller's assumed-role session ARN and the replicator resource ARN the policy is evaluated against. Authorization precedes validation: the identical request WITHOUT Tags, and the identical tagged request from a twin principal that also holds kafka:TagResource, both get past authorization and are then refused by MSK's own validation with BadRequestException and 'Kafka cluster list contains duplicate cluster ARNs. Please ensure all the cluster ARNs are unique.'
Emulator: the tagged request from the principal lacking kafka:TagResource is answered ('BadRequestException', 'Kafka cluster list contains duplicate cluster ARNs. Please ensure all the cluster ARNs are unique.') — exactly the answer the untagged control gets. The tag-on-create permission is never evaluated, so carrying Tags makes no difference to authorization.
Why: a client validating its least-privilege policies here cannot discover that tag-on-create needs a second action. A role that would be refused by real MSK appears to work (it only trips on an unrelated validation error), so a deployment built against the emulator fails in production the first time it tags a replicator; conversely, code branching on AccessDeniedException to prompt for a policy fix never sees it.
Fix: the CreateReplicator handler's authorization step in the kafka crate — when the request carries Tags, evaluate kafka:TagResource against the replicator resource ARN BEFORE the request's own validation, and emit the access-denied refusal with the message template above when no identity-based policy allows it.
Traces: iam__kafka.create-replicator-tags-without-tag-resource-permission-denied.

## Evidence
Behavioral replay simparity-behavioral-aws-v1 against the emulator built from this checkout (220/277 passed).

[mismatch] iam__kafka.create-replicator-tags-without-tag-resource-permission-denied
  AssertionError: tagged request: expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<caller-role>/replicator-caller is not authorized to perform: kafka:TagResource on resource: arn:aws:kafka:<region>:<account>:replicator/* because no identity-based policy allows the kafka:TagResource action'), got ('BadRequestException', 'Kafka cluster list contains duplicate cluster ARNs. Please ensure all the cluster ARNs are unique.')

The check establishes both controls before asserting: the same request without Tags, and the same tagged request from a twin role that also holds kafka:TagResource, must both reach validation and answer BadRequestException / 'Kafka cluster list contains duplicate cluster ARNs. Please ensure all the cluster ARNs are unique.'. Only the tagged request from the role lacking kafka:TagResource must be refused.

Requirement vs per-run values: required are error code AccessDeniedException and the message's fixed text around the action name kafka:TagResource, with the caller principal ARN and the replicator resource ARN taken from the request/policy. NOT requirements: the generated role names, the session name, the account id, the region, or the uuid cluster ARN of any single run.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with kafka, iam and sts mounted.
2. Create a service-execution role trusted by kafka.amazonaws.com, and a caller role whose policy allows kafka:CreateReplicator on arn:<partition>:kafka:<region>:<account>:replicator/*, kafka:DescribeClusterV2, kafka:GetBootstrapBrokers and iam:PassRole on the execution role — but NOT kafka:TagResource. Create a twin role identical plus kafka:TagResource.
3. Assume the caller role and call CreateReplicator WITHOUT Tags (two KafkaClusters entries naming the same cluster ARN). Assert it reaches validation: BadRequestException / 'Kafka cluster list contains duplicate cluster ARNs. Please ensure all the cluster ARNs are unique.'
4. Repeat the identical call WITH Tags={'sim2real':'tag-permission'}. Assert AccessDeniedException and the message 'User: <assumed-role session arn> is not authorized to perform: kafka:TagResource on resource: arn:<partition>:kafka:<region>:<account>:replicator/* because no identity-based policy allows the kafka:TagResource action', and that no replicator with that name exists.
5. Repeat the tagged call as the twin role and assert it again reaches validation with the BadRequestException above.
6. Re-replay iam__kafka.create-replicator-tags-without-tag-resource-permission-denied.
