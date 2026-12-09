Issue-Source: trace-sweep-divergence
Issue-Trace: es-cross-cluster-outbound-connection-lifecycle
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-cross-cluster-outbound-connection-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|CreateDomain|2xx->4xx|status
Issue-Key: es|DescribeDomain|2xx->4xx|$
Issue-Key: es|DescribeDomain|2xx->4xx|$.DomainStatus.Processing
Issue-Key: es|DescribeDomain|2xx->4xx|status
Issue-Key: es|DescribeOutboundConnections|2xx->2xx|$.Connections[*].ConnectionStatus.Message
Issue-Key: es|DescribeOutboundConnections|2xx->2xx|$.Connections[*].ConnectionStatus.StatusCode
Issue-Key: es|DeleteDomain|2xx->4xx|status
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: CreateDomain refuses the cross-cluster domain pair, blocking the outbound-connection lifecycle

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
CreateDomain refuses a domain configuration AWS accepts, and the whole cross-cluster outbound-connection lifecycle fails behind it. The three downstream causes are reported separately because each is a distinct fixture step a fixer must re-replay to confirm the lifecycle recovered. 4 causes.

Cause 1 of 4 — CreateDomain refuses the cross-cluster-search domain configuration.
AWS: Smithy: CreateDomain declares ValidationException/BaseException as its client refusals; for the recorded cross-cluster domain configuration AWS answers 200 and returns the DomainStatus of a domain entering Processing.
Emulator: answers 400, so no domain is created.
Why: the domain is the prerequisite for everything else on this API. A client following AWS's contract gets a refusal for a configuration AWS provisions, and cannot stand up a cross-cluster pair at all.
Fix: the CreateDomain handler's input validation / configuration admission for this domain shape — it is rejecting a combination AWS admits.
Traces: es-cross-cluster-outbound-connection-lifecycle#setup#1 (cluster also covers #setup#2).

Cause 2 of 4 — DescribeDomain 404s for the domain that should exist.
AWS: 200 with DomainStatus, converging to Processing false.
Emulator: 404 ResourceNotFoundException "Domain not found: <domainName>" and the readiness poll is capped at 180 s.
Why: the client's create-then-wait loop never terminates; it burns its whole polling budget and then reports the domain missing.
Fix: follows cause 1 (the domain must exist); re-replay this step to confirm.
Traces: es-cross-cluster-outbound-connection-lifecycle#setup#3 (cluster also covers #setup#4).

Cause 3 of 4 — DescribeOutboundConnections reports VALIDATION_FAILED instead of PENDING_ACCEPTANCE.
AWS: a newly created outbound connection reports ConnectionStatus.StatusCode 'PENDING_ACCEPTANCE' with Message null, awaiting the remote domain's acceptance.
Emulator: reports StatusCode 'VALIDATION_FAILED' with Message "Validation failed: no domain found for <localDomain>, <remoteDomain>" — a terminal failure state, which the fixture's poll correctly treats as fatal.
Why: PENDING_ACCEPTANCE is retriable-by-acceptance; VALIDATION_FAILED is terminal. A client sees a connection it must delete and re-create rather than one it should accept.
Fix: follows cause 1 (the peer domains must exist for validation to pass); re-replay this step to confirm the status converges to PENDING_ACCEPTANCE.
Traces: es-cross-cluster-outbound-connection-lifecycle#task#8 (cluster also covers #task#9).

Cause 4 of 4 — DeleteDomain 404s during teardown.
AWS: 200 with the deleted domain's DomainStatus.
Emulator: 404.
Why: the teardown path cannot complete, so a client's cleanup reports failures for resources it believes it created.
Fix: follows cause 1; re-replay this step to confirm.
Traces: es-cross-cluster-outbound-connection-lifecycle#teardown#15 (cluster also covers #teardown#16).

## Evidence
Cause 1: CreateDomain status expected 200, got 400.
Cause 2: DescribeDomain status expected 200, got 404; body {'__type': 'ResourceNotFoundException', 'message': 'Domain not found: <domainName>'}; $.DomainStatus.Processing poll 'not in [False] after 13 attempt(s)', capped at 180 s.
Cause 3: $.Connections[0].ConnectionStatus.StatusCode expected 'PENDING_ACCEPTANCE', got 'VALIDATION_FAILED' (poll hit fail_on after 2 attempts); $.Connections[0].ConnectionStatus.Message type_mismatch (expected None, got 'Validation failed: no domain found for <localDomain>, <remoteDomain>').
Cause 4: DeleteDomain status expected 200, got 404.

## Steps to Reproduce
Replay es-cross-cluster-outbound-connection-lifecycle end to end:
1. setup#1/#setup#2 — CreateDomain for the local and remote cross-cluster domains; both answer 400 instead of 200.
2. setup#3/#setup#4 — DescribeDomain on each; 404 instead of 200/Processing=false.
3. task#8/#task#9 — DescribeOutboundConnections after CreateOutboundConnection; ConnectionStatus.StatusCode is VALIDATION_FAILED instead of PENDING_ACCEPTANCE.
4. teardown#15/#teardown#16 — DeleteDomain; 404 instead of 200.
