Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-auto-snapshot-add-on
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-auto-snapshot-add-on lightsail-container-service-deployment-and-log lightsail-domain-subdomain-name-refused lightsail-instance-alarm-put-update-delete lightsail-static-ip-attach-detach-instance
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|DeleteDisk|4xx->2xx|$.__type
Issue-Key: lightsail|DeleteDisk|4xx->2xx|$.code
Issue-Key: lightsail|DeleteDisk|4xx->2xx|$.message
Issue-Key: lightsail|DeleteDisk|4xx->2xx|status
Issue-Key: lightsail|DeleteDisk|2xx->4xx|$.operations
Issue-Key: lightsail|DeleteDisk|2xx->4xx|status
Issue-Key: lightsail|CreateContainerServiceDeployment|4xx->2xx|$.__type
Issue-Key: lightsail|CreateContainerServiceDeployment|4xx->2xx|$.message
Issue-Key: lightsail|CreateContainerServiceDeployment|4xx->2xx|status
Issue-Key: lightsail|CreateDomain|4xx->2xx|$.__type
Issue-Key: lightsail|CreateDomain|4xx->2xx|$.code
Issue-Key: lightsail|CreateDomain|4xx->2xx|$.message
Issue-Key: lightsail|CreateDomain|4xx->2xx|status
Issue-Key: lightsail|GetDomain|4xx->2xx|$.__type
Issue-Key: lightsail|GetDomain|4xx->2xx|$.code
Issue-Key: lightsail|GetDomain|4xx->2xx|$.message
Issue-Key: lightsail|GetDomain|4xx->2xx|status
Issue-Key: lightsail|GetAlarms|4xx->2xx|$.__type
Issue-Key: lightsail|GetAlarms|4xx->2xx|$.code
Issue-Key: lightsail|GetAlarms|4xx->2xx|$.message
Issue-Key: lightsail|GetAlarms|4xx->2xx|status
Issue-Key: lightsail|DetachStaticIp|4xx->2xx|$.__type
Issue-Key: lightsail|DetachStaticIp|4xx->2xx|$.code
Issue-Key: lightsail|DetachStaticIp|4xx->2xx|$.message
Issue-Key: lightsail|DetachStaticIp|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail accepts requests AWS refuses and serves deleted or unattached resources as live

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDisk

## Description
7 net-new causes sharing ONE fault: guards AWS enforces are missing, so a request AWS refuses with 400 is answered 200 (and, where the refusal is the state check that protects a resource, the emulator's state then diverges from AWS's for the rest of the flow). A missing refusal is the most damaging kind of divergence: client code that relies on the service to reject bad input silently proceeds. A fixer must close all 7 causes below before submitting.

