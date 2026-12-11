Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-domain-read-back-and-delete
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-domain-read-back-and-delete lightsail-load-balancer-tls-certificate-lifecycle lightsail-relational-database-create-read-delete lightsail-relational-database-log-streams-and-events lightsail-relational-database-update-events-metrics lightsail-research-computer-gui-session-stop lightsail-catalog-get-bundles
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDomain|2xx->2xx|$.domain.domainEntries[*]
Issue-Key: lightsail|GetDomain|2xx->2xx|$.domain.location.regionName
Issue-Key: lightsail|GetDomain|2xx->2xx|$.domain.registeredDomainDelegationInfo
Issue-Key: lightsail|GetDomain|2xx->2xx|$.domain.supportCode
Issue-Key: lightsail|DeleteDomain|2xx->2xx|$.operation.location.regionName
Issue-Key: lightsail|GetLoadBalancerTlsCertificates|2xx->2xx|$.tlsCertificates[*].domainValidationRecords[*].dnsRecordCreationState
Issue-Key: lightsail|GetLoadBalancerTlsCertificates|2xx->2xx|$.tlsCertificates[*].issuer
Issue-Key: lightsail|GetLoadBalancerTlsCertificates|2xx->2xx|$.tlsCertificates[*].keyAlgorithm
Issue-Key: lightsail|GetLoadBalancerTlsCertificates|2xx->2xx|$.tlsCertificates[*].supportCode
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.latestRestorableTime
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.masterEndpoint.address
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.masterEndpoint.port
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.pendingModifiedValues
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.preferredMaintenanceWindow
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.supportCode
Issue-Key: lightsail|GetRelationalDatabase|2xx->2xx|$.relationalDatabase.location.availabilityZone
Issue-Key: lightsail|CreateGUISessionAccessDetails|2xx->2xx|$.sessions[*]
Issue-Key: lightsail|GetBundles|2xx->2xx|$.bundles[*]
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail domain, TLS-certificate, database and bundle reads omit modeled members and publish wrong values

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomain

## Description
8 net-new causes sharing ONE fault: the read projections for domains, load-balancer TLS certificates, relational databases, GUI sessions and the bundle catalog serve records that omit modeled members and carry emulator-chosen values where AWS carries derived ones. A fixer must close all 8 causes below before submitting.

