Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.container-environment-files-beyond-ten-rejected ecs.environment-file-without-env-extension-rejected ecs.ephemeral-storage-on-an-ec2-only-task-definition-rejected ecs.fargate-required-task-definition-with-ipc-mode-rejected ecs.host-ipc-mode-with-ipc-namespaced-system-control-rejected ecs.mount-point-without-source-volume-rejected ecs.register-task-definition-mount-point-without-container-path-rejected ecs.task-memory-that-is-not-a-size-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.container-environment-files-beyond-ten-rejected|_refusal#15|AssertionError|raise AssertionError(f"the register was accepted, expected a refusal: {answer!r}")
Issue-Key: ecs.environment-file-without-env-extension-rejected|_error_of#9|AssertionError|raise AssertionError(f"RegisterTaskDefinition accepted the definition: {accepted!r}")
Issue-Key: ecs.ephemeral-storage-on-an-ec2-only-task-definition-rejected|_refusal#7|AssertionError|raise AssertionError(f"the register call was accepted, it should be refused: {result!r}")
Issue-Key: ecs.fargate-required-task-definition-with-ipc-mode-rejected|_rejection#6|AssertionError|raise AssertionError(f"the request should have been refused, it returned {out!r}")
Issue-Key: ecs.host-ipc-mode-with-ipc-namespaced-system-control-rejected|_refused#8|AssertionError|raise AssertionError(f"expected a refusal, the request was accepted: {answer!r}")
Issue-Key: ecs.mount-point-without-source-volume-rejected|_error_of#3|AssertionError|raise AssertionError(f"the register should have been refused, it returned {accepted!r}")
Issue-Key: ecs.register-task-definition-mount-point-without-container-path-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: ecs.task-memory-that-is-not-a-size-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, the register was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# ecs: 8 net-new causes — RegisterTaskDefinition accepts container/volume definitions AWS refuses (environment files, ephemeral storage, ipcMode, systemControls, mount points, task memory)

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Eight net-new root causes under the `### ecs` heading of this replay, all in RegisterTaskDefinition input validation: each of these requests is ACCEPTED with HTTP 200 and mints a revision, where AWS refuses it with a 400 and stores nothing. None of the listed failing checks carried an ALREADY FILED or an OWNED by marker. They are grouped here because they share a service and an entry point, but each is a separate missing admission rule and each must be closed on its own.

=== Cause 1 of 8: more than ten environmentFiles on one container definition is accepted. Failing check: ecs.container-environment-files-beyond-ten-rejected.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ContainerDefinition.environmentFiles: EnvironmentFiles, whose documentation states "You can specify up to ten environment files. The file must have a .env file extension." RegisterTaskDefinition declares ClientException (errorKind client, httpError 400 defaulted). Recorded behavior: an eleventh entry is refused with HTTP 400 ClientException and the message `The maximum number of environment files was exceeded. Specify ten or less and try again.` — the whole sentence is fixed text, nothing is interpolated from the request — and the refused call consumes no revision number (the next accepted register is revision 2).
Emulator: the eleven-file register returns HTTP 200 with a full taskDefinition (revision 2, all eleven environmentFiles echoed back under containerDefinitions[0].environmentFiles, status ACTIVE).
Why:      a client that relies on the ten-file cap to fail fast gets a revision whose eleventh file the real agent would never load, so the task starts in production missing environment variables instead of being rejected at registration; the revision numbering also diverges from AWS from that point on, because AWS does not spend a revision on a refused register.
Fix:      the RegisterTaskDefinition input validation in the ecs service — count environmentFiles per container definition and refuse above ten with AWS's sentence before any revision is minted.
Traces:   ecs.container-environment-files-beyond-ten-rejected.

=== Cause 2 of 8: an environmentFiles value whose S3 object key does not end in .env is accepted. Failing check: ecs.environment-file-without-env-extension-rejected.
AWS:      same member documentation: "The file must have a .env file extension." Recorded behavior: a value naming `.../settings.txt` is refused with HTTP 400 ClientException and the message `An invalid environment file extension was used. Specify a valid .env file and try again.` — entirely fixed text — while the identical request naming `.../settings.env` is accepted.
Emulator: the `.txt` register returns HTTP 200 with revision 1 and the `.txt` object echoed in environmentFiles, plus the derived requiresAttributes entry `ecs.capability.env-files.s3`.
Why:      the extension rule is the only pre-flight a client has against a mistyped object key; accepting it moves the failure to task start-up, where it surfaces as an opaque container-pull/boot failure instead of a 400 at registration.
Fix:      the RegisterTaskDefinition input validation in the ecs service — require the `.env` suffix on each environmentFiles[].value object key and emit AWS's sentence.
Traces:   ecs.environment-file-without-env-extension-rejected.

