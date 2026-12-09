Issue-Source: trace-sweep-divergence
Issue-Trace: batch-get-deployments-requires-an-id
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-get-deployments-requires-an-id codedeploy-batch-get-deployment-groups-input-validation-errors codedeploy-deployment-config-name-required codedeploy-zonal-deployment-config-validation codedeploy-get-deployment-without-deployment-id-refused codedeploy-list-application-revisions-empty-bucket-filter codedeploy-list-application-revisions-invalid-application-name codedeploy-list-application-revisions-invalid-deployed-filter codedeploy-list-revisions-malformed-next-token-rejected codedeploy-list-revisions-unknown-sort-column-rejected codedeploy-list-revisions-unknown-sort-order-rejected codedeploy-list-deployment-configs-unissued-next-token codedeploy-register-application-revision-empty-content-refused codedeploy-register-application-revision-without-revision-refused codedeploy-register-revision-overlong-application-name-rejected codedeploy-deployment-config-in-use-by-group custom-deployment-config-in-use-by-group
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|BatchGetDeployments|4xx->4xx|$.message
Issue-Key: codedeploy|BatchGetDeploymentGroups|4xx->4xx|$.message
Issue-Key: codedeploy|CreateDeploymentConfig|4xx->4xx|$.message
Issue-Key: codedeploy|GetDeploymentConfig|4xx->4xx|$.message
Issue-Key: codedeploy|GetDeployment|4xx->4xx|$.message
Issue-Key: codedeploy|ListApplicationRevisions|4xx->4xx|$.message
Issue-Key: codedeploy|ListDeploymentConfigs|4xx->4xx|$.message
Issue-Key: codedeploy|RegisterApplicationRevision|4xx->4xx|$.message
Issue-Key: codedeploy|DeleteDeploymentConfig|4xx->4xx|$.message
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy required-input and filter refusals carry reworded messages instead of AWS's text

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetDeployments

## Description
This bundle has 9 causes, all one shared fault: the emulator raises the RIGHT status (400) and the right error class for a missing required input, an empty filter, a bad continuation token or an in-use resource, but words the message itself differently from CodeDeploy. The error message is part of the contract, so each of these is a divergence; the nine differ by operation and by which message template must be corrected, so all nine must be closed.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006). Every error below is modeled httpError 400, errorKind client. CodeDeploy's required-input messages are fixed sentences with no interpolation; its in-use and continuation-token messages have named variable parts, called out per cause.

Cause 1 of 9 — BatchGetDeployments with an empty/absent deploymentIds. AWS: Smithy BatchGetDeployments.deploymentIds is @required (DeploymentsList); error DeploymentIdRequiredException, 400; message exactly 'At least one deployment Id is required' (fixed text, no variables). Emulator: 400 with 'Deployment ID is missing'. Fix: the BatchGetDeployments input validation. Traces: batch-get-deployments-requires-an-id#task#1 (cluster also covers task#2).

Cause 2 of 9 — BatchGetDeploymentGroups with an empty/absent deploymentGroupNames. AWS: Smithy BatchGetDeploymentGroups.deploymentGroupNames is @required; error DeploymentGroupNameRequiredException, 400; message exactly 'At least one Deployment Group name is required' (fixed text). Note this is the batch-specific wording — the single-resource operations use 'Deployment Group name is missing'. Emulator: 400 with 'Deployment Group name is missing', i.e. the singular form. Fix: the BatchGetDeploymentGroups input validation. Traces: codedeploy-batch-get-deployment-groups-input-validation-errors#task#2 (cluster also covers task#3 and task#4).

Cause 3 of 9 — CreateDeploymentConfig with deploymentConfigName absent. AWS: Smithy CreateDeploymentConfig.deploymentConfigName is @required; error DeploymentConfigNameRequiredException, 400; message exactly 'Deployment Config name is missing' — AWS abbreviates it to 'Config'. Emulator: 400 with 'Deployment configuration name is missing' (expanded word). Fix: the CreateDeploymentConfig input validation. Traces: codedeploy-deployment-config-name-required#task#1 (cluster also covers codedeploy-zonal-deployment-config-validation#task#4).

Cause 4 of 9 — GetDeploymentConfig with deploymentConfigName absent. AWS: Smithy GetDeploymentConfig.deploymentConfigName is @required; error DeploymentConfigNameRequiredException, 400; message exactly 'Deployment Config name is missing'. Emulator: 400 with 'Deployment configuration name is missing'. Fix: the GetDeploymentConfig input validation. Traces: codedeploy-deployment-config-name-required#task#2.

