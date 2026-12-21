Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.on-premises-tag-set-type-outside-enum-rejected codedeploy.listed-revisions-resolve-unchanged-through-get-application-revision codedeploy.lambda-redeploy-with-stale-current-version-fails-and-alias-holds codedeploy.list-deployments-group-scoped-grant-denies-unscoped-listing-rejected codedeploy.stop-deployment-runs-no-further-lifecycle-events codedeploy.appspec-without-files-removes-files-the-previous-deployment-installed codedeploy.file-from-another-deployment-group-blocks-install-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.on-premises-tag-set-type-outside-enum-rejected|run#23|AssertionError|assert code == "InvalidTagException", f"a tag set filter Type of VALUE was refused with {code!r}"
Issue-Key: codedeploy.listed-revisions-resolve-unchanged-through-get-application-revision|run#29|AssertionError|assert by_type["AppSpecContent"] == listed_inline, (
Issue-Key: codedeploy.lambda-redeploy-with-stale-current-version-fails-and-alias-holds|run#30|AssertionError|assert stale["status"] == "Failed", f"a stale CurrentVersion ended {stale['status']!r}"
Issue-Key: codedeploy.list-deployments-group-scoped-grant-denies-unscoped-listing-rejected|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: codedeploy.stop-deployment-runs-no-further-lifecycle-events|_until#28|AssertionError|raise AssertionError(f"timed out waiting for {what}; last value {value!r}")
Issue-Key: codedeploy.appspec-without-files-removes-files-the-previous-deployment-installed|_await_agent#19|AssertionError|assert state.strip() == "active", f"the CodeDeploy agent unit reports {state.strip()!r}"
Issue-Key: codedeploy.file-from-another-deployment-group-blocks-install-rejected|_until#20|AssertionError|raise AssertionError(f"timed out waiting for {what}; last value {value!r}")
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeDeploy: framework validation replaces InvalidTagException, inline revisions echo their content, stale Lambda redeploys succeed, IAM is not enforced, targets omit lifecycleEvents, and the emulated host never runs the agent (7 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationRevisions

## Description
This bundle has 7 net-new root causes in the codedeploy service, distinct from the ten filed alongside it. All seven must be closed before submitting.

Cause 1 of 7 — an on-premises tag filter Type outside the enum is refused by the framework, not by CodeDeploy.
AWS: Smithy CreateDeploymentGroup takes onPremisesTagSet -> OnPremisesTagSet and binds InvalidTagException (errorKind client, httpError 400), documented as 'The tag was specified in an invalid format.' Recorded behavior: a tag set whose filter carries Type 'VALUE' (the enum holds KEY_ONLY, VALUE_ONLY, KEY_AND_VALUE) is refused 400 with __type InvalidTagException and NO message at all (the message member is absent/empty), and no deployment group is created — GetDeploymentGroup for the name is refused DeploymentGroupDoesNotExistException / `No Deployment Group found for name: <deploymentGroupName>`.
Emulator: 400 with __type `ValidationException` — the generic framework constraint report stands in for the service's modeled error.
Why: a client branching on InvalidTagException never sees it, and ValidationException is not even bound to this operation. (Related but a different replay key: the open issue 20261216T211726Z-codedeploy-enum-member-refusals-return-generic-framework-validation.md.)
Fix: the CreateDeploymentGroup handler's onPremisesTagSet validation — raise InvalidTagException (no message) instead of letting the protocol layer's enum check answer.
Traces: codedeploy.on-premises-tag-set-type-outside-enum-rejected.

Cause 2 of 7 — a listed AppSpecContent revision echoes its content instead of naming it by sha256.
AWS: Smithy ListApplicationRevisions/BatchGetApplicationRevisions return RevisionLocation with revisionType -> RevisionLocationType and appSpecContent -> AppSpecContent {content, sha256}. Recorded behavior: a revision CodeDeploy lists for an application names an inline revision by its hash alone — `{'revisionType': 'AppSpecContent', 'appSpecContent': {'sha256': '<hex>'}}`, with no `content` member — and that listed location resolves unchanged through GetApplicationRevision.
Emulator: the listed location carries the full `content` string alongside the sha256.
Why: a client that round-trips the listed location (the documented way to feed GetApplicationRevision/BatchGetApplicationRevisions) sends back a body AWS never returns, and the listing leaks the whole AppSpec where AWS returns only its digest.
Fix: the ListApplicationRevisions serializer (strip appSpecContent.content from stored revision locations when listing).
Traces: codedeploy.listed-revisions-resolve-unchanged-through-get-application-revision.

Cause 3 of 7 — a Lambda deployment whose AppSpec names a stale CurrentVersion succeeds.
AWS: recorded behavior. The AppSpec's CurrentVersion must match the alias's current version; a redeploy of an AppSpec whose CurrentVersion is no longer what the alias points at FAILS the deployment and the alias holds its version.
Emulator: the deployment ends 'Succeeded'.
Why: the optimistic-concurrency guard that protects a Lambda alias from a racing deployment does not exist, so a client cannot test the conflict and the emulator will shift an alias AWS refuses to move.
Fix: the Lambda deployment's AppSpec validation in the deployment runner — compare CurrentVersion against the alias before shifting, and fail the deployment otherwise.
Traces: codedeploy.lambda-redeploy-with-stale-current-version-fails-and-alias-holds.

Cause 4 of 7 — a group-scoped ListDeployments grant admits unscoped listing.
AWS: recorded behavior (IAM authorization). A principal granted codedeploy:ListDeployments on ONE deployment group may list that group only; an unscoped ListDeployments is refused 400 AccessDeniedException whose message is IAM's template `User: <principal arn> is not authorized to perform: codedeploy:ListDeployments on resource: <resource arn> because no identity-based policy allows the codedeploy:ListDeployments action. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization id>` — fixed text with the assumed-role session ARN, the resource ARN (`arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:*` for an unscoped call, `...:deploymentgroup:<app>/<group>` for an ungranted sibling), the region and the per-request authorization id interpolated. The same refusal covers listing an ungranted sibling group.
Emulator: HTTP 200 with the deployment list.
Why: authorization is not evaluated for this operation, so a client cannot verify that its least-privilege policy actually scopes listings — and the emulator discloses deployments the principal may not see.
Fix: the ListDeployments handler's authorization check (resource-scoping of the deployment-group ARN) in the codedeploy service.
Traces: codedeploy.list-deployments-group-scoped-grant-denies-unscoped-listing-rejected.

Cause 5 of 7 — instance targets carry no lifecycleEvents and an agentless host is reported Succeeded.
AWS: Smithy InstanceTarget has members deploymentId, targetId, targetArn, status -> TargetStatus, lastUpdatedAt, lifecycleEvents -> LifecycleEventList and instanceLabel. Recorded behavior: while a deployment waits on a host with no agent, GetDeploymentTarget/BatchGetDeploymentTargets report the target with its seven EC2/on-premises lifecycle events (ApplicationStop, DownloadBundle, BeforeInstall, Install, AfterInstall, ApplicationStart, ValidateService) each 'Pending'; StopDeployment then turns every one 'Skipped' and the target status reads 'Skipped', with GetDeploymentInstance agreeing and repeated reads not advancing them.
Emulator: the instanceTarget has NO lifecycleEvents member at all and its status already reads 'Succeeded' while the deployment is still InProgress and no agent ever ran.
Why: a client cannot observe per-event progress (the main progress channel for EC2/on-premises deployments), and a target is reported successful although nothing was deployed to it.
Fix: the deployment-target state for instance targets — materialise the lifecycle events and keep the target Pending/InProgress until an agent reports (and mark them Skipped on stop) — plus the GetDeploymentTarget/BatchGetDeploymentTargets/GetDeploymentInstance serializers.
Traces: codedeploy.stop-deployment-runs-no-further-lifecycle-events.

Cause 6 of 7 — the emulated host's `systemctl is-active --quiet` writes the state to stdout.
AWS: recorded behavior of a shell command run on the host through Systems Manager: `systemctl is-active --quiet <unit> && echo active` prints exactly `active` once, because --quiet suppresses systemctl's own output.
Emulator: the command output is `active\nactive` — the emulated systemctl ignores --quiet and prints the unit state in addition to the script's own echo.
Why: any script (not only this check) that relies on --quiet suppressing output and parses the remaining stdout reads a different value on the emulator than on a real host, so host-side verification steps of a deployment cannot be modelled.
Fix: the emulated host's command execution for systemctl (honour --quiet) in whichever component serves the SSM command output.
Traces: codedeploy.appspec-without-files-removes-files-the-previous-deployment-installed.

Cause 7 of 7 — the CodeDeploy agent never becomes active on an EC2 host that installs it from user data.
AWS: recorded behavior. An instance whose user data installs and enables the codedeploy-agent unit reaches `systemctl is-active codedeploy-agent` = `active` within a few minutes, which is what lets the instance join a deployment.
Emulator: the unit stays `inactive` until the check's 240s+ budget expires, so no EC2 host ever becomes a live deployment target.
Why: every scenario that deploys to a real EC2 host (as opposed to a registered on-premises instance) is unreachable.
Fix: the emulated instance's user-data/agent lifecycle in the component that serves the host's unit state.
Traces: codedeploy.file-from-another-deployment-group-blocks-install-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: service codedeploy 162/187 with 25 failures (two already filed/owned).

Cause 1: AssertionError: a tag set filter Type of VALUE was refused with 'ValidationException'; expected code 'InvalidTagException' with an empty message.
Cause 2: AssertionError: listed inline revision {'revisionType': 'AppSpecContent', 'appSpecContent': {'content': 'version: 0.0\nResources: ...', 'sha256': '<hex>'}}, expected it named by its sha256 alone: {'revisionType': 'AppSpecContent', 'appSpecContent': {'sha256': '<hex>'}}.
Cause 3: AssertionError: a stale CurrentVersion ended 'Succeeded' (expected the deployment to fail with the alias held).
Cause 4: AssertionError: the call was expected to be refused but returned {'deployments': ['d-MTHIWF3M1'], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected 400 AccessDeniedException with IAM's not-authorized sentence for codedeploy:ListDeployments on arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:*.
Cause 5: AssertionError: timed out waiting for the target to list its events; last value {'deploymentId': ..., 'targetId': ..., 'targetArn': 'arn:aws:codedeploy:<region>:<account>:instance/<host>_<uuid>', 'status': 'Succeeded', 'lastUpdatedAt': ...} — no lifecycleEvents member, and status 'Succeeded' while the deployment was still running.
Cause 6: AssertionError: the CodeDeploy agent unit reports 'active\nactive' (expected 'active').
Cause 7: AssertionError: timed out waiting for the CodeDeploy agent to be active; last value 'inactive'.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client (plus ec2/ssm/iam/sts) at it.
2. Cause 1: CreateDeploymentGroup with onPremisesTagSet.onPremisesTagSetList containing a filter {'Value': v, 'Type': 'VALUE'}. Expect 400 InvalidTagException with no message and no group created; observe ValidationException.
3. Cause 2: register an AppSpecContent revision, then ListApplicationRevisions for the application. Expect each location to carry only appSpecContent.sha256; observe the full content.
4. Cause 3: run a Lambda deployment shifting 1->2, then create another deployment whose AppSpec still names CurrentVersion '1'. Expect it to fail with the alias held; observe Succeeded.
5. Cause 4: assume a role granted codedeploy:ListDeployments only on one deployment group's ARN, then call ListDeployments() with no scope and with a sibling group. Expect 400 AccessDeniedException with IAM's sentence; observe 200.
6. Cause 5: start a deployment whose only target is a registered on-premises host with no agent; read GetDeploymentTarget/BatchGetDeploymentTargets. Expect the seven lifecycle events Pending, then Skipped after StopDeployment; observe no lifecycleEvents and status 'Succeeded'.
7. Cause 6: run `systemctl is-active --quiet codedeploy-agent && echo active` on an emulated host via SSM SendCommand. Expect stdout 'active'; observe 'active\nactive'.
8. Cause 7: launch an EC2 instance whose user data installs and enables codedeploy-agent and poll `systemctl is-active codedeploy-agent`. Expect 'active'; observe 'inactive' indefinitely.
9. Re-replay the checks in trace_ids.
