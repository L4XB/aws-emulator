Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-ai-prompt-version-epoch-timestamps
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-ai-prompt-version-epoch-timestamps qconnect-email-message-template-iso-timestamps
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: qconnect|GetAIPrompt|4xx->2xx|$.message
Issue-Key: qconnect|GetAIPrompt|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: qconnect|GetAIPrompt|4xx->2xx|status
Issue-Key: qconnect|CreateMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Key: qconnect|GetMessageTemplate|2xx->2xx|$.messageTemplate.messageTemplateContentSha256
Issue-Commit: 658e5b5a8e2042c03ddbb7980e1179f8cf254737

# qconnect reads diverge from AWS: GetAIPrompt misses 404 and message-template content checksum is wrong

> _Note: this issue was identified against the code base at commit `658e5b5a8e2042c03ddbb7980e1179f8cf254737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAIPrompt

## Description
Replay of the simparity-wire-aws-v1 corpus against the com-amazonaws-qconnect-wisdomservice emulator produced three divergence clusters, all on READ paths of this service: a read that must fail does not, and a read that must report a content checksum reports a checksum AWS never returns. THIS ISSUE CARRIES 3 CAUSES (Cause 1 of 3 .. Cause 3 of 3); all three must be closed before submitting.

=== Cause 1 of 3: GetAIPrompt answers 200 with an AIPromptData for an AI prompt revision AWS reports as non-existent (fixture qconnect-ai-prompt-version-epoch-timestamps, step task#8) ===
AWS: GetAIPrompt is GET /assistants/{assistantId}/aiprompts/{aiPromptId} and models ResourceNotFoundException at HTTP 404 (Smithy: GetAIPrompt errors = AccessDeniedException 403, ResourceNotFoundException 404, ThrottlingException 400, UnauthorizedException 401, ValidationException 400; ResourceNotFoundException doc: "The specified resource does not exist."). aiPromptId is modelled UuidOrArnOrEitherWithQualifier, so the label may carry a ':<QUALIFIER>' naming a VERSION of the prompt rather than the prompt itself; the output's versionNumber is documented as "returned if an AI Prompt version was specified via use of a qualifier". When the label resolves to no prompt revision this account holds — because the prompt or the addressed version is gone, or was never published — AWS refuses the read with 404 ResourceNotFoundException. Recorded response for this step: HTTP 404, error type header x-amzn-errortype naming the shaped error, body message "AI Prompt does not exist." In that message the whole sentence is FIXED text (the resource token "AI Prompt" is how this API names the resource); it carries no value from the request or from state, so nothing in it is a per-run value.
Emulator: HTTP 200 with a populated aiPrompt body. No $.message member and no x-amzn-errortype header are emitted at all (replay detail: "status: expected 404, got 200; $.message: missing (expected 'AI Prompt does not exist.', got None); $headers.x-amzn-errortype: missing"). So the emulator still resolves a revision for a label AWS resolves to nothing, and serves the prompt body instead of the modelled not-found.
Why: a client cannot tell a live AI prompt revision from one that is gone. Code that probes with GetAIPrompt and branches on ResourceNotFoundException (delete-then-verify, idempotent reconcilers, "does this version still exist?" checks) takes the success branch forever, and an SDK hands back an AIPromptData for a resource the real service would have refused — so a caller writes against, caches, or reports a revision that does not exist on AWS.
Fix: the GetAIPrompt handler's revision resolution and the state lookups behind it — GetAIPrompt::handle and the AI-prompt revision/version lookups it calls — must return no revision for a label whose addressed version the store does not hold, and whose working copy an earlier delete removed, so the handler takes its existing not_found(MESSAGE_AI_PROMPT_NOT_FOUND, …) path and answers 404 ResourceNotFoundException with that exact message. Hypothesis: the fixture reaches this state through a preceding version-lifecycle step whose operation is still a scaffold (DeleteAIPromptVersion returns 501 not_implemented), so the version the GET addresses is never released and the read keeps succeeding; the GetAIPrompt read path must answer 404 once that state transition actually lands. Neither the model nor the recording states that linkage — it is a hypothesis — but the filed divergence is the 200-instead-of-404 on GetAIPrompt itself.
Traces: qconnect-ai-prompt-version-epoch-timestamps#task#8 (GetAIPrompt, expected 404, got 200).

=== Cause 2 of 3: CreateMessageTemplate reports a messageTemplateContentSha256 computed over an emulator-internal rendering, not over the template content (fixture qconnect-email-message-template-iso-timestamps, step task#2) ===
AWS: CreateMessageTemplate (POST /knowledgeBases/{knowledgeBaseId}/messageTemplates) answers with MessageTemplateData, whose messageTemplateContentSha256 the model documents as "The checksum value of the message template content that is referenced by the $LATEST qualifier. It can be returned in MessageTemplateData or ExtendedMessageTemplateData. It's calculated by content, language, defaultAttributes and Attachments of the message template." (Smithy: doc on MessageTemplateData$messageTemplateContentSha256; shape MessageTemplateContentSha256). The exact canonicalisation AWS digests is not in the model — recorded behavior only: the recording shows that for the template content this fixture creates, AWS returns the SHA-256 hex digest 68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7, and returns the SAME value on the subsequent read of that template, i.e. the value is a pure function of the template's content/language/defaultAttributes/attachments and is stable across operations. The requirement is the derivation (64 lowercase hex digits of a SHA-256 over the canonical form of those four parts, reproducing the digest AWS returns for the same content); the literal digest above is this recording's value for this recording's content, not a constant to hard-code.
Emulator: HTTP 200 with messageTemplateContentSha256 = 8728d29ee5a5b336fb0ac9fcd6f7926875bd9ab6385c6796fcbc4799ad17d7dc for the same request — a digest of a different byte string. The checksum is produced by MessageTemplate::content_sha256, which digests an emulator-private, length-prefixed "fingerprint" string whose content part is the Rust Debug rendering of the MessageTemplateContentProvider union (content_fingerprint: format!("{content:?}")) concatenated with language, an attributes fingerprint and an attachment-id/name/disposition fingerprint. That input is internal to the emulator, so the digest it yields cannot equal AWS's for any content: the member is wrong for every template, not just this one.
Why: the checksum is the API's content-identity token. A client that compares the checksum it computes (or one it stored from an earlier read) against the one the service reports to decide whether a template's content changed, to de-duplicate templates, or to assert a copy landed intact, sees a mismatch on every comparison and concludes the content differs when it does not — and conversely cannot trust equality, since the emulator's digest also changes with emulator-internal rendering details (e.g. attachment ids) that AWS's does not necessarily include.
Fix: the message-template state projection that computes this member — MessageTemplate::content_sha256 and its helpers (content_fingerprint / attributes_fingerprint / the attachments fingerprint) in the service's message-template state module — must digest a canonical serialization of the four documented parts (content, language, defaultAttributes, Attachments) rather than a Debug-rendered internal fingerprint, so the reported 64-hex-digit value reproduces AWS's for identical content. Both projections that report the member (to_message_template_data and to_extended_message_template_data) read from this one function, so one correction covers Causes 2 and 3.
Traces: qconnect-email-message-template-iso-timestamps#task#2 (CreateMessageTemplate, 200/200, $.messageTemplate.messageTemplateContentSha256 value_mismatch).

=== Cause 3 of 3: GetMessageTemplate reports the same wrong messageTemplateContentSha256 (fixture qconnect-email-message-template-iso-timestamps, step task#3) ===
AWS: GetMessageTemplate is GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId} and answers with ExtendedMessageTemplateData, which carries the same messageTemplateContentSha256 member with the same documented derivation (Smithy: GetMessageTemplate output ExtendedMessageTemplateData; doc on messageTemplateContentSha256 as quoted in Cause 2). Recorded behavior only: the read reports the identical digest the create reported for the unchanged template — 68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7 in this recording — confirming the member is a function of stored content and must agree between the write and every later read.
Emulator: HTTP 200 with 8728d29ee5a5b336fb0ac9fcd6f7926875bd9ab6385c6796fcbc4799ad17d7dc — self-consistent with its own create, but not AWS's value, because to_extended_message_template_data reports the same MessageTemplate::content_sha256 described in Cause 2.
Why: a client that reads a template back to learn its current content checksum — the documented way to detect that the $LATEST content moved, and the value an activation/version workflow carries forward — gets a token that no AWS-computed checksum will ever match, so change detection and content-identity checks are wrong on the read path as well as the write path.
Fix: same component as Cause 2 (the shared content-checksum computation in the message-template state module, reached from to_extended_message_template_data); verify this step as well as task#2, since a fix validated only on the create leaves the read unexercised.
Traces: qconnect-email-message-template-iso-timestamps#task#3 (GetMessageTemplate, 200/200, $.messageTemplate.messageTemplateContentSha256 value_mismatch).

No open issue covers any of these three: the only open qconnect-tagged issue is the CloudFormation one (cloudformation__qconnect: CloudFormation does not register any AWS::Wisdom::* resource type), which is about resource-type registration in CloudFormation and does not carry a replay key for any of these steps.

## Evidence
Replay summary: trace_set_id=simparity-wire-aws-v1, emulator_up=true, bootstrap_signal=false, steps_total=239, steps_passed=207, steps_mismatched=28, steps_blocked=4, divergence_count=3, score_pct=86.6.

Cause 1 — fixture qconnect-ai-prompt-version-epoch-timestamps, step task#8, operation GetAIPrompt, verdict mismatch:
  Expected (AWS recording): HTTP 404; shaped ResourceNotFoundException (x-amzn-errortype present); body $.message = "AI Prompt does not exist."
  Actual (emulator):        HTTP 200; $.message missing; $headers.x-amzn-errortype missing; aiPrompt body returned.
  divergence_key: service=qconnect|GetAIPrompt|status=404->200|keys=$.message,$headers.x-amzn-errortype,status
  Smithy: GetAIPrompt -> errors include ResourceNotFoundException (client, httpError 404); input aiPromptId: UuidOrArnOrEitherWithQualifier (may carry :<QUALIFIER> naming a version).

Cause 2 — fixture qconnect-email-message-template-iso-timestamps, step task#2, operation CreateMessageTemplate, verdict mismatch (status 200 -> 200):
  $.messageTemplate.messageTemplateContentSha256
    expected: 68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7
    actual:   8728d29ee5a5b336fb0ac9fcd6f7926875bd9ab6385c6796fcbc4799ad17d7dc
  divergence_key: service=qconnect|CreateMessageTemplate|status=200->200|keys=$.messageTemplate.messageTemplateContentSha256

Cause 3 — fixture qconnect-email-message-template-iso-timestamps, step task#3, operation GetMessageTemplate, verdict mismatch (status 200 -> 200):
  $.messageTemplate.messageTemplateContentSha256
    expected: 68b207353a14302f6eee7d8ef02613c420d8a8f9c124bee9cce3c093196041f7  (identical to the create's value)
    actual:   8728d29ee5a5b336fb0ac9fcd6f7926875bd9ab6385c6796fcbc4799ad17d7dc  (identical to the create's value)
  divergence_key: service=qconnect|GetMessageTemplate|status=200->200|keys=$.messageTemplate.messageTemplateContentSha256
  The expected value is stable across create and read, so AWS derives it from stored content; the emulator is internally consistent but diverges from AWS on both operations.

Code evidence (checkout services/service-com-amazonaws-qconnect-wisdomservice):
  src/ops/get_ai_prompt.rs:167-207 — handle() resolves store.ai_prompt_revision(assistant_id, ai_prompt_id) and only answers not_found(MESSAGE_AI_PROMPT_NOT_FOUND) when that lookup yields None; it yielded Some for the step above.
  src/state/ai_prompts.rs:26 — MESSAGE_AI_PROMPT_NOT_FOUND = "AI Prompt does not exist." (matches the recorded message text).
  src/ops/delete_ai_prompt_version.rs:151-169 — DeleteAIPromptVersion is still a scaffold returning Scaffolded::not_implemented (basis for the labelled hypothesis about how the stale revision survives).
  src/state/message_templates.rs:292-330 — MessageTemplate::content_sha256 digests request_fingerprint([content_fingerprint(..), language, attributes_fingerprint(..), attachments_fingerprint]); src/state/message_templates.rs:482-484 — content_fingerprint renders the content union with format!("{content:?}") (Rust Debug), an emulator-internal byte string.
  src/state/message_templates.rs:427 and :469 — both MessageTemplateData and ExtendedMessageTemplateData report that same value, which is why Causes 2 and 3 share one root.

## Steps to Reproduce
Prerequisite: clone the repo and boot the emulator built from it, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). Per-cause reproduction:

Cause 1 (GetAIPrompt 200 instead of 404):
  1. Replay fixture qconnect-ai-prompt-version-epoch-timestamps from its first step (the fixture's earlier steps create the assistant, the AI prompt and its version, and exercise the version lifecycle).
  2. Stop at step task#8, the GetAIPrompt on /assistants/{assistantId}/aiprompts/{aiPromptId} whose label addresses an AI prompt revision the recording shows AWS no longer holds.
  3. Observe: emulator answers HTTP 200 with an aiPrompt body. Expected: HTTP 404, shaped ResourceNotFoundException with x-amzn-errortype set and body message "AI Prompt does not exist."

Causes 2 and 3 (messageTemplateContentSha256):
  1. Replay fixture qconnect-email-message-template-iso-timestamps.
  2. Step task#2 — CreateMessageTemplate POST /knowledgeBases/{knowledgeBaseId}/messageTemplates for the recorded EMAIL template content. Read $.messageTemplate.messageTemplateContentSha256 from the 200 response and compare it to the recorded AWS value: it differs.
  3. Step task#3 — GetMessageTemplate GET /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId} for the template just created. Read the same member from the 200 response: it again differs from the recorded AWS value (and equals the emulator's own create value).
  4. After a fix, re-replay BOTH task#2 and task#3 (not just the create) plus qconnect-ai-prompt-version-epoch-timestamps#task#8; all three must pass.
