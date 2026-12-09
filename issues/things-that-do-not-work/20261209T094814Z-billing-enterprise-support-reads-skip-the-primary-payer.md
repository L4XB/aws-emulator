Issue-Source: trace-sweep-divergence
Issue-Trace: billing-enterprise-support-charge-summary-non-payer-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-enterprise-support-charge-summary-non-payer-refused billing-enterprise-support-contract-details-non-payer-refused billing-enterprise-support-linked-account-charges-non-payer-refused
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|GetEnterpriseSupportChargeSummary|4xx->2xx|$.__type
Issue-Key: billing|GetEnterpriseSupportChargeSummary|4xx->2xx|$.message
Issue-Key: billing|GetEnterpriseSupportChargeSummary|4xx->2xx|status
Issue-Key: billing|GetEnterpriseSupportContractDetails|4xx->2xx|$.__type
Issue-Key: billing|GetEnterpriseSupportContractDetails|4xx->2xx|$.message
Issue-Key: billing|GetEnterpriseSupportContractDetails|4xx->2xx|status
Issue-Key: billing|ListEnterpriseSupportLinkedAccountCharges|4xx->2xx|$.__type
Issue-Key: billing|ListEnterpriseSupportLinkedAccountCharges|4xx->2xx|$.message
Issue-Key: billing|ListEnterpriseSupportLinkedAccountCharges|4xx->2xx|status
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# billing Enterprise Support reads skip the primary-payer authorization gate

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnterpriseSupportChargeSummary

## Description
The three Enterprise Support reads of the billing service serve a caller that is NOT a designated primary payer of the Enterprise Support profile a full HTTP 200 body instead of refusing it 403 AccessDeniedException. The authorization gate is simply absent on this surface, so Enterprise Support charge and contract data of the payer organization is readable by any caller. This is ONE root cause (the missing primary-payer check shared by the Enterprise Support read handlers) with three affected operations, written out below as the three causes a fixer must close.

Cause 1 of 3: GetEnterpriseSupportChargeSummary called by a non-payer account.
AWS: Smithy billing#GetEnterpriseSupportChargeSummary is documented 'Returns a summary of Enterprise Support data aggregated across all accounts in the Enterprise Support profile' and declares AccessDeniedException (errorKind client, httpError 403, awsQueryError BillingAccessDenied, required member message). The model does not word the message, so recorded behavior only: the recording answers HTTP 403 with the AccessDeniedException error shape (__type present) and message 'Caller is not a designated primary payer'. The whole sentence 'Caller is not a designated primary payer' is fixed text — it names no account id, ARN or other per-request value, so nothing in it is interpolated.
Emulator: answers HTTP 200 with the full charge-summary body; no $.__type and no $.message are present at all.
Why: a client relying on AWS's behavior is told the caller is authorized when it is not. A non-payer linked account reads the organization's aggregated Support charge figures (supportCharge, totalSupportEligibleSpend, the effective pricing plan), and error-path code that expects AccessDeniedException for a non-payer caller never runs — the condition is silently inverted from a refusal into a disclosure.
Fix: the Enterprise Support read handlers' authorization/validation step in the billing crate must resolve the caller against the designated primary payer(s) of the Enterprise Support profile and refuse 403 AccessDeniedException before producing a body; the check belongs in one place shared by all three operations below, next to the payer resolution the Support charge reads already use for their state lookups.
Traces: billing-enterprise-support-charge-summary-non-payer-refused#task#1.

Cause 2 of 3: GetEnterpriseSupportContractDetails called by a non-payer account.
AWS: billing#GetEnterpriseSupportContractDetails declares AccessDeniedException (403); recorded behavior only — 403, AccessDeniedException shape, message 'Caller is not a designated primary payer' (entire sentence fixed text).
Emulator: 200 with the contract-details body (contractPayerAccountIds, chargedPayerAccountIds, pricingPlans), $.__type and $.message absent.
Why: worse than Cause 1 — the body enumerates the organization's payer and charged account ids to a caller AWS refuses outright.
Fix: as Cause 1.
Traces: billing-enterprise-support-contract-details-non-payer-refused#task#1.

Cause 3 of 3: ListEnterpriseSupportLinkedAccountCharges called by a non-payer account.
AWS: billing#ListEnterpriseSupportLinkedAccountCharges declares AccessDeniedException (403); recorded behavior only — 403, AccessDeniedException shape, message 'Caller is not a designated primary payer' (entire sentence fixed text).
Emulator: 200 with the linkedAccount charge list, $.__type and $.message absent; the same divergence recurs on the fixture's second step (the paginated follow-up), so the refusal is missing on both the first page and a resumed page.
Why: per-linked-account Support charges are disclosed to a caller that is not a payer, and a paginating client never meets the refusal on any page.
Fix: as Cause 1 — the gate must run before the page is assembled, for a request with and without nextToken.
Traces: billing-enterprise-support-linked-account-charges-non-payer-refused#task#1 (cluster also covers #task#2).

## Evidence
Replay of simparity-wire-aws-v1, 3 mismatch clusters, all expected 403 / actual 200:
- GetEnterpriseSupportChargeSummary (billing-enterprise-support-charge-summary-non-payer-refused#task#1): status: expected 403, got 200; $.__type missing (expected the AccessDeniedException error shape, got None); $.message missing (expected 'Caller is not a designated primary payer', got None).
- GetEnterpriseSupportContractDetails (billing-enterprise-support-contract-details-non-payer-refused#task#1): identical detail — status 403 vs 200, $.__type and $.message absent.
- ListEnterpriseSupportLinkedAccountCharges (billing-enterprise-support-linked-account-charges-non-payer-refused#task#1, affected_count 2, also #task#2): identical detail — status 403 vs 200, $.__type and $.message absent.
Smithy: all three operations declare AccessDeniedException with httpError 403 / awsQueryError BillingAccessDenied and a required message member; none of the three emulator responses carries an error envelope at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. As an account that is NOT a designated primary payer of the Enterprise Support profile, call billing GetEnterpriseSupportChargeSummary with a valid billingMonth (pattern ^\\d{4}-(0[1-9]|1[0-2])$).
3. Observe HTTP 200 with the full charge summary, where AWS answers 403 AccessDeniedException with message 'Caller is not a designated primary payer'.
4. Repeat as the same non-payer caller with GetEnterpriseSupportContractDetails, and with ListEnterpriseSupportLinkedAccountCharges both without and with the nextToken returned by the first page; every call is served 200 and no AccessDeniedException is ever produced.
