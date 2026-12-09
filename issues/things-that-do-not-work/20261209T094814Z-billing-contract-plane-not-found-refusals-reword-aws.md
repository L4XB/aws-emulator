Issue-Source: trace-sweep-divergence
Issue-Trace: billing-get-contract-information-unknown-contract-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-get-contract-information-unknown-contract-rejected billing-disassociate-contract-unknown-contract-refused billing-cancel-contractual-investment-attestation-unknown-contract-rejected billing-list-contractual-investment-attestations-unknown-contract-rejected billing-list-contractual-investment-summaries-unknown-contract-rejected billing-list-contractual-investments-unknown-contract-rejected
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|GetContractInformation|4xx->4xx|$.message
Issue-Key: billing|DisassociateContract|4xx->4xx|$.message
Issue-Key: billing|CancelContractualInvestmentAttestation|4xx->4xx|$.message
Issue-Key: billing|ListContractualInvestmentAttestations|4xx->4xx|$.message
Issue-Key: billing|ListContractualInvestmentSummaries|4xx->4xx|$.message
Issue-Key: billing|ListContractualInvestments|4xx->4xx|$.message
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# billing contract-plane not-found refusals reword AWS's ResourceNotFoundException message

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetContractInformation

## Description
Six operations of the billing private-pricing contract plane refuse a request naming a contract ARN that is not stored. All six pick the right error class (404 ResourceNotFoundException) but populate its required `message` member with the sentence that is the EXCEPTION SHAPE'S DOCUMENTATION rather than the message AWS returns for this refusal, so every not-found refusal of this plane carries the wrong text. This is ONE root cause with six affected operations (the shared not-found refusal constructor of the contract plane), written out below as the six causes a fixer must close.

Cause 1 of 6: GetContractInformation, contract ARN not stored.
AWS: Smithy billing#GetContractInformation declares error ResourceNotFoundException (errorKind client, httpError 404, awsQueryError BillingResourceNotFound); its required members are message, resourceId and resourceType. The model does not state the message text for this refusal, so recorded behavior only: the recording answers 404 with message 'The requested resource was not found'. Fixed text of that message is the whole sentence 'The requested resource was not found' — it has no variable parts; the request's contract ARN is reported in resourceId and the kind in resourceType, not interpolated into the message.
Emulator: answers 404 with $.message = "The specified ARN in the request doesn't exist." — verbatim the documentation string on com.amazonaws.billing#ResourceNotFoundException.
Why: a client that branches on, logs, or asserts the error message (test suites and support tooling pin error text) sees a message AWS never emits for this refusal, so a not-found condition is reported with the wrong wording while the status and code look correct.
Fix: the contract plane's shared ResourceNotFoundException construction in the billing crate (the refusal helper the contract handlers call) must carry AWS's not-found message instead of the exception shape's doc sentence; all six handlers below go through it.
Traces: billing-get-contract-information-unknown-contract-rejected#task#1.

Cause 2 of 6: DisassociateContract, contract ARN not stored. AWS: billing#DisassociateContract declares ResourceNotFoundException (404); recorded behavior only — 404 with message 'The requested resource was not found' (whole sentence is fixed text). Emulator: 404 with "The specified ARN in the request doesn't exist." Why/Fix: as Cause 1. Traces: billing-disassociate-contract-unknown-contract-refused#task#1.

Cause 3 of 6: CancelContractualInvestmentAttestation, contract ARN not stored. AWS: billing#CancelContractualInvestmentAttestation declares ResourceNotFoundException (404) alongside ConflictException (409); recorded behavior only — 404 with message 'The requested resource was not found'. Emulator: 404 with "The specified ARN in the request doesn't exist." Why/Fix: as Cause 1. Traces: billing-cancel-contractual-investment-attestation-unknown-contract-rejected#task#1.

Cause 4 of 6: ListContractualInvestmentAttestations, contract ARN not stored. AWS: billing#ListContractualInvestmentAttestations declares ResourceNotFoundException (404); recorded behavior only — 404 with message 'The requested resource was not found'. Emulator: 404 with "The specified ARN in the request doesn't exist." Why/Fix: as Cause 1. Traces: billing-list-contractual-investment-attestations-unknown-contract-rejected#task#1.

Cause 5 of 6: ListContractualInvestmentSummaries, contract ARN not stored. AWS: billing#ListContractualInvestmentSummaries declares ResourceNotFoundException (404); recorded behavior only — 404 with message 'The requested resource was not found'. Emulator: 404 with "The specified ARN in the request doesn't exist." Why/Fix: as Cause 1. Traces: billing-list-contractual-investment-summaries-unknown-contract-rejected#task#1.

Cause 6 of 6: ListContractualInvestments, contract ARN not stored. AWS: billing#ListContractualInvestments declares ResourceNotFoundException (404); recorded behavior only — 404 with message 'The requested resource was not found'. Emulator: 404 with "The specified ARN in the request doesn't exist." Why/Fix: as Cause 1. Traces: billing-list-contractual-investments-unknown-contract-rejected#task#1.

Related but NOT covering this: open issue 20261202T224149Z-billing-associatesourceviews-wrong-behavior and the fixed 20261126T131635Z-billing-updatebillingview-... concern the billing-VIEW plane's not-found handling, not the contract plane's refusal text.

## Evidence
Replay of simparity-wire-aws-v1, 6 mismatch clusters, all status 404 expected and 404 actual, diverging only on $.message:
- GetContractInformation (billing-get-contract-information-unknown-contract-rejected#task#1): $.message value_mismatch — expected 'The requested resource was not found', got "The specified ARN in the request doesn't exist."
- DisassociateContract (billing-disassociate-contract-unknown-contract-refused#task#1): same expected/actual pair.
- CancelContractualInvestmentAttestation (billing-cancel-contractual-investment-attestation-unknown-contract-rejected#task#1): same expected/actual pair.
- ListContractualInvestmentAttestations (billing-list-contractual-investment-attestations-unknown-contract-rejected#task#1): same expected/actual pair.
- ListContractualInvestmentSummaries (billing-list-contractual-investment-summaries-unknown-contract-rejected#task#1): same expected/actual pair.
- ListContractualInvestments (billing-list-contractual-investments-unknown-contract-rejected#task#1): same expected/actual pair.
The actual string is byte-identical to the documentation trait on com.amazonaws.billing#ResourceNotFoundException ("The specified ARN in the request doesn't exist."), which is how the wrong text was selected.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Call billing GetContractInformation with a well-formed contractArn (matching ArnString pattern ^arn:aws[a-z-]*:billing::[0-9]{12}:contract/...$) that no contract is stored under.
3. Observe HTTP 404 ResourceNotFoundException whose message is "The specified ARN in the request doesn't exist." where AWS returns 'The requested resource was not found'.
4. Repeat with DisassociateContract, CancelContractualInvestmentAttestation, ListContractualInvestmentAttestations, ListContractualInvestmentSummaries and ListContractualInvestments against the same unknown contract ARN; each shows the same substituted message.
