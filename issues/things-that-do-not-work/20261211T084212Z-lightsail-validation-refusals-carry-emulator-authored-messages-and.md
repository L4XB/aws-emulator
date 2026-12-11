Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-block-disk-create-attach-detach-delete
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-block-disk-create-attach-detach-delete lightsail-bucket-instance-access-grant-and-revoke lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-snapshot-restore-lifecycle lightsail-instance-alarm-put-update-delete lightsail-instance-ip-address-type-switch lightsail-instance-ports-and-metadata-options lightsail-relational-database-log-streams-and-events lightsail-relational-database-update-events-metrics
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|DetachDisk|4xx->4xx|$.code
Issue-Key: lightsail|DetachDisk|4xx->4xx|$.message
Issue-Key: lightsail|SetResourceAccessForBucket|4xx->4xx|$.__type
Issue-Key: lightsail|CreateDisk|4xx->4xx|$.message
Issue-Key: lightsail|CreateDiskFromSnapshot|4xx->4xx|$.message
Issue-Key: lightsail|PutAlarm|4xx->4xx|$.code
Issue-Key: lightsail|PutAlarm|4xx->4xx|$.message
Issue-Key: lightsail|SetIpAddressType|4xx->4xx|$.code
Issue-Key: lightsail|SetIpAddressType|4xx->4xx|$.message
Issue-Key: lightsail|PutInstancePublicPorts|4xx->4xx|$.message
Issue-Key: lightsail|UpdateInstanceMetadataOptions|4xx->4xx|$.message
Issue-Key: lightsail|GetRelationalDatabaseLogEvents|4xx->4xx|$.code
Issue-Key: lightsail|UpdateRelationalDatabase|4xx->4xx|$.message
Issue-Related: 20261211T084212Z-lightsail-not-found-refusals-use-code-doesnotexist-and.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail validation refusals carry emulator-authored messages and the wrong error code

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetachDisk

## Description
10 net-new causes sharing ONE fault: the emulator refuses invalid requests with its OWN explanatory prose (and in several cases its own error code) instead of AWS's message for that error class. The status is right in every case; the code and/or the message are not, and an error code and message are requirements. A fixer must close all 10 causes below before submitting.

