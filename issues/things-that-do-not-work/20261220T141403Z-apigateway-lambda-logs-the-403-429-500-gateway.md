Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals
Issue-Key: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals|run#28|AssertionError|assert answers == want_answers, f"the stage answered {answers!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__lambda__logs: the 403/429/500 gateway-response bodies are served with a trailing newline AWS does not send, while the 502 DEFAULT_5XX body on the same stage is not — so access-log responseLength is also one byte off

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates the default MISSING_AUTHENTICATION_TOKEN (403), THROTTLED (429) and AUTHORIZER_CONFIGURATION_ERROR (500) gateway-response bodies with a single LF that AWS does not send, while the DEFAULT_5XX (502) body served by the same stage carries no LF. The check is listed under the apigateway__lambda__logs heading and is not marked ALREADY FILED or OWNED in the replay report. It is the same serializer defect reported for the apigateway heading in the sibling issue filed in this same pass; it is filed separately because it belongs to a different service heading and takes its own verdict. This check is the clearest evidence of the defect because it probes five refusal classes on ONE stage in one run and shows the inconsistency inside the emulator itself.

AWS: recorded behavior only for the body bytes (the Smithy model defines the surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include MISSING_AUTHENTICATION_TOKEN, THROTTLED, AUTHORIZER_CONFIGURATION_ERROR and DEFAULT_5XX; statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recording shows all five answers from one stage, each a bare JSON object with NO terminating newline: 200 '{"served": true}'; 403 MissingAuthenticationTokenException '{"message":"Missing Authentication Token"}'; 429 TooManyRequestsException '{"message":"Too Many Requests"}'; 500 AuthorizerConfigurationException '{"message":null}'; 502 InternalServerErrorException '{"message": "Internal server error"}' (the space after the colon is part of AWS's fixed text for that one). Every one of these objects is entirely FIXED text — no part is taken from the request or from state — so the only request-derived facts are the status and the x-amzn-ErrorType header. The recording further pins that the access log's $context.responseLength equals the body's byte count.

Emulator: the 403, 429 and 500 bodies each carry one appended 0x0A; the 502 body does not. Replay output, verbatim: the stage answered {'open': (200, None, '{"served": true}'), 'missing': (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n'), 'throttled': (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}\n'), 'authorizer': (500, 'AuthorizerConfigurationException', '{"message":null}\n'), 'malformed': (502, 'InternalServerErrorException', '{"message": "Internal server error"}')}. All five statuses and all five error types are correct; three of the five bodies are one byte long.

Why: a client comparing the refusal body byte-for-byte, hashing it, or reading Content-Length sees one byte more than AWS sends on three of the five refusal classes, and the access log is wrong with it — the check goes on to assert that each line's responseLength equals its body size, so an operator reading $context.responseLength out of an access log gets 43/31/17 where AWS logs 42/30/16. Because the 502 leg is right and the others are wrong, the emulator is also internally inconsistent: a caller cannot derive one rule for refusal-body framing from it. The error-context fields this check exists to pin ($context.error.responseType, $context.error.message, $context.authorizer.error, integrationLatency) are never compared, because the body assertion fails first.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders a default (non-customised) GatewayResponseType body must emit the JSON object with NO terminating LF on every response type, matching the DEFAULT_5XX path that already does so, and the responseLength / Content-Length written to the access log must equal that byte count.

Traces: apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals.

## Evidence
check apigateway__lambda__logs.access-log-error-context-fields-on-gateway-refusals:
  AssertionError: the stage answered {'open': (200, None, '{"served": true}'), 'missing': (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n'), 'throttled': (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}\n'), 'authorizer': (500, 'AuthorizerConfigurationException', '{"message":null}\n'), 'malformed': (502, 'InternalServerErrorException', '{"message": "Internal server error"}')}

  Expected (real AWS), the check's want_answers:
    open:      (200, None, '{"served": true}')
    missing:   (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}')
    throttled: (429, 'TooManyRequestsException', '{"message":"Too Many Requests"}')
    authorizer:(500, 'AuthorizerConfigurationException', '{"message":null}')
    malformed: (502, 'InternalServerErrorException', '{"message": "Internal server error"}')
  Actual (emulator): identical except that 'missing', 'throttled' and 'authorizer' each have one 0x0A appended. 'open' and 'malformed' match exactly.
  Difference: three trailing LFs. Every status and every x-amzn-ErrorType is correct.

Fixed text vs variable parts: each of these bodies is fixed text in full for its refusal class ('{"message":"Missing Authentication Token"}', '{"message":"Too Many Requests"}', '{"message":null}', '{"message": "Internal server error"}' — the last one with a space after the colon); none contains a value from the request or from emulator state. The access log's responseLength is the only request-derived number, and it must equal the body's byte count.

Downstream assertions not reached: the check then compares each access-log line's responseLength with the body size, and its $context.error.responseType / $context.error.message / $context.authorizer.error / integrationLatency fields.

## Steps to Reproduce
1. CreateRestApi (REGIONAL); create a log group and set the stage's accessLogSettings.format to a JSON template containing $context.requestId, $context.resourcePath, $context.status, $context.error.responseType, $context.error.message, $context.authorizer.error and $context.responseLength.
2. On the same API, set up five probes: an open MOCK method that serves 200 '{"served": true}'; a path that matches no method (403); a method throttled to rateLimit/burstLimit 0 via methodSettings (429); a CUSTOM method whose Lambda authorizer raises (500); and an AWS_PROXY method whose Lambda returns a malformed proxy response (502).
3. CreateDeployment, then call all five.
   AWS answers, in order: 200 '{"served": true}'; 403 '{"message":"Missing Authentication Token"}'; 429 '{"message":"Too Many Requests"}'; 500 '{"message":null}'; 502 '{"message": "Internal server error"}' — none terminated by a newline.
   The emulator appends one LF to the 403, 429 and 500 bodies and none to the 200 and 502 bodies.
4. Read the access-log lines: each line's responseLength must equal its body's byte count (AWS: 42, 30, 16 for the three refusals; emulator: one more each).
