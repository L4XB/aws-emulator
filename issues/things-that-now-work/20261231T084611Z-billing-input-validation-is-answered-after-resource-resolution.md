Issue-Source: trace-sweep-divergence
Issue-Trace: billing-create-attestation-currency-amount-needs-fraction
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-create-attestation-currency-amount-needs-fraction billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected billing-create-attestation-distribution-currency-amount-form billing-untag-resource-tag-key-length-bound-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.__type
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|$.message
Issue-Key: billing|CreateContractualInvestmentAttestation|4xx->4xx|status
Issue-Key: billing|UntagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: 0bed19ba344df1ee592eabaaada36f4bc2edebc9

# billing input validation is answered after resource resolution, and its ValidationException messages are emulator-authored

> _Note: this issue was identified against the code base at commit `0bed19ba344df1ee592eabaaada36f4bc2edebc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContractualInvestmentAttestation

## Description
Three net-new divergences in the billing service share one root cause family: constraint validation of the request shape is not what answers a malformed request. Either resource resolution answers first (so a request that AWS refuses as 400 ValidationException comes back 404), or the refusal that does fire is written in the emulator's own words instead of AWS's validation-error sentence. All three are request-validation refusals, none of them touches stored state, and all three must be closed before this issue is submitted.

Cause 1 of 3: CreateContractualInvestmentAttestation — required members missing inside attestationDetails.investmentDistributions are not validated at all; the request is answered by resource lookup.
AWS: Smithy (com.amazonaws.billing) — CreateContractualInvestmentAttestation declares both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). InvestmentDistribution.accountId is @required (pattern ^[0-9]{12}$) and InvestmentDistribution.investmentAmount is @required, with Amount.currencyCode (@required, pattern ^[A-Z]{3}$) and Amount.currencyAmount (@required). AWS validates the modeled input shape before it resolves contractArn/investmentId, and answers HTTP 400 with __type ValidationException and the standard AWS validation sentence: the fixed text "<N> validation errors detected: ", then one "Value null at '<member path>' failed to satisfy constraint: Member must not be null" clause per violated member, joined by "; ". Fixed text: "validation error(s) detected:", "Value null at", "failed to satisfy constraint: Member must not be null". Variable parts taken from the request: the violation count N, and each member path (here the index and member name under attestationDetails.investmentDistributions, e.g. the accountId, investmentAmount.currencyAmount and investmentAmount.currencyCode of the offending list element).
Emulator: answers HTTP 404 with __type ResourceNotFoundException and message "The requested resource was not found" — no validation error is reported at all.
Why: a client that sends a partly-filled investment distribution is told the contract/investment does not exist. It retries against a different ARN or treats the attestation target as missing, instead of fixing the null members it actually sent; the per-member paths AWS returns, which are the only way to locate the bad element, never reach it. ResourceNotFoundException is also not retried or surfaced the same way as ValidationException by the SDKs' error classification.
Fix: CreateContractualInvestmentAttestation's input validation in the billing crate — required-member validation over the attestationDetails/investmentDistributions closure must run (and accumulate every violation into one ValidationException) before the handler resolves the contract and investment.
Traces: billing-create-attestation-currency-amount-needs-fraction#task#2 (representative); clustered with billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3.

Cause 2 of 3: CreateContractualInvestmentAttestation — the currencyAmount pattern refusal fires with the right status but the wrong sentence.
AWS: Smithy — Amount.currencyAmount is a @required string; the on-disk model records the pattern as ^[0-9]+(.[0-9]+)$, while the recorded AWS response reports the constraint as the pattern -?\d+(\.\d+)? (recorded behavior; AWS's service-side pattern is the authority for the message text). The refusal is HTTP 400, __type ValidationException, message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "validation error(s) detected:", "Value", "at", "failed to satisfy constraint: Member must satisfy regular expression pattern:". Variable parts: the rejected value quoted from the request, the member path from the request (the indexed investmentDistributions element's investmentAmount.currencyAmount), and the pattern from the constraint.
Emulator: returns 400/ValidationException but with "1 validation error detected: Value at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]+(.[0-9]+)" — the offending value is dropped from the "Value '<value>' at" clause entirely, and the quoted pattern is neither anchored nor AWS's (it loses the leading -? and the trailing ?, and uses [0-9]/. instead of \d/\. escapes).
Why: a client (or a human reading a log) cannot tell which value was rejected, because the only copy of it in the response is gone; and the pattern it is told to satisfy is a different language from the one the service enforces, so a value built to match the reported pattern can still be refused. Message text for a ValidationException is a requirement, not cosmetic.
Fix: the billing crate's validation-message formatter for pattern violations — emit the rejected value in the "Value '<v>' at '<path>'" clause and report the constraint's own pattern as AWS words it.
Traces: billing-create-attestation-distribution-currency-amount-form#task#4.

Cause 3 of 3: UntagResource — an over-length tag key is refused with the correct ValidationException body but under HTTP 404.
AWS: Smithy — UntagResource.resourceTagKeys is @required, targets ResourceTagKeyList (@length max 200) whose member ResourceTagKey carries @length min 1 max 128. A key outside that bound is a ValidationException, which the model binds to httpError 400; ResourceNotFoundException (404) is reserved for a resourceArn that names no existing resource. AWS answers the length violation with HTTP 400 and the standard validation sentence naming the member path under resourceTagKeys and the length constraint.
Emulator: serves the expected error body but under HTTP status 404 instead of 400 — the status line does not agree with the error it carries.
Why: SDK and HTTP clients classify on the status line first. A 404 makes a malformed-input failure look like a missing resource: retry/alarm logic treats it as a resolution problem, error-shape dispatch disagrees with the body, and the caller never learns its tag key is too long.
Fix: UntagResource's handler/error mapping in the billing crate — the ValidationException it raises for the resourceTagKeys length bound must be emitted with its modeled httpError 400, not the 404 of the resource-not-found path.
Traces: billing-untag-resource-tag-key-length-bound-rejected#task#1.

Not covered by the open billing issues 20261229T133651Z-billing-refusal-messages-are-emulator-authored-and-two.md or 20261230T033940Z-billing-refusal-messages-are-emulator-authored-listbillingviewsegments-future.md: those carry the replay keys for the GetBillingPreferences filter refusals, ListBillingViewSegments, RedeemCredits and AssociateSourceViews clusters only. The three causes above are on different operations and no open issue carries their replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (77 fixtures, 212 steps, 199 passed, 13 mismatched).

Cause 1 — fixture billing-create-attestation-currency-amount-needs-fraction, step task#2 (cluster also covers billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected#task#3):
  expected: HTTP 400, $.__type = "ValidationException", $.message = "3 validation errors detected: Value null at 'attestationDetails.investmentDistributions.1.member.accountId' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must not be null; Value null at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode' failed to satisfy constraint: Member must not be null"
  actual:   HTTP 404, $.__type = "ResourceNotFoundException", $.message = "The requested resource was not found"

Cause 2 — fixture billing-create-attestation-distribution-currency-amount-form, step task#4:
  expected $.message: "1 validation error detected: Value '25,00' at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must satisfy regular expression pattern: -?\\d+(\\.\\d+)?"
  actual   $.message: "1 validation error detected: Value at 'attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]+(.[0-9]+)"
  (status 400 and __type ValidationException agree; only the sentence diverges. '25,00' is this recording's value — the requirement is that the rejected value from the request appears in the clause.)

Cause 3 — fixture billing-untag-resource-tag-key-length-bound-rejected, step task#1:
  expected: HTTP 400 (ValidationException)
  actual:   HTTP 404, body otherwise as expected

Model grounding: smithy_query on services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json — CreateContractualInvestmentAttestation errors {ValidationException 400, ResourceNotFoundException 404}; InvestmentDistribution.accountId/@required, investmentAmount/@required; Amount.currencyCode/@required pattern ^[A-Z]{3}$, Amount.currencyAmount/@required pattern ^[0-9]+(.[0-9]+)$; UntagResource errors {ValidationException 400, ResourceNotFoundException 404}, ResourceTagKeyList member ResourceTagKey @length min 1 max 128.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture billing-create-attestation-currency-amount-needs-fraction step task#2 — POST CreateContractualInvestmentAttestation with an attestationDetails.investmentDistributions element whose accountId and investmentAmount.currencyAmount/currencyCode are null. Observe HTTP 404 ResourceNotFoundException instead of HTTP 400 ValidationException listing the three null members. Same cluster: billing-create-contractual-investment-attestation-investment-id-off-pattern-rejected step task#3.
4. Cause 2: replay fixture billing-create-attestation-distribution-currency-amount-form step task#4 — send an investmentAmount.currencyAmount that does not match the decimal pattern (e.g. a comma decimal separator). Observe a 400 ValidationException whose message omits the rejected value and quotes the pattern as [0-9]+(.[0-9]+).
5. Cause 3: replay fixture billing-untag-resource-tag-key-length-bound-rejected step task#1 — call UntagResource with a resourceTagKeys entry longer than 128 characters. Observe HTTP 404 where AWS answers HTTP 400 for the ValidationException.
