Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden codebuild.start-build-variable-override-reaches-build-while-project-keeps-none codebuild.code-coverage-page-size-bounds codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them codebuild.cbnv-project-environment-defaults-applied codebuild.cbnv-undeclared-project-blocks-stay-absent codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden|_builds_done#18|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.start-build-variable-override-reaches-build-while-project-keeps-none|_builds_done#19|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.code-coverage-page-size-bounds|_finished#16|AssertionError|raise AssertionError(f"build still {build['buildStatus']!r} at the deadline")
Issue-Key: codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key|_finish#13|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file|run#17|AssertionError|assert len(reports) == 1, f"the build produced {len(reports)} reports, expected 1"
Issue-Key: codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them|run#11|AssertionError|assert _shape(created) == expected, f"CreateProject answered {_shape(created)!r}, expected {expected!r}"
Issue-Key: codebuild.cbnv-project-environment-defaults-applied|run#19|AssertionError|assert proj.get("artifacts") == {
Issue-Key: codebuild.cbnv-undeclared-project-blocks-stay-absent|run#12|AssertionError|assert proj.get("tags") == [], f"an untagged project reports tags {proj.get('tags')!r}"
Issue-Key: codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key|run#41|AssertionError|assert stored_key == alias_arn, (
Issue-Key: codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports|run#20|AssertionError|assert abs(stats["average"] - pooled) < 0.01, (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# CodeBuild: 6 net-new divergences — builds never reach a terminal status, a finished build mints no declared report, type-blind ProjectArtifacts defaults, tags omitted for an untagged project, an alias encryptionKey is not normalised to its alias ARN, and GetReportGroupTrend averages per-report rates

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds, BatchGetProjects, CreateProject, GetReportGroupTrend

## Description
Twelve behavioral checks of the `codebuild` service fail on six distinct root causes. None of them is marked ALREADY FILED or OWNED by the replay report, so all six are net-new here; where an open issue describes a similar symptom for OTHER checks it is named under the cause so a fixer can land one change for both.

Cause 1 of 6: a build started by StartBuild never reaches a terminal buildStatus.
AWS: a build is a terminal-state resource — Smithy: StartBuild returns Build.buildStatus of StatusType (SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED | IN_PROGRESS), and Build.buildComplete becomes true. Whatever the buildspec declares, the build leaves QUEUED, runs its phases and settles on a terminal status; Project.queuedTimeoutInMinutes (@range 5..480, default 480) and timeoutInMinutes (@range 5..2160, default 60) bound how long it may sit queued or run before it is TIMED_OUT, so no build stays IN_PROGRESS indefinitely.
Emulator: BatchGetBuilds keeps reporting buildStatus 'IN_PROGRESS' for the whole poll budget, in several checks with the current phase still 'QUEUED'. Nothing downstream of the build — its artifacts, its environment variables, its reports, its queued-timeout echo — is ever observable.
Why: every client that starts a build and waits for it hangs until its own deadline and then reads a build that never ran. CI drivers (CodePipeline, Step Functions, EventBridge Scheduler), `aws codebuild start-build` followed by any wait, and any assertion on artifacts or reports are all unreachable: the emulator accepts the StartBuild and then silently never completes the run.
Fix: the build run/queue state of the CodeBuild service — the component that claims a queued build, performs its phases and RECORDS the terminal result; a step of the run that never answers leaves the record untouched, and a reader then reports IN_PROGRESS for ever. The already-open issue `20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md` describes the same symptom for three OTHER checks and points at `state/build_run.rs` (`settle_due_builds`) and `state/build_queue.rs` (`release_claimed_run`); these six checks are not in its Issue-Trace-Ids/Issue-Keys, so they are filed here and should be re-replayed with it.
Traces: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden, codebuild.start-build-variable-override-reaches-build-while-project-keeps-none, codebuild.code-coverage-page-size-bounds, codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend, codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest, codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key.

