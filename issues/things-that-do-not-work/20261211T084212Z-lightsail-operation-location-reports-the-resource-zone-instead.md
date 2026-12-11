Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-snapshot-copy lightsail-disk-snapshot-restore-lifecycle lightsail-disk-tag-resource-merge-and-overwrite lightsail-load-balancer-create-attach-detach lightsail-research-computer-gui-session-stop lightsail-relational-database-update-events-metrics
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDiskSnapshot|2xx->2xx|$.diskSnapshot.location.availabilityZone
Issue-Key: lightsail|GetDiskSnapshot|2xx->2xx|$.diskSnapshot.supportCode
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/44ca29bd-5e29-715a-a11e-291d80f160c7"].location.availabilityZone
Issue-Key: lightsail|DeleteDiskSnapshot|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|CopySnapshot|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|CopySnapshot|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|TagResource|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|TagResource|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|UntagResource|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|GetOperation|2xx->2xx|$.operation.location.availabilityZone
Issue-Key: lightsail|StopGUISession|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|StopGUISession|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|CreateRelationalDatabase|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|UpdateRelationalDatabase|2xx->2xx|$.operations[*].location.availabilityZone
Issue-Key: lightsail|UpdateRelationalDatabase|2xx->2xx|$.operations[*].operationDetails
Issue-Related: 20261211T084212Z-lightsail-operation-records-omit-operationdetails-errorcode-and-errordetails.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail Operation.location reports the resource zone instead of the operation scope

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiskSnapshot

## Description
10 net-new causes sharing ONE fault: the emulator stamps ResourceLocation.availabilityZone with the zone of the underlying compute resource for records and resources that are NOT zonal. Smithy ResourceLocation = {availabilityZone ('The Availability Zone. Follows the format us-east-2a (case-sensitive)'), regionName}. AWS reports 'all' for a zone-independent resource or operation (snapshots, load-balancer and tag operations), the bare Region for a Region-scoped operation, and a zone only where the record really is zonal. The emulator instead copies the source instance/disk zone (or picks a different zone than the one the request asked for). A fixer must close all 10 causes below before submitting.

