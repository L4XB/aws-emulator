Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.workload-identity-provider-trust-domain-taken-refused
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.workload-identity-provider-trust-domain-taken-refused|run#12|AssertionError|assert (code, message) == ("EntityAlreadyExists", (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 63113602e205db05153c7e3490cab655ef981980

# iam: CreateWorkloadIdentityProvider duplicate-trust-domain refusal says "Provider with workload identity domain ... already exists." instead of AWS's "Workload Identity Provider with workload identity domain ... already exists."

> _Note: this issue was identified against the code base at commit `63113602e205db05153c7e3490cab655ef981980`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityProvider

## Description
Cause 1 of 1: the EntityAlreadyExists message IAM returns when a second workload identity provider claims a trust domain another provider in the account already holds names the entity as "Provider" rather than AWS's "Workload Identity Provider". Failing check id: iam.workload-identity-provider-trust-domain-taken-refused.

AWS: CreateWorkloadIdentityProvider refuses a provider whose WorkloadIdentityDomain is already held by another provider in the same account. Smithy: CreateWorkloadIdentityProvider errors include EntityAlreadyExistsException (errorKind client, httpError 409, awsQueryError code EntityAlreadyExists / 409); input member WorkloadIdentityDomain targets WorkloadIdentityDomainType (@length 1..64, pattern ^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?){0,31}$). The model does not carry the message text, so the message itself is recorded behavior only: AWS words this refusal as the fixed text "Workload Identity Provider with workload identity domain " + <WorkloadIdentityDomain> + " already exists.", where the only variable part is the trust domain taken verbatim from the request; everything else is fixed text. The refused provider is not created, so a subsequent GetWorkloadIdentityProvider on its ARN is refused NoSuchEntity "The Workload Identity Provider with name <ProviderName> cannot be found."

Emulator: the error code is right (EntityAlreadyExists) but the message's fixed text is wrong — it serves "Provider with workload identity domain <domain> already exists.", dropping the "Workload Identity " that AWS puts in front of the entity name. The variable part (the domain) is interpolated correctly; the divergence is purely in the fixed text, so it reproduces on every request, not just the recorded one.

Why: a client that matches AWS's refusal wording — error-message assertions, support tooling, operator runbooks and SDK/CLI test suites that distinguish IAM's per-entity EntityAlreadyExists texts — does not recognise this refusal as the duplicate-trust-domain case, because "Provider" is not the entity name AWS uses anywhere for workload identity providers.

Fix: the duplicate-WorkloadIdentityDomain refusal in the CreateWorkloadIdentityProvider handler of the IAM service (the EntityAlreadyExists message template it formats), under services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/. No other part of the behaviour diverges: the status, the error code, the fact the provider is not created, and the control provider created with a free domain all replay correctly.

Traces: behavioral check iam.workload-identity-provider-trust-domain-taken-refused (verdict: mismatch).

## Evidence
Expected (AWS): Code=EntityAlreadyExists, HTTP 409, Message="Workload Identity Provider with workload identity domain <WorkloadIdentityDomain> already exists." — fixed text "Workload Identity Provider with workload identity domain " ... " already exists.", variable part = the WorkloadIdentityDomain value sent in the request.

Actual (emulator): Code=EntityAlreadyExists, Message="Provider with workload identity domain <WorkloadIdentityDomain> already exists."

Suite report, ### iam, [mismatch] iam.workload-identity-provider-trust-domain-taken-refused:
  AssertionError: a provider claiming a taken trust domain gave 'EntityAlreadyExists' 'Provider with workload identity domain held-<suffix>.example.org already exists.'
(the check asserts (code, message) == ("EntityAlreadyExists", f"Workload Identity Provider with workload identity domain {taken} already exists."); the host-, run- and name-specific parts of the domain are generated per run and are not part of the requirement — only the fixed prefix "Workload Identity Provider with workload identity domain " is.)

## Steps to Reproduce
1. iam.create_workload_identity_provider(ProviderName=<holder>, Scheme="SPIFFE", WorkloadIdentityDomain=<domain>, ResourceScope="ACCOUNT") — succeeds.
2. iam.create_workload_identity_provider(ProviderName=<rival>, Scheme="SPIFFE", WorkloadIdentityDomain=<same domain>, ResourceScope="ACCOUNT").
3. Observe the ClientError: the code is EntityAlreadyExists as AWS returns, but Error.Message reads "Provider with workload identity domain <domain> already exists." where AWS returns "Workload Identity Provider with workload identity domain <domain> already exists."

Replay: behavioral check iam.workload-identity-provider-trust-domain-taken-refused.