Cause 5 of 9 — GetDeployment with deploymentId absent. AWS: Smithy GetDeployment.deploymentId is @required; error DeploymentIdRequiredException, 400; message exactly 'DeploymentId is required' (fixed text, one word, no space). Emulator: 400 with 'Deployment ID is missing'. Note this differs from cause 1's wording even though both are DeploymentIdRequiredException: the batch form says 'At least one deployment Id is required', the single form 'DeploymentId is required'. Fix: the GetDeployment input validation. Traces: codedeploy-get-deployment-without-deployment-id-refused#task#1.

Cause 6 of 9 — ListApplicationRevisions with an empty s3Bucket filter. AWS: Smithy ListApplicationRevisions.s3Bucket -> S3Bucket, with modeled errors BucketNameFilterRequiredException and InvalidBucketNameFilterException (both 400). An s3Bucket present but empty is refused with the fixed message 'S3 bucket name filter is specified but missing'. Emulator: 400 with 'The bucket name filter was specified in an invalid format: it names no bucket'. Fix: the ListApplicationRevisions filter validation. Traces: codedeploy-list-application-revisions-empty-bucket-filter#task#2 (cluster also covers codedeploy-list-application-revisions-invalid-application-name#task#1 and #task#2, codedeploy-list-application-revisions-invalid-deployed-filter#task#2, codedeploy-list-revisions-malformed-next-token-rejected#task#3, codedeploy-list-revisions-unknown-sort-column-rejected#task#3, codedeploy-list-revisions-unknown-sort-order-rejected#task#3).

Cause 7 of 9 — ListDeploymentConfigs with a nextToken the service never issued. AWS: Smithy ListDeploymentConfigs is @paginated (inputToken/outputToken nextToken) and its only modeled error is InvalidNextTokenException (400); message exactly 'Invalid continuation token. The token does not correspond to a valid request.' (fixed text, both sentences, no interpolation of the token). Emulator: 400 with 'The next token was specified in an invalid format'. Fix: the ListDeploymentConfigs pagination-token validation. Traces: codedeploy-list-deployment-configs-unissued-next-token#task#1.