Cause 2 of 6: a build that COMPLETES SUCCEEDED still mints no report for the group its buildspec's `reports:` section declares.
AWS: recorded behavior only for the buildspec semantics (the `reports` section is not modelled in Smithy) — a build whose buildspec declares `reports: {<report-group-arn>: {files: [...], base-directory: ..., file-format: LCOVINFO}}` creates exactly one report in that group while it runs; the build's Build.reportArns names it and ListReportsForReportGroup returns it, after which DescribeCodeCoverages can page the report's files.
Emulator: the build reaches buildStatus 'SUCCEEDED' and buildComplete true (so this is NOT cause 1), yet the group holds zero reports — the check reads 'the build produced 0 reports, expected 1'. The declared report group is simply never populated, so DescribeCodeCoverages has nothing to page and the paging contract under test is unreachable.
Why: a client that uses a code-coverage or test report group gets a green build with no report at all; coverage gates, report trends and test-case readers all see an empty group and conclude nothing was produced.
Fix: the build run's report-minting step (the component that reads the buildspec's `reports` section and creates/updates the report and its code-coverage rows) and the report state it writes into.
Traces: codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file.

Cause 3 of 6: ProjectArtifacts is read back with a fixed set of defaults applied regardless of its `type`.
AWS: Smithy: ProjectArtifacts.type is the only @required member; namespaceType (ArtifactNamespace), name, packaging (ArtifactPackaging) and encryptionDisabled are optional, and the model states of each that 'If type is set to NO_ARTIFACTS, this value is ignored if specified, because no build output is produced' and that CodePipeline manages the output name/namespace for CODEPIPELINE. Accordingly a project created with `artifacts={'type': 'NO_ARTIFACTS'}` reads back from CreateProject/BatchGetProjects as exactly `{'type': 'NO_ARTIFACTS'}` — no other artifacts member is materialised — while a CODEPIPELINE artifacts block reads back as `{'type': 'CODEPIPELINE', 'name': <the project's name>, 'packaging': 'NONE', 'encryptionDisabled': false}`, i.e. with the CodeBuild-derived name, the NONE packaging default and the encryptionDisabled default, but WITHOUT namespaceType.
Emulator: both shapes come back with the same blanket default set `{'namespaceType': 'NONE', 'name': <project name>, 'packaging': 'NONE', 'encryptionDisabled': false}` added on top of the type. For NO_ARTIFACTS it answered `{'type': 'NO_ARTIFACTS', 'namespaceType': 'NONE', 'name': '<project>', 'packaging': 'NONE', 'encryptionDisabled': False}` where AWS answers `{'type': 'NO_ARTIFACTS'}`; for CODEPIPELINE it answered `{'type': 'CODEPIPELINE', 'namespaceType': 'NONE', 'name': '<project>', 'packaging': 'NONE', 'encryptionDisabled': False}` — the extra `namespaceType: NONE` is the divergence there.
Why: a client that diffs a project's read-back representation against the template it submitted (CloudFormation drift, CDK, Terraform, any idempotent reconciler) sees members it never declared and reports a permanent, unresolvable difference; code that branches on the presence of artifacts.namespaceType or artifacts.name mis-reads a NO_ARTIFACTS project as one producing output.
Fix: the artifacts defaulting in the CreateProject/UpdateProject handler and the project serializer for BatchGetProjects — the default set must be chosen per ArtifactsType, not applied unconditionally.
Traces: codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them, codebuild.cbnv-project-environment-defaults-applied.

