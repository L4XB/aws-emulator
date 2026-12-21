Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-instance-ports-and-metadata-options
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-instance-ports-and-metadata-options lightsail-instance-reboot-returns-to-running lightsail-instance-stop-reaches-stopped lightsail-static-ip-attach-detach-instance lightsail-stopped-instance-start-reaches-running lightsail-instance-snapshot-listed-and-restored lightsail-instance-ip-address-type-switch lightsail-instance-port-close-and-active-names lightsail-instance-port-states-follow-public-ports lightsail-instance-alarm-put-update-delete lightsail-disk-auto-snapshot-add-on
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.hardware.disks[*].iops
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.ipv6Addresses[*]
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.metadataOptions.httpPutResponseHopLimit
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.metadataOptions.httpTokens
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.networking.ports[*]
Issue-Key: lightsail|GetInstance|2xx->2xx|$.instance.supportCode
Issue-Key: lightsail|GetInstancePortStates|2xx->2xx|$.portStates[*].cidrListAliases
Issue-Key: lightsail|GetInstancePortStates|2xx->2xx|$.portStates[*].ipv6Cidrs
Issue-Key: lightsail|GetAlarms|2xx->2xx|$.alarms[*].notificationTriggers[*]
Issue-Key: lightsail|GetAlarms|2xx->2xx|$.alarms[*].supportCode
Issue-Key: lightsail|GetAlarms|2xx->2xx|$.alarms[*].tags[*]
Issue-Key: lightsail|GetDisk|2xx->2xx|$.disk.addOns[*]
Issue-Key: lightsail|GetDisk|2xx->2xx|$.disk.addOns[*].status
Issue-Related: 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail instance, port-state and alarm read projections drop modeled members and default them wrongly

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInstance

## Description
9 net-new causes sharing ONE fault: the instance, port-state, alarm and disk read projections are built from a record that is missing modeled members and that defaults others to values AWS does not use, so a client reading a resource back sees a different resource than AWS reports. A fixer must close all 9 causes below before submitting.

