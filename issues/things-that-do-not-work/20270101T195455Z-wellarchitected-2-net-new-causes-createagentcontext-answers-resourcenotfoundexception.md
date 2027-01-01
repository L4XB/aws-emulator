Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-association-arn-form
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-association-arn-form wellarchitected-agent-context-free-text-pattern
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|AssociateProfiles|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Fields
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Reason
Issue-Related: 20261230T131904Z-wellarchitected-createagentcontext-skips-content-field-validation-and-answers-resourcenotfoundexception.md
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 7dc9b124dc7cfbe9ef9431e46c180eeee435afcc

# wellarchitected: 2 net-new causes — CreateAgentContext answers ResourceNotFoundException instead of field validation, and the AssociateProfiles pattern message re-anchors the quoted regex

> _Note: this issue was identified against the code base at commit `7dc9b124dc7cfbe9ef9431e46c180eeee435afcc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateProfiles

## Description
Two net-new wellarchitected divergences, both in how the service answers an INVALID input: one refuses the wrong way (wrong status and wrong error shape), one refuses with the right status and shape but the wrong message text. Both are in the input-validation path, so they are bundled; a fixer must close BOTH before submitting.

Cause 1 of 2 — AssociateProfiles: the pattern-constraint ValidationException message quotes the member's regex WITH its ^/$ anchors, where AWS quotes it without them (fixture wellarchitected-profile-association-arn-form, step task#4).
AWS: Smithy: AssociateProfiles (PATCH /workloads/{WorkloadId}/associateProfiles) input ProfileArns -> ProfileArns, a list with @length(min 1) whose member targets ProfileArn, a string with @length(max 2084) and @pattern "^arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\\d:\\d{12}:profile/[a-z0-9]+$"; the operation models ValidationException (httpError 400). The recorded AWS response for a ProfileArns element that fails that pattern is HTTP 400 ValidationException whose Message is the template "[Validation] [ECMA 262 regex \"<regex>\" does not match input string \"<value>\"]". Its FIXED text is the "[Validation] [ECMA 262 regex \"" prefix, the "\" does not match input string \"" infix and the closing "\"]"; its VARIABLE parts are (a) the regular expression as the service renders it for this member — recorded behavior only: AWS renders it DE-ANCHORED here, i.e. "arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\\d:\\d{12}:profile/[a-z0-9]+" with no leading ^ and no trailing $ — and (b) the rejected string taken verbatim from the request's ProfileArns element. The recording also shows the same 400 carries a Fields entry for the offending member.
Emulator: same status (400) and same error shape, but the Message interpolates the anchored model pattern, i.e. the identical expression preceded by ^ and followed by $. The only diverging key is $.Message; the echoed input string is correct.
Why: the error message is part of the contract. A client that parses the quoted expression out of a ValidationException to show the user the rule, to drive client-side pre-validation, or to assert against recorded AWS behavior receives an expression the service does not advertise, and message-equality assertions in SDK/integration suites fail even though the status and shape are right. Hypothesis: the renderer was changed to interpolate the model @pattern verbatim (anchors included) for every member, which is what open issue 20261231T125551Z-wellarchitected-validationexception-pattern-messages-echo-the-model-regex-with.md asks for on CreateReviewTemplate.TemplateName and CreateWorkload.ArchitecturalDesign; the recordings show the rendering is NOT uniform across members, so a global rule in either direction is wrong and this member's recorded form (de-anchored) must be honoured. That open issue names neither AssociateProfiles nor this fixture step and does not carry this replay key.
Fix: the shared pattern-constraint ValidationException message renderer used by the AssociateProfiles input validation — it must emit, per member, the regex form the service advertises for that member rather than applying one normalisation to all; the matcher's internal compiled form is unaffected.
Traces: wellarchitected-profile-association-arn-form#task#4.

Cause 2 of 2 — CreateAgentContext does not validate the members of its `content` structure and answers 404 ResourceNotFoundException where AWS answers 400 ValidationException (fixture wellarchitected-agent-context-free-text-pattern, step task#6).
AWS: Smithy: CreateAgentContext (POST /api/v1/agent-profiles/{profileArn}/contexts) models ValidationException (httpError 400) alongside ResourceNotFoundException (httpError 404). CreateAgentContextRequest.content -> ContextContent (required); ContextContent.resourceTags -> ContextResourceTagList (@length max 20) of ContextResourceTag{key: String @length(1,128) @pattern "^(?:(?!\\$\\{[a-zA-Z]+:)[\\P{C}])+$" (required), value: String @length(0,256) @pattern "^(?:(?!\\$\\{[a-zA-Z]+:)[\\P{C}])*$" (required)}. ValidationException carries Message (required), Reason (ValidationExceptionReason enum: UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER) and Fields (list of ValidationExceptionField{Name, Message}). The recorded response for a content value that fails its pattern is HTTP 400 ValidationException with Message "One or more fields failed validation" (fixed text), Reason "FIELD_VALIDATION_FAILED", and one Fields entry whose Message is the fixed text "Value does not match the required format" and whose Name is the request-derived member path of the offending element — "content.resourceTags.<index>.member.value", where the path segments are fixed and the zero-based list index comes from the request. The recording therefore also shows AWS evaluating body field validation BEFORE resolving the {profileArn} path resource.
Emulator: the step is answered HTTP 404 with x-amzn-errortype "ResourceNotFoundException:..." and Message "Profile not found"; no Reason and no Fields member is serialized, and the resourceTags pattern violation is never reported. Hypothesis: the handler resolves the agent profile named by the {profileArn} label first and never reaches body validation (every other step of that fixture replays clean, so the profile the step addresses was established by an earlier passing step and the "Profile not found" verdict is itself wrong as well as out of order).
Why: a client submitting a context whose tag value contains a control character or a "${name:" sequence is told the profile does not exist. SDK error handling branches on the shape, so a 404 ResourceNotFoundException (read as a missing/not-yet-propagated resource, commonly retried or escalated as a provisioning fault) is taken instead of a non-retryable 400 ValidationException that points at the offending member; callers that surface Fields[].Name to tell the user which tag to correct get nothing.
Fix: the CreateAgentContext handler's input validation — evaluate the ContextContent closure's constraints (list-member length/pattern on ContextResourceTag.key/value plus the free-text members) before the {profileArn} resource lookup, and have the ValidationException serializer emit Reason=FIELD_VALIDATION_FAILED plus one Fields entry per offending member.
Traces: wellarchitected-agent-context-free-text-pattern#task#6. The replay reports this cluster with an empty owned_by, so it is not gated by any open issue; open issue 20261230T131904Z-wellarchitected-createagentcontext-skips-content-field-validation-and-answers-resourcenotfoundexception.md describes the same fault but the replay does not resolve it as the owner of this key, and 20261229T140128Z-wellarchitected-valid-requests-are-refused-and-invalid-inputs-are.md covers accept/refuse verdicts on other operations.

## Evidence
Cause 1 — fixture wellarchitected-profile-association-arn-form, step task#4, operation AssociateProfiles.
  Expected status 400, actual status 400 (status and error shape agree); only $.Message diverges.
  $.Message expected: [Validation] [ECMA 262 regex "arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\d:\d{12}:profile/[a-z0-9]+" does not match input string "<rejected ProfileArn from the request>"]
  $.Message actual:   [Validation] [ECMA 262 regex "^arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\d:\d{12}:profile/[a-z0-9]+$" does not match input string "<rejected ProfileArn from the request>"]
  Delta is exactly the added leading ^ and trailing $ in the quoted regex; the echoed input string matches.
  Divergence key: service=wellarchitected|AssociateProfiles|status=400->400|keys=$.Message (verdict mismatch, affected_count 1, owned_by empty, stub_path empty).
  Model citation: ProfileArns -> list @length(min 1), member ProfileArn -> string @length(max 2084) @pattern "^arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\d:\d{12}:profile/[a-z0-9]+$"; AssociateProfiles errors include ValidationException (httpError 400).

Cause 2 — fixture wellarchitected-agent-context-free-text-pattern, step task#6, operation CreateAgentContext.
  Expected (recorded AWS): HTTP 400 ValidationException
    $.Message = "One or more fields failed validation"
    $.Reason  = "FIELD_VALIDATION_FAILED"
    $.Fields  = [{"Name": "content.resourceTags.<index>.member.value", "Message": "Value does not match the required format"}]
    $headers.x-amzn-errortype = ValidationException (shape asserted, value not)
  Actual (emulator): HTTP 404 ResourceNotFoundException
    $.Message = "Profile not found"
    $.Reason  = absent
    $.Fields  = absent
    $headers.x-amzn-errortype = "ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/"
  Divergence key: service=wellarchitected|CreateAgentContext|status=400->404|keys=$.Fields,$.Message,$.Reason,$headers.x-amzn-errortype,status (verdict mismatch, affected_count 1, owned_by empty, stub_path empty).
  Model citation: CreateAgentContext errors include ValidationException (400) and ResourceNotFoundException (404); ContextResourceTag.value @length(0,256) @pattern "^(?:(?!\$\{[a-zA-Z]+:)[\P{C}])*$"; ValidationException.Reason -> ValidationExceptionReason (FIELD_VALIDATION_FAILED); ValidationException.Fields -> list of ValidationExceptionField{Name, Message}.

Replay context: corpus simparity-wire-aws-v1, 416 steps, 394 passed, score 94.7%, emulator_up true; these are the only two clusters with an empty owned_by and an empty stub_path.

## Steps to Reproduce
Cause 1 (AssociateProfiles message):
1. Replay fixture wellarchitected-profile-association-arn-form against the emulator and stop at step task#4.
2. By hand: create a workload, then PATCH /workloads/{WorkloadId}/associateProfiles with a ProfileArns list containing one ARN that violates ProfileArn's pattern (e.g. a profile id containing uppercase letters, which [a-z0-9]+ rejects).
3. Observe HTTP 400 ValidationException whose Message quotes the regex with a leading ^ and trailing $.
4. Expected: the same status, shape and Fields, with the Message quoting the de-anchored form the service advertises for this member, and the rejected ARN echoed from the request.
5. Cross-check against a member whose recorded message DOES carry anchors (CreateReviewTemplate.TemplateName, CreateWorkload.ArchitecturalDesign) to confirm the rendering must be per-member rather than one global normalisation.

Cause 2 (CreateAgentContext validation order):
1. Replay fixture wellarchitected-agent-context-free-text-pattern against the emulator and stop at step task#6.
2. By hand: create an agent profile as the fixture's earlier steps do, then POST /api/v1/agent-profiles/{profileArn}/contexts with a valid title and contextType and a `content` object whose `resourceTags` list has an element whose `value` violates ContextResourceTag.value's pattern (a control character, or the sequence "${name:").
3. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and body {"Message":"Profile not found"}.
4. Expected: HTTP 400 ValidationException with Message "One or more fields failed validation", Reason "FIELD_VALIDATION_FAILED" and a Fields entry naming content.resourceTags.<index>.member.value with Message "Value does not match the required format".
5. Repeat with a conforming resourceTags value to confirm the step otherwise succeeds, showing the 404 replaces field validation rather than reporting a genuinely absent profile.