=== Cause 3 of 8: ephemeralStorage on a task definition whose requiresCompatibilities is [EC2] is accepted. Failing check: ecs.ephemeral-storage-on-an-ec2-only-task-definition-rejected.
AWS:      Smithy models RegisterTaskDefinition.ephemeralStorage: EphemeralStorage and requiresCompatibilities: CompatibilityList; ClientException is a modeled 400. Recorded behavior: requiresCompatibilities=["EC2"] together with ephemeralStorage={sizeInGiB: <n>} is refused with HTTP 400 ClientException and the message `Tasks using the EC2 launch type do not support EphemeralStorage.` — entirely fixed text.
Emulator: HTTP 200, revision 2, with `ephemeralStorage: {sizeInGiB: 30}` stored and echoed, requiresCompatibilities ["EC2"], compatibilities ["EC2","FARGATE"].
Why:      a client reads the accepted revision as a working EC2 task definition with configured ephemeral storage; on AWS no such revision can exist, so templates and IaC that the emulator validates are rejected the moment they are applied to real AWS.
Fix:      the RegisterTaskDefinition input validation in the ecs service — refuse ephemeralStorage when requiresCompatibilities names EC2 (and not FARGATE).
Traces:   ecs.ephemeral-storage-on-an-ec2-only-task-definition-rejected.

=== Cause 4 of 8: ipcMode on a FARGATE-requiring task definition is accepted. Failing check: ecs.fargate-required-task-definition-with-ipc-mode-rejected.
AWS:      Smithy models RegisterTaskDefinition.ipcMode: IpcMode (enum host|task|none). Recorded behavior: requiresCompatibilities=["FARGATE"] with ipcMode="task" is refused with HTTP 400 ClientException and the message `Fargate compatible task definitions do not support ipcMode` — entirely fixed text, no trailing period — and the family keeps no revision; the identical request without ipcMode is accepted.
Emulator: HTTP 200, revision 1, with `ipcMode: 'task'` stored beside requiresCompatibilities ["FARGATE"].
Why:      ipcMode is silently unsupported on Fargate; a client that registers it against the emulator believes the namespace sharing is configured, and the task runs on AWS only after the registration is re-rejected there.
Fix:      the RegisterTaskDefinition input validation in the ecs service — refuse any ipcMode when requiresCompatibilities names FARGATE.
Traces:   ecs.fargate-required-task-definition-with-ipc-mode-rejected.

=== Cause 5 of 8: ipcMode=host together with an IPC-namespaced systemControls entry is accepted. Failing check: ecs.host-ipc-mode-with-ipc-namespaced-system-control-rejected.
AWS:      Smithy models ipcMode: IpcMode and ContainerDefinition.systemControls: SystemControls{namespace,value}. Recorded behavior: ipcMode="host" with a container carrying an IPC-namespaced kernel parameter (the developer guide names `kernel.shmmax` as one) is refused with HTTP 400 ClientException and the message `Specifying 'systemControls' with an ipc namespace is not allowed when ipcMode is set to 'HOST'. Change the value and try again.` — entirely fixed text, including the upper-case `'HOST'`; the same definition carrying only a network-namespaced parameter (`net.ipv4.tcp_keepalive_time`) is accepted.
Emulator: HTTP 200, revision 2, with `ipcMode: 'host'` and `systemControls: [{namespace: 'kernel.shmmax', value: '...'}]` both stored.
Why:      writing an IPC sysctl into the host's own IPC namespace is exactly what the rule protects the instance from; the emulator lets a definition through that AWS treats as a configuration error, so the refusal branch of a client cannot be exercised at all.
Fix:      the RegisterTaskDefinition input validation in the ecs service — classify each systemControls namespace and refuse IPC-namespaced ones when ipcMode is host.
Traces:   ecs.host-ipc-mode-with-ipc-namespaced-system-control-rejected.

