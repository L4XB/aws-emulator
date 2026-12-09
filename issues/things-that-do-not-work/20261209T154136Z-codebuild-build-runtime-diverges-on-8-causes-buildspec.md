Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.cd-in-the-build-phase-carries-into-the-post-build-phase codebuild.s3-source-root-buildspec-runs-in-codebuild-src-dir-when-the-project-names-none codebuild.s3-source-without-a-root-buildspec-build-rejected-until-a-buildspec-path-is-given codebuild.secondary-s3-source-unpacks-into-its-identifier-dir-and-the-project-buildspec-path-runs codebuild.s3-zip-source-without-a-buildspec-fails-download-source-with-yaml-file-error codebuild.build-phase-on-failure-continue-runs-post-build-while-abort-skips-it-and-finally-runs-in-both codebuild.bash-shell-runs-bash-syntax-and-base-directory-artifacts-drop-the-directory-prefix codebuild.build-container-sets-the-documented-build-variables-and-image-tools-on-path codebuild.report-group-delete-with-reports-flag-removes-build-report codebuild.report-group-delete-without-reports-flag-rejected-while-report-held codebuild.start-build-override-naming-one-variable-twice-rejected codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.cd-in-the-build-phase-carries-into-the-post-build-phase|run#11|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.s3-source-root-buildspec-runs-in-codebuild-src-dir-when-the-project-names-none|run#29|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.s3-source-without-a-root-buildspec-build-rejected-until-a-buildspec-path-is-given|run#31|AssertionError|assert restored["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.secondary-s3-source-unpacks-into-its-identifier-dir-and-the-project-buildspec-path-runs|run#27|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.s3-zip-source-without-a-buildspec-fails-download-source-with-yaml-file-error|run#30|AssertionError|assert _phases(missing) == [
Issue-Key: codebuild.build-phase-on-failure-continue-runs-post-build-while-abort-skips-it-and-finally-runs-in-both|run#26|AssertionError|assert _phases(abort) == stopped, f"with on-failure ABORT the phases ran as {_phases(abort)!r}"
Issue-Key: codebuild.bash-shell-runs-bash-syntax-and-base-directory-artifacts-drop-the-directory-prefix|run#9|AssertionError|assert under_bash["SHELL_SEEN"].startswith("v") and len(under_bash["SHELL_SEEN"]) > 1, (
Issue-Key: codebuild.build-container-sets-the-documented-build-variables-and-image-tools-on-path|_grade#10|AssertionError|assert got["GOT_TOOLS"] == want_tools, (
Issue-Key: codebuild.report-group-delete-with-reports-flag-removes-build-report|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.start-build-override-naming-one-variable-twice-rejected|_refusal#6|AssertionError|raise AssertionError(f"StartBuild accepted the override and started a build "
Issue-Key: codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected|run#24|AssertionError|assert msg == "Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL", (
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# CodeBuild build runtime diverges on 8 causes — buildspec files in the source tree are never read, failed builds skip FINALIZING, on-failure ABORT ignored, shell: bash ignored, the build image has no toolchain, a reports: build hangs IN_PROGRESS, and 2 StartBuild validations diverge

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Eight net-new root causes in the CodeBuild emulator, all surfaced by behavioral checks that create a project, start a build and read it back with BatchGetBuilds. Causes 1-6 are in the build runner (source/buildspec resolution, the phase state machine, the command shell, the build image, the reports path); causes 7-8 are in StartBuild input validation. None of these is covered by an existing open issue: the open CodeBuild issues 20261209T141626Z-codebuild-input-validation-stops-at-smithy-constraints-and.md, 20261209T141626Z-codebuild-enum-value-sets-are-stale-and-enum.md and 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md name other operations/members than the two below, and 20261025T014438Z-codebuild-builds-never-execute-so-no-report-or-test-case-flow-is-observable.md describes builds that never execute at all, whereas builds now do run phases. The fixed issues 20261114T044645Z-codebuild-4-net-new-causes-a-buildspec-reports.md (reports: section, on-failure in PRE_BUILD) and 20261109T181128Z-codebuild-buildspec-commands-are-not-run-through-a.md (commands not run through a shell) are adjacent but resolved; the behavior below is what the emulator does now.

