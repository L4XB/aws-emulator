Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-describe-type-arn-length-and-type-enum-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-describe-type-arn-length-and-type-enum-edges list-type-versions-name-and-arn-length-edge set-type-configuration-length-edge set-type-default-version-arn-length-edge cloudformation-stack-refactor-description-length-edge
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeType|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListTypeVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|SetTypeConfiguration|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|SetTypeDefaultVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|CreateStackRefactor|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# ValidationError truncates the rejected value on type-registry and refactor paths (5 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
This bundle carries FIVE causes. They are the registry/refactor half of the same message-rendering defect: the ValidationError message abbreviates the rejected value instead of quoting it in full. All five must be closed before submitting. (The change-set/stack half is filed separately as 'ValidationError truncates the rejected value on change-set and stack write paths'.)

Shared fault
AWS: a modeled @length violation is answered 400 with Error.Type 'Sender', Error.Code 'ValidationError' and the message '1 validation error detected: Value '<the complete submitted value>' at '<member name>' failed to satisfy constraint: Member must have length less than or equal to <max>'. Fixed text: 'validation error detected: Value', 'at', 'failed to satisfy constraint: Member must have length less than or equal to'. Variable parts: the entire submitted value, the member name, the modeled bound. The recorded responses quote all 1025 / 1601 characters.
Emulator: renders the value as a ~250-character prefix plus the emulator-authored suffix '... [<N> bytes]'.
Why: clients that surface or diff the rejected value from the refusal see a mutilated value and a bracketed byte count that no AWS message contains.
Fix: the shared input-constraint validator / ValidationError message builder (the value-rendering helper), the same component as the change-set/stack bundle.

Cause 1 of 5: DescribeType.Arn (Smithy: DescribeType input Arn -> TypeArn @length 0..1024). Emulator message: "Value 'arn:aws:cloudformation:nowhere::type/resource/Exampleco-Edge-wwww... [1025 bytes]' at 'arn' failed to satisfy constraint: Member must have length less than or equal to 1024"; recorded message quotes the whole 1025-character ARN. Fixture cloudformation-describe-type-arn-length-and-type-enum-edges, step task#1 (cluster also covers task#4).

Cause 2 of 5: ListTypeVersions.Arn (same shape and bound). Emulator truncates the 'arn:aws:cloudformation:us-west-2:<account>:type/module/Unregistered-Edge-Neighbour-xxx…' value with '... [1025 bytes]'. Fixture list-type-versions-name-and-arn-length-edge, step task#1 (cluster also covers task#3).

Cause 3 of 5: SetTypeConfiguration.Configuration. Expected the full '{"Padding":"pppp…"}' document quoted; emulator truncates. Fixture set-type-configuration-length-edge, step task#1.

Cause 4 of 5: SetTypeDefaultVersion.Arn (Smithy: PrivateTypeArn @length 0..1024). Emulator truncates the 'arn:aws:cloudformation:us-west-2:<account>:type/module/Sim2Real…MODULE/00000001' value with '... [1025 bytes]'. Fixture set-type-default-version-arn-length-edge, step task#1.

Cause 5 of 5: CreateStackRefactor.Description (@length max 1024). Emulator message: "Value 'Rename one parameter resource inside its stack. …... [1025 bytes]' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024"; recorded message quotes the whole 1025-character description. Fixture cloudformation-stack-refactor-description-length-edge, step task#3.

Traces: the five fixture/step pairs above; every one is a 400->400 mismatch confined to $.ErrorResponse.Error.Message.

## Evidence
Representative (Cause 1, fixture cloudformation-describe-type-arn-length-and-type-enum-edges#task#1, expected 400 / actual 400):
expected: "1 validation error detected: Value 'arn:aws:cloudformation:nowhere::type/resource/Exampleco-Edge-wwww…(all 1025 chars)…wwww' at 'arn' failed to satisfy constraint: Member must have length less than or equal to 1024"
actual:   "1 validation error detected: Value 'arn:aws:cloudformation:nowhere::type/resource/Exampleco-Edge-wwww…ww... [1025 bytes]' at 'arn' failed to satisfy constraint: Member must have length less than or equal to 1024"

Cause 5 (cloudformation-stack-refactor-description-length-edge#task#3):
expected: "1 validation error detected: Value 'Rename one parameter resource inside its stack. …(all 1025 chars)…Rename one paramx' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024"
actual:   "...Value 'Rename one parameter resource inside its stack. …... [1025 bytes]' at 'description' ..."

Status and Error.Code match; only the quoted value diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture cloudformation-describe-type-arn-length-and-type-enum-edges step task#1: DescribeType with a 1025-character Arn.
3. Inspect $.ErrorResponse.Error.Message — the emulator emits '... [1025 bytes]' in place of the value's tail; the recorded AWS message quotes the full value.
4. Repeat for list-type-versions-name-and-arn-length-edge#task#1, set-type-configuration-length-edge#task#1, set-type-default-version-arn-length-edge#task#1 and cloudformation-stack-refactor-description-length-edge#task#3.
