Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ssm.parameter-store-project-without-environment-type-rejected codebuild__ssm.start-build-override-variable-type-outside-enum-rejected codebuild__ssm.parameter-store-variable-precedence-start-build-over-project-over-buildspec
Issue-Key: codebuild__ssm.parameter-store-project-without-environment-type-rejected|run#20|AssertionError|assert (code, message) == (
Issue-Key: codebuild__ssm.start-build-override-variable-type-outside-enum-rejected|run#20|AssertionError|assert (code, message) == (
Issue-Key: codebuild__ssm.parameter-store-variable-precedence-start-build-over-project-over-buildspec|run#28|AssertionError|assert labels["no override"] == {"PICKED_FROM": "project", "SPEC_ONLY_FROM": "buildspec"}, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# codebuild__ssm: 2 net-new divergences — generic Smithy validation messages instead of CodeBuild's InvalidInputException wording, and buildspec env variables are not applied to the build

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Cause 1 of 2: CodeBuild input refusals carry generic constraint-validation messages instead of the service's own wording.
AWS: recorded behavior only. CreateProject with an environment that has no type is refused HTTP 400 InvalidInputException with message exactly "Type is required for environment" (all fixed text), and nothing is created (BatchGetProjects answers projectsNotFound). StartBuild with environmentVariablesOverride whose type is outside the enum is refused HTTP 400 InvalidInputException with message "Invalid environment variable type provided: <type>" — fixed text plus the rejected type from the request — and no build is started.
Emulator: the same code but a generic validation dump: "1 validation error detected: Value null at 'environment.type' failed to satisfy constraint: Member must not be null" and "1 validation error detected: Value 'PARAMETERSTORE' at 'environmentVariablesOverride.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [PARAMETER_STORE, SECRETS_MANAGER, PLAINTEXT]".
Why: a caller that matches or shows CodeBuild's documented refusal reason sees text AWS never emits, and the message exposes internal member paths (environmentVariablesOverride.1.member.type) rather than naming the field as CodeBuild does.
Fix: the CreateProject and StartBuild handlers' input validation messages (service-specific wording, not the generic constraint serializer).
Traces: codebuild__ssm.parameter-store-project-without-environment-type-rejected, codebuild__ssm.start-build-override-variable-type-outside-enum-rejected.

Cause 2 of 2: environment variables declared in the buildspec never reach the build.
AWS: recorded behavior only. A variable declared only in the buildspec's env block is present in the build with the buildspec's value, while a variable defined in both the project environment and the buildspec takes the project's value (project beats buildspec, StartBuild override beats both).
Emulator: with no override the build read PICKED_FROM='project' (correct) but SPEC_ONLY_FROM='unknown' — the buildspec-only variable was never set in the build environment.
Why: any buildspec that declares its own env variables runs with them unset, so builds that succeed on AWS fail or silently take defaults here, and the documented precedence cannot be observed.
Fix: the build execution path that merges buildspec env/variables with the project environment and StartBuild overrides.
Traces: codebuild__ssm.parameter-store-variable-precedence-start-build-over-project-over-buildspec.

## Evidence
Cause 1 — AssertionError: CreateProject with no environment type answered 'InvalidInputException': "1 validation error detected: Value null at 'environment.type' failed to satisfy constraint: Member must not be null" (expected message 'Type is required for environment'); AssertionError: StartBuild with variable type 'PARAMETERSTORE' answered 'InvalidInputException': "1 validation error detected: Value 'PARAMETERSTORE' at 'environmentVariablesOverride.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [PARAMETER_STORE, SECRETS_MANAGER, PLAINTEXT]" (expected 'Invalid environment variable type provided: PARAMETERSTORE').
Cause 2 — AssertionError: without an override the build saw {'PICKED_FROM': 'project', 'SPEC_ONLY_FROM': 'unknown'}; the project's parameter must beat the buildspec's and the buildspec-only variable keep its own.

## Steps to Reproduce
1. codebuild.create_project(..., environment={'image':..., 'computeType':'BUILD_GENERAL1_SMALL', 'environmentVariables':[...]}) with no 'type' key (use a client with parameter_validation disabled) and read Error.Message.
2. codebuild.start_build(projectName=..., environmentVariablesOverride=[{'name':'X','value':'/p','type':'PARAMETERSTORE'}]) and read Error.Message.
3. Create a project whose buildspec env/variables declares a variable not present in the project environment, start a build and echo it. Re-run the three checks in trace_ids.
