Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-instance-reboot-returns-to-running
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-instance-reboot-returns-to-running lightsail-load-balancer-create-attach-detach lightsail-load-balancer-tls-certificate-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetOperationsForResource|2xx->2xx|$.operations[*]
Issue-Key: lightsail|GetOperations|2xx->2xx|$.operations[*]
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail operation-history reads return the wrong operation records

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOperationsForResource

## Description
4 net-new causes sharing ONE fault: the two operation-history readers (GetOperationsForResource, GetOperations) serve the account's operation records in the wrong order and with the wrong membership, so the record a client expects at a given position is a different operation entirely. Smithy: GetOperationsForResource -> {operations: OperationList, nextPageCount, nextPageToken} and GetOperations -> {operations: OperationList, nextPageToken}; each Operation carries id, operationType, resourceName, resourceType, operationDetails, status and timestamps. The recordings show the history led by the MOST RECENT operations for the addressed resource, each record carrying the operationDetails of its counterpart. A fixer must close all 4 causes below before submitting.

Cause 1 of 4: GetOperationsForResource after a reboot (lightsail-instance-reboot-returns-to-running, task#8; cluster also covers lightsail-load-balancer-create-attach-detach#task#9).
AWS: operations[0] is the RebootInstance record (operationType 'RebootInstance', status 'Succeeded', isTerminal true, operationDetails ''), operations[1] the PutInstancePublicPorts record.
Emulator: operations[0] is the instance's CreateInstance record and operations[1] the PutInstancePublicPorts record — the reboot record is not at the head of the history, so the ordering is the reverse of AWS's.
Why: a client that reads the first element to find the operation it just issued gets an unrelated, much older operation, and polling that id never reports the reboot.
Fix: the GetOperationsForResource handler and the per-resource operation index in state must order the history as AWS does (most recent first) and include every record minted for the resource.
Traces: lightsail-instance-reboot-returns-to-running#task#8.

Cause 2 of 4: GetOperationsForResource for a load balancer (lightsail-load-balancer-create-attach-detach, task#13).
AWS: the load balancer's history is led by the DetachInstancesFromLoadBalancer record and then the AttachInstancesToLoadBalancer record, each with operationDetails naming the instance.
Emulator: the list is led by the CreateLoadBalancer record, the attach record carries no operationDetails, and the detach record is not in the expected position.
Fix: same handler and index.
Traces: lightsail-load-balancer-create-attach-detach#task#13.

Cause 3 of 4: GetOperationsForResource for the attached instance (same fixture, task#14).
AWS: the instance's history is led by the DetachInstancesFromLoadBalancer record (operationDetails the load-balancer name), then the AttachInstancesToLoadBalancer record, then its PutInstancePublicPorts records.
Emulator: the list is led by CreateInstance and a PutInstancePublicPorts record; the attach/detach records are absent from their positions because the instance-side mirror records are never minted (see the companion issue on one-Operation-per-affected-resource).
Fix: the handler and index, once the mirror records exist.
Traces: lightsail-load-balancer-create-attach-detach#task#14.

Cause 4 of 4: GetOperations, the account-wide history (lightsail-load-balancer-tls-certificate-lifecycle, task#9).
AWS: the account history carries, in order, the records for the load balancer's TLS-certificate lifecycle — the LoadBalancer-side DeleteLoadBalancerTlsCertificate record, the LoadBalancer-side CreateLoadBalancerTlsCertificate record (operationDetails the certificate name) and the certificate-side CreateLoadBalancerTlsCertificate record (operationDetails the load-balancer name).
Emulator: the list is led by the CreateLoadBalancer record, the LoadBalancer-side certificate records are missing entirely, and the positions hold unrelated records.
Why: the account-wide audit trail of an operation is unreadable: a client cannot reconstruct what happened from GetOperations.
Fix: the GetOperations handler plus the account operation log in state must record every minted Operation (both halves of each pair) and serve them in AWS's order.
Traces: lightsail-load-balancer-tls-certificate-lifecycle#task#9.

## Evidence
All 4 clusters are HTTP 200 vs 200 body mismatches on $.operations[...].
1. GetOperationsForResource (instance) — expected operations[0] = {operationType 'RebootInstance', status 'Succeeded', isTerminal true, operationDetails ''}; got {operationType 'CreateInstance', status 'Succeeded'}. operations[1] expected the PutInstancePublicPorts record with operationDetails '', got that record without operationDetails.
2. GetOperationsForResource (load balancer) — expected operations[0] the DetachInstancesFromLoadBalancer record (operationDetails the instance name) and operations[1] the AttachInstancesToLoadBalancer record (operationDetails the instance name); got CreateLoadBalancer at [0] and the attach record with no operationDetails at [1]; operations[2] also diverges.
3. GetOperationsForResource (instance attached to the load balancer) — expected operations[0..3] the Detach/Attach/PutInstancePublicPorts records with operationDetails; got CreateInstance and PutInstancePublicPorts records, no operationDetails.
4. GetOperations — expected operations[0], [2] and [3] to be the LoadBalancer-side and certificate-side TLS-certificate records (operationDetails naming the counterpart); got CreateLoadBalancer at [0], the certificate-side delete record at [2] and nothing at [3].
Ids and timestamps in the recordings are per-run values; the requirement is the membership and ordering of the history and the per-record operationDetails.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateInstances, PutInstancePublicPorts, RebootInstance, then GetOperationsForResource(resourceName=<instance>) — operations[0] is the CreateInstance record, not the reboot. CreateLoadBalancer, AttachInstancesToLoadBalancer, DetachInstancesFromLoadBalancer, then GetOperationsForResource for the load balancer AND for the instance. CreateLoadBalancerTlsCertificate + DeleteLoadBalancerTlsCertificate, then GetOperations and compare the leading records.
