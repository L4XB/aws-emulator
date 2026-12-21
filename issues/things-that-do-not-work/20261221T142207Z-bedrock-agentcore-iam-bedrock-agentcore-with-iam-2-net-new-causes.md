Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow
Issue-Key: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix|run#36|AssertionError|assert (linked["code"], linked["message"]) == (
Issue-Key: bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow|run#38|AssertionError|assert (code, message) == passed_iam, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 039e20fddbafd376dd0581af48db95dce0f801b7

# bedrock-agentcore (with iam): 2 net-new causes — GetWorkloadAccessToken mints a token for a service-linked workload identity, and ProcessPayment misclassifies an unknown instrument as ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `039e20fddbafd376dd0581af48db95dce0f801b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadAccessToken

## Description
Two net-new root causes surfaced by the cross-service (bedrock-agentcore + iam) checks, both reached only after the IAM grants under test were in effect, so neither is an IAM-propagation artefact.

Cause 1 of 2: GetWorkloadAccessToken returns a token for a workload identity that is LINKED TO A SERVICE, where AWS refuses it.
AWS: a payment manager owns a workload identity for its own name, and that identity is linked to the service — only the service may mint its access token. A caller holding the base policy's bedrock-agentcore:GetWorkloadAccessToken grant can mint tokens for the sibling identities under the manager's name prefix, but naming the manager's OWN identity is refused with the modeled ValidationException (Smithy: GetWorkloadAccessToken errors include ValidationException, httpError 400) and the message "WorkloadIdentity is linked to a service and cannot retrieve an access token by the caller." That message is entirely fixed text — it carries no value from the request. An identity OUTSIDE the granted prefix is refused separately with AccessDeniedException whose message reads "User: <caller-arn> is not authorized to perform: bedrock-agentcore:GetWorkloadAccessToken on resource: <workload-identity-arn> because no identity-based policy allows the bedrock-agentcore:GetWorkloadAccessToken action".
Emulator: the call for the manager's own, service-linked identity SUCCEEDS — it answers a workloadAccessToken with no error at all (the check observed code None, message None), so the service-link restriction is not modelled.
Why: a caller can mint the service's own workload token here, which AWS forbids; any test of that boundary passes against the emulator and fails on AWS, and the modeled ValidationException is unreachable.
Fix: the GetWorkloadAccessToken handler — before minting, check whether the named workload identity is linked to a service and refuse with the quoted ValidationException; the identity's service-link flag belongs in the workload-identity state it reads.
Traces: bedrock-agentcore__iam.payment-manager-base-policy-scopes-workload-token-to-manager-name-prefix.

Cause 2 of 2: ProcessPayment reports an unknown payment instrument as ResourceNotFoundException instead of ValidationException.
AWS: once the caller's IAM grants allow bedrock-agentcore:ProcessPayment (here, after an explicit Deny in a second inline policy is removed and only the execution grant remains), the call reaches the payment-instrument lookup and a paymentInstrumentId that matches no instrument for the given user and manager is refused with ValidationException, HTTP 400, message "Payment instrument not found: <paymentInstrumentId> for the given user and manager." (Smithy: ProcessPayment models BOTH ValidationException httpError 400 and ResourceNotFoundException httpError 404; AWS answers the former for this miss.) Fixed text: "Payment instrument not found: ", " for the given user and manager."; the variable part is the instrument id from the request. The preceding half of the check — explicit Deny beating the Allow with AccessDeniedException "...with an explicit deny in an identity-based policy" — passed, so only the post-IAM classification diverges.
Emulator: the identical post-IAM call is refused with ResourceNotFoundException (HTTP 404) carrying the same message text.
Why: a client cannot tell "your IAM allowed it, the instrument is simply invalid input" (400) from "the resource is absent" (404); branching on the error code takes the wrong path, and a 404 is treated differently by intermediaries and SDK retry policies.
Fix: the ProcessPayment handler's payment-instrument lookup — classify the miss as ValidationException. Same underlying defect as cause 8 of the bedrock-agentcore issue filed in this sweep; fixing it there should close this check too, but this check must be re-replayed because it also exercises the IAM Deny/Allow sequence that precedes the lookup.
Traces: bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow.

## Evidence
Cause 1 — expected ('ValidationException', 'WorkloadIdentity is linked to a service and cannot retrieve an access token by the caller.'); actual: success, no error. AssertionError: "a token for the manager's own identity answered None: None". The preceding step — minting a token for a sibling identity under the manager's name prefix — succeeded, so the grant was in effect when the service-linked identity was named.

Cause 2 — expected ('ValidationException', 'Payment instrument not found: <instrument-id> for the given user and manager.'); actual ('ResourceNotFoundException', 'Payment instrument not found: <instrument-id> for the given user and manager.'). AssertionError: "with only the execution grant the call should reach the payment instrument lookup; got 'ResourceNotFoundException' 'Payment instrument not found: ... for the given user and manager.'". The earlier assertion in the same check — AccessDeniedException "User: <assumed-role-arn> is not authorized to perform: bedrock-agentcore:ProcessPayment on resource: <manager-arn> with an explicit deny in an identity-based policy" — passed.

## Steps to Reproduce
1. Cause 1: create a payment manager; attach to a role the manager's base policy granting bedrock-agentcore:GetWorkloadAccessToken on the workload identities under the manager's name prefix; assume that role. GetWorkloadAccessToken(workloadName=<sibling under the prefix>) must mint a token; GetWorkloadAccessToken(workloadName=<the manager's own identity>) must be refused ValidationException with the quoted message; GetWorkloadAccessToken(workloadName=<identity outside the prefix>) must be refused AccessDeniedException. Widening the policy to name the outside identity then allows it.
2. Cause 2: with an operator role carrying an 'execution' inline policy allowing ProcessPayment and a 'management' inline policy that both allows CreatePaymentSession and explicitly denies ProcessPayment, assume the role, CreatePaymentSession (proves the management document is in effect), then ProcessPayment with an uncreated paymentInstrumentId — expect AccessDeniedException. Delete the 'management' policy and repeat the identical ProcessPayment: it must now answer ValidationException/400 "Payment instrument not found: <id> for the given user and manager."