=== Cause 6 of 8: a mountPoints entry with no sourceVolume is accepted. Failing check: ecs.mount-point-without-source-volume-rejected.
AWS:      Smithy models MountPoint.sourceVolume with the doc "The name of the volume to mount. Must be a volume name referenced in the name parameter of task definition volume." Recorded behavior: a container mountPoint of `{containerPath: '/data'}` with no sourceVolume is refused with HTTP 400 ClientException and the message `Unknown volume 'null'.` — the fixed text is `Unknown volume '` + the resolved volume name + `'.`, and an omitted sourceVolume resolves to the literal `null`; after the refusal the family does not describe at all (DescribeTaskDefinition answers ClientException `Unable to describe task definition.`).
Emulator: HTTP 200, revision 1, with `mountPoints: [{'containerPath': '/data'}]` stored verbatim and the declared volume left unreferenced.
Why:      a mount point with no source volume mounts nothing; the emulator stores a revision whose container appears to have a data volume and does not, so a client's storage wiring looks correct until it runs on AWS.
Fix:      the RegisterTaskDefinition input validation in the ecs service — resolve every mountPoints[].sourceVolume against the declared volumes and refuse an unresolved one with AWS's sentence.
Traces:   ecs.mount-point-without-source-volume-rejected.

=== Cause 7 of 8: a mountPoints entry with no containerPath — or an empty one — is accepted. Failing check: ecs.register-task-definition-mount-point-without-container-path-rejected.
AWS:      Smithy models MountPoint.containerPath ("The path on the container to mount the host volume at"). Recorded behavior: both `{sourceVolume: '<v>'}` and `{sourceVolume: '<v>', containerPath: ''}` are refused with HTTP 400 ClientException and the message `containerPath should not be null or empty.` — entirely fixed text — and neither refusal stores a revision of the family; the same mount point with a real path and readOnly=true is accepted and reads back unchanged.
Emulator: HTTP 200, revision 1, with `mountPoints: [{'sourceVolume': 'workspace'}]` stored.
Why:      same as Cause 6: a revision that cannot mount anything is presented as valid, and the family now holds a revision AWS would not have minted, so revision numbers drift.
Fix:      the RegisterTaskDefinition input validation in the ecs service — require a non-empty containerPath on every mountPoints entry.
Traces:   ecs.register-task-definition-mount-point-without-container-path-rejected.

=== Cause 8 of 8: a task-level `memory` that is neither a MiB number nor a GB string is accepted. Failing check: ecs.task-memory-that-is-not-a-size-rejected.
AWS:      Smithy models RegisterTaskDefinition.memory: String; InvalidParameterException is a modeled client 400. Recorded behavior: `memory='1 GB'` is accepted and normalised to `'1024'`, `memory='2048'` is accepted, and `memory='lots'` is refused with HTTP 400 InvalidParameterException and the message `Invalid 'memory' setting for task.` — entirely fixed text, the member name in quotes is part of the template — with no revision number consumed.
Emulator: HTTP 200, revision 2, with `memory: 'lots'` stored verbatim on the task definition.
Why:      the task-level memory value is what the scheduler reserves; a revision carrying an unparseable size is accepted here and refused by AWS, and anything that reads the stored value back (placement, CloudFormation drift, cost tooling) now sees a non-numeric size.
Fix:      the RegisterTaskDefinition input validation in the ecs service — parse task cpu/memory into their canonical MiB form and refuse unparseable values with AWS's sentence, keeping the refusal distinct from the task-cpu one.
Traces:   ecs.task-memory-that-is-not-a-size-rejected.

## Evidence
All eight failures are AssertionErrors of the form "expected a refusal, the request was accepted", raised by the check's own `_refusal`/`_error_of` helper after RegisterTaskDefinition answered HTTP 200.

