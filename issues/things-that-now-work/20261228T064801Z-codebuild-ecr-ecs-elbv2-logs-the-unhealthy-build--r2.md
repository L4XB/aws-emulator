Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: c8361644a30e01c824f413d4f9e4bb903c738913
Issue-Resolution: PARTIAL — the blocker that aborted this chain before its FIRST assertable observation is fixed: Amazon ECR published the push target `Repository$repositoryUri` on a minted host (`<registryId>.dkr.ecr.<region>.localhost:<port>`) that no resolver on a client's machine answers, so the check refused the value before sending a request; it is now the `host:port` of the core listener serving that registry. The replay key stays still_failing: with that refusal gone the check reaches the chain's polls and is then cut off by the harness's 60 s per-check cap (see "Resolution" below).

# codebuild__ecr__ecs__elbv2__logs: the unhealthy-build circuit-breaker rollback chain still reaches no observable step — no SUCCEEDED build, no pushed digest, no placed task, no target health, no rolloutState and no served bytes

> _Note: this issue was identified against the code base at commit `c8361644a30e01c824f413d4f9e4bb903c738913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1 (failing check: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served): the container CI/CD chain — CodeBuild builds and docker-pushes an image to ECR, an ECS Fargate service with the deployment circuit breaker enabled pins it by digest behind an ALB, a revision whose image fails the target group's health check is stopped and rolled back, and the ALB keeps serving the previous revision's bytes — never advances to its FIRST assertable observation. The whole check is cut off by the harness budget with no step completed and no response captured, so the circuit-breaker safety property is wholly unobservable.

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) — com.amazonaws.ecs#DeploymentRolloutState is an enum with values [COMPLETED, FAILED, IN_PROGRESS]; com.amazonaws.ecs#DeploymentCircuitBreaker has required booleans enable and rollback, and rollback's doc states that "when a service deployment fails, the service is rolled back to the last deploym[ent]" that completed, while the shape doc states that with the circuit breaker on "a service deployment will transition to a failed state and stop launching new tasks". Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006) — com.amazonaws.codebuild#StatusType = [SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED] over com.amazonaws.codebuild#BuildPhaseType = [SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED]. On AWS a StartBuild of a project whose buildspec succeeds returns buildStatus IN_PROGRESS and walks those phases until BatchGetBuilds reports SUCCEEDED; the image the buildspec pushed is then addressable in ECR by an imageDigest beginning 'sha256:' with non-zero imageSizeInBytes; a Fargate service on a task definition pinning '<repoUri>@<digest>' reaches exactly one RUNNING task whose awsvpc ENI address the ELBv2 target group reports 'healthy'; a GET through the HTTP listener returns 200 carrying the bytes the buildspec baked into that image. After UpdateService onto a revision whose payload is NOT at the health-check path, DescribeServices reports that deployment with rolloutState 'FAILED' plus the circuit-breaker rolloutStateReason, the PRIMARY deployment returns to the last COMPLETED revision, and every 200 sampled through the ALB meanwhile still carries the previous revision's body. The per-step intermediate values (ids, tags, digests, addresses) are recorded behavior only.

Emulator: nothing in the chain is answered observably. The only captured result is `[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served` with `Error: Check timed out after 60.0s`. Unlike the other failures in this run there is no HTTP status, no error code and no mismatched field, because the flow produced none: no terminal buildStatus, no ECR image digest, no placed task, no target-health entry, no ALB response and no deployment rolloutState. Hypothesis (stated by neither the model nor any captured response in this run): the first blocker is the CodeBuild build-execution gap this project records repeatedly, where a started build never leaves QUEUED/IN_PROGRESS (or ends FAILED/FAULT) instead of reaching SUCCEEDED, so no digest is ever pushed and nothing downstream can exist; a second candidate is an ECS/ELBv2 steady state (service task placement, target health evaluation, or the deployment rollout state machine) that never settles and consumes the whole budget.

Why: building an image in CodeBuild, pushing it to ECR and rolling it out to an ECS service behind an ALB is the standard container CI/CD topology, and the property a client depends on is exactly the one asserted here — a bad build must not take the service down, because the circuit breaker stops the rollout and the previous bytes keep being served. Against this emulator the client gets no chain at all: the build never reports a terminal successful outcome, no digest exists, no task becomes healthy, no deployment ever reports a rolloutState, so client code that polls these documented steady states hangs until its own deadline rather than completing or failing — strictly worse than a wrong answer.

Fix: the CodeBuild build-execution state machine behind StartBuild/BatchGetBuilds (phase progression and terminal buildStatus) must drive a succeeding buildspec to SUCCEEDED so the chain's first observation exists; then every downstream steady state this flow waits on must settle in its own component — the ECR image/manifest digest written by the push, the ECS service scheduler's task placement and its deployment rollout state machine (the circuit-breaker FAILED path, its rolloutStateReason and the rollback to the last COMPLETED revision, in the DescribeServices/UpdateService state), and the ELBv2 target-group health evaluation plus the listener data path.

Traces: behavioral check codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served (verdict mismatch, 'Check timed out after 60.0s'). This run's replay report does NOT mark the check as OWNED by any open issue, so no filed issue carries its replay key for this run. Open issues that describe a similar chain but do not carry this check's key, and so do not cover it: 20261227T055939Z-codebuild-ecr-ecs-elbv2-logs-the-unhealthy-rollout--r2.md (same check, recorded key _poll_until#2|Timeout|last = probe(), which did not match this run), 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md, 20261226T021402Z-codebuild-ecr-ecs-elbv2-logs-the-codebuild-ecr--r3.md (the SIBLING roll-forward check, which is marked OWNED in this run) and 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave-buildstatus.md. The resolved issue 20261225T171538Z-codebuild-ecr-ecs-elbv2-logs-the-deployment-circuit.md claimed this same chain; a resolved issue never covers a failure, and the chain is still unobservable.

## Evidence
Expected (AWS): StartBuild returns buildStatus IN_PROGRESS; BatchGetBuilds polls it to 'SUCCEEDED' over the BuildPhaseType sequence; DescribeImages for the pushed tag returns an imageDigest beginning 'sha256:' with imageSizeInBytes > 0, and the broken build's digest differs from the good build's; an ECS Fargate service on a task definition pinning '<repoUri>@<digest>' reaches exactly one RUNNING task whose private awsvpc ENI address lies inside the check's VPC CIDR and which DescribeTargetHealth reports 'healthy'; a GET through the ALB's HTTP listener returns 200 carrying the body the buildspec baked into that image. After UpdateService onto the revision that serves nothing at the health-check path: DescribeServices reports that deployment with rolloutState 'FAILED' (DeploymentRolloutState) together with the circuit-breaker rolloutStateReason, no target on the broken revision is ever reported 'healthy', the PRIMARY deployment returns to the last good taskDefinition with rolloutState 'COMPLETED', every 200 sampled through the ALB during the failed rollout still carries the previous build's body and none carries the broken build's id; a repaired revision then rolls forward and the PRIMARY deployment on it reports rolloutState 'COMPLETED'.

Actual (emulator): none of those observations was reached. Replay verdict line, verbatim:
  [mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
  Error: Check timed out after 60.0s
No HTTP status, error code or message was produced to compare, because the emulator answered no step of the chain observably.

Message/requirement scoping: the requirement is the modelled vocabulary and the transitions themselves — buildStatus IN_PROGRESS -> SUCCEEDED over BuildPhaseType; DeploymentRolloutState IN_PROGRESS -> COMPLETED, and IN_PROGRESS -> FAILED with a rolloutStateReason when the circuit breaker trips; target health 'healthy'; the ALB continuing to answer HTTP 200 with the previous revision's body. The fixed text of the circuit-breaker rolloutStateReason is AWS's own circuit-breaker sentence, with the deployment's task counts as its variable parts. The project name, build ids, token, image tags, sha256 digests, task ENI addresses, load-balancer DNS name, host/port and timestamps any one run mints are values of that run and are NOT part of the requirement.

## Steps to Reproduce
1. CreateRepository in ECR and create two CloudWatch Logs log groups (one for the build, one for the ECS tasks).
2. Create a CodeBuild service role trusted by codebuild.amazonaws.com with ECR push/pull and logs permissions, and a task execution role trusted by ecs-tasks.amazonaws.com with ECR pull permissions.
3. CreateProject with a buildspec that docker-builds a tiny HTTP-serving image (baking a token, $CODEBUILD_BUILD_ID and the image tag into the body served at '/') and docker-pushes it to that repository under tag 'good1'.
4. StartBuild with environmentVariablesOverride carrying the token, the tag and the Dockerfile; assert the returned buildStatus is IN_PROGRESS.
5. Create a public VPC with two subnets and an internet gateway, an ALB security group open on tcp/80 to the client CIDRs, a task security group admitting tcp/80 only from the ALB group, an ip-type ELBv2 target group, an ALB and an HTTP:80 listener forwarding to it; create an ECS cluster.
6. Poll BatchGetBuilds until the build leaves IN_PROGRESS and assert buildStatus == 'SUCCEEDED'; read the pushed image's digest and size with DescribeImages.
   -> AWS: SUCCEEDED, digest 'sha256:...' with imageSizeInBytes > 0. Emulator: never observed — the check is cut off at its 60 s budget with nothing captured.
7. RegisterTaskDefinition pinning '<repoUri>@<digest1>'; CreateService (Fargate, behind the target group, deploymentCircuitBreaker enable=true rollback=true); poll for one RUNNING task, a 'healthy' target at that task's private ENI address, and an HTTP 200 through the ALB whose body equals the baked body.
8. Build and push a second image whose payload is written OFF the health-check path, register it in the same family and UpdateService onto it.
9. Poll DescribeServices for that deployment's rolloutState == 'FAILED' with the circuit-breaker rolloutStateReason, then for the PRIMARY deployment to be the last good task definition with rolloutState == 'COMPLETED'; while polling, sample the ALB and assert every 200 still carries the previous build's body and none carries the broken build's id.
10. Repair the build (payload back at the health-check path), UpdateService onto the repaired revision and poll until the ALB serves the repaired body and the PRIMARY deployment on it reports rolloutState 'COMPLETED'.

## Resolution

PARTIAL. One blocker on this chain is removed and the rest of the cause is still open.

REMOVED — the published push target. Step 3's buildspec and step 7's task definition are both
composed on `Repository$repositoryUri`, and the check asserts the published value is an address it
may dial before it sends anything. Amazon ECR published the authority as a name this emulator
minted, `<registryId>.dkr.ecr.<region>.localhost:<port>`: `localhost` itself is answered out of a
machine's own hosts file and NO name below it is, so a container client — and the check — reaches
nothing at it, and the replay ended at
`assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p` with no request sent. The
authority is now the `host:port` of the core listener this emulator answers that registry's
registry API on
(`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/state/registry_socket.rs`),
which a client dials with nothing to look up; the registry's own documented name over that same
address is served beside it, so a reference written in AWS's spelling still resolves. The same
change landed on the mainline in parallel with this one and is merged here; what this change adds
beside the report is the test reading that let the defect through — a published host under the
`.localhost` zone counted as dialable out of this process — and the rows that now put the served
name to the service rather than composing it and reading the composition back. Pinned by
`published_repository_uri_is_a_bound_socket.rs` in that crate, beside its sibling suites.

STILL OPEN — the key `_poll_until#2|Timeout|time.sleep(interval_s)`. With that refusal gone the
check reaches the chain's polls and is then cut off by the harness's 60 s per-check cap. The
chain itself is produced: `core/router/tests/all/cicd_chain_rejected_build_leaves_the_served_bytes_alone.rs`
drives this very scenario end to end on one engine — build, push, a revision pinned by digest, the
circuit-breaker `FAILED` rollout with its reason, the rollback to the last `COMPLETED` revision and
the previous bytes still served through the front door — and passes in about 26 s in process. What
is left of the budget goes on waits this emulator honours as configured: the target group's own
`HealthCheckIntervalSeconds` times the documented threshold count, once per rollout, for three
rollouts, plus the chain's own transition spans. None of those was shortened, because a wait the
caller asked for keeps the value the target group reports for it.