Cause 1 of 7: DeleteDisk on a disk that still has add-ons, without forceDeleteAddOns (lightsail-disk-auto-snapshot-add-on, task#9).
AWS: 400 with __type 'InvalidInputException', code 'InvalidParams' and message 'You cannot delete the Disk <diskName> with addons. Specify the forceDeleteAddons parameter to delete the Disk and its associated addons.' — fixed text with the resource type and the disk name from the request. Smithy DeleteDisk input = {diskName (required), forceDeleteAddOns}; the optional flag exists precisely because the delete is refused without it.
Emulator: 200 — the disk is deleted with its add-ons still configured, and no error body at all.
Why: a client that depends on the guard destroys a disk (and its auto-snapshot schedule) it was supposed to be warned about.
Fix: the DeleteDisk handler must check the stored add-ons and refuse unless forceDeleteAddOns is set.
Traces: lightsail-disk-auto-snapshot-add-on#task#9.

Cause 2 of 7: DeleteDisk WITH forceDeleteAddOns (same fixture, task#10).
AWS: 200 with operations = [the DisableAddOn record {status 'Started', isTerminal false, operationDetails 'DisableAddOn - AutoSnapshot'}, the DeleteDisk record {status 'Succeeded', isTerminal true, operationDetails ''}] — the forced delete first disables the add-on and reports BOTH operations.
Emulator: 400 with no operations — because cause 1 already deleted the disk, the forced delete now finds nothing. Even for a live disk the paired add-on operation record is not modelled by the handler.
Why: the documented forced-delete path is unusable and its operation list is absent.
Fix: the DeleteDisk handler must mint the DisableAddOn + DeleteDisk pair when forceDeleteAddOns is set.
Traces: lightsail-disk-auto-snapshot-add-on#task#10.

Cause 3 of 7: CreateContainerServiceDeployment with an invalid container name (lightsail-container-service-deployment-and-log, task#7).
AWS: 400 with __type 'InvalidInputException' and message 'Container name "<name>" does not match pattern: ^(?:[a-z0-9]{1,2}|[a-z0-9][a-z0-9-]+[a-z0-9])$' — the offending name quoted and the pattern as fixed text. Smithy: the container map's key is constrained by that pattern (the same pattern ContainerServiceName carries).
Emulator: 201 with a deployment body — the deployment is created with an illegal container name.
Why: a name no real deployment can carry is accepted, so a client's validation testing passes against the emulator and fails against AWS.
Fix: the CreateContainerServiceDeployment input validation must enforce the container-name pattern on every map key.
Traces: lightsail-container-service-deployment-and-log#task#7.

Cause 4 of 7: CreateDomain with a trailing-dot/sub-domain-form name (lightsail-domain-subdomain-name-refused, task#1).
AWS: 400 with __type 'InvalidInputException', code 'InvalidDomainName' and message "Input error: The format of this domain name is invalid. Domain names must be a series of labels separated by '.'. Domain Name: <domainName>" — fixed text with the requested name appended.
Emulator: 200, the domain is created.
Fix: the CreateDomain handler must validate the domain-name form and refuse with that code and message.
Traces: lightsail-domain-subdomain-name-refused#task#1.

Cause 5 of 7: GetDomain for that never-created domain (same fixture, task#2).
AWS: 400 with __type 'NotFoundException', code 'DoesNotExist' and message 'The Domain does not exist: <domainName>' — the domain was refused at create time, so it does not exist.
Emulator: 200 with the domain the invalid create minted.
Why: the state diverges for the rest of the flow — the emulator holds a DNS zone AWS would never have.
Fix: follows from cause 4.
Traces: lightsail-domain-subdomain-name-refused#task#2.

Cause 6 of 7: GetAlarms for a deleted alarm (lightsail-instance-alarm-put-update-delete, task#10).
AWS: 400 with __type and code 'NotFoundException' and message 'The specified resource <alarmName> does not exist within types [Alarm]. Please provide a valid resource name.' — fixed text with the requested name and the type list.
Emulator: 200 (an alarm listing) for a name DeleteAlarm has already removed.
Why: a client cannot confirm a delete; the deleted alarm reads back as live.
Fix: the GetAlarms handler must refuse an alarmName that names no stored alarm instead of answering a 200 listing.
Traces: lightsail-instance-alarm-put-update-delete#task#10.

Cause 7 of 7: DetachStaticIp on a static IP that is not attached (lightsail-static-ip-attach-detach-instance, task#11).
AWS: 400 with __type 'OperationFailureException', code 'InvalidResourceState' and message '<staticIpName> is not attached to an instance.' — the name from the request plus the fixed text. Smithy DetachStaticIp models OperationFailureException (400) exactly for this.
Emulator: 200 with an operations list, as if a detach had happened.
Why: idempotency and error handling around static-IP detach are wrong: a client is told a no-op detach succeeded.
Fix: the DetachStaticIp handler must check the stored attachment and raise OperationFailureException when there is none.
Traces: lightsail-static-ip-attach-detach-instance#task#11.

## Evidence
Expected (recorded AWS) vs actual (emulator):
1. DeleteDisk (add-ons, no force) — expected 400 {__type 'InvalidInputException', code 'InvalidParams', message 'You cannot delete the Disk <disk> with addons. Specify the forceDeleteAddons parameter to delete the Disk and its associated addons.'}; got 200 with no error members.
2. DeleteDisk (forceDeleteAddOns) — expected 200 with operations = [DisableAddOn record (Started, isTerminal false, operationDetails 'DisableAddOn - AutoSnapshot'), DeleteDisk record (Succeeded, isTerminal true, operationDetails '')]; got 400 with operations absent.
3. CreateContainerServiceDeployment — expected 400 {__type 'InvalidInputException', message 'Container name "worker_one" does not match pattern: ^(?:[a-z0-9]{1,2}|[a-z0-9][a-z0-9-]+[a-z0-9])$'}; got 201 with a deployment body ('worker_one' is the recording's offending name).
4. CreateDomain — expected 400 {__type 'InvalidInputException', code 'InvalidDomainName', message "Input error: The format of this domain name is invalid. Domain names must be a series of labels separated by '.'. Domain Name: <name>"}; got 200.
5. GetDomain — expected 400 {__type 'NotFoundException', code 'DoesNotExist', message 'The Domain does not exist: <name>'}; got 200 with the domain.
6. GetAlarms (deleted alarm) — expected 400 {__type 'NotFoundException', code 'NotFoundException', message 'The specified resource <alarm> does not exist within types [Alarm]. Please provide a valid resource name.'}; got 200.
7. DetachStaticIp (not attached) — expected 400 {__type 'OperationFailureException', code 'InvalidResourceState', message '<staticIp> is not attached to an instance.'}; got 200 with an operations list.
Names in the messages come from the request; the fixed text, codes and statuses are the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateDisk + EnableAddOn(AutoSnapshot) then DeleteDisk(diskName) with no forceDeleteAddOns (answered 200, AWS 400) and then DeleteDisk(forceDeleteAddOns=True) and compare the operations list; CreateContainerServiceDeployment with a container map key 'worker_one'; CreateDomain(domainName='<label>.example.com.'); GetDomain for it; PutAlarm then DeleteAlarm then GetAlarms(alarmName=<deleted>); AllocateStaticIp then DetachStaticIp without attaching it.
