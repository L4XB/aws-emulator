Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-container-service-create-read-metrics-delete
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-container-service-create-read-metrics-delete lightsail-container-service-deployment-and-log
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateContainerService|2xx->2xx|status
Issue-Key: lightsail|DeleteContainerService|2xx->2xx|status
Issue-Key: lightsail|CreateContainerServiceDeployment|2xx->2xx|status
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail container-service calls answer the modeled REST status instead of the protocol's 200

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContainerService

## Description
3 net-new causes sharing ONE fault: the container-service handlers answer with the @http success code written in the Smithy model (201 for the two creates, 204 for the delete) although Lightsail is an RPC JSON service where those bindings are INERT. Smithy: CreateContainerService http {method POST, uri /ls/api/2016-11-28/container-services, code 201, inert true}, CreateContainerServiceDeployment {POST …/deployments, code 201, inert true}, DeleteContainerService {DELETE …/{serviceName}, code 204, inert true} — each flagged httpBindingsInert with the reason 'RPC protocol (awsJson/awsQuery/ec2Query/rpcv2Cbor): @http/httpLabel/httpQuery/httpHeader are ignored on the wire; dispatch by X-Amz-Target (or query action), payload in the body'. The recordings confirm AWS answers 200 for all three. A fixer must close all 3 causes below before submitting.

Cause 1 of 3: CreateContainerService (lightsail-container-service-create-read-metrics-delete, setup#1; cluster also covers lightsail-container-service-deployment-and-log#setup#1).
AWS: HTTP 200 with {containerService: ContainerService}.
Emulator: HTTP 201 with the same body.
Why: a client or proxy that treats only 200 as the success status for this RPC service (or asserts on the status) sees an unexpected status; a 201 also implies REST create semantics the protocol does not have.
Fix: the CreateContainerService handler must return 200 — the response-status selection must ignore the inert @http code for this RPC protocol.
Traces: lightsail-container-service-create-read-metrics-delete#setup#1.

Cause 2 of 3: DeleteContainerService (same fixture, task#5; cluster also covers lightsail-container-service-deployment-and-log#teardown#9).
AWS: HTTP 200 with an empty JSON document (DeleteContainerService models an empty output).
Emulator: HTTP 204.
Why: 204 carries no body, so a client that parses the (empty) JSON document AWS returns gets nothing to parse.
Fix: the DeleteContainerService handler must answer 200 with the empty document.
Traces: lightsail-container-service-create-read-metrics-delete#task#5.

Cause 3 of 3: CreateContainerServiceDeployment (lightsail-container-service-deployment-and-log, setup#3).
AWS: HTTP 200 with {containerService: ContainerService}.
Emulator: HTTP 201.
Fix: as cause 1, in the CreateContainerServiceDeployment handler.
Traces: lightsail-container-service-deployment-and-log#setup#3.

## Evidence
1. CreateContainerService — expected status 200, got 201 (body otherwise matching).
2. DeleteContainerService — expected status 200, got 204.
3. CreateContainerServiceDeployment — expected status 200, got 201.
Smithy: the three operations' @http codes are 201/201/204 but are reported inert (httpBindingsInert true) because Lightsail dispatches as an RPC JSON service; the recorded AWS responses are 200 in all three cases.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay lightsail-container-service-create-read-metrics-delete (setup#1, task#5) and lightsail-container-service-deployment-and-log (setup#3, teardown#9).
3. Or by hand: CreateContainerService(serviceName=<n>, power='nano', scale=1) and inspect the HTTP status (201, AWS 200); CreateContainerServiceDeployment on it (201, AWS 200); DeleteContainerService (204, AWS 200 with an empty JSON body).
