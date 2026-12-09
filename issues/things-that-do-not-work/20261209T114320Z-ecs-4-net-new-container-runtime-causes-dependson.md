Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.container-depends-on-complete-starts-main-only-after-init-exits ecs.environment-file-variables-reach-the-container-and-a-run-task-override-wins-a-shared-name ecs.fargate-entry-point-runs-its-command-inside-the-amazon-linux-image-from-the-working-directory ecs.read-only-root-filesystem-rejects-writes-of-a-container-running-as-its-user-in-its-working-directory
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.container-depends-on-complete-starts-main-only-after-init-exits|_wait#21|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {last!r}")
Issue-Key: ecs.environment-file-variables-reach-the-container-and-a-run-task-override-wins-a-shared-name|run#33|AssertionError|assert lines == [f"SHARED=override-{token}", f"FILE_ONLY=only-{token}"], (
Issue-Key: ecs.fargate-entry-point-runs-its-command-inside-the-amazon-linux-image-from-the-working-directory|run#30|AssertionError|assert lines == expected, (
Issue-Key: ecs.read-only-root-filesystem-rejects-writes-of-a-container-running-as-its-user-in-its-working-directory|_wait#25|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {last!r}")
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecs: 4 net-new container-runtime causes — dependsOn COMPLETE never completes, S3 environmentFiles are dropped, the container session is not the image (no $0/$HOME/rootfs), and user/readonlyRootFilesystem are not enforced

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Four net-new ECS data-plane causes found by the behavioral replay of this checkout. Containers DO now produce log lines, so these are not the old 'containers never execute' finding: each cause is a specific in-container behaviour the emulator gets wrong, and all FOUR must be closed before this issue is submitted. Neighbouring open issues 20261104T062603Z-ecs-containers-never-execute-no-in-container-behaviour.md, 20261105T143800Z-ecs-2-net-new-causes-containers-never-execute.md and 20261112T091000Z-ecs-container-session-has-no-program-for-the-utilities-recorded-probes-use.md describe the surrounding area but carry none of these checks' replay keys; the checks below now reach real output and diverge on it.

Cause 1 of 4: a non-essential container another container dependsOn with condition COMPLETE never exits, so the task never reaches STOPPED.
AWS: Smithy com.amazonaws.ecs#ContainerDependency.condition targets ContainerCondition [START, COMPLETE, SUCCESS, HEALTHY]; COMPLETE requires the dependent container to run to completion (exit) before the depending container starts. AWS runs the init container's command, it exits, the essential container then starts, and when the essential container exits the task stops: DescribeTasks reports lastStatus STOPPED with stopCode EssentialContainerExited and the containers' exitCodes (the check's main container exits 4).
Emulator: the init container stays at lastStatus RUNNING forever and the task never leaves RUNNING — the check times out waiting for the task to stop, with DescribeTasks still reporting containers[name='init'].lastStatus 'RUNNING'. The container's command is accepted but its process is never reaped, so no COMPLETE dependency is ever satisfied and the task has no terminal state.
Why: every init-container pattern (migrations, config fetch, log shipper warm-up) depends on COMPLETE releasing the main container, and every one-shot task depends on the task reaching STOPPED with a stopCode/exitCode. A client waiting on either waits forever, and the exit code of the work it ran is unreadable.
Fix: the container lifecycle in the ecs crate's task state machine — run a container's command to completion, record its exitCode and move it to STOPPED, release containers whose dependsOn COMPLETE/SUCCESS is then satisfied, and stop the task with stopCode EssentialContainerExited when an essential container exits.
Traces: ecs.container-depends-on-complete-starts-main-only-after-init-exits.

