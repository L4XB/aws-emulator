Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__lambda.lambda-data-source-before-its-function-exists-rejected-then-resolves
Issue-Key: appsync__lambda.lambda-data-source-before-its-function-exists-rejected-then-resolves|run#15|AssertionError|assert [(e.get("errorType"), e.get("path")) for e in errs] == [
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# AppSync GraphQL errors from a Lambda data source omit errorType

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataSource

## Description
Cause 1 of 1: the GraphQL error AppSync returns when a Lambda data source's function does not exist carries no errorType member.

AWS: a field resolved by an AWS_LAMBDA data source whose function does not exist resolves to null and the response's errors[] entry carries message ('Function not found: <function ARN>:$LATEST'), path, locations AND errorType - AppSync's machine-readable classification of the failure (the Lambda-invocation family, e.g. 'Lambda:AWSLambdaException'/'Lambda:IllegalArgument' as seen on the sibling permission refusals). The message's fixed text is 'Function not found: ' followed by the function ARN from the data source's configuration.
Emulator: the errors[] entry has only message, path and locations - errorType is absent (reads as null).
Why: a GraphQL client cannot classify the failure; code that switches on errors[].errorType (the documented way to tell an authorization failure from a missing function from a mapping-template error) sees nothing and must fall back to string-matching the message.
Fix: the appsync resolver error serializer - populate errorType for data-source invocation failures alongside message/path/locations.
Traces: the failing check below. The neighbouring Lambda-data-source causes are already filed as 20261127T155934Z-appsync-lambda-8-net-new-causes-event-invocations.md; this errorType omission is not covered by it.

## Evidence
Check appsync__lambda.lambda-data-source-before-its-function-exists-rejected-then-resolves:

AssertionError: errors before the function existed: [{'path': ['shout'], 'message': 'Function not found: arn:aws:lambda:us-west-2:<account>:function:<fn>:$LATEST', 'locations': [{'line': 1, 'column': 22, 'sourceName': None}]}]

The assertion compares (errorType, path) pairs; errorType is missing from the emulator's error entry. The function ARN and the source location are per-run values; the requirement is that errorType is present and names the Lambda invocation failure.

## Steps to Reproduce
1. CreateGraphqlApi and CreateDataSource of type AWS_LAMBDA whose LambdaConfig names a function ARN that does not exist yet; attach a resolver for a field.
2. Run a query for that field and read response.errors[0].
3. Observe no errorType member; AWS returns one alongside message/path/locations.
4. Create the function and re-run: the field resolves.
