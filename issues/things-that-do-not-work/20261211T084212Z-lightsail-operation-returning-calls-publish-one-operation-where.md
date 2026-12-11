Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-block-disk-create-attach-detach-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-block-disk-create-attach-detach-delete lightsail-instance-alarm-put-update-delete lightsail-static-ip-attach-detach-instance lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-snapshot-restore-lifecycle lightsail-load-balancer-create-attach-detach lightsail-bucket-instance-access-grant-and-revoke
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|AttachDisk|2xx->2xx|$.operations[*]
Issue-Key: lightsail|AttachDisk|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DetachDisk|2xx->2xx|$.operations[*]
Issue-Key: lightsail|DetachDisk|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|PutAlarm|2xx->2xx|$.operations[*]
Issue-Key: lightsail|AttachStaticIp|2xx->2xx|$.operations[*]
Issue-Key: lightsail|AttachStaticIp|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DetachStaticIp|2xx->2xx|$.operations[*]
Issue-Key: lightsail|DetachStaticIp|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|CreateDiskSnapshot|2xx->2xx|$.operations[*]
Issue-Key: lightsail|CreateDiskSnapshot|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|CreateDiskSnapshot|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|AttachInstancesToLoadBalancer|2xx->2xx|$.operations[*]
Issue-Key: lightsail|DetachInstancesFromLoadBalancer|2xx->2xx|$.operations[*]
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*]
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].errorCode
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].errorDetails
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].resourceName
Issue-Key: lightsail|SetResourceAccessForBucket|2xx->2xx|$.operations[*].resourceType
Issue-Related: 20261211T084212Z-lightsail-operation-records-omit-operationdetails-errorcode-and-errordetails.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail operation-returning calls publish one Operation where AWS publishes one per affected resource

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachDisk

## Description
10 net-new causes sharing ONE fault: for an operation that touches TWO resources, AWS returns an OperationList with one Operation PER AFFECTED RESOURCE — the first keyed to the resource the request addresses (resourceName/resourceType of that resource, operationDetails naming the counterpart) and the second the mirror record keyed to the counterpart resource. The emulator mints a single record, and that record is also missing operationDetails, so the second half of the pair is simply absent from the response. Smithy: every one of these operations is modelled `-> {operations: OperationList}` (a LIST, not a single Operation) precisely because a multi-resource operation yields several records; Operation.operationDetails is documented 'Details about the operation'. A fixer must close all 10 causes below before submitting.