Cause 4 of 6: BatchGetProjects omits `tags` entirely for a project created with no tags.
AWS: Smithy: Project.tags is a TagList with @length min 0, max 50. A project created without tags reads back from BatchGetProjects with `tags` present and EMPTY (`[]`); the member is not dropped. (CreateProject's own echo omits it, which the emulator gets right — the divergence is on the later read.)
Emulator: BatchGetProjects returns no `tags` member at all for an untagged project, so a client reads None/absent — 'an untagged project reports tags None'.
Why: a client that iterates `project['tags']` without a default raises KeyError, and tag-based inventory/cost-allocation tooling cannot distinguish 'no tags' from 'tags not reported'.
Fix: the project serializer behind BatchGetProjects — serialise an empty TagList rather than skipping the member.
Traces: codebuild.cbnv-undeclared-project-blocks-stay-absent.

Cause 5 of 6: an `alias/<name>` encryptionKey is stored verbatim instead of being normalised to the alias ARN.
AWS: Smithy: Project.encryptionKey (NonEmptyString) — 'You can specify either the Amazon Resource Name (ARN) of the CMK or, if available, the CMK's alias (using the format alias/<alias-name>)'. A project created with `encryptionKey='alias/<name>'` reads back from BatchGetProjects as the full alias ARN, `arn:<partition>:kms:<region>:<account>:alias/<name>` — the region, account and partition are taken from the caller's own request context and the name from the request; the bare `alias/<name>` form is accepted on input only.
Emulator: BatchGetProjects reads encryptionKey back as the bare request form, `'alias/<name>'`, and the build it starts carries the same bare form.
Why: a client comparing a project's encryptionKey with a KMS alias ARN (from ListAliases/DescribeKey, or from a CloudFormation/CDK template that passes an alias ARN) finds no match, and cross-account and cross-region key resolution has nothing to resolve against because the partition/region/account are absent from the stored value.
Fix: the encryptionKey normalisation in the CreateProject/UpdateProject handler (or the project state that stores it) — expand the `alias/<name>` form to the alias ARN in the caller's partition/region/account before storing. The open issue `20261217T015810Z-codebuild-kms-an-alias-form-encryptionkey-is-stored.md` records the same normalisation gap for the `codebuild__kms` checks; this check is filed under the `codebuild` heading and is not carried by it.
Traces: codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key.

Cause 6 of 6: GetReportGroupTrend's PASS_RATE average is the mean of the per-report rates instead of being pooled over the analyzed test cases.
AWS: Smithy: GetReportGroupTrend takes numOfReports and a trendField of ReportGroupTrendFieldType (PASS_RATE | DURATION | TOTAL | LINE_COVERAGE | LINES_COVERED | LINES_MISSED | BRANCH_COVERAGE | BRANCHES_COVERED | BRANCHES_MISSED) and answers rawData plus ReportGroupTrendStats{average, max, min} — 'Contains the average of all values analyzed'. For PASS_RATE the analyzed population is the test cases of the N most recent reports pooled together: over a 1-case all-passing report and a 2-case half-passing report, rawData is {older: 100.0, newer: 50.0} and `average` is 100 * passed/total over the pooled cases = 2/3 = 66.67, while max is 100.0 and min is 50.0.
Emulator: `average` comes back as 75.0 — the unweighted mean of the two per-report rates ((100.0 + 50.0) / 2) — where AWS reports 66.67. rawData, max and min matched.
Why: any dashboard or quality gate reading the trend average gets a figure that is wrong whenever the analyzed reports hold different numbers of test cases, and the error grows with the imbalance; a threshold set from AWS's pooled figure passes or fails differently against the emulator.
Fix: the GetReportGroupTrend handler's statistics computation — for the case-count-backed trend fields the average must be pooled over the analyzed cases, not averaged across reports.
Traces: codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports.

## Evidence
Cause 1 — builds never terminal (BatchGetBuilds.buildStatus):
  codebuild.build-inherits-defaulted-queued-timeout-unless-overridden:
    AssertionError: builds not terminal within -60s: {'<project>:<uuid>': 'IN_PROGRESS', '<project>:<uuid>': 'IN_PROGRESS'}
    (the negative budget is itself a consequence: earlier waits in the same check consumed the run budget on builds that never settled)
  codebuild.start-build-variable-override-reaches-build-while-project-keeps-none:
    AssertionError: builds not terminal within -60s: {'<project>:<uuid>': 'IN_PROGRESS', '<project>:<uuid>': 'IN_PROGRESS'}
  codebuild.code-coverage-page-size-bounds:
    AssertionError: build still 'IN_PROGRESS' at the deadline
  codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend:
    AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out
  codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest:
    AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out
  codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key:
    AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out
  Expected: the build leaves QUEUED, runs, and BatchGetBuilds reports a terminal buildStatus (SUCCEEDED/FAILED/FAULT/TIMED_OUT/STOPPED) with buildComplete true, within queuedTimeoutInMinutes/timeoutInMinutes.

Cause 2 — finished build mints no declared report:
  codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file:
    the build reached buildStatus 'SUCCEEDED' (the check's own SUCCEEDED assertion passed), then
    AssertionError: the build produced 0 reports, expected 1
  Expected: one report in the CODE_COVERAGE group named by the buildspec's `reports:` section (file-format LCOVINFO), named in Build.reportArns and returned by ListReportsForReportGroup.

Cause 3 — type-blind ProjectArtifacts defaults:
  codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them:
    actual   artifacts: {'type': 'NO_ARTIFACTS', 'namespaceType': 'NONE', 'name': '<project name>', 'packaging': 'NONE', 'encryptionDisabled': False}
    expected artifacts: {'type': 'NO_ARTIFACTS'}
    (every other member of that check's shape — description None, timeoutInMinutes 60, queuedTimeoutInMinutes 480, encryptionKey the aws/s3 managed alias, tags absent, environmentVariables [], privilegedMode False, imagePullCredentialsType CODEBUILD, sourceType NO_SOURCE, cacheType NO_CACHE, badgeEnabled False — matched; artifacts is the sole difference)
  codebuild.cbnv-project-environment-defaults-applied:
    actual   artifacts: {'type': 'CODEPIPELINE', 'namespaceType': 'NONE', 'name': '<project name>', 'packaging': 'NONE', 'encryptionDisabled': False}
    expected artifacts: {'type': 'CODEPIPELINE', 'name': '<project name>', 'packaging': 'NONE', 'encryptionDisabled': False}
    i.e. the extra member is `namespaceType: 'NONE'`.

Cause 4 — tags omitted for an untagged project:
  codebuild.cbnv-undeclared-project-blocks-stay-absent:
    AssertionError: an untagged project reports tags None
    actual: BatchGetProjects answers the project with no `tags` member
    expected: `tags: []`

Cause 5 — alias encryptionKey not normalised:
  codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key:
    AssertionError: BatchGetProjects reads encryptionKey 'alias/<alias-name>', build used 'alias/<alias-name>'
    actual:   'alias/<alias-name>' (the bare request form)
    expected: 'arn:<partition>:kms:<region>:<account>:alias/<alias-name>' — fixed text 'arn:', ':kms:' and ':alias/'; partition/region/account from the caller's context and the alias name from the request.

Cause 6 — GetReportGroupTrend average:
  codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports:
    AssertionError: numOfReports=2 average is 75.0, expected 66.67 within 0.01
    rawData {older: 100.0, newer: 50.0} and stats max 100.0 / min 50.0 matched; only `average` diverges — 75.0 = (100+50)/2 instead of 100*2/3 = 66.67 pooled over the 3 analyzed test cases.

## Steps to Reproduce
All against the ASSEMBLED emulator (the full router), region/account from the caller's credentials.

Cause 1: CreateProject with source {type: NO_SOURCE, buildspec: a 0.2 spec whose build phase echoes}, artifacts {type: NO_ARTIFACTS}, environment {type: LINUX_CONTAINER, image: aws/codebuild/amazonlinux-x86_64-standard:5.0, computeType: BUILD_GENERAL1_SMALL}, a CodeBuild-trusting serviceRole. StartBuild, then poll BatchGetBuilds on the returned build id — buildStatus stays 'IN_PROGRESS' (currentPhase 'QUEUED') past any deadline instead of settling.

Cause 2: CreateReportGroup (type CODE_COVERAGE, exportConfig NO_EXPORT). CreateProject (NO_SOURCE) whose buildspec writes coverage/lcov.info and declares reports: {<group arn>: {files: [lcov.info], base-directory: coverage, file-format: LCOVINFO}}. StartBuild and wait for buildComplete — the build reports SUCCEEDED, but ListReportsForReportGroup(<group arn>) returns zero reports and Build.reportArns is empty; DescribeCodeCoverages then has no report to page.

Cause 3: (a) CreateProject with artifacts={'type':'NO_ARTIFACTS'} and no other artifacts member; read the CreateProject response and BatchGetProjects — artifacts carries namespaceType/name/packaging/encryptionDisabled instead of only type. (b) CreateProject with source {type: CODEPIPELINE} and artifacts {type: CODEPIPELINE}; BatchGetProjects — artifacts carries namespaceType 'NONE', which AWS does not set for CODEPIPELINE.

Cause 4: CreateProject with no `tags` member at all, then BatchGetProjects(names=[<project>]) — the returned project has no `tags` member; AWS returns `tags: []`.

Cause 5: kms:CreateKey, then CreateAlias alias/<name> on it. CreateProject with encryptionKey='alias/<name>'. BatchGetProjects(names=[<project>]) — encryptionKey reads back as 'alias/<name>' instead of 'arn:<partition>:kms:<region>:<account>:alias/<name>'.

Cause 6: CreateReportGroup (type TEST, NO_EXPORT). CreateProject whose buildspec writes a JUnit document into that group. Run one build whose JUnit has 1 case, 0 failures (PASS_RATE 100), then a second whose JUnit has 2 cases, 1 failure (PASS_RATE 50). GetReportGroupTrend(reportGroupArn=<group>, trendField='PASS_RATE', numOfReports=2) — stats.average is 75.0; AWS reports 66.67 (2 passed of the 3 pooled cases).
