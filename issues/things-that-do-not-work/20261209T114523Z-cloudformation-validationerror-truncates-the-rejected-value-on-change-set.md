Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-delete-change-set-name-length-limit
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-delete-change-set-name-length-limit change-set-delete-arn-form-name-over-length cfn-describe-change-set-hooks-member-length-bounds change-set-describe-name-and-token-length-edges change-set-template-url-and-role-arn-length-edges change-set-type-and-on-stack-failure-enum-edges cloudformation-get-template-summary-url-length-and-call-as-edges cloudformation-rollback-stack-role-and-token-length-edges cloudformation-stack-policy-body-length-edge cloudformation-update-stack-template-url-and-policy-length-edges
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DeleteChangeSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DescribeChangeSetHooks|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DescribeChangeSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|CreateChangeSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|GetTemplateSummary|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|RollbackStack|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|SetStackPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|UpdateStack|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# ValidationError truncates the rejected value on change-set and stack write paths (8 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
This bundle carries EIGHT causes, all the same defect in one place: the shared Query-protocol constraint validator abbreviates the rejected value when it builds the ValidationError message, instead of quoting it in full as AWS does. All eight must be closed before submitting.

Shared fault
AWS: for a member that violates a modeled @length constraint, the Query/XML error body is 400 ValidationError (Error.Type 'Sender', Error.Code 'ValidationError') with the message template '<N> validation error(s) detected: Value '<the complete submitted value>' at '<lowerCamel member name>' failed to satisfy constraint: Member must have length less than or equal to <max>'. The fixed text is 'validation error detected: Value', 'at', 'failed to satisfy constraint: Member must have length less than or equal to'; the variable parts are the whole submitted value, the member name and the modeled bound. AWS never elides the value, however long it is — the recorded responses quote the entire 1025/1601/2049-character value verbatim.
Emulator: the same message, but the value is rendered as the first ~250 characters followed by '... [<byte count> bytes]' (e.g. "Value 'Pgggg...gggg... [1025 bytes]' at 'nextToken' failed to satisfy constraint: ..."), so the quoted value is not the submitted one and carries an emulator-authored '[N bytes]' suffix AWS never emits.
Why: a client that parses or logs the refusal message to find which value it sent was rejected (or echoes it back to a user) gets a mutilated value and a bracketed byte count that is not part of any AWS message, so value-level diffing and message assertions fail even though the status and code are right.
Fix: the service's shared input-constraint validator / ValidationError message builder — the value-rendering helper must emit the whole value, not a truncated preview.

Cause 1 of 8: DeleteChangeSet.ChangeSetName (Smithy: ChangeSetNameOrId @length max 1600). Expected message quotes the full 1601-character 'Csxxx…b88d9b98' value; emulator quotes a truncated prefix. Fixture cfn-delete-change-set-name-length-limit, step task#3 (same cluster: change-set-delete-arn-form-name-over-length#task#3).

Cause 2 of 8: DescribeChangeSetHooks.ChangeSetName (same shape and bound). Expected the full 'Hkkkk…' value; emulator truncates. Fixture cfn-describe-change-set-hooks-member-length-bounds, step task#4 (cluster also covers task#6 and task#7).

Cause 3 of 8: DescribeChangeSet.ChangeSetName (same shape and bound). Expected the full 'Absentqqq…a36fd057' value; emulator truncates. Fixture change-set-describe-name-and-token-length-edges, step task#3.

Cause 4 of 8: CreateChangeSet.TemplateURL. Expected the full 'https://example.com/tttt…' URL in the message; emulator truncates. Fixture change-set-template-url-and-role-arn-length-edges, step task#1 (cluster also covers task#3 and change-set-type-and-on-stack-failure-enum-edges task#1-#3).

Cause 5 of 8: GetTemplateSummary.TemplateURL. Expected the full 'https://templates.example.com/tttt…' URL; emulator truncates. Fixture cloudformation-get-template-summary-url-length-and-call-as-edges, step task#1.

Cause 6 of 8: RollbackStack.RoleARN (Smithy: RoleARN @length 20..2048). Expected the full 'arn:aws:iam::<account>:role/rrrr…' value; emulator truncates. Fixture cloudformation-rollback-stack-role-and-token-length-edges, step task#1 (cluster also covers task#2 and task#4).

Cause 7 of 8: SetStackPolicy.StackPolicyBody. Expected the full policy document quoted in the message; emulator truncates. Fixture cloudformation-stack-policy-body-length-edge, step task#3.

Cause 8 of 8: UpdateStack.TemplateURL / StackPolicyBody. Expected the full 'https://s3.amazonaws.com/<bucket>/template.json?pad=uuuu…' value; emulator truncates. Fixture cloudformation-update-stack-template-url-and-policy-length-edges, step task#1 (cluster also covers task#2 and task#3).

Traces: see the fixture/step pairs named per cause above; all eight are 400->400 mismatches on $.ErrorResponse.Error.Message only.

## Evidence
Representative (Cause 1, fixture cfn-delete-change-set-name-length-limit#task#3, expected 400 / actual 400):
expected $.ErrorResponse.Error.Message = "1 validation error detected: Value 'Csxxxxxxxx…(full 1601 chars)…b88d9b98' at 'changeSetName' failed to satisfy constraint: Member must have length less than or equal to 1600"
actual   $.ErrorResponse.Error.Message = "1 validation error detected: Value 'Csxxxxxxxx…(prefix only)' at 'changeSetName' failed to satisfy constraint: Member must have length less than or equal to 1600"

The truncation marker is explicit in the sibling clusters, e.g. cloudformation-describe-type-arn-length-and-type-enum-edges#task#1 actual: "Value 'arn:aws:cloudformation:nowhere::type/resource/Exampleco-Edge-wwww…ww... [1025 bytes]' at 'arn' failed to satisfy constraint: Member must have length less than or equal to 1024" versus the recorded AWS message which quotes all 1025 characters and has no '[N bytes]' suffix.

Status (400) and Error.Code (ValidationError) match in all eight clusters; only the message's quoted value diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture cfn-delete-change-set-name-length-limit step task#3: DeleteChangeSet with a ChangeSetName of 1601 characters.
3. Compare $.ErrorResponse.Error.Message against the recorded response: the recorded message quotes the entire 1601-character value; the emulator quotes a ~250-character prefix plus '... [1601 bytes]'.
4. Repeat for the other seven fixture/step pairs listed in trace_ids (DescribeChangeSetHooks, DescribeChangeSet, CreateChangeSet, GetTemplateSummary, RollbackStack, SetStackPolicy, UpdateStack).