Cause 1 of 10: AttachDisk (lightsail-block-disk-create-attach-detach-delete, task#8).
AWS: operations = [Disk-side record (operationDetails = the instance name), Instance-side record (resourceType 'Instance', resourceName the instance, operationDetails = the disk name, operationType 'AttachDisk', status 'Started', isTerminal false)].
Emulator: one record, and its operationDetails is absent; operations[1] missing entirely.
Why: a client that polls the instance-side operation id (or lists operations for the instance) never learns the attach happened; waiters keyed to the instance record never settle.
Fix: the AttachDisk handler must mint the mirror Operation for the instance as well as the disk record, and set operationDetails on both.
Traces: lightsail-block-disk-create-attach-detach-delete#task#8.

Cause 2 of 10: DetachDisk success (same fixture, task#13).
AWS: the same pair, operationType 'DetachDisk'.
Emulator: single record, operationDetails absent, operations[1] missing.
Fix: the DetachDisk handler, same rule.
Traces: lightsail-block-disk-create-attach-detach-delete#task#13.

Cause 3 of 10: PutAlarm creating an alarm (lightsail-instance-alarm-put-update-delete, task#4).
AWS: operations = [Alarm-side record (operationDetails = the alarm name), record keyed to the MONITORED resource (resourceType 'Instance', resourceName the monitored instance, operationDetails = the alarm's metric resource, status 'Succeeded', isTerminal true)].
Emulator: one record with operationDetails absent; the monitored-resource record missing.
Why: the alarm's effect on the monitored resource is invisible in that resource's operation history.
Fix: the PutAlarm handler must mint both records.
Traces: lightsail-instance-alarm-put-update-delete#task#4.

Cause 4 of 10: AttachStaticIp (lightsail-static-ip-attach-detach-instance, task#6).
AWS: operations = [StaticIp-side record (operationDetails = the instance name), Instance-side record (operationDetails = the static-IP name, operationType 'AttachStaticIp', isTerminal true, status 'Succeeded')].
Emulator: single record, operationDetails absent, operations[1] missing.
Fix: the AttachStaticIp handler.
Traces: lightsail-static-ip-attach-detach-instance#task#6.

Cause 5 of 10: DetachStaticIp (same fixture, task#9).
AWS: the mirror pair with operationType 'DetachStaticIp'.
Emulator: single record, operations[1] missing.
Fix: the DetachStaticIp handler.
Traces: lightsail-static-ip-attach-detach-instance#task#9.

Cause 6 of 10: CreateDiskSnapshot (lightsail-disk-and-snapshot-listing-lifecycle, task#5).
AWS: operations = [DiskSnapshot-side record (location.availabilityZone the operation scope 'all', operationDetails = the source disk name), Disk-side record (resourceType 'Disk', operationDetails = the snapshot name)].
Emulator: one record only, keyed to the snapshot, with operationDetails absent and the zone set to the snapshot's zone; the disk-side record is missing.
Why: a client watching the SOURCE DISK for snapshot progress sees nothing.
Fix: the CreateDiskSnapshot handler must mint both records.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#5.

Cause 7 of 10: CreateDiskSnapshot in the restore flow (lightsail-disk-snapshot-restore-lifecycle, task#3).
AWS/Emulator/Fix: identical to cause 6, reached from the restore fixture; operations[1] (the Disk-side record) is missing and operationDetails is absent on the record that is served.
Traces: lightsail-disk-snapshot-restore-lifecycle#task#3.

Cause 8 of 10: AttachInstancesToLoadBalancer (lightsail-load-balancer-create-attach-detach, task#6).
AWS: operations = [LoadBalancer-side record (operationDetails = the instance name, location.availabilityZone 'all'), Instance-side record (resourceType 'Instance', operationDetails = the load-balancer name, location.availabilityZone 'all')].
Emulator: both records are minted but neither carries operationDetails, and the instance-side record's availabilityZone is the instance's zone instead of the operation scope 'all'.
Why: the client cannot tell which instance/load-balancer each record refers to.
Fix: the AttachInstancesToLoadBalancer handler must set operationDetails on both records and use the load-balancer operation scope for both locations.
Traces: lightsail-load-balancer-create-attach-detach#task#6.

Cause 9 of 10: DetachInstancesFromLoadBalancer (same fixture, task#10).
AWS/Emulator/Fix: as cause 8 with operationType 'DetachInstancesFromLoadBalancer'.
Traces: lightsail-load-balancer-create-attach-detach#task#10.

Cause 10 of 10: SetResourceAccessForBucket (lightsail-bucket-instance-access-grant-and-revoke, task#7; cluster also covers task#9).
AWS: operations = [Instance-side record FIRST (resourceType 'Instance', resourceName the instance named in the request, location.availabilityZone the Region), Bucket-side record SECOND (resourceType 'Bucket', resourceName the bucket), both with operationDetails and empty errorCode/errorDetails].
Emulator: a single Bucket-side record whose resourceName/resourceType are the bucket, availabilityZone 'all', operationDetails/errorCode/errorDetails absent; the instance-side record is missing, so the record order is wrong too.
Why: granting an instance access to a bucket leaves no trace in the instance's operation history.
Fix: the SetResourceAccessForBucket handler must mint the instance record first and the bucket record second, both fully populated.
Traces: lightsail-bucket-instance-access-grant-and-revoke#task#7.

## Evidence
All 10 clusters are HTTP 200 vs 200 body mismatches.
1. AttachDisk — $.operations[0].operationDetails expected the instance name, got None; $.operations[1] expected {resourceType:'Instance', operationType:'AttachDisk', status:'Started', isTerminal:false, operationDetails:<disk name>, location:{availabilityZone:<instance zone>, regionName:<region>}}, got None.
2. DetachDisk — same two keys, operationType 'DetachDisk'.
3. PutAlarm — $.operations[0].operationDetails expected the alarm name, got None; $.operations[1] expected the Instance-side record (status 'Succeeded', isTerminal true), got None.
4./5. Attach/DetachStaticIp — $.operations[0].operationDetails expected the instance name, got None; $.operations[1] expected the Instance-side record, got None.
6./7. CreateDiskSnapshot — expected operations[0] with location.availabilityZone 'all' and operationDetails = source disk name, got a record with availabilityZone the resource zone and no operationDetails; expected operations[1] (resourceType 'Disk'), got None.
8./9. Attach/DetachInstancesFromLoadBalancer — expected operationDetails on BOTH records and location.availabilityZone 'all' on the Instance-side record; got no operationDetails and the instance's own zone.
10. SetResourceAccessForBucket — expected operations[0] resourceName/resourceType = the Instance and availabilityZone the Region, got the Bucket record with availabilityZone 'all'; expected operations[1] = the Bucket record, got None; errorCode/errorDetails/operationDetails absent.
Resource names, zones and ids in the recordings fill the templates; the requirement is the pair-of-records rule and the populated members.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps named under Traces.
3. Or by hand: CreateInstances + CreateDisk, then AttachDisk(diskName, instanceName) — the response carries ONE operation where AWS carries two (one keyed to the Disk, one to the Instance); repeat for DetachDisk, AttachStaticIp/DetachStaticIp, AttachInstancesToLoadBalancer/DetachInstancesFromLoadBalancer, CreateDiskSnapshot, PutAlarm and SetResourceAccessForBucket, and compare the OperationList length, the per-record resourceName/resourceType and operationDetails.
