Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#28|AssertionError|assert answers == want_answers, f"the stage answered {answers!r}"
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# API Gateway gateway-response refusals carry the wrong body and no error type: AuthorizerConfigurationException answers {"message":null} and a malformed integration omits x-amzn-ErrorType

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the gateway responses a REST stage serves for its own refusals do not match AWS's body/header pairs.

AWS: each gateway-response type has a fixed body and an x-amzn-ErrorType header. A request with no authentication token gets 403 {"message":"Missing Authentication Token"} with x-amzn-ErrorType: MissingAuthenticationTokenException. An authorizer the stage cannot use gets 500 with body {"message": "Internal server error"} and x-amzn-ErrorType: AuthorizerConfigurationException - the message text is the fixed 'Internal server error', never a null. A malformed integration response gets 502 {"message": "Internal server error"} with x-amzn-ErrorType: InternalServerErrorException. Only the names/ids in the access log vary per run; the bodies and error types are fixed.
Emulator: the authorizer-configuration cell answers 500 with body {"message":null} (a JSON null where the fixed text belongs), and the malformed-integration cell answers 502 with NO x-amzn-ErrorType header at all.
Why: a client that classifies failures by x-amzn-ErrorType sees nothing for a 502, and {"message":null} breaks consumers that read the message string; both also make the access log's error context useless for diagnosis.
Fix: the gateway-response serializer for the REST stage (body templates and the x-amzn-ErrorType header) and the access-log error-context fields that follow from it.
Traces: the failing check below.

## Evidence
Check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals:

AssertionError: the stage answered {'open': (200, None, '{"served": true}'), 'missing': (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), 'throttled': (200, None, '{"served": true}'), 'authorizer': (500, 'AuthorizerConfigurationException', '{"message":null}'), 'malformed': (502, None, '{"message": "Internal server error"}')}

Diverging tuples (status, x-amzn-ErrorType, body):
- authorizer: body must be {"message": "Internal server error"}, not {"message":null}.
- malformed: x-amzn-ErrorType must be InternalServerErrorException, not absent.

## Steps to Reproduce
1. Create a REST API with access logging to a log group, a method behind a Lambda authorizer that the stage cannot invoke, and a method whose integration returns a malformed proxy envelope.
2. Call: a valid method; a path with no authentication token; the broken-authorizer method; the malformed-integration method.
3. Compare each (status, x-amzn-ErrorType, body) triple with AWS's fixed gateway-response bodies.