Cause 1 of 10: DetachDisk while the attached instance is running (lightsail-block-disk-create-attach-detach-delete, task#10).
AWS: 400 with code 'InvalidResourceState' and message 'You can only detach the disk when the target instance is stopped. The current state of your instance is: running' — fixed text ending with the instance's current state from the emulator's own state.
Emulator: no code member at all, and the message "You can't detach this disk right now. The instance it is attached to must be stopped first; the state of instance <instance> is: running."
Why: the response carries no error code, so a client cannot classify the refusal at all, and the wording differs from AWS's.
Fix: the DetachDisk handler's state-guard refusal must carry code 'InvalidResourceState' and AWS's sentence.
Traces: lightsail-block-disk-create-attach-detach-delete#task#10.

Cause 2 of 10: SetResourceAccessForBucket with an out-of-enum access value (lightsail-bucket-instance-access-grant-and-revoke, task#11).
AWS: 400 with __type and code 'InvalidInputException' and message "Sorry, parameter {access} must be one of these values: 'allow', 'deny'" — the fixed text with the member name in braces and the enum's values quoted.
Emulator: __type 'ValidationException' and the generic framework sentence "1 validation error detected: Value 'readonly' at 'access' failed to satisfy constraint: Member must satisfy enum value set: [allow, deny]".
Why: Lightsail has no ValidationException; a client catching InvalidInputException (the only modelled 400 for a bad parameter — Smithy SetResourceAccessForBucket errors: AccessDeniedException, InvalidInputException, NotFoundException, RegionSetupInProgressException, ServiceException, UnauthenticatedException) does not catch this refusal.
Fix: the SetResourceAccessForBucket input validation must raise InvalidInputException with AWS's parameter-enum sentence rather than the shared constraint-violation formatter.
Traces: lightsail-bucket-instance-access-grant-and-revoke#task#11.

Cause 3 of 10: CreateDisk with sizeInGb below the minimum (lightsail-disk-and-snapshot-listing-lifecycle, task#1).
AWS: 400 with message 'The size of a block storage disk must be between 8 and 16384 GB.' — fixed text; the bounds are the service's limits, the offending value is NOT echoed.
Emulator: 'sizeInGb must be between 8 and 16384 GB, got 7'.
Fix: the CreateDisk validation.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#1.

Cause 4 of 10: CreateDiskFromSnapshot smaller than the snapshot (lightsail-disk-snapshot-restore-lifecycle, task#5).
AWS: 400 with message "You can't create a new disk that's smaller than the source disk snapshot." — fixed text, no values interpolated.
Emulator: "sizeInGb 8 is smaller than the 16 GB volume disk snapshot '<snapshot>' captured: a disk restored from a snapshot must be at least as large as the snapshotted volume".
Fix: the CreateDiskFromSnapshot validation.
Traces: lightsail-disk-snapshot-restore-lifecycle#task#5.

Cause 5 of 10: PutAlarm with a metric the resource type does not publish (lightsail-instance-alarm-put-update-delete, task#8).
AWS: 400 with code 'InvalidInputException' and message 'The specified metric <metricName> is not supported for resource type <resourceType>.' — fixed text with the metric from the request and the monitored resource's type.
Emulator: code 'InvalidParams' and a message that enumerates the full list of metrics the emulator believes the type publishes.
Fix: the PutAlarm validation must raise InvalidInputException (Smithy PutAlarm errors include InvalidInputException) with AWS's one-sentence form.
Traces: lightsail-instance-alarm-put-update-delete#task#8.

Cause 6 of 10: SetIpAddressType without the required acceptBundleUpdate (lightsail-instance-ip-address-type-switch, task#6).
AWS: 400 with code 'MissingParams' and message 'These parameters are required: acceptBundleUpdate' — the fixed text plus the missing member name(s).
Emulator: code 'InvalidParams' and a paragraph explaining the bundle/billing consequence.
Why: the refusal is classified as a bad parameter rather than a MISSING one, so a client cannot tell it merely has to supply the flag.
Fix: the SetIpAddressType validation must use the missing-parameter code and AWS's sentence.
Traces: lightsail-instance-ip-address-type-switch#task#6.

Cause 7 of 10: PutInstancePublicPorts with a malformed CIDR (lightsail-instance-ports-and-metadata-options, task#8).
AWS: 400 with message '"<value>" is not a valid IPv4 CIDR format.' — the offending value quoted, then the fixed text.
Emulator: "portInfos[0].cidrs entry '<value>' is not an IPv4 address or an IPv4 range in CIDR notation".
Fix: the PutInstancePublicPorts CIDR validation.
Traces: lightsail-instance-ports-and-metadata-options#task#8.

Cause 8 of 10: UpdateInstanceMetadataOptions with an out-of-range hop limit (same fixture, task#15).
AWS: 400 with message 'The HttpPutResponseHopLimit attribute must be a number between 1 and 64.' — fixed text with the attribute name, no offending value.
Emulator: 'httpPutResponseHopLimit 65 is outside the 1 to 64 hops the instance metadata service accepts'.
Fix: the UpdateInstanceMetadataOptions validation.
Traces: lightsail-instance-ports-and-metadata-options#task#15.

Cause 9 of 10: GetRelationalDatabaseLogEvents with an invalid window (lightsail-relational-database-log-streams-and-events, task#7).
AWS: 400 with code 'InvalidParams' (the message already matches).
Emulator: code 'InvalidInputException'.
Why: the message is right but the code is not, so code-based handling misroutes the refusal. (Related but not covering it: open issue 20261028T134325Z-lightsail-getrelationaldatabaselogevents-validation.md is about an out-of-range window being coerced instead of refused; it does not carry this replay key or the code divergence.)
Fix: the GetRelationalDatabaseLogEvents validation must emit the recorded error code.
Traces: lightsail-relational-database-log-streams-and-events#task#7.

Cause 10 of 10: UpdateRelationalDatabase with a backup window overlapping the maintenance window (lightsail-relational-database-update-events-metrics, task#5).
AWS: 400 with message 'The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap.' — fixed text, no member values interpolated.
Emulator: "preferredBackupWindow '<window>' conflicts with preferredMaintenanceWindow '<window>': the daily backup window and the weekly maintenance window may not overlap".
Fix: the UpdateRelationalDatabase overlap guard. (The same wording defect is described as cause 7 of the behavioral issue 20261209T131143Z-lightsail-7-state-representation-divergences-disableaddon-drops-the.md; that issue carries no wire replay key for this step, so this cause is filed here with its fixture binding.)
Traces: lightsail-relational-database-update-events-metrics#task#5.

## Evidence
All 10 clusters are HTTP 400 vs 400 with a diverging envelope. Expected (recorded AWS) vs actual (emulator):
1. DetachDisk — code 'InvalidResourceState' vs absent; message 'You can only detach the disk when the target instance is stopped. The current state of your instance is: running' vs "You can't detach this disk right now. The instance it is attached to must be stopped first; the state of instance <instance> is: running."
2. SetResourceAccessForBucket — __type 'InvalidInputException' vs 'ValidationException'; code 'InvalidInputException' vs absent; message "Sorry, parameter {access} must be one of these values: 'allow', 'deny'" vs "1 validation error detected: Value 'readonly' at 'access' failed to satisfy constraint: Member must satisfy enum value set: [allow, deny]".
3. CreateDisk — 'The size of a block storage disk must be between 8 and 16384 GB.' vs 'sizeInGb must be between 8 and 16384 GB, got 7'.
4. CreateDiskFromSnapshot — "You can't create a new disk that's smaller than the source disk snapshot." vs "sizeInGb 8 is smaller than the 16 GB volume disk snapshot '<snap>' captured: …".
5. PutAlarm — code 'InvalidInputException' vs 'InvalidParams'; message 'The specified metric HealthyHostCount is not supported for resource type Instance.' vs "metricName 'HealthyHostCount' is not published by a Instance: the metrics an alarm on a Instance can watch are [BurstCapacityPercentage, …]".
6. SetIpAddressType — code 'MissingParams' vs 'InvalidParams'; message 'These parameters are required: acceptBundleUpdate' vs "acceptBundleUpdate must be true to change the ipAddressType of instance '<instance>' from ipv4 to ipv6: …".
7. PutInstancePublicPorts — '"192.0.2.0/33" is not a valid IPv4 CIDR format.' vs "portInfos[0].cidrs entry '192.0.2.0/33' is not an IPv4 address or an IPv4 range in CIDR notation".
8. UpdateInstanceMetadataOptions — 'The HttpPutResponseHopLimit attribute must be a number between 1 and 64.' vs 'httpPutResponseHopLimit 65 is outside the 1 to 64 hops the instance metadata service accepts'.
9. GetRelationalDatabaseLogEvents — code 'InvalidParams' vs 'InvalidInputException'.
10. UpdateRelationalDatabase — 'The preferredBackupWindow and the preferredMaintenanceWindow parameters cannot overlap.' vs "preferredBackupWindow '17:00-17:30' conflicts with preferredMaintenanceWindow 'Tue:17:00-Tue:17:30': …".
The metric names, sizes, CIDRs, hop limits and windows quoted are the recordings' request values filling each template; the fixed text, the member names and the error codes are the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: attach a disk to a RUNNING instance and call DetachDisk; SetResourceAccessForBucket(access='readonly'); CreateDisk(sizeInGb=7); CreateDiskFromSnapshot(sizeInGb smaller than the snapshot); PutAlarm(metricName='HealthyHostCount', monitoredResourceName=<an instance>); SetIpAddressType(ipAddressType='ipv6') without acceptBundleUpdate; PutInstancePublicPorts with cidrs=['192.0.2.0/33']; UpdateInstanceMetadataOptions(httpPutResponseHopLimit=65); GetRelationalDatabaseLogEvents with an invalid window; UpdateRelationalDatabase with a preferredBackupWindow overlapping the maintenance window. Compare code and message with the expected values above.
