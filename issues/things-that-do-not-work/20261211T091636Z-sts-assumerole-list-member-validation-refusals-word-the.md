Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-policy-arn-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-policy-arn-length-bounds sts-assume-role-transitive-tag-key-length-bounds sts-assume-role-transitive-tag-key-pattern
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: c695ee8b0786e880cf9cab1444d24dbfb4190608

# sts AssumeRole list-member validation refusals word the message differently from AWS: indexed element path and a 256-byte-elided echo

> _Note: this issue was identified against the code base at commit `c695ee8b0786e880cf9cab1444d24dbfb4190608`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: AssumeRole refuses an out-of-bounds LIST member (PolicyArns[].arn, TransitiveTagKeys[]) with the right status and the right error code, but with a message whose text is not the sentence AWS states for that refusal class.

AWS: Smithy (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json): AssumeRole.PolicyArns -> policyDescriptorListType of PolicyDescriptorType, whose member `arn` targets arnType with @length min 20 / max 2048 and @pattern ^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$; AssumeRole.TransitiveTagKeys -> tagKeyListType @length 0..50 whose member targets tagKeyType with @length min 1 / max 128 and @pattern ^[\p{L}\p{Z}\p{N}_.:/=+\-@]+$. A request violating one of those member constraints is refused by the request boundary as a validation error: HTTP 400 with an awsQuery <ErrorResponse> whose <Code> is the service's validation code (the recorded and emulated codes AGREE here — only <Message> diverges). Recorded behavior for the message: the recorded response echoes the REJECTED VALUE IN FULL and renders it as the list's own element rendering rather than as one indexed scalar. The recorded expected <Message> for sts-assume-role-policy-arn-length-bounds#task#6 reads (replay capped the quote): 'PolicyDescriptorType(arn=arn:aws:iam::<account-id>:policy/<path>/<policy name padded past the 2048-character bound>...'. In that sentence the FIXED text is AWS's validation wording — "<N> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]" — and the VARIABLE parts are: the echoed value, taken verbatim and UNELIDED from the request (for a structure element, rendered as `PolicyDescriptorType(arn=<the arn sent>)`), the member name taken from the model (`policyArns`, `transitiveTagKeys`), and the bounds/pattern taken from the model (2048/20 for PolicyDescriptorType$arn, 128/1 for tagKeyType). No value, account id, policy name or key from any single recording is part of the requirement; the account '000000000000' and the 'sim2real/xxxxx...' padding in the recording are just one run filling that template.

Emulator: answers 400 with a matching <Code> and a DIFFERENT <Message>. The sentence comes from the generic constraint walk the request boundary runs (vendor/smithy-schema-server/src/constraints.rs), which spells it as "1 validation error detected: Value '<echoed>' at '<path>' failed to satisfy constraint: <one requirement clause>" (Violation::message + envelope). Two parts of that cannot reproduce AWS's sentence for a list member: (a) `path::element` contributes a `<1-based-index>.member` segment, so the clause names the ELEMENT (e.g. 'policyArns.1.member.arn', 'transitiveTagKeys.1.member') instead of naming the list member with a nested "Member must satisfy constraint: [...]" clause, and (b) `echoed()` caps the echoed value at MAX_ECHOED_VALUE = 256 bytes and appends "... [<len> bytes]", so a value that is over-long precisely BECAUSE it breaches a 2048- or 128-character bound can never be echoed in full. Hypothesis (the replay detail truncated the actual half of the comparison): the served message is the capped, element-pathed form those two helpers produce; the replay verdict itself only establishes that $.ErrorResponse.Error.Message differs while the status (400) and Code agree.

Why: a client or test that keys on AWS's validation sentence — matching the member path it names, or reading back the value that was refused so it can report or re-send it — mis-handles the emulator's refusal: it sees a member path AWS never emits for this class ('policyArns.1.member.arn' rather than 'policyArns'), a single clause where AWS lists the member's whole constraint set, and a value truncated to 256 bytes plus a byte-count marker that is not part of any AWS message. Error-message assertions and user-facing surfacing of "what exactly was rejected" both break, while the status/code path looks correct.

Fix: the AssumeRole request-boundary validation refusal wording for LIST members — this service's refusal seam (`override_refusal` in services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/service.rs, which is the documented place to reword a refusal the framework made before any handler ran), reading the violation facts the framework hands over. Note for the fixer that the echo cap and the path spelling are applied upstream in the shared walk (vendor/smithy-schema-server/src/constraints.rs: `echoed`/`MAX_ECHOED_VALUE`, `path::element`, `Violation::message`), so the value is already elided by the time the seam sees it; whichever of the two components is changed, the member-level path, the nested member-constraint clause and the unelided echo have to be restored together.

Traces: sts-assume-role-policy-arn-length-bounds#task#6 (representative, PolicyArns[].arn over @length max 2048), sts-assume-role-transitive-tag-key-length-bounds#task#2 and #task#3 (TransitiveTagKeys[] outside @length 1..128), sts-assume-role-transitive-tag-key-pattern#task#2 (TransitiveTagKeys[] violating tagKeyType @pattern).

## Evidence
Replay cluster (divergence_key service=sts|AssumeRole|status=400->400|keys=$.ErrorResponse.Error.Message), 4 affected steps, owned_by: [] (no open issue carries this replay key).

Expected (recorded AWS, 400): $.ErrorResponse.Error.Message = 'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxxxxxx...' — the rejected policyArns value rendered element-wise and echoed unelided (the recording's account id and x-padding are per-run values, not requirements).
Actual (emulator, 400): same HTTP status and same Error.Code, but a different Error.Message. Its text is produced by vendor/smithy-schema-server/src/constraints.rs: `envelope` -> "1 validation error detected: " + `Violation::message` -> "Value '<echoed>' at '<path>' failed to satisfy constraint: <requirement>", with `path::element` = "<1-based index>.member" (module docs: "list elements contribute a `<1-based-index>.member` segment") and `echoed()` = value truncated at MAX_ECHOED_VALUE = 256 with "... [<len> bytes]" appended (lines ~401-427, pinned by the test `a_huge_rejected_value_is_elided_in_the_message`).

So for every one of the four steps the request is refused with the correct class but a message that neither names the list member AWS names nor carries the value AWS echoes.

Model evidence: PolicyDescriptorType$arn -> arnType @length{20,2048} + @pattern; tagKeyListType member -> tagKeyType @length{1,128} + @pattern ^[\p{L}\p{Z}\p{N}_.:/=+\-@]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Fixture sts-assume-role-policy-arn-length-bounds, step task#6: AssumeRole with a valid RoleArn/RoleSessionName and one PolicyArns entry whose arn exceeds the 2048-character @length max. The emulator answers 400 with the right error code but $.ErrorResponse.Error.Message differs from the recorded message, which echoes the whole rejected value as `PolicyDescriptorType(arn=...)` at 'policyArns'.
3. Same for sts-assume-role-transitive-tag-key-length-bounds task#2 and task#3 (a TransitiveTagKeys entry outside @length 1..128) and sts-assume-role-transitive-tag-key-pattern task#2 (a TransitiveTagKeys entry breaking tagKeyType's @pattern): 400 with a message naming 'transitiveTagKeys.<n>.member' and/or a 256-byte-elided value instead of AWS's member-level sentence.
4. Compare the served <Message> byte-for-byte with the recorded one for each step.