Cause 1 of 9: GetInstance full projection (lightsail-instance-ports-and-metadata-options, task#3).
AWS: instance.hardware.disks[0].iops is populated for the system disk; ipv6Addresses entries are the instance's assigned IPv6 addresses in their compressed lowercase form; metadataOptions defaults are httpTokens 'required' and httpPutResponseHopLimit 2; networking.ports entries each carry accessDirection 'inbound', accessFrom 'Anywhere (0.0.0.0/0 and ::/0)' (the fixed text naming BOTH families when the rule is open to both), accessType 'public' (lower case), cidrListAliases [], cidrs, commonName '', fromPort/toPort, ipv6Cidrs and protocol, and the list is ordered as AWS orders it.
Emulator: iops absent; the IPv6 address is the uppercase uncompressed documentation literal; httpTokens 'optional' and hop limit 1; each port entry omits cidrListAliases and commonName, spells accessType 'Public' and accessFrom 'Anywhere (0.0.0.0/0)' (dropping the IPv6 half), and the two entries are in the opposite order.
Why: hardening audits read httpTokens/httpPutResponseHopLimit; firewall tooling reads accessType/accessFrom/cidrListAliases and breaks on a capitalised enum or an absent member; IOPS-based sizing has no value to read.
Fix: the instance record in state (as written by CreateInstances) and the GetInstance projection must carry the disk iops, AWS's metadata-options defaults, the modeled port members with AWS's casing/order, and the IPv6 addresses in their canonical form.
Traces: lightsail-instance-ports-and-metadata-options#task#3.

Cause 2 of 9: GetInstance after the metadata update (same fixture, task#14).
AWS: iops populated and ipv6Addresses canonical.
Emulator: iops absent, the uppercase uncompressed literal.
Fix: as cause 1 (the projection, independent of the metadata update).
Traces: lightsail-instance-ports-and-metadata-options#task#14.

Cause 3 of 9: GetInstance after a reboot (lightsail-instance-reboot-returns-to-running, task#7; cluster also covers lightsail-instance-stop-reaches-stopped#task#7, lightsail-static-ip-attach-detach-instance#task#8, lightsail-stopped-instance-start-reaches-running#task#9).
AWS: iops, canonical ipv6Addresses, metadataOptions httpTokens 'required'/hop limit 2, and the opaque supportCode shape.
Emulator: iops absent, the uppercase literal, 'optional'/1, and the '<account>/<uuid>' support code.
Fix: as cause 1 plus the support-code helper.
Traces: lightsail-instance-reboot-returns-to-running#task#7.

Cause 4 of 9: GetInstance on an instance restored from a snapshot (lightsail-instance-snapshot-listed-and-restored, task#10).
AWS: the restored instance reports the restored disk's iops, canonical ipv6Addresses and the same metadata defaults.
Emulator: iops absent, the uppercase literal, 'optional'/1.
Fix: as cause 1, through CreateInstancesFromSnapshot.
Traces: lightsail-instance-snapshot-listed-and-restored#task#10.

Cause 5 of 9: GetInstance after SetIpAddressType (lightsail-instance-ip-address-type-switch, task#5).
AWS: metadataOptions httpTokens 'required', httpPutResponseHopLimit 2.
Emulator: 'optional' and 1.
Fix: the instance record's default metadata options.
Traces: lightsail-instance-ip-address-type-switch#task#5.

Cause 6 of 9: GetInstancePortStates (lightsail-instance-port-close-and-active-names, task#5; cluster also covers lightsail-instance-port-states-follow-public-ports#task#7 and lightsail-instance-ports-and-metadata-options#task#7 and #task#9).
AWS: each portStates entry carries cidrListAliases and ipv6Cidrs as EMPTY LISTS when nothing is configured. Smithy InstancePortState = {fromPort, toPort, protocol, state, cidrs, ipv6Cidrs ('The IPv6 address, or range of IPv6 addresses … allowed to connect'), cidrListAliases ('An alias that defines access for a preconfigured range of IP addresses')}.
Emulator: both members are absent.
Why: a client that iterates portStates[i]['ipv6Cidrs'] or ['cidrListAliases'] raises instead of reading an empty list.
Fix: the GetInstancePortStates projection must serve both lists, empty when unset.
Traces: lightsail-instance-port-close-and-active-names#task#5.

Cause 7 of 9: GetAlarms after PutAlarm (lightsail-instance-alarm-put-update-delete, task#5).
AWS: alarms[0].notificationTriggers carries the alarm states the request asked to be notified on (Smithy Alarm.notificationTriggers, NotificationTriggerList — 'The alarm states that trigger a notification'), and supportCode has the opaque shape.
Emulator: notificationTriggers[0] is absent — the triggers the create request carried are not stored — and supportCode is '<account>/<uuid>'.
Why: the notification configuration a client set cannot be read back, so drift detection and idempotent re-puts always see a difference.
Fix: the PutAlarm handler must persist notificationTriggers and the GetAlarms projection must serve them.
Traces: lightsail-instance-alarm-put-update-delete#task#5.

Cause 8 of 9: GetAlarms after the alarm is updated (same fixture, task#7).
AWS: notificationTriggers as in cause 7, plus alarms[0].tags carrying the tags the alarm was created with.
Emulator: notificationTriggers and tags both absent, plus the wrong supportCode.
Why: an alarm's tags are lost, so tag-based inventory and cost allocation cannot see the alarm.
Fix: the alarm record must retain tags and notificationTriggers across PutAlarm updates.
Traces: lightsail-instance-alarm-put-update-delete#task#7.

Cause 9 of 9: GetDisk after DisableAddOn (lightsail-disk-auto-snapshot-add-on, task#8).
AWS: disk.addOns still lists the add-on as {name 'AutoSnapshot', snapshotTimeOfDay <the hour last enabled>, status 'Disabled'} — a disable is a status change, not a removal; supportCode has the opaque shape.
Emulator: addOns is empty (the entry is dropped), so the fixture's poll for status 'Disabled' never settles (40 attempts), and supportCode is '<account>/<uuid>'.
Why: a client cannot confirm a disable and the configured snapshot hour is destroyed. (The state half of this is also cause 1 of the behavioral issue 20261209T131143Z-lightsail-7-state-representation-divergences-disableaddon-drops-the.md; that issue carries no wire replay key for this step, so the cause is filed here with its fixture binding.)
Fix: the DisableAddOn handler must set the stored add-on's status to 'Disabled' and keep snapshotTimeOfDay; the GetDisk projection must serve the entry.
Traces: lightsail-disk-auto-snapshot-add-on#task#8.

## Evidence
All 9 clusters are HTTP 200 vs 200 body mismatches. Expected (recorded AWS) vs actual (emulator):
1. GetInstance — hardware.disks[0].iops expected 3000, got None; ipv6Addresses[0] shape assertion failed, got '2001:DB8:0:0:0:0:0:1'; metadataOptions.httpTokens expected 'required', got 'optional'; httpPutResponseHopLimit expected 2, got 1; networking.ports[0]/[1] expected {accessDirection 'inbound', accessFrom 'Anywhere (0.0.0.0/0 and ::/0)', accessType 'public', cidrListAliases [], cidrs ['0.0.0.0/0'], commonName '', fromPort 80/22, ipv6Cidrs ['::/0'], protocol 'tcp', toPort 80/22}, got entries with accessType 'Public', accessFrom 'Anywhere (0.0.0.0/0)', no cidrListAliases/commonName, and in the reverse order.
2. GetInstance — iops expected 3000, got None; ipv6Addresses[0] off-shape.
3. GetInstance — iops 3000/None, ipv6 off-shape, httpTokens 'required'/'optional', hop limit 2/1, supportCode off-shape ('000000000000/2777f146-…').
4. GetInstance (restored) — iops expected 120, got None; same ipv6/metadata divergences.
5. GetInstance — httpTokens 'required'/'optional', hop limit 2/1.
6. GetInstancePortStates — portStates[0].cidrListAliases expected [], got None; ipv6Cidrs expected [], got None.
7. GetAlarms — alarms[0].notificationTriggers[0] expected 'ALARM', got None; supportCode off-shape.
8. GetAlarms — notificationTriggers[0] expected 'ALARM', got None; tags[0] expected the alarm's tag pair, got None; supportCode off-shape.
9. GetDisk — disk.addOns[0] expected {name 'AutoSnapshot', snapshotTimeOfDay <hour>, status 'Disabled'}, got None, and the poll for status 'Disabled' failed after 40 attempts; supportCode off-shape.
IOPS values, tag values and the hour are the recordings' values filling the templates; the requirement is that each member is served and defaulted as AWS does.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateInstances then GetInstance — hardware.disks[0] has no iops, metadataOptions is {httpTokens 'optional', httpPutResponseHopLimit 1}, ipv6Addresses[0] is '2001:DB8:0:0:0:0:0:1', and networking.ports entries lack cidrListAliases/commonName and spell accessType 'Public'. PutInstancePublicPorts then GetInstancePortStates — cidrListAliases and ipv6Cidrs are absent. PutAlarm(notificationTriggers=['ALARM'], tags=[{key,value}]) then GetAlarms — notificationTriggers and tags are absent. EnableAddOn(AutoSnapshot) then DisableAddOn then GetDisk — addOns is empty.
