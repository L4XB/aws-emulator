Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-auto-snapshot-add-on
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-auto-snapshot-add-on lightsail-instance-ip-address-type-switch lightsail-instance-ports-and-metadata-options lightsail-instance-reboot-returns-to-running lightsail-relational-database-create-read-delete lightsail-relational-database-log-streams-and-events lightsail-relational-database-update-events-metrics lightsail-load-balancer-tls-certificate-lifecycle lightsail-stopped-instance-start-reaches-running
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|EnableAddOn|2xx->2xx|$.operations[*].isTerminal
Issue-Key: lightsail|EnableAddOn|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|EnableAddOn|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|EnableAddOn|2xx->2xx|$.operations[*].status
Issue-Key: lightsail|DisableAddOn|2xx->2xx|$.operations[*].isTerminal
Issue-Key: lightsail|DisableAddOn|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|DisableAddOn|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DisableAddOn|2xx->2xx|$.operations[*].status
Issue-Key: lightsail|SetIpAddressType|2xx->2xx|$.operations[*].isTerminal
Issue-Key: lightsail|SetIpAddressType|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|SetIpAddressType|2xx->2xx|$.operations[*].status
Issue-Key: lightsail|UpdateInstanceMetadataOptions|2xx->2xx|$.operation.isTerminal
Issue-Key: lightsail|UpdateInstanceMetadataOptions|2xx->2xx|$.operation.operationDetails
Issue-Key: lightsail|UpdateInstanceMetadataOptions|2xx->2xx|$.operation.status
Issue-Key: lightsail|RebootInstance|2xx->2xx|$.operations[*].isTerminal
Issue-Key: lightsail|RebootInstance|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|RebootInstance|2xx->2xx|$.operations[*].status
Issue-Key: lightsail|DeleteRelationalDatabase|2xx->2xx|$.operations[*].isTerminal
Issue-Key: lightsail|DeleteRelationalDatabase|2xx->2xx|$.operations[*].status
Issue-Key: lightsail|DeleteRelationalDatabase|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|CreateLoadBalancerTlsCertificate|2xx->2xx|$.operations[*]
Issue-Key: lightsail|DeleteLoadBalancerTlsCertificate|2xx->2xx|$.operations[*]
Issue-Key: lightsail|StartInstance|2xx->2xx|$.operations[*].operationDetails
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail asynchronous operations report the wrong status and isTerminal

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAddOn

## Description
10 net-new causes sharing ONE fault: the emulator decides Operation.status/isTerminal from whether its own handler finished, not from whether the modelled asynchronous work is complete. Smithy Operation.status is the OperationStatus enum and isTerminal is documented 'A Boolean value indicating whether the operation is terminal'. AWS returns status 'Started' with isTerminal false for work that continues after the call (add-on changes, reboots, deletes, certificate creation) and status 'Succeeded' with isTerminal true only for work that is already complete when the response is written. The emulator inverts this per operation — some asynchronous calls are reported already Succeeded/terminal, some synchronous ones are reported Started/non-terminal. Either way a client's wait loop reads the opposite of the truth. A fixer must close all 10 causes below before submitting.