Cause 1 of 8: a buildspec that lives as a FILE in the downloaded source (or is named by a path) is never read; DOWNLOAD_SOURCE fails with YAML_FILE_ERROR.
AWS: per the buildspec reference (https://docs.aws.amazon.com/codebuild/latest/userguide/build-spec-ref.html), when a project names no buildspec CodeBuild reads buildspec.yml from the root of the primary source; when the project's source `buildspec` (or StartBuild's `buildspecOverride`, Smithy: StartBuild.buildspecOverride : String) holds a RELATIVE PATH rather than inline YAML, CodeBuild reads the buildspec at that path inside the primary source directory; a path is resolved relative to CODEBUILD_SRC_DIR. Such a build downloads the S3 zip, resolves the buildspec file and runs INSTALL/PRE_BUILD/BUILD/POST_BUILD normally (recorded behavior: the same zip with an INLINE buildspec succeeds, so the download itself works).
Emulator: every build whose buildspec is a file in the source, or is addressed by a path, ends buildStatus FAILED with phases [... (PROVISIONING, SUCCEEDED), (DOWNLOAD_SOURCE, FAILED), (COMPLETED, None)] and a DOWNLOAD_SOURCE context statusCode 'YAML_FILE_ERROR'. The message is 'YAML file does not exist' when the project names no buildspec and the zip carries buildspec.yml at its root, or when buildspecOverride names a path such as tools/buildspec.yml; it is 'Unable to parse YAML file' when the project's source.buildspec holds a path such as ci/spec.yml (the emulator evidently parses the path string itself as YAML instead of opening it). No command phase runs, so nothing the buildspec declares is observable.
Why: every client that keeps its buildspec in the repository/zip — the default and documented layout — gets a build that fails before any command runs, with a diagnostic that says the buildspec is absent when it is present. Only inline buildspecs work, which no real project uses.
Fix: the build runner's source/buildspec resolution step in the CodeBuild service crate: after the source archive is unpacked, resolve the buildspec in this order — buildspecOverride/source.buildspec treated as inline YAML only when it parses as a buildspec mapping, otherwise as a path under the primary source root, otherwise buildspec.yml at the source root — and only report YAML_FILE_ERROR 'YAML file does not exist' when that resolution finds no file.
Traces: codebuild.cd-in-the-build-phase-carries-into-the-post-build-phase, codebuild.s3-source-root-buildspec-runs-in-codebuild-src-dir-when-the-project-names-none, codebuild.s3-source-without-a-root-buildspec-build-rejected-until-a-buildspec-path-is-given, codebuild.secondary-s3-source-unpacks-into-its-identifier-dir-and-the-project-buildspec-path-runs.

Cause 2 of 8: a build that fails in DOWNLOAD_SOURCE records no FINALIZING phase.
AWS: Smithy: BuildPhaseType = [SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED]. A build that fails early still finalizes: AWS records (SUBMITTED, SUCCEEDED), (QUEUED, SUCCEEDED), (PROVISIONING, SUCCEEDED), (DOWNLOAD_SOURCE, FAILED), (FINALIZING, SUCCEEDED), (COMPLETED, null) with the failed phase's contexts carrying statusCode YAML_FILE_ERROR and message 'YAML file does not exist' (fixed text; no variable part).
Emulator: the phase list jumps straight from the failed phase to COMPLETED — (DOWNLOAD_SOURCE, FAILED), (COMPLETED, None) — with FINALIZING absent. The same omission is visible on every early-failing build in cause 1.
Why: a client that keys off the FINALIZING record (to tell a finalized build from one torn down mid-flight, or to compute per-phase timing) sees a phase list AWS never emits, and a phase-sequence assertion over a failed build cannot be satisfied.
Fix: the build runner's phase state machine: on any terminal failure before COMPLETED, append the FINALIZING phase with phaseStatus SUCCEEDED before COMPLETED, as the success path already does.
Traces: codebuild.s3-zip-source-without-a-buildspec-fails-download-source-with-yaml-file-error.

Cause 3 of 8: `on-failure: ABORT` on a phase is ignored — POST_BUILD and UPLOAD_ARTIFACTS run after a failed BUILD.
AWS: in buildspec 0.2, phases.<phase>.on-failure takes ABORT or CONTINUE (recorded + buildspec reference). With CONTINUE (and with on-failure unset, the default for BUILD) a failed BUILD is followed by POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED; with ABORT the build stops after the failed phase and runs only FINALIZING then COMPLETED — POST_BUILD's commands never run and its output never appears in the log. In both arms buildStatus is FAILED and the BUILD phase context is COMMAND_EXECUTION_ERROR 'Error while executing command: <command>. Reason: exit status <code>' (fixed text with the failing command and its exit status taken from the build).
Emulator: the ABORT arm ran (BUILD, FAILED), (POST_BUILD, SUCCEEDED), (UPLOAD_ARTIFACTS, SUCCEEDED), (FINALIZING, SUCCEEDED), (COMPLETED, None) — identical to the CONTINUE arm, so the directive has no effect and post_build output is emitted.
Why: a buildspec that uses ABORT to stop a broken build before its publish/deploy post_build step has that step executed anyway; the emulator runs work AWS would have skipped.
Fix: the build runner's phase state machine: honour each phase's on-failure directive, defaulting to CONTINUE, and skip the remaining command/artifact phases on ABORT.
Traces: codebuild.build-phase-on-failure-continue-runs-post-build-while-abort-skips-it-and-finally-runs-in-both.

Cause 4 of 8: `env: shell: bash` is ignored — commands still run under the default sh.
AWS: buildspec 0.2 supports env/shell; with shell: bash the phase commands run under bash, so BASH_VERSION is set in the command environment and bash-only syntax such as [[ a == a ]] is accepted. With no shell set, Linux builds run under the default /bin/sh, where BASH_VERSION is unset.
Emulator: with shell: bash the build SUCCEEDS but the exported SHELL_SEEN is the empty marker, i.e. BASH_VERSION read '' — the same value the no-shell control produces — so the commands did not run under bash.
Why: a buildspec that selects bash and relies on bash-only syntax ([[ ]], arrays, process substitution) silently runs under sh; constructs either misbehave or fail with a syntax error that AWS would not produce, and the two shells become indistinguishable.
Fix: the build runner's command execution step: read env.shell from the resolved buildspec and invoke the phase command sequence under that interpreter (bash when requested), falling back to /bin/sh.
Traces: codebuild.bash-shell-runs-bash-syntax-and-base-directory-artifacts-drop-the-directory-prefix.

Cause 5 of 8: the standard build images carry none of the documented tools on PATH.
AWS: the managed images (recorded behavior for aws/codebuild/standard:7.0 and aws/codebuild/amazonlinux-x86_64-standard:5.0, documented at https://docs.aws.amazon.com/codebuild/latest/userguide/build-env-ref-available.html) provide a shell plus the runtimes and CLIs the image's tool list names, so `command -v sh`, `uname`, `python3`, `node`, `java`, `git` and `aws` all resolve inside a build.
Emulator: inside a build on aws/codebuild/standard:7.0, `command -v` reported ' sh=missing uname=missing python3=missing node=missing java=missing git=missing aws=missing' — not one documented tool, not even sh or uname, is resolvable.
Why: any buildspec that calls a tool from the image (git clone, pip/npm, the AWS CLI) fails inside the emulator for a reason AWS never produces, so no realistic build can be emulated even though the phase flow reports success.
Fix: the build environment/container provisioning for the managed image ids in the CodeBuild service crate: the execution environment a phase command runs in must expose the image's documented toolchain on PATH.
Traces: codebuild.build-container-sets-the-documented-build-variables-and-image-tools-on-path.

Cause 6 of 8: a build whose buildspec declares a `reports:` section never leaves IN_PROGRESS.
AWS: a buildspec with a reports section naming a report-group ARN (files/base-directory/file-format JUNITXML) runs its commands, creates one report in that group during the build and reaches a terminal buildStatus (SUCCEEDED here) like any other build; the report then lists under ListReportsForReportGroup with an ARN arn:aws:codebuild:<region>:<account>:report/<group>:<id> and its test cases read back via DescribeTestCases.
Emulator: BatchGetBuilds keeps reporting buildStatus 'IN_PROGRESS' for the whole poll budget (~600 s) and the build never becomes complete, so no report is ever created and nothing downstream (ListReportsForReportGroup, DescribeTestCases, DeleteReportGroup with and without deleteReports) can be exercised. Both checks that drive a reports: build hang the same way; the buildspec in both is supplied as JSON text on source.buildspec.
Why: a build is a terminal-state resource — a client polling BatchGetBuilds waits forever, and the entire test-report surface (reports, test cases, report-group deletion semantics) is unreachable.
Fix: the build runner's reports handling (and the JSON-form buildspec parse it goes through): the build must advance to a terminal status and create/update the declared report, instead of stalling the phase machine.
Traces: codebuild.report-group-delete-with-reports-flag-removes-build-report, codebuild.report-group-delete-without-reports-flag-rejected-while-report-held.

Cause 7 of 8: StartBuild accepts an environmentVariablesOverride that names one variable twice.
AWS: Smithy: StartBuild.environmentVariablesOverride : EnvironmentVariables (list of EnvironmentVariable{name required, value required, type}); errors include InvalidInputException (client, HTTP 400). AWS refuses an override list with a duplicated name and starts NO build: error code InvalidInputException, message 'EnvironmentVariable name cannot be duplicated' (fixed text, no variable part), and the project then lists no build for the refused start.
Emulator: the call succeeds and returns a started build (a build id was handed back), so a duplicate-name override is accepted and leaves a build behind.
Why: the duplicated variable resolves to whichever entry the emulator keeps, so a client gets a build running with a value AWS would never have let it start; the refusal a caller handles never arrives and the extra build pollutes ListBuildsForProject.
Fix: StartBuild's input validation in the StartBuild handler: reject duplicate names across environmentVariablesOverride before any build state is created, with InvalidInputException and the message above.
Traces: codebuild.start-build-override-naming-one-variable-twice-rejected.

Cause 8 of 8: a secondary artifact's bucketOwnerAccess outside the enum is refused with the generic Smithy constraint message instead of CodeBuild's artifacts wording.
AWS: Smithy: BucketOwnerAccess is an enum with values [NONE, READ_ONLY, FULL], reached via StartBuild.secondaryArtifactsOverride : ProjectArtifactsList (max 12). A value outside the set is refused with InvalidInputException and CodeBuild's own artifacts message 'Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL' — the whole string is fixed text; it names neither the rejected value nor the member path.
Emulator: the refusal message is "1 validation error detected: Value 'WRITE' at 'secondaryArtifactsOverride.1.member.bucketOwnerAccess' failed to satisfy constraint: Member must satisfy enum value set: [FULL, READ_ONLY, NONE]" — the generic constraint template, interpolating the rejected value and a member path AWS does not report here.
Why: a client matching on the documented artifacts wording (or logging it for operators) sees a message AWS never sends; this is the same message-style defect class as the open issues 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md and 20261209T141626Z-codebuild-enum-value-sets-are-stale-and-enum.md, but on the secondary-artifact bucketOwnerAccess path, which neither of them names.
Fix: StartBuild's artifacts validation in the CodeBuild service crate: validate bucketOwnerAccess on primary and secondary artifacts in the service's own validation layer and emit the fixed artifacts message, rather than letting the generic Smithy enum-constraint serializer answer.
Traces: codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected.

## Evidence
Cause 1 — expected: the build reads the buildspec from the source and SUCCEEDS; actual (4 checks):
  codebuild.cd-in-the-build-phase-carries-into-the-post-build-phase: "build ended 'FAILED', expected SUCCEEDED; phases=[('SUBMITTED','SUCCEEDED',[]),('QUEUED','SUCCEEDED',[]),('PROVISIONING','SUCCEEDED',['']),('DOWNLOAD_SOURCE','FAILED',['YAML file does not exist']),('COMPLETED',None,[])]" — the zip holds buildspec.yml at its root and sub/f.txt beneath it.
  codebuild.s3-source-root-buildspec-runs-in-codebuild-src-dir-when-the-project-names-none: "the build from the source's own buildspec ended 'FAILED'; ... ('DOWNLOAD_SOURCE','FAILED',[{'statusCode':'YAML_FILE_ERROR','message':'YAML file does not exist'}]),('COMPLETED',None,None)".
  codebuild.s3-source-without-a-root-buildspec-build-rejected-until-a-buildspec-path-is-given: "the same zip with buildspecOverride tools/buildspec.yml ended 'FAILED'; phases [... ('DOWNLOAD_SOURCE','FAILED',['YAML_FILE_ERROR']),('COMPLETED',None,[])]".
  codebuild.secondary-s3-source-unpacks-into-its-identifier-dir-and-the-project-buildspec-path-runs: "the two-source build ended 'FAILED'; ... ('DOWNLOAD_SOURCE','FAILED',[{'statusCode':'YAML_FILE_ERROR','message':'Unable to parse YAML file'}]),('COMPLETED',None,None)" — the project names buildspec ci/spec.yml.

Cause 2 — expected phases for a buildspec-less build: [('SUBMITTED','SUCCEEDED'),('QUEUED','SUCCEEDED'),('PROVISIONING','SUCCEEDED'),('DOWNLOAD_SOURCE','FAILED'),('FINALIZING','SUCCEEDED'),('COMPLETED',None)]; actual: [('SUBMITTED','SUCCEEDED'),('QUEUED','SUCCEEDED'),('PROVISIONING','SUCCEEDED'),('DOWNLOAD_SOURCE','FAILED'),('COMPLETED',None)] — FINALIZING missing.

Cause 3 — expected with on-failure ABORT: head + [('FINALIZING','SUCCEEDED'),('COMPLETED',None)] after ('BUILD','FAILED'); actual: "with on-failure ABORT the phases ran as [('SUBMITTED','SUCCEEDED'),('QUEUED','SUCCEEDED'),('PROVISIONING','SUCCEEDED'),('DOWNLOAD_SOURCE','SUCCEEDED'),('INSTALL','SUCCEEDED'),('PRE_BUILD','SUCCEEDED'),('BUILD','FAILED'),('POST_BUILD','SUCCEEDED'),('UPLOAD_ARTIFACTS','SUCCEEDED'),('FINALIZING','SUCCEEDED'),('COMPLETED',None)]".

Cause 4 — expected: with shell: bash, BASH_VERSION is a non-empty version and [[ a == a ]] yields 'matched'; actual: "with shell bash, BASH_VERSION read '', expected a version".

Cause 5 — expected: " sh=found uname=found python3=found node=found java=found git=found aws=found"; actual: "on 'aws/codebuild/standard:7.0' command -v reported ' sh=missing uname=missing python3=missing node=missing java=missing git=missing aws=missing'".

Cause 6 — expected: the build reaches SUCCEEDED and the report group then holds exactly one report whose test cases read back; actual (both checks): "build still 'IN_PROGRESS' at the deadline" after the full poll budget.

Cause 7 — expected: ('InvalidInputException', 'EnvironmentVariable name cannot be duplicated') and no build started; actual: "StartBuild accepted the override and started a build (68-character id)".

Cause 8 — expected message: "Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL"; actual message: "1 validation error detected: Value 'WRITE' at 'secondaryArtifactsOverride.1.member.bucketOwnerAccess' failed to satisfy constraint: Member must satisfy enum value set: [FULL, READ_ONLY, NONE]".

## Steps to Reproduce
All steps use the codebuild (plus s3/iam/logs) clients against the emulator.

Cause 1: put a zip in S3 holding buildspec.yml at its root plus a data file; CreateProject with source {type: S3, location: <bucket>/<key>} and no buildspec; StartBuild; poll BatchGetBuilds. Repeat with (a) buildspecOverride="tools/buildspec.yml" naming a file inside the zip and (b) the project's source.buildspec set to a path such as "ci/spec.yml". Each build FAILS in DOWNLOAD_SOURCE with YAML_FILE_ERROR; the same zip with an inline buildspec string succeeds.

Cause 2: same S3 zip source but with NO buildspec anywhere and none on the project; StartBuild; read the completed build's phases — FINALIZING is absent between the FAILED DOWNLOAD_SOURCE and COMPLETED.

Cause 3: CreateProject (NO_SOURCE) and StartBuild three times with buildspecOverride where the build phase runs a command that exits non-zero, once with on-failure: CONTINUE, once with on-failure: ABORT, once with no directive, each with a post_build phase; compare the phase lists — the ABORT arm still runs POST_BUILD and UPLOAD_ARTIFACTS.

Cause 4: StartBuild with a buildspec whose env sets shell: bash and whose build phase exports "v${BASH_VERSION}" as an exported-variable; read exportedEnvironmentVariables from BatchGetBuilds — the value is "v".

Cause 5: StartBuild on image aws/codebuild/standard:7.0 with a buildspec that runs `command -v sh uname python3 node java git aws` and exports the result; every tool reports missing.

Cause 6: CreateReportGroup (type TEST, NO_EXPORT); CreateProject (NO_SOURCE) whose buildspec declares reports: {<group-arn>: {files: [junit.xml], base-directory: out, file-format: JUNITXML}} and whose build phase writes out/junit.xml; StartBuild and poll BatchGetBuilds — buildStatus stays IN_PROGRESS indefinitely.

Cause 7: CreateProject (NO_SOURCE); StartBuild with environmentVariablesOverride=[{name: PICKED, value: first, type: PLAINTEXT}, {name: PICKED, value: second, type: PLAINTEXT}] — it returns a build instead of InvalidInputException.

Cause 8: StartBuild with secondaryArtifactsOverride whose entry sets bucketOwnerAccess='WRITE' — the InvalidInputException message is the generic constraint text, not the artifacts text.