Cause 1 of 10: GetDiskSnapshot (lightsail-disk-and-snapshot-listing-lifecycle, task#6; cluster also covers lightsail-disk-snapshot-copy#task#6 and lightsail-disk-snapshot-restore-lifecycle#task#4).
AWS: a disk snapshot is not zonal — diskSnapshot.location.availabilityZone is 'all'.
Emulator: the source disk's zone.
Why: a client that filters or places restores by the snapshot's zone concludes the snapshot is pinned to one zone.
Fix: the DiskSnapshot record in state (as written by CreateDiskSnapshot/CopySnapshot) must store the zone-independent scope, and the read projections must serve it.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#6.

Cause 2 of 10: GetDiskSnapshots listing (same fixture, task#7).
AWS/Emulator: same divergence on each listed snapshot's location.availabilityZone.
Fix: the GetDiskSnapshots projection reads the same stored field.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7.

Cause 3 of 10: DeleteDiskSnapshot (same fixture, task#8; cluster also covers lightsail-disk-snapshot-copy#task#8, lightsail-disk-snapshot-restore-lifecycle#task#8).
AWS: $.operations[0].location.availabilityZone is 'all'.
Emulator: the source disk's zone.
Fix: the DeleteDiskSnapshot handler must mint the record with the snapshot's zone-independent scope.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#8.

Cause 4 of 10: CopySnapshot (lightsail-disk-snapshot-copy, task#5).
AWS: the operation record's location.availabilityZone is 'all' and operationDetails is '<source region>:<source snapshot name>'.
Emulator: the disk's zone, and operationDetails absent.
Why: the client cannot see which source the copy came from and believes the copy is zonal.
Fix: the CopySnapshot handler.
Traces: lightsail-disk-snapshot-copy#task#5.

Cause 5 of 10: TagResource (lightsail-disk-tag-resource-merge-and-overwrite, task#3; cluster also covers task#5).
AWS: tagging is not a zonal operation — the record's location.availabilityZone is 'all' and operationDetails is ''.
Emulator: the tagged resource's zone, operationDetails absent.
Fix: the TagResource handler.
Traces: lightsail-disk-tag-resource-merge-and-overwrite#task#3.

Cause 6 of 10: UntagResource (same fixture, task#7).
AWS/Emulator/Fix: as cause 5, in the UntagResource handler.
Traces: lightsail-disk-tag-resource-merge-and-overwrite#task#7.

Cause 7 of 10: GetOperation for a load-balancer operation (lightsail-load-balancer-create-attach-detach, task#8; cluster also covers task#12 and lightsail-research-computer-gui-session-stop#task#8).
AWS: a load-balancer operation's location.availabilityZone is 'all' and operationDetails names the counterpart resource.
Emulator: the attached instance's zone and no operationDetails.
Why: polling the operation id returns a record that contradicts the record the mutating call returned.
Fix: the load-balancer attach/detach handlers must persist the operation scope so GetOperation reads it back unchanged.
Traces: lightsail-load-balancer-create-attach-detach#task#8.

Cause 8 of 10: StopGUISession (lightsail-research-computer-gui-session-stop, task#7).
AWS: the record's location.availabilityZone is the bare Region (the GUI-session operation is Region-scoped), and operationDetails is ''.
Emulator: the instance's zone, operationDetails absent.
Fix: the StopGUISession handler.
Traces: lightsail-research-computer-gui-session-stop#task#7.

Cause 9 of 10: CreateRelationalDatabase default zone (lightsail-relational-database-update-events-metrics, setup#1).
AWS: when the request does not name an availabilityZone, the database and its operation record are placed in the Region's FIRST zone (the 'a' zone), the same default every other Lightsail create uses.
Emulator: a different zone of the Region is chosen ('…c' instead of '…a'), so operations[0].location.availabilityZone diverges.
Why: a client that colocates an instance with its database by reading the database's zone places it in the wrong zone.
Fix: the CreateRelationalDatabase handler's default-zone selection in state must match the Region's default zone used elsewhere.
Traces: lightsail-relational-database-update-events-metrics#setup#1.

Cause 10 of 10: UpdateRelationalDatabase (same fixture, task#3).
AWS: the record's location.availabilityZone is the database's zone (the Region default) and operationDetails is ''.
Emulator: the wrong zone (inherited from cause 9) and no operationDetails.
Fix: the UpdateRelationalDatabase handler; it is fixed once the stored zone is right and operationDetails is emitted.
Traces: lightsail-relational-database-update-events-metrics#task#3.

## Evidence
All 10 clusters are HTTP 200 vs 200 body mismatches on ResourceLocation.availabilityZone (plus the missing operationDetails noted per cause):
1. GetDiskSnapshot — $.diskSnapshot.location.availabilityZone expected 'all', got the source disk's zone (recording: 'us-west-2a').
2. GetDiskSnapshots — same key on the listed snapshot, expected 'all'.
3. DeleteDiskSnapshot — $.operations[0].location.availabilityZone expected 'all', got 'us-west-2a'.
4. CopySnapshot — expected 'all' + operationDetails '<region>:<source snapshot>', got 'us-west-2a' and None.
5./6. Tag/UntagResource — expected 'all' + operationDetails '', got 'us-west-2a' and None.
7. GetOperation — $.operation.location.availabilityZone expected 'all', got 'us-west-2a'; operationDetails expected the load-balancer name, got None.
8. StopGUISession — expected the Region ('us-west-2'), got the instance zone ('us-west-2a'); operationDetails expected '', got None.
9. CreateRelationalDatabase — $.operations[0].location.availabilityZone expected the Region's first zone ('us-west-2a'), got another zone of the Region ('us-west-2c').
10. UpdateRelationalDatabase — same key, same divergence, plus operationDetails expected '', got None.
Smithy: com.amazonaws.lightsail#ResourceLocation{availabilityZone, regionName}. The literal zone names are the recording's Region filling the template; the requirement is that a non-zonal record carries the zone-independent scope and that a defaulted create uses the Region's default zone.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateDisk in zone <region>a, CreateDiskSnapshot, then GetDiskSnapshot/GetDiskSnapshots/DeleteDiskSnapshot and read location.availabilityZone — it is '<region>a' where AWS reports 'all'. TagResource/UntagResource on that disk and read operations[0].location.availabilityZone. CreateLoadBalancer + AttachInstancesToLoadBalancer, then GetOperation(operationId). StopGUISession on a Lightsail-for-Research instance. CreateRelationalDatabase WITHOUT availabilityZone and read operations[0].location.availabilityZone.