Cause 1 of 10: EnableAddOn (lightsail-disk-auto-snapshot-add-on, task#4).
AWS: operations[0] = {status 'Started', isTerminal false, operationDetails 'EnableAddOn - AutoSnapshot' (the fixed label 'EnableAddOn - ' plus the addOnType from the request), location.availabilityZone the Region}.
Emulator: status 'Succeeded', isTerminal true, operationDetails absent, availabilityZone the disk's zone.
Why: a client that waits for the add-on change to settle is told it is already done, then reads an unchanged resource.
Fix: the EnableAddOn handler must mint a non-terminal Started record with the add-on label and the Region scope.
Traces: lightsail-disk-auto-snapshot-add-on#task#4.

Cause 2 of 10: DisableAddOn (same fixture, task#7).
AWS: operations[0] = {status 'Started', isTerminal false, operationDetails 'DisableAddOn - AutoSnapshot', location.availabilityZone the Region}.
Emulator: 'Succeeded'/true, no operationDetails, the disk's zone.
Fix: the DisableAddOn handler, same rule.
Traces: lightsail-disk-auto-snapshot-add-on#task#7.

Cause 3 of 10: SetIpAddressType (lightsail-instance-ip-address-type-switch, task#4).
AWS: the address-type switch is complete when the call returns — operations[0] = {status 'Succeeded', isTerminal true, operationDetails ''}.
Emulator: status 'Started', isTerminal false, operationDetails absent.
Why: the inverse failure — a client polls an operation that will never change state because nothing is pending.
Fix: the SetIpAddressType handler must mint a terminal Succeeded record.
Traces: lightsail-instance-ip-address-type-switch#task#4.

Cause 4 of 10: UpdateInstanceMetadataOptions (lightsail-instance-ports-and-metadata-options, task#12).
AWS: $.operation = {status 'Succeeded', isTerminal true, operationDetails ''}.
Emulator: 'Started'/false, operationDetails absent.
Fix: the UpdateInstanceMetadataOptions handler.
Traces: lightsail-instance-ports-and-metadata-options#task#12.

Cause 5 of 10: RebootInstance (lightsail-instance-reboot-returns-to-running, task#5).
AWS: operations[0] = {status 'Succeeded', isTerminal true, operationDetails ''} — the reboot request is accepted and the record is terminal.
Emulator: 'Started'/false, operationDetails absent.
Fix: the RebootInstance handler.
Traces: lightsail-instance-reboot-returns-to-running#task#5.

Cause 6 of 10: DeleteRelationalDatabase (lightsail-relational-database-create-read-delete, task#4; cluster also covers lightsail-relational-database-log-streams-and-events#task#8).
AWS: deleting a database is asynchronous — operations[0] = {status 'Started', isTerminal false}.
Emulator: 'Succeeded'/true.
Why: a client that waits for the delete to reach a terminal state skips the wait and then finds the database still listed.
Fix: the DeleteRelationalDatabase handler must mint a non-terminal Started record and settle it as the delete completes.
Traces: lightsail-relational-database-create-read-delete#task#4.

Cause 7 of 10: DeleteRelationalDatabase in the update fixture (lightsail-relational-database-update-events-metrics, task#8).
AWS/Emulator: as cause 6, plus the record's location.availabilityZone is the wrong zone of the Region.
Fix: same handler.
Traces: lightsail-relational-database-update-events-metrics#task#8.

Cause 8 of 10: CreateLoadBalancerTlsCertificate (lightsail-load-balancer-tls-certificate-lifecycle, task#4).
AWS: operations = [certificate-side record {status 'Started', isTerminal false, operationDetails = the load-balancer name}, load-balancer-side record {status 'Succeeded', isTerminal true, operationDetails = the certificate name}].
Emulator: one record, already Succeeded/terminal, with no operationDetails; the load-balancer-side record is missing.
Why: certificate validation is reported finished the instant it is requested, and the load balancer's own history has no record of it.
Fix: the CreateLoadBalancerTlsCertificate handler must mint the pair with the documented status/isTerminal per record.
Traces: lightsail-load-balancer-tls-certificate-lifecycle#task#4.

Cause 9 of 10: DeleteLoadBalancerTlsCertificate (same fixture, task#7).
AWS: operations = [certificate-side record {status 'Started', isTerminal false, operationDetails ''}, load-balancer-side record {status 'Started', isTerminal false, operationDetails ''}].
Emulator: one already-terminal Succeeded record; the load-balancer-side record missing.
Fix: same handler family.
Traces: lightsail-load-balancer-tls-certificate-lifecycle#task#7.

Cause 10 of 10: StartInstance (lightsail-stopped-instance-start-reaches-running, task#7).
AWS: operations[0].operationDetails is ''.
Emulator: the member is absent, so the record published for the start is incomplete in the same way the records above are.
Fix: the StartInstance handler / the shared Operation builder must emit operationDetails.
Traces: lightsail-stopped-instance-start-reaches-running#task#7.

## Evidence
All 10 clusters are HTTP 200 vs 200 body mismatches.
1. EnableAddOn — isTerminal expected false, got true; status expected 'Started', got 'Succeeded'; operationDetails expected 'EnableAddOn - AutoSnapshot', got None; location.availabilityZone expected the Region, got the resource zone.
2. DisableAddOn — same, operationDetails expected 'DisableAddOn - AutoSnapshot'.
3. SetIpAddressType — isTerminal expected true, got false; status expected 'Succeeded', got 'Started'; operationDetails expected '', got None.
4. UpdateInstanceMetadataOptions — $.operation.isTerminal expected true, got false; status expected 'Succeeded', got 'Started'.
5. RebootInstance — isTerminal expected true, got false; status expected 'Succeeded', got 'Started'.
6./7. DeleteRelationalDatabase — isTerminal expected false, got true; status expected 'Started', got 'Succeeded' (cause 7 additionally: availabilityZone expected the database's zone, got another zone).
8. CreateLoadBalancerTlsCertificate — expected operations[0] {status 'Started', isTerminal false, operationDetails <load-balancer name>}, got {status 'Succeeded', isTerminal true, no operationDetails}; expected operations[1] (the LoadBalancer-side Succeeded record), got None.
9. DeleteLoadBalancerTlsCertificate — expected two Started/non-terminal records, got one Succeeded/terminal record.
10. StartInstance — operationDetails expected '', got None.
Smithy: com.amazonaws.lightsail#Operation.status (OperationStatus enum) and .isTerminal; add-on labels are the fixed text plus the request's addOnType.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: EnableAddOn/DisableAddOn(AutoSnapshot) on a disk and read operations[0].status/isTerminal (Succeeded/true where AWS reports Started/false); SetIpAddressType, UpdateInstanceMetadataOptions and RebootInstance on an instance (Started/false where AWS reports Succeeded/true); DeleteRelationalDatabase (Succeeded/true where AWS reports Started/false); CreateLoadBalancerTlsCertificate and DeleteLoadBalancerTlsCertificate (one terminal record where AWS returns two); StartInstance and read operations[0].operationDetails.
