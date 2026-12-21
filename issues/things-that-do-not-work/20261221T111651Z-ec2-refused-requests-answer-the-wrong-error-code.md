Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-image-name-description-and-enum-edges
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-image-name-description-and-enum-edges ec2-page-describe-instances-tag-filtered-two-pages ec2-dvpc-traj-text-output-none-fed-back-as-id
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateImage|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstances|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVpcs|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261207T145149Z-ec2-describeinstances-refusals-carry-the-wrong-error-code.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e

# ec2 refused requests answer the wrong error code and message text

> _Note: this issue was identified against the code base at commit `e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImage

## Description
Four net-new divergences (all reported with owned_by=[] and no stub) where the emulator refuses the request with the right HTTP status but the wrong error code, the wrong fixed message text, or a message whose variable part is not taken from the request. For the ec2Query protocol the error code and message live in $.Response.Errors.Error.Code/.Message and are part of the wire contract.

Cause 1 of 4: CreateImage name-validation message uses 'digits' where AWS says 'numbers'.
AWS: Smithy CreateImage.Name targets ImageNameRequest with @length min 3 max 128; a name outside the accepted character set or length is refused 400 InvalidParameterValue with the fixed text "AMI names must be between 3 and 128 characters long, and may contain letters, numbers, '(', ')', '.', '-', '/' and '_'". The whole message is fixed text — it has no variable parts — and the bounds 3/128 are the modeled @length.
Emulator: same status and code, but the fixed text reads "...may contain letters, digits, '(', ')', '.', '-', '/' and '_'" — 'digits' substituted for 'numbers'.
Why: clients and test suites that match AWS's message text (or surface it to a user) see a message AWS never emits; any assertion on the documented wording fails.
Fix: the CreateImage input validation message constant (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_image.rs validation).
Traces: ec2-create-image-name-description-and-enum-edges#task#5 (representative; also task#8).

Cause 2 of 4: CreateImage over-long Description is refused as ValidationError in generic constraint prose instead of InvalidParameterValue.
AWS: Smithy CreateImage.Description targets ImageDescriptionRequest with @length min 0 max 255. EC2 refuses an over-long description 400 with Code 'InvalidParameterValue' and message of the form "Value (<the submitted description>) for parameter Description is invalid. Length exceeds maximum of 255." — fixed text "Value (", ") for parameter Description is invalid. Length exceeds maximum of " and "."; the variable parts are the submitted value (echoed from the request) and the limit 255 (the modeled @length max). The parameter is named in the API's own casing (Description).
Emulator: 400 with Code 'ValidationError' and the generic AWS-SDK-style message "1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 255".
Why: EC2 clients branch on the error code; 'ValidationError' is not a code EC2 returns for a parameter-constraint refusal, so retry/branching logic keyed on InvalidParameterValue takes the wrong path and the operator-facing text names a lowercase wire member instead of the API parameter.
Fix: the CreateImage validation path — length constraints must raise the service's InvalidParameterValue error with EC2's message template, not the generic constraint reporter. (The open issue 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md describes the same class for CreateFleet enum refusals; it does not carry this CreateImage replay key, which is why this is filed.)
Traces: ec2-create-image-name-description-and-enum-edges#task#6 (also task#7, task#9).

Cause 3 of 4: DescribeInstances rejects a malformed NextToken with InvalidPaginationToken instead of InvalidParameterValue 'Not base64 encoded.'.
AWS: a NextToken that is not valid base64 is refused 400 with Code 'InvalidParameterValue' and the fixed message "Not base64 encoded." (no variable parts). Recorded behavior only — the ec2Query model declares no errors on DescribeInstances, so the recording is the contract.
Emulator: 400 with Code 'InvalidPaginationToken' and message "The passed pagination token is invalid".
Why: a paginating client that distinguishes a corrupt token (client bug, do not retry) from an expired one keys on the code and message; it sees a code AWS does not emit here.
Fix: NextToken decoding in the DescribeInstances handler/pagination helper — a base64 decode failure must surface as InvalidParameterValue with AWS's text.
Traces: ec2-page-describe-instances-tag-filtered-two-pages#task#16.

Cause 4 of 4: DescribeVpcs not-found message does not echo the vpc id from the request.
AWS: an unknown VPC id is refused 400 with the message "The vpc ID '<id>' does not exist", where the fixed text is "The vpc ID '" ... "' does not exist" and the single variable part is the vpc id exactly as supplied in the request (byte-for-byte, including unusual values such as the literal string 'none'). Recorded behavior only for the message text.
Emulator: emits "The vpc ID 'None' does not exist" — the request value is not echoed; a null/absent-value rendering ('None') is interpolated instead, so the id in the message is not the one the client sent.
Why: a client that parses the offending id out of the message (or just shows it) is told about a resource it never named; any flow that feeds a prior command's text output back as an id gets an unrecognisable diagnostic.
Fix: the DescribeVpcs id-resolution error path — interpolate the request's vpc id value into the message instead of the lookup result's empty/None rendering.
Traces: ec2-dvpc-traj-text-output-none-fed-back-as-id#task#1.

## Evidence
Cause 1 — ec2-create-image-name-description-and-enum-edges#task#5 (status 400 both sides): `$.Response.Errors.Error.Message: value_mismatch (expected "AMI names must be between 3 and 128 characters long, and may contain letters, numbers, '(', ')', '.', '-', '/' and '_'", got "...may contain letters, digits, '(', ')', '.', '-', '/' and '_'")`.
Cause 2 — ec2-create-image-name-description-and-enum-edges#task#6 (400 both sides): `$.Response.Errors.Error.Code: expected 'InvalidParameterValue', got 'ValidationError'`; `$.Response.Errors.Error.Message: expected 'Value (<description>) for parameter Description is invalid. Length exceeds maximum of 255.', got "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 255"`. Smithy: CreateImage.Description @length max 255.
Cause 3 — ec2-page-describe-instances-tag-filtered-two-pages#task#16 (400 both sides): `Code: expected 'InvalidParameterValue', got 'InvalidPaginationToken'`; `Message: expected 'Not base64 encoded.', got 'The passed pagination token is invalid'`.
Cause 4 — ec2-dvpc-traj-text-output-none-fed-back-as-id#task#1 (400 both sides): `Message: expected "The vpc ID 'none' does not exist", got "The vpc ID 'None' does not exist"`.
All four clusters were returned with owned_by=[] and stub_path="".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay ec2-create-image-name-description-and-enum-edges step task#5 (CreateImage with a name outside the accepted character set) — compare Error.Message word-for-word.
3. Replay the same fixture step task#6 (CreateImage with a 256-character Description) — compare Error.Code and Error.Message.
4. Replay ec2-page-describe-instances-tag-filtered-two-pages step task#16 (DescribeInstances with a non-base64 NextToken) — compare Error.Code and Error.Message.
5. Replay ec2-dvpc-traj-text-output-none-fed-back-as-id step task#1 (DescribeVpcs with vpc id 'none') — check the message echoes the submitted id.
6. All four steps must pass before the issue is closed.