Cause 1 of 8: GetDomain (lightsail-domain-read-back-and-delete, task#2).
AWS: a Lightsail DNS zone is a GLOBAL resource — domain.location.regionName is 'global'; a newly created zone is provisioned with its delegation record set, so domainEntries carries four NS entries plus one SOA entry (each {id, isAlias false, name <the zone name>, target, type}); and registeredDomainDelegationInfo is served as {nameServersUpdateState:{}, r53HostedZoneDeletionState:{}} (Smithy Domain.registeredDomainDelegationInfo — 'An object that describes the state of the Route 53 domain delegation to a Lightsail DNS zone'). supportCode has the opaque shape.
Emulator: regionName is the request's Region, domainEntries is empty (no NS/SOA records are provisioned), registeredDomainDelegationInfo is absent, and supportCode is '<account>/<uuid>'.
Why: a zone with no NS/SOA records cannot be delegated, and a client that reads the delegation state or filters domains by the 'global' Region finds neither.
Fix: the domain record in state (written by CreateDomain) must provision the NS/SOA entries, stamp the global Region scope and carry the delegation-info object; the GetDomain projection must serve them.
Traces: lightsail-domain-read-back-and-delete#task#2.

Cause 2 of 8: DeleteDomain (same fixture, task#4).
AWS: the delete operation record's location.regionName is 'global', matching the resource's scope.
Emulator: the request's Region.
Fix: the DeleteDomain handler must use the domain's global scope for the record it mints.
Traces: lightsail-domain-read-back-and-delete#task#4.

Cause 3 of 8: GetLoadBalancerTlsCertificates (lightsail-load-balancer-tls-certificate-lifecycle, task#5).
AWS: tlsCertificates[0].issuer is 'Amazon' (Smithy LoadBalancerTlsCertificate.issuer — 'The issuer of the certificate'); keyAlgorithm is 'RSA-2048' (hyphen); every domainValidationRecords entry carries dnsRecordCreationState as an object (served as {} while no DNS record has been created); supportCode has the opaque shape.
Emulator: issuer absent, keyAlgorithm 'RSA_2048' (underscore), dnsRecordCreationState absent on every validation record, supportCode '<account>/<uuid>'.
Why: a client that matches on the key algorithm string or reads the DNS-record creation state to drive validation gets a value AWS never emits, or no member at all.
Fix: the load-balancer TLS-certificate record and the GetLoadBalancerTlsCertificates projection must set issuer, spell keyAlgorithm with the hyphen and serve dnsRecordCreationState per validation record.
Traces: lightsail-load-balancer-tls-certificate-lifecycle#task#5.

Cause 4 of 8: GetRelationalDatabase after create (lightsail-relational-database-create-read-delete, task#2).
AWS: relationalDatabase.masterEndpoint.port is the engine's port (3306 for MySQL) and .address is the database's resolvable endpoint host; latestRestorableTime is populated (Smithy RelationalDatabase.latestRestorableTime, IsoDate — 'The latest point in time to which the database can be restored'); pendingModifiedValues is served as an object ({} when nothing is pending); preferredMaintenanceWindow is the auto-assigned weekly window in the modeled ddd:hh24:mi-ddd:hh24:mi form with LOWER-CASE day names; supportCode has the opaque shape.
Emulator: port is the emulator's ephemeral listener port and address the loopback literal '127.0.0.1'; latestRestorableTime and pendingModifiedValues absent; the maintenance window's day names are capitalised; supportCode '<account>/<uuid>'.
Why: a client that builds a connection string from masterEndpoint gets the engine's port wrong, and point-in-time-restore tooling has no latestRestorableTime to read. (The host portion of the endpoint is environment-specific; the requirement is that the port is the engine's port and the address is the database's endpoint host rather than a bare loopback literal.)
Fix: the relational-database record in state and the GetRelationalDatabase projection must publish the engine port, an endpoint host for the database, latestRestorableTime, an (empty) pendingModifiedValues object and a day-lowercased maintenance window.
Traces: lightsail-relational-database-create-read-delete#task#2.

Cause 5 of 8: GetRelationalDatabase in the log fixture (lightsail-relational-database-log-streams-and-events, task#3).
AWS/Emulator/Fix: as cause 4 — port 3306 vs the ephemeral port, latestRestorableTime and pendingModifiedValues absent, the maintenance window capitalised.
Traces: lightsail-relational-database-log-streams-and-events#task#3.

Cause 6 of 8: GetRelationalDatabase after UpdateRelationalDatabase (lightsail-relational-database-update-events-metrics, task#4).
AWS: the maintenance window a client SETS reads back with its day names lower-cased ('Tue:17:00-Tue:17:30' stored as 'tue:17:00-tue:17:30'); the rest as cause 4, and location.availabilityZone is the database's zone (the Region default).
Emulator: the window is stored verbatim with capitalised days, the zone is a different zone of the Region, port/latestRestorableTime/pendingModifiedValues/supportCode as in cause 4.
Why: a client comparing the window it set with the window reported sees permanent drift and re-issues the update forever.
Fix: the UpdateRelationalDatabase write path must normalise the weekly window's day names (the backup window stays verbatim) and the projection must serve the remaining members.
Traces: lightsail-relational-database-update-events-metrics#task#4.

Cause 7 of 8: CreateGUISessionAccessDetails (lightsail-research-computer-gui-session-stop, task#9).
AWS: sessions is a list of Session records (Smithy Session = {name, url, isPrimary}) whose name identifies the session's TARGET as AWS names it — both the primary and the secondary session are named after the instance's operating system/blueprint.
Emulator: the two entries are named 'application' and 'operating-system' — emulator-authored role labels AWS does not use.
Why: a client that picks a session by name (or displays it) shows a label no AWS response carries.
Fix: the CreateGUISessionAccessDetails handler must derive each Session.name from the instance's blueprint/OS as AWS does rather than from a fixed role label.
Traces: lightsail-research-computer-gui-session-stop#task#9.

Cause 8 of 8: GetBundles catalogue (lightsail-catalog-get-bundles, task#1).
AWS: the bundle catalogue's entries beyond the shared prefix are the published bundles with their published monthly prices (recorded behavior only — Smithy GetBundles -> {bundles: BundleList, nextPageToken} fixes the shape, not the contents).
Emulator: from index 46 onward the catalogue diverges — the same bundleIds carry different prices (for the larger general-purpose bundles the price is lower than the published one) and the tail of the list does not match the published membership.
Why: cost estimation and bundle-selection logic that reads price/power/transfer from GetBundles computes the wrong monthly cost and may pick a bundle that does not exist.
Fix: the bundle catalogue in the service's state module read by the GetBundles handler must carry the published bundle set and prices.
Traces: lightsail-catalog-get-bundles#task#1.

## Evidence
All 8 clusters are HTTP 200 vs 200 body mismatches. Expected (recorded AWS) vs actual (emulator):
1. GetDomain — domain.location.regionName expected 'global', got the request Region ('us-east-1'); domainEntries[0..3] expected four NS records and [4] an SOA record for the zone, got None; registeredDomainDelegationInfo expected {nameServersUpdateState:{}, r53HostedZoneDeletionState:{}}, got None; supportCode off-shape.
2. DeleteDomain — $.operation.location.regionName expected 'global', got 'us-east-1'.
3. GetLoadBalancerTlsCertificates — tlsCertificates[0].issuer expected 'Amazon', got None; keyAlgorithm expected 'RSA-2048', got 'RSA_2048'; domainValidationRecords[0]/[1].dnsRecordCreationState expected {}, got None; supportCode off-shape.
4. GetRelationalDatabase — masterEndpoint.port expected 3306, got 35323 (an ephemeral listener port); masterEndpoint.address shape assertion failed, got '127.0.0.1'; latestRestorableTime expected a timestamp, got None; pendingModifiedValues expected {}, got None; preferredMaintenanceWindow off-shape, got 'Tue:14:30-Tue:15:00'; supportCode off-shape.
5. GetRelationalDatabase — port expected 3306, got 40059; latestRestorableTime/pendingModifiedValues None; window 'Thu:08:00-Thu:08:30' off-shape.
6. GetRelationalDatabase — preferredMaintenanceWindow expected 'tue:17:00-tue:17:30', got 'Tue:17:00-Tue:17:30'; location.availabilityZone expected the database's zone ('us-west-2a'), got 'us-west-2c'; port expected 3306, got 44625; latestRestorableTime/pendingModifiedValues None; supportCode off-shape.
7. CreateGUISessionAccessDetails — sessions[0] expected {isPrimary true, name <the instance OS>, url ''}, got {name 'application', url '', isPrimary true}; sessions[1] expected {isPrimary false, name <the instance OS>, url ''}, got {name 'operating-system', …}.
8. GetBundles — bundles[46..99] diverge; e.g. bundleId 'm_2xlarge_1_0' expected price 294.0, got 284.0; 'm_4xlarge_1_0' expected 584.0, got 564.0; 'm_8xlarge_1_0' expected 1174.0, got 1124.0 (same cpuCount/ram/transfer).
Ports, zones, windows and timestamps from the recordings fill the templates; the engine port, the day-lowercasing rule, the published prices and the presence of each member are the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateDomain then GetDomain — domainEntries is empty, registeredDomainDelegationInfo absent, location.regionName is the request Region not 'global'; DeleteDomain and read operation.location.regionName. CreateLoadBalancer + CreateLoadBalancerTlsCertificate then GetLoadBalancerTlsCertificates — no issuer, keyAlgorithm 'RSA_2048', no dnsRecordCreationState. CreateRelationalDatabase then GetRelationalDatabase — masterEndpoint is 127.0.0.1 on an ephemeral port, no latestRestorableTime, no pendingModifiedValues; UpdateRelationalDatabase(preferredMaintenanceWindow='Tue:17:00-Tue:17:30', applyImmediately=True) and read it back. CreateGUISessionAccessDetails on a Lightsail-for-Research instance and read sessions[].name. GetBundles() and compare entries from index 46 onward with the published catalogue.