Cause 2 of 4: variables from a container's S3 environmentFiles never reach the container.
AWS: Smithy ContainerDefinition.environmentFiles — "A list of files containing the environment variables to pass to a container. This parameter maps to the --env-file option to docker run ... Each line in an environment file contains an environment variable in VARIABLE=VALUE format", and "If there are environment variables specified using the environment parameter in a container definition, they take precedence over the variables contained within an environment file." With a RunTask containerOverrides environment entry sharing a name with the file, the override wins; a name only the file sets is still visible to the process.
Emulator: the name shared with the RunTask override is correct, but the file-only name is EMPTY — the container printed ['SHARED=override-<token>', 'FILE_ONLY='] where AWS prints ['SHARED=override-<token>', 'FILE_ONLY=only-<token>'] (the token is a per-run value; the requirement is that the file-only variable has the file's value). The environmentFiles member is accepted and round-trips on the task definition, but its S3 object is never fetched or parsed into the container's environment.
Why: environment files are how task definitions keep configuration out of the definition itself. A container silently starts with those variables unset, so the workload reads empty configuration instead of failing loudly, and the documented precedence rule cannot be tested at all.
Fix: the container-launch environment composition in the ecs crate's task runtime — read each environmentFiles entry from S3 with the execution role, parse VARIABLE=VALUE lines (ignoring # comments), apply them under the container definition's `environment` and under RunTask containerOverrides.environment.
Traces: ecs.environment-file-variables-reach-the-container-and-a-run-task-override-wins-a-shared-name.

Cause 3 of 4: the container's session is not the image — $0 is a bare command name, HOME is unset, and the image's root filesystem is absent.
AWS: Smithy ContainerDefinition.entryPoint/command/workingDirectory map to docker run's --entrypoint, the command and --workdir; the process runs inside the image's filesystem. Recorded behavior for the public.ecr.aws/amazonlinux/amazonlinux image: with workingDirectory /var and entryPoint ['/bin/sh','-c'], the script `pwd && cd /tmp && pwd && echo $0 $HOME && cat /etc/os-release | head -1` prints exactly '/var', '/tmp', '/bin/sh /root' ($0 is the entryPoint's program path, HOME is /root) and 'NAME="Amazon Linux"' from the image's /etc/os-release.
Emulator: the awslogs stream holds '/var', '/tmp', 'sh ' and 'cat: /etc/os-release: No such file or directory' — the working directory is honoured, but $0 is the bare word 'sh' instead of the entryPoint's path, HOME is empty, and nothing from the image's root filesystem exists, so reading any file the image ships fails.
Why: a container is defined by its image. Anything that re-executes itself through $0, resolves paths under $HOME, or reads a file the image ships (certificates, interpreters, /etc/os-release, package metadata) behaves differently from AWS, and a caller cannot tell whether a failure is its own or the platform's.
Fix: the container execution component in the ecs crate's task runtime — run the command through the image's root filesystem with the entryPoint's argv[0] as $0 and the image's environment (including HOME) applied, rather than a built-in shell over an empty filesystem.
Traces: ecs.fargate-entry-point-runs-its-command-inside-the-amazon-linux-image-from-the-working-directory.

Cause 4 of 4: neither `user` nor `readonlyRootFilesystem` is enforced on a container's writes.
AWS: Smithy ContainerDefinition.readonlyRootFilesystem — "When this parameter is true, the container is given read-only access to its root file system. This parameter maps to ReadonlyRootfs ... and the --read-only option to docker run" — and ContainerDefinition.user (docker run --user). Recorded behavior for the script `id -u; pwd; touch /x 2>&1 || echo ro; touch w 2>&1 && echo wrote || echo ro-w` run as user 1000 in /tmp: the writable twin prints 1000, /tmp, a `touch: ...: Permission denied` line (EACCES, because uid 1000 may not write /), 'ro', then 'wrote'; the readonlyRootFilesystem container prints 1000, /tmp, a `touch: ...: Read-only file system` line (EROFS), 'ro', a second EROFS line for its own working directory, then 'ro-w'.
Emulator: the twin printed only ['1000', '/tmp', 'wrote'] — `touch /x` SUCCEEDED (no error line and no 'ro'), so the container's filesystem honours neither the uid's permissions nor, for the locked container, the read-only root; the check times out waiting for the five lines AWS produces.
Why: readonlyRootFilesystem and a non-root user are security controls. A client's hardening test passes against the emulator while the container is in fact writing anywhere as a privileged identity, which is the opposite of the guarantee being verified, and a workload that depends on EROFS/EACCES behaviour diverges silently.
Fix: the container filesystem/identity enforcement in the ecs crate's task runtime — run the process as the container definition's `user` with that uid's permissions on the mounted filesystem, and mount the root filesystem read-only (EROFS on every write outside a declared volume) when readonlyRootFilesystem is true.
Traces: ecs.read-only-root-filesystem-rejects-writes-of-a-container-running-as-its-user-in-its-working-directory.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (827/941 passed). The four failing checks:

Cause 1 — ecs.container-depends-on-complete-starts-main-only-after-init-exits:
  AssertionError: 'timed out waiting for task arn:aws:ecs:<region>:<account>:task/<cluster>/<task-id> to stop'; last DescribeTasks read shows the task still CONNECTED/RUNNING with containers[0] {'name': 'init', 'lastStatus': 'RUNNING'}.
  Expected (AWS): init exits, main starts after it, task lastStatus STOPPED, stopCode EssentialContainerExited, main exitCode 4.

Cause 2 — ecs.environment-file-variables-reach-the-container-and-a-run-task-override-wins-a-shared-name:
  AssertionError: 'expected the override to win SHARED and the file to supply FILE_ONLY; the container printed [\'SHARED=override-<token>\', \'FILE_ONLY=\']'.
  Expected (AWS): ['SHARED=override-<token>', 'FILE_ONLY=only-<token>'].

Cause 3 — ecs.fargate-entry-point-runs-its-command-inside-the-amazon-linux-image-from-the-working-directory:
  AssertionError: "the stream holds ['/var', '/tmp', 'sh ', 'cat: /etc/os-release: No such file or directory'], expected exactly these lines in order: ['/var', '/tmp', '/bin/sh /root', 'NAME=\"Amazon Linux\"']".

Cause 4 — ecs.read-only-root-filesystem-rejects-writes-of-a-container-running-as-its-user-in-its-working-directory:
  AssertionError: 'timed out waiting for five lines from the twin container; last read [\'1000\', \'/tmp\', \'wrote\']'.
  Expected (AWS), after reducing each failed write to its errno: twin = ['1000', '/tmp', 'EACCES', 'ro', 'wrote']; readonlyRootFilesystem container = ['1000', '/tmp', 'EROFS', 'ro', 'EROFS', 'ro-w'].

Cluster, task, log-group and token values above are per-run; the requirements are the task's terminal state and stopCode, the environment values, the exact ordered output lines and the EACCES/EROFS refusals.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1.
2. Cause 1: register a FARGATE/awsvpc task definition with a non-essential 'init' container that exits and an essential 'main' container with dependsOn [{containerName:'init', condition:'COMPLETE'}] exiting 4; RunTask, then poll DescribeTasks. The emulator leaves 'init' RUNNING and the task never reaches STOPPED; AWS stops the task with stopCode EssentialContainerExited.
3. Cause 2: put an .env file in S3 containing SHARED=... and FILE_ONLY=only-<token>, reference it from the container's environmentFiles with an execution role allowed to read it, and RunTask with containerOverrides.environment SHARED=override-<token>; have the container print both variables. The emulator prints FILE_ONLY empty; AWS prints the file's value.
4. Cause 3: register a container on public.ecr.aws/amazonlinux/amazonlinux with entryPoint ['/bin/sh','-c'], workingDirectory /var and the command `pwd && cd /tmp && pwd && echo $0 $HOME && cat /etc/os-release | head -1`, then read its awslogs stream. The emulator logs 'sh ' and 'cat: /etc/os-release: No such file or directory'; AWS logs '/bin/sh /root' and 'NAME="Amazon Linux"'.
5. Cause 4: register two otherwise-identical containers with user '1000', workingDirectory /tmp and command ['sh','-c','id -u; pwd; touch /x 2>&1 || echo ro; touch w 2>&1 && echo wrote || echo ro-w'], one with readonlyRootFilesystem true and one false; RunTask and read both streams. The emulator's writes to / succeed; AWS refuses them with Permission denied (writable twin) and Read-only file system (locked container, including in /tmp).