Cause 8 of 9 — RegisterApplicationRevision with a String revision whose content is empty. AWS: Smithy RegisterApplicationRevision.revision is @required (RevisionLocation); error InvalidRevisionException, 400; message exactly 'Content can not be empty when registering new revision' (fixed text; note AWS's 'can not', two words). Emulator: 400 with "Content and Sha256 value of the string can't both be empty". Fix: the RegisterApplicationRevision revision validation. Traces: codedeploy-register-application-revision-empty-content-refused#task#2 (cluster also covers that fixture's task#3, codedeploy-register-application-revision-without-revision-refused#task#2 and codedeploy-register-revision-overlong-application-name-rejected#task#2).

Cause 9 of 9 — DeleteDeploymentConfig for a config a deployment group still references: the message names the WRONG entities. AWS: Smithy DeleteDeploymentConfig.deploymentConfigName is @required; error DeploymentConfigInUseException (400). The message template is 'Deployment configuration <deploymentConfigId> is in use by Deployment Group <deploymentGroupId>' — its fixed text is 'Deployment configuration ' / ' is in use by Deployment Group ', and its two variable parts are the deployment config's ID and the referencing deployment group's ID (the opaque ids the service assigned, i.e. DeploymentConfigId and DeploymentGroupId from the model — not the caller-supplied names). The recorded values 'fc3add11-1059-344e-13e8-c0191ce57a55' and '56590c04-3a29-a609-2689-55501cbba4b6' are one run's ids and are not part of the requirement. Emulator: 400 with 'The deployment configuration <deploymentConfigName> is currently in use and cannot be deleted' — reworded, substitutes the caller-supplied NAME for the id, and omits the referencing deployment group entirely. Fix: the DeleteDeploymentConfig handler and its in-use check, which must report the config's id and the id of the group holding the reference. Traces: codedeploy-deployment-config-in-use-by-group#task#6 (cluster also covers codedeploy-deployment-config-name-required#task#3 and custom-deployment-config-in-use-by-group#task#5).

Why (all nine): error messages are the contract surface clients read, log and assert on. A client that string-matches CodeDeploy's documented sentences (or a test suite recorded against AWS) fails against the emulator even though the status and error class agree. Cause 9 is worse than a wording difference: a user debugging a failed DeleteDeploymentConfig against AWS learns WHICH deployment group blocks the delete and can go remove it; against the emulator the message names only the config, so the blocking reference is unidentifiable. Causes 1/2/5 also lose a real distinction AWS draws between batch and single-resource required-input wording.

Fix (all nine): the error construction sites for these operations in the codedeploy service under services/service-com-amazonaws-codedeploy-codedeploy-20141006 — each operation's validation (and, for cause 9, the DeleteDeploymentConfig in-use state check) must emit CodeDeploy's message template, with its fixed text verbatim and its variable parts taken from the request and the emulator's own state.

## Evidence
Replayed corpus simparity-wire-aws-v1; 9 clusters, all service=codedeploy, verdict=mismatch, expected_status 400 and actual_status 400 in every cause (the error class matches; only $.message diverges).

Cause 1 BatchGetDeployments (batch-get-deployments-requires-an-id#task#1, 2 steps): $.message expected 'At least one deployment Id is required', got 'Deployment ID is missing'.
Cause 2 BatchGetDeploymentGroups (codedeploy-batch-get-deployment-groups-input-validation-errors#task#2, 3 steps): expected 'At least one Deployment Group name is required', got 'Deployment Group name is missing'.
Cause 3 CreateDeploymentConfig (codedeploy-deployment-config-name-required#task#1, 2 steps): expected 'Deployment Config name is missing', got 'Deployment configuration name is missing'.
Cause 4 GetDeploymentConfig (codedeploy-deployment-config-name-required#task#2, 1 step): expected 'Deployment Config name is missing', got 'Deployment configuration name is missing'.
Cause 5 GetDeployment (codedeploy-get-deployment-without-deployment-id-refused#task#1, 1 step): expected 'DeploymentId is required', got 'Deployment ID is missing'.
Cause 6 ListApplicationRevisions (codedeploy-list-application-revisions-empty-bucket-filter#task#2, 7 steps): expected 'S3 bucket name filter is specified but missing', got 'The bucket name filter was specified in an invalid format: it names no bucket'.
Cause 7 ListDeploymentConfigs (codedeploy-list-deployment-configs-unissued-next-token#task#1, 1 step): expected 'Invalid continuation token. The token does not correspond to a valid request.', got 'The next token was specified in an invalid format'.
Cause 8 RegisterApplicationRevision (codedeploy-register-application-revision-empty-content-refused#task#2, 4 steps): expected 'Content can not be empty when registering new revision', got "Content and Sha256 value of the string can't both be empty".
Cause 9 DeleteDeploymentConfig (codedeploy-deployment-config-in-use-by-group#task#6, 3 steps): expected 'Deployment configuration <configId> is in use by Deployment Group <groupId>' (recorded instance: 'Deployment configuration fc3add11-1059-344e-13e8-c0191ce57a55 is in use by Deployment Group 56590c04-3a29-a609-2689-55501cbba4b6'), got 'The deployment configuration <configName> is currently in use and cannot be deleted' (recorded instance names 'sim2real-probe-cdcfg-inuse-aff6524a'). The two UUIDs and the generated config name are per-run values; the divergence is the template, which must carry both ids.

## Steps to Reproduce
1. Boot the emulator; point a codedeploy client at it.
2. BatchGetDeployments(deploymentIds=[]) -> expect 400 DeploymentIdRequiredException 'At least one deployment Id is required'.
3. BatchGetDeploymentGroups(applicationName=<app>, deploymentGroupNames=[]) -> expect 'At least one Deployment Group name is required'.
4. CreateDeploymentConfig({}) and GetDeploymentConfig({}) -> expect 'Deployment Config name is missing' from both.
5. GetDeployment({}) -> expect 'DeploymentId is required'.
6. ListApplicationRevisions(applicationName=<app>, s3Bucket='') -> expect 'S3 bucket name filter is specified but missing'.
7. ListDeploymentConfigs(nextToken='not-a-token-this-service-issued') -> expect 'Invalid continuation token. The token does not correspond to a valid request.'
8. RegisterApplicationRevision(applicationName=<app>, revision={revisionType:'String', string:{content:''}}) -> expect 'Content can not be empty when registering new revision'.
9. CreateDeploymentConfig(<cfg>); CreateDeploymentGroup referencing <cfg>; then DeleteDeploymentConfig(deploymentConfigName=<cfg>) -> expect 400 DeploymentConfigInUseException whose message names the config's id AND the referencing deployment group's id.
10. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids.
