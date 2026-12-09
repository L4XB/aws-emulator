Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain
Issue-Key: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone|_open_patiently#6|Timeout|time.sleep(backoff)
Issue-Key: acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain|_open_patiently#6|Timeout|time.sleep(backoff)
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# WebSocket API reached through an ACM/Route53 custom domain never answers: both custom-domain WebSocket scenarios hang for the whole budget

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostToConnection

## Description
Cause 1 of 1: a WebSocket API published behind an ACM-certified Route53 custom domain never serves its management-API traffic, so the scenario cannot complete.

AWS: a WebSocket API with a regional custom domain name (ACM certificate + Route53 alias + ApiMapping) accepts the $connect handshake on that domain and @connections calls against it. ApiGatewayManagementApi PostToConnection to a live connection answers 200 and to a connection closed by the peer answers 410 GoneException (Smithy: apigatewaymanagementapi PostToConnection errors GoneException httpError 410, LimitExceededException 429, PayloadTooLargeException 413, ForbiddenException 403). The recorded runs reach that point.
Emulator: neither scenario produces any response at all - the replay reports only 'Error: Check timed out after 60.0s' for both checks, i.e. the custom-domain WebSocket front door accepts nothing within 60s (no handshake, no @connections answer, no error).
Why: a client that builds a WebSocket estate on a custom domain hangs instead of getting an answer; no status, no error code, nothing to retry on. Every broadcast/disconnect flow built on @connections is unusable through a custom domain.
Fix: the WebSocket front door's custom-domain listener and its binding to the API's $connect/$disconnect routes, plus the ApiGatewayManagementApi PostToConnection handler that must resolve a connection reached through that domain. Because no response was produced, a fixer should first confirm the custom-domain listener is reachable at all.
Traces: the two failing checks named below; both end in the 60s budget with no emulator response.

## Evidence
Both failing checks report exactly: Error: Check timed out after 60.0s

- acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-closed-connection-rejected-gone - expected a 410 GoneException from PostToConnection for a connection the peer closed; got no response inside 60s.
- acm__apigatewaymanagementapi__apigatewayv2__lambda__route53.websocket-post-to-connection-via-custom-domain - expected the 200 PostToConnection round trip through the custom domain; got no response inside 60s.

## Steps to Reproduce
1. Request/issue an ACM certificate for a test domain and create an apigatewayv2 WebSocket API with $connect/$disconnect/$default routes backed by a Lambda integration.
2. CreateDomainName (REGIONAL) with that certificate, CreateApiMapping to the WebSocket API's stage, and point a Route53 record at the domain.
3. Open a WebSocket handshake against the custom domain, then call ApiGatewayManagementApi PostToConnection with the returned connectionId.
4. Observe no answer at all (the handshake and/or the @connections call never complete); AWS answers 200, and 410 GoneException once the peer has closed.
