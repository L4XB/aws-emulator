Issue-Source: trace-sweep-divergence
Issue-Trace: billing-create-attestation-currency-amount-needs-fraction
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-create-attestation-currency-amount-needs-fraction billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.__type
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.message
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: 18a34f650edc7216f196c20136343ed4ecc0a154

# CreateContractualInvestmentAttestation resolves the contract before validating input, answering 404 ResourceNotFoundException instead of 400 ValidationException

> _Note: this issue was identified against the code base at commit `18a34f650edc7216f196c20136343ed4ecc0a154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContractualInvestmentAttestation

## Description
CreateContractualInvestmentAttestation performs resource resolution before it validates the request payload, so a structurally invalid request against a contract/investment the store does not (yet) hold is answered as a missing resource rather than as a rejected input. Both replayed causes below share this one root cause (the replay clustered them under divergence_key service=billing|CreateContractualInvestmentAttestation|status=400->404|keys=$.__type,$.message,status).

Cause 1 of 1: input validation is not run ahead of resource lookup for CreateContractualInvestmentAttestation (fixture billing-create-attestation-currency-amount-needs-fraction, step task#2; same cause also recorded at fixture billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected, step task#3).

AWS: Smithy (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json) models CreateContractualInvestmentAttestation with required members contractArn, investmentSummaryId, investmentId, contractDocumentId, approverDetails and attestationDetails; investmentId targets IdentifierString (@length 1..36, @pattern ^[a-zA-Z0-9_\-]+$); AttestationDetails.investmentDistributions is a list of InvestmentDistribution whose accountId (@pattern ^[0-9]{12}$) and investmentAmount (Amount) are both @required, and Amount requires currencyCode (@pattern ^[A-Z]{3}$) and currencyAmount (@pattern ^[0-9]+(.[0-9]+)$). The operation models both ValidationException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). AWS serialises constraint failures first, as a 400 whose __type is ValidationException and whose message is the standard aggregate form: the fixed text "<N> validation errors detected: " followed by one "Value <value> at '<member path>' failed to satisfy constraint: <constraint text>" clause per failure, joined by "; ". The fixed parts are "validation errors detected", "Value", "at", "failed to satisfy constraint:" and the constraint text itself (for a missing @required member, "Member must not be null"); the variable parts are N (the number of failures), the offending value, and the fully-qualified member path taken from the request (e.g. attestationDetails.investmentDistributions.<i>.member.accountId / .investmentAmount.currencyAmount / .investmentAmount.currencyCode for a distribution element, investmentId for an off-pattern identifier). The recorded response for the representative step is exactly that shape: status 400, __type ValidationException, message "3 validation errors detected: Value null at 'attestationDetails.investmentDistributions.1.member.accountId' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode' failed to satisfy constraint: Member must not be null" (the index 1 and the three member names come from that request's payload, not from the template).

Emulator: answers HTTP 404 with __type "ResourceNotFoundException" and message "The requested resource was not found" — no constraint checking is reported at all, for either a malformed investmentDistributions element or an off-pattern investmentId. The handler evidently looks the contract/investment up first and returns not-found before any shape or pattern check runs.

Why: a client that relies on AWS's behaviour cannot distinguish a bad request from a missing resource. It sees a retriable/ownership-shaped 404 ResourceNotFoundException where AWS returns a terminal 400 ValidationException, so SDK error-type dispatch picks the wrong branch, the per-field detail (which member failed and why) that drives form-level error reporting is absent, and callers that retry or re-resolve on ResourceNotFoundException will loop on a request that can never succeed. It also masks genuine input bugs during integration testing.

Fix: the CreateContractualInvestmentAttestation handler's request-validation stage — run required-member, pattern and length validation over the whole input (including every investmentDistributions element and the nested Amount members) and emit ValidationException/400 with the aggregate message before the handler consults state to resolve contractArn/investmentSummaryId/investmentId. None of the currently open billing issues cover this ordering (the closest, 20261226T100354Z-billing-createbillingview-validation--r3 and 20261115T030950Z-billing-associatesourceviews-error-response, concern other operations).

Traces: billing-create-attestation-currency-amount-needs-fraction#task#2 (missing accountId + currencyAmount + currencyCode in distribution element); billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3 (investmentId violating ^[a-zA-Z0-9_\-]+$).

## Evidence
Replay cluster (divergence_key service=billing|CreateContractualInvestmentAttestation|status=400->404|keys=$.__type,$.message,status), 2 affected steps:

Expected (recorded AWS response) for billing-create-attestation-currency-amount-needs-fraction#task#2:
  status: 400
  $.__type: "ValidationException"
  $.message: "3 validation errors detected: Value null at 'attestationDetails.investmentDistributions.1.member.accountId' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode' failed to satisfy constraint: Member must not be null"

Actual (emulator):
  status: 404
  $.__type: "ResourceNotFoundException"
  $.message: "The requested resource was not found"

Same expected-vs-actual shape for billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3, where the rejected member is investmentId (off @pattern ^[a-zA-Z0-9_\-]+$).

Model evidence: Smithy CreateContractualInvestmentAttestation errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); InvestmentDistribution.accountId and .investmentAmount are @required, Amount.currencyCode and .currencyAmount are @required, investmentId is IdentifierString @length 1..36 @pattern ^[a-zA-Z0-9_\-]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Step billing-create-attestation-currency-amount-needs-fraction#task#2: POST CreateContractualInvestmentAttestation with a valid contractArn/investmentSummaryId/investmentId and an attestationDetails.investmentDistributions list whose second element omits accountId and whose investmentAmount omits both currencyAmount and currencyCode. Expect 400 ValidationException listing the three null members; the emulator returns 404 ResourceNotFoundException "The requested resource was not found".
3. Step billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3: POST the same operation with an investmentId that violates ^[a-zA-Z0-9_\-]+$. Expect 400 ValidationException naming investmentId; the emulator again returns 404 ResourceNotFoundException.
4. Both steps pass once validation precedes resource resolution and emits the modeled ValidationException.