Cause 1 — [mismatch] ecs.container-environment-files-beyond-ten-rejected
  expected: ('ClientException', 'The maximum number of environment files was exceeded. Specify ten or less and try again.')
  actual:   HTTP 200, taskDefinition revision 2 with 11 environmentFiles echoed (the bucket/key names in the recording are this run's generated values, not part of the requirement).

Cause 2 — [mismatch] ecs.environment-file-without-env-extension-rejected
  expected: ('ClientException', 'An invalid environment file extension was used. Specify a valid .env file and try again.')
  actual:   HTTP 200, revision 1 with environmentFiles [{'value': '...settings.txt', 'type': 's3'}].

Cause 3 — [mismatch] ecs.ephemeral-storage-on-an-ec2-only-task-definition-rejected
  expected: ('ClientException', 'Tasks using the EC2 launch type do not support EphemeralStorage.')
  actual:   HTTP 200 (ResponseMetadata HTTPStatusCode 200), revision 2 with 'ephemeralStorage': {'sizeInGiB': 30} and requiresCompatibilities ['EC2'].

Cause 4 — [mismatch] ecs.fargate-required-task-definition-with-ipc-mode-rejected
  expected: ('ClientException', 'Fargate compatible task definitions do not support ipcMode')
  actual:   HTTP 200, revision 1 with 'ipcMode': 'task' and requiresCompatibilities ['FARGATE'].

Cause 5 — [mismatch] ecs.host-ipc-mode-with-ipc-namespaced-system-control-rejected
  expected: ('ClientException', "Specifying 'systemControls' with an ipc namespace is not allowed when ipcMode is set to 'HOST'. Change the value and try again.")
  actual:   HTTP 200, revision 2 with 'ipcMode': 'host' and systemControls [{'namespace': 'kernel.shmmax', 'value': '68719476736'}].

Cause 6 — [mismatch] ecs.mount-point-without-source-volume-rejected
  expected: ('ClientException', "Unknown volume 'null'.")
  actual:   HTTP 200, revision 1 with mountPoints [{'containerPath': '/data'}] and volumes [{'name': 'scratch', 'host': {}}].

Cause 7 — [mismatch] ecs.register-task-definition-mount-point-without-container-path-rejected
  expected: ('ClientException', 'containerPath should not be null or empty.') for both the omitted and the empty containerPath
  actual:   HTTP 200, revision 1 with mountPoints [{'sourceVolume': 'workspace'}].

Cause 8 — [mismatch] ecs.task-memory-that-is-not-a-size-rejected
  expected: ('InvalidParameterException', "Invalid 'memory' setting for task.")
  actual:   HTTP 200, revision 2 with 'memory': 'lots'.
  (The control in the same check passes: memory='1 GB' is stored as '1024'.)

## Steps to Reproduce
For every cause: register the legal neighbour first, confirm it is accepted, then send the one invalid variant and assert the refusal, then confirm the family holds only the accepted revisions (a refused register must not consume a revision number).

1. Cause 1: RegisterTaskDefinition(family=F, networkMode='bridge', executionRoleArn=<role>, containerDefinitions=[{name,image,memory:128, environmentFiles:[10 x {type:'s3', value:'arn:aws:s3:::<bucket>/<key>.env'}]}]) -> 200 revision 1. Repeat with 11 files -> expect 400 ClientException 'The maximum number of environment files was exceeded. Specify ten or less and try again.' Then register the 10-file body again -> revision 2.
2. Cause 2: same shape with one environmentFiles entry ending '.txt' -> expect 400 ClientException 'An invalid environment file extension was used. Specify a valid .env file and try again.'; the '.env' twin is accepted.
3. Cause 3: RegisterTaskDefinition(requiresCompatibilities=['EC2'], networkMode='awsvpc', cpu='256', memory='512', ephemeralStorage={'sizeInGiB':30}) -> expect 400 ClientException 'Tasks using the EC2 launch type do not support EphemeralStorage.'
4. Cause 4: RegisterTaskDefinition(requiresCompatibilities=['FARGATE'], networkMode='awsvpc', cpu='256', memory='512', ipcMode='task') -> expect 400 ClientException 'Fargate compatible task definitions do not support ipcMode'; the same body without ipcMode is accepted.
5. Cause 5: RegisterTaskDefinition(networkMode='bridge', ipcMode='host', containerDefinitions=[{..., systemControls:[{'namespace':'kernel.shmmax','value':'68719476736'}]}]) -> expect 400 ClientException "Specifying 'systemControls' with an ipc namespace is not allowed when ipcMode is set to 'HOST'. Change the value and try again."; the same body with systemControls namespace 'net.ipv4.tcp_keepalive_time' is accepted.
6. Cause 6: RegisterTaskDefinition(volumes=[{'name':'scratch','host':{}}], containerDefinitions=[{..., mountPoints:[{'containerPath':'/data'}]}]) -> expect 400 ClientException "Unknown volume 'null'.", then DescribeTaskDefinition(F) -> ClientException 'Unable to describe task definition.'
7. Cause 7: same with mountPoints [{'sourceVolume':'workspace'}] and with [{'sourceVolume':'workspace','containerPath':''}] -> expect 400 ClientException 'containerPath should not be null or empty.' for both; ListTaskDefinitions(familyPrefix=F) must be empty afterwards.
8. Cause 8: RegisterTaskDefinition(requiresCompatibilities=['EC2'], memory='1 GB', containerDefinitions=[{name,image,memoryReservation:32,essential:true}]) -> 200 with memory '1024'; then memory='lots' -> expect 400 InvalidParameterException "Invalid 'memory' setting for task."; then memory='2048' -> revision 2.
9. Re-replay all eight checks listed in trace_ids.
