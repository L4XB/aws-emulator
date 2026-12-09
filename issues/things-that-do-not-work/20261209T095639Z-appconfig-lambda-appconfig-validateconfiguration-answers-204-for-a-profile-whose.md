Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__lambda.json-schema-validator-holding-a-function-arn-refuses-validation-rejected
Issue-Key: appconfig__lambda.json-schema-validator-holding-a-function-arn-refuses-validation-rejected|_refused#17|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {result!r}")
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# AppConfig ValidateConfiguration answers 204 for a profile whose JSON_SCHEMA validator content is not a JSON schema

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateConfiguration

## Description
Cause 1 of 1: a configuration profile carrying a JSON_SCHEMA validator whose Content is a Lambda function ARN is validated successfully instead of being refused.

AWS: a profile's Validators entry is either {Type: JSON_SCHEMA, Content: <a JSON Schema document>} or {Type: LAMBDA, Content: <function ARN>} (Smithy: appconfig Validator members Type (enum JSON_SCHEMA|LAMBDA) and Content; ValidateConfiguration errors BadRequestException httpError 400, ResourceNotFoundException 404, InternalServerException 500; ValidateConfiguration returns 204 No Content on success). A function ARN placed in a JSON_SCHEMA validator is not a schema, so the validation cannot run and AppConfig refuses the call with BadRequestException (400) rather than reporting the configuration valid.
Emulator: ValidateConfiguration answers HTTP 204 - the configuration version is reported valid, the bad validator never consulted.
Why: a misconfigured validator looks healthy; a configuration that AWS would block from deployment is reported as validated, so a bad configuration reaches a deployment.
Fix: the appconfig validator handling in ValidateConfiguration (and the same check where the profile is created/updated): a JSON_SCHEMA validator's Content must parse as a JSON Schema before it is applied.
Traces: the failing check below.

## Evidence
Check appconfig__lambda.json-schema-validator-holding-a-function-arn-refuses-validation-rejected:

AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 204, ...}}

Expected: a 400 BadRequestException. 204 is AppConfig's success code for ValidateConfiguration, so the emulator reported the configuration valid.

## Steps to Reproduce
1. CreateApplication and CreateConfigurationProfile with Validators [{Type: 'JSON_SCHEMA', Content: 'arn:aws:lambda:<region>:<account>:function:<name>'}].
2. CreateHostedConfigurationVersion with any content.
3. Call ValidateConfiguration for that profile/version.
4. Observe 204; AWS refuses with BadRequestException (400).
