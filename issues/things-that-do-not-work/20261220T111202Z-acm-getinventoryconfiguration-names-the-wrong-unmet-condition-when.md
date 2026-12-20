Issue-Source: trace-sweep-divergence
Issue-Trace: acm-inventory-configuration-get-refused-outside-management
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-inventory-configuration-get-refused-outside-management
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|GetInventoryConfiguration|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: d348ddaa332adbddacd2038927282da48617fd37

# ACM GetInventoryConfiguration names the wrong unmet condition when the caller is not confirmed as delegated administrator

> _Note: this issue was identified against the code base at commit `d348ddaa332adbddacd2038927282da48617fd37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInventoryConfiguration

## Description
One root cause in ACM's inventory-configuration authorization refusal. The emulator refuses GetInventoryConfiguration with the right HTTP status (400) and the right error class (the access-denied envelope, whose message member is the capitalised `Message`), but the SENTENCE it serves names a DIFFERENT unmet condition from the one AWS names for this caller, so the refusal misreports why the call was refused.

Cause 1 of 1: the refusal message asserts the caller's account is not in an organization, where AWS reports that the caller could not be confirmed as the organization's delegated administrator and invites a retry.
AWS: Smithy: GetInventoryConfiguration (input has no members; output Configuration -> InventoryConfiguration, required) models AccessDeniedException (member `Message` -> ServiceErrorMessage), ResourceNotFoundException, ThrottlingException and InternalServerException. Its documentation states: "The caller must be the organization's management account or its delegated administrator. If the caller's account is not in an organization, or the caller is neither of these accounts, the operation returns AccessDeniedException. The message names the unmet condition." So the message is contractually a per-condition sentence, not one fixed service-wide string. Recorded response for this step: HTTP 400 with $.Message = "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later." The whole sentence is FIXED text for this condition — there are no request or state values interpolated into it (no account id, no organization id, no Region); the only variable thing about it is WHICH condition sentence is selected.
Emulator: same status (400) and same error class/member (`$.Message`), but the sentence is "The caller's account is not in an organization. The caller must be the organization's management account or its delegated administrator for the inventory." — the not-in-an-organization condition plus a restatement of the requirement, i.e. a different branch of the unmet-condition message than the recorded refusal selects, and with no "Try again later." retry hint.
Why: the operation's documented contract is that the message NAMES the unmet condition, so a client (or an operator reading a log) uses the sentence to decide what to do next. AWS's sentence says the delegated-administrator relationship could not be CONFIRMED and that the call may be retried; the emulator's says the account is categorically not in an organization, which is an un-retryable configuration error. A client that matches AWS's text never matches, and one that acts on the text abandons a call AWS told it to retry — and is pointed at the wrong remediation (join/para-configure an organization rather than wait and retry, or register a delegated administrator).
Fix: the authorization gate in the GetInventoryConfiguration handler and the condition-to-message mapping it feeds the access-denied envelope from — it must select the condition sentence that matches the caller's actual unmet condition (delegated-administrator confirmation) rather than defaulting to the not-in-an-organization sentence, and must reproduce that sentence's fixed text verbatim, including the trailing retry hint.
Traces: acm-inventory-configuration-get-refused-outside-management#task#1.

Related open issues that do NOT cover this: 20261217T054918Z-acm-validation-error-messages-diverge-from-aws-wording.md bundles eight ACM refusal-message causes, but every one of them is an input-constraint/pagination-token refusal rendered into the lowercase `$.message` ValidationException envelope (ListInventoryRelatedResources, SearchInventory, ListInventoryUsages, CreateAcmeEndpoint, GetInventoryInsights, SearchCertificates, CreateAcmeExternalAccountBinding) — none is an authorization refusal and none touches GetInventoryConfiguration or the capitalised `$.Message` access-denied envelope. 20261216T212303Z-acm-iam-acm-operations-are-not-authorized-against.md concerns IAM policy evaluation for ACM operations, not the organization management/delegated-administrator gate on the inventory configuration.

## Evidence
Fixture acm-inventory-configuration-get-refused-outside-management, step task#1, operation GetInventoryConfiguration.
Status: expected 400, got 400 (status and error class agree).
$.Message: value_mismatch.
  Expected: "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later."
  Actual:   "The caller's account is not in an organization. The caller must be the organization's management account or its delegated administrator for the inventory."
Both sentences are entirely fixed text for their condition — no request or state values appear in either, so the divergence is the condition the emulator names, not an interpolated value.
Model grounding: GetInventoryConfiguration errors = AccessDeniedException (Message -> ServiceErrorMessage), ResourceNotFoundException, ThrottlingException, InternalServerException; operation documentation: "The caller must be the organization's management account or its delegated administrator... the operation returns AccessDeniedException. The message names the unmet condition."
Cluster: affected_count 1 (this step only).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay wire fixture `acm-inventory-configuration-get-refused-outside-management`, step `task#1`: call ACM GetInventoryConfiguration as a caller that is not the organization's management account and whose delegated-administrator status for the inventory cannot be confirmed.
3. Read the refusal body's `$.Message`. Expected AWS text: "The caller could not be confirmed as the organization's delegated administrator for the inventory. Try again later." The emulator instead serves "The caller's account is not in an organization. The caller must be the organization's management account or its delegated administrator for the inventory."
4. The HTTP status (400) and the error class both match, so only the message text needs to change for this step to pass.
