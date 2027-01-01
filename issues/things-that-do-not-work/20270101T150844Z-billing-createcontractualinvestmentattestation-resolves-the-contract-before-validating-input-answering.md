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
Issue-Commit: a228cde87e3a39e4a1a74d2528bdcd1c2e932acb

# CreateContractualInvestmentAttestation resolves the contract before validating input, answering 404 ResourceNotFoundException where AWS answers 400 ValidationException

> _Note: this issue was identified against the code base at commit `a228cde87e3a39e4a1a74d2528bdcd1c2e932acb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContractualInvestmentAttestation

## Description
CreateContractualInvestmentAttestation performs its resource resolution (contract / investment summary lookup) BEFORE it validates the request shape, so every constrained-member violation in the request is reported as a missing resource instead of as a validation failure. Both recorded causes below are the same ordering fault, seen through two different constrained members.

Cause 1 of 2: a request whose attestationDetails.investmentDistributions entries omit required members.
  AWS: Smithy (services/service-com-amazonaws-billing-awsbilling) models InvestmentDistribution.accountId as @required (pattern ^[0-9]{12}$) and InvestmentDistribution.investmentAmount as @required, and Amount's currencyAmount (pattern ^[0-9]+(.[0-9]+)$) / currencyCode as required members; CreateContractualInvestmentAttestation binds ValidationException (httpError 400, awsQueryError BillingValidation). Constraint validation is applied to the deserialized input before any resource is looked up, so the recorded response is HTTP 400 with __type 'ValidationException' and the standard AWS multi-error message: the fixed text is "<n> validation errors detected: " followed by one "Value null at '<member path>' failed to satisfy constraint: Member must not be null" clause per violation, joined by "; ". The variable parts are the violation count and each member path, which the service derives from the request document — here the three unset members under attestationDetails.investmentDistributions.<index>.member (accountId, investmentAmount.currencyAmount, investmentAmount.currencyCode). The count and the index are values from the request, not part of the template.
  Emulator: answers HTTP 404 with __type 'ResourceNotFoundException' and message 'The requested resource was not found'. No constraint violation is reported at all.
  Traces: billing-create-attestation-currency-amount-needs-fraction#task#2.

Cause 2 of 2: a request whose investmentId does not match its modeled pattern.
  AWS: Smithy models CreateContractualInvestmentAttestationRequest.investmentId as @required IdentifierString with @length min 1 max 36 and @pattern ^[a-zA-Z0-9_\-]+$. A value outside that pattern is a shape-constraint violation, so AWS answers HTTP 400 ValidationException before it ever attempts to resolve the contract or the investment; the message is the same validation-error template, with the offending member path and value taken from the request.
  Emulator: answers HTTP 404 ResourceNotFoundException / 'The requested resource was not found' — it treats the malformed identifier as a lookup miss.
  Traces: billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3.

Why: a client cannot distinguish a malformed request from a genuinely absent contract. SDK retry and error-handling policies branch on the error shape: ResourceNotFoundException reads as "this contract/investment does not exist (yet)", which drives callers to re-create or re-poll the contract, while ValidationException reads as "my payload is wrong, do not retry". Clients also lose the per-member diagnostics (the member paths and violation count) that the validation message carries, so the caller has nothing to correct. Worse, a request that is BOTH malformed and targets an existing contract is silently reported as a missing contract, masking a payload bug.

Fix: the CreateContractualInvestmentAttestation handler's request-validation stage. Validate the deserialized input against the modeled constraints (required members of AttestationDetails/InvestmentDistribution/Amount, and the length/pattern constraints on investmentId, investmentSummaryId, contractArn, contractDocumentId, clientToken) and return ValidationException (400) with the aggregated "<n> validation errors detected: ..." message BEFORE the handler resolves the contract / investment summary in state and raises ResourceNotFoundException.

## Evidence
Fixture billing-create-attestation-currency-amount-needs-fraction, step task#2 (cluster of 2, divergence_key service=billing|CreateContractualInvestmentAttestation|status=400->404|keys=$.__type,$.message,status):
  expected: HTTP 400, $.__type = 'ValidationException', $.message = "3 validation errors detected: Value null at 'attestationDetails.investmentDistributions.1.member.accountId' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode' failed to satisfy constraint: Member must not be null"
  actual:   HTTP 404, $.__type = 'ResourceNotFoundException', $.message = 'The requested resource was not found'
Also affected (same root cause): billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3 — an off-pattern investmentId is likewise answered 404 ResourceNotFoundException instead of 400 ValidationException.
Model evidence: Smithy CreateContractualInvestmentAttestation binds ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); investmentId = @required @length(1,36) @pattern(^[a-zA-Z0-9_\-]+$); InvestmentDistribution.accountId and .investmentAmount are @required.
Note: no open issue covers this operation; the nearest open billing issues (20261229T030400Z-billing-cancelcontractualinvestmentattestation-wrong-behavior.md, 20261226T100354Z-billing-createbillingview-validation--r3.md) are about other operations and do not carry this replay key.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture billing-create-attestation-currency-amount-needs-fraction, step task#2 — POST CreateContractualInvestmentAttestation with attestationDetails.investmentDistributions containing an entry that omits accountId and the currencyAmount/currencyCode of investmentAmount. Observe 404 ResourceNotFoundException instead of 400 ValidationException with the '3 validation errors detected: ...' message.
3. Cause 2: replay fixture billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected, step task#3 — the same operation with an investmentId that violates ^[a-zA-Z0-9_\-]+$. Observe 404 ResourceNotFoundException instead of 400 ValidationException.
4. Both steps must answer 400 with __type ValidationException and the per-member validation message before the handler consults state for the contract.
