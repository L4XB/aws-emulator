Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.http-api-https-wildcard-origin-refuses-plain-http-origin apigatewayv2.http-api-options-without-request-method-gets-no-cors-grant apigatewayv2.http-api-preflight-header-outside-allow-headers-rejected apigatewayv2.http-api-preflight-lists-the-allowed-methods-in-sorted-order
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.http-api-https-wildcard-origin-refuses-plain-http-origin|_poll#10|AssertionError|raise AssertionError(f"{what} never arrived; the last answer was {last!r}")
Issue-Key: apigatewayv2.http-api-options-without-request-method-gets-no-cors-grant|_poll#14|AssertionError|raise AssertionError(f"{what} never arrived; the last answer was {last!r}")
Issue-Key: apigatewayv2.http-api-preflight-header-outside-allow-headers-rejected|run#15|AssertionError|assert cors == {}, f"a preflight asking for {asked!r} still received CORS headers {cors!r}"
Issue-Key: apigatewayv2.http-api-preflight-lists-the-allowed-methods-in-sorted-order|run#14|AssertionError|assert hdrs.get("access-control-allow-methods") == "DELETE,GET,POST,PUT", (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigatewayv2 HTTP API CORS preflight: wildcard origins never match, OPTIONS without a request method 404s, unlisted request headers are still granted, and Allow-Methods is unsorted (4 causes)

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Four net-new root causes in the HTTP API CORS preflight answer served by the apigatewayv2 execute-api front door. All four must be closed before this issue is submitted. Reference for all four: https://docs.aws.amazon.com/apigateway/latest/developerguide/http-api-cors.html

--- Cause 1 of 4: a wildcard entry in CorsConfiguration.AllowOrigins never matches an origin ---
AWS: Smithy: CreateApi.CorsConfiguration -> Cors (AllowOrigins/AllowMethods/AllowHeaders/MaxAge); the model does not state the matching rule, so recorded behavior only. Recorded behavior: with `AllowOrigins: ['https://*']` a preflight from ANY https origin is granted - answered 204 with `access-control-allow-origin` echoing the request's own Origin, `access-control-allow-methods` listing the configured methods, and `access-control-max-age` carrying the configured MaxAge. Only the scheme the wildcard does not cover (an `http://` origin, or the bare scheme `https://`) is answered 204 with no CORS headers at all. Adding `http://*` through UpdateApi then grants the http origin too.
Emulator: the https origin's preflight is answered `(204, {})` - status 204 with no `access-control-*` headers - so the wildcard entry matches nothing and no origin is ever granted.
Why: every browser request from an app behind a wildcard-origin HTTP API is blocked by the browser; the most common CORS configuration AWS supports produces no grant at all.
Fix: origin matching in the CORS preflight handler of the apigatewayv2 execute-api data plane - wildcard (`*`) expansion within an AllowOrigins entry.
Traces: apigatewayv2.http-api-https-wildcard-origin-refuses-plain-http-origin.

--- Cause 2 of 4: an OPTIONS request that is not a complete preflight is answered 404 instead of 204 ---
AWS: recorded behavior only. An OPTIONS request to a CORS-enabled HTTP API stage is a preflight only when it carries BOTH `Origin` and a non-empty `Access-Control-Request-Method`. With both it is granted (204 plus the CORS headers). Missing or empty either one, it is still answered HTTP 204, but with no `access-control-*` headers - the request is answered, just not granted. This holds for all three breaks: no Access-Control-Request-Method, an empty Access-Control-Request-Method, and no Origin.
Emulator: the OPTIONS request with `Origin` but no `Access-Control-Request-Method` is answered HTTP 404 with no CORS headers. The status is wrong (404 vs 204); it is answered as an unrouted request rather than as a non-preflight OPTIONS.
Why: a client or proxy that issues a plain OPTIONS (capability probe, health check, a browser preflight missing a header) gets a not-found instead of an empty success, so it concludes the route does not exist.
Fix: the OPTIONS/preflight branch of the apigatewayv2 execute-api data plane - an OPTIONS request to a CORS-enabled stage must be answered 204 even when it is not a complete preflight, instead of falling through to route-miss handling.
Traces: apigatewayv2.http-api-options-without-request-method-gets-no-cors-grant.

--- Cause 3 of 4: a preflight naming a header outside AllowHeaders is still granted ---
AWS: recorded behavior only. `Access-Control-Request-Headers` is checked against the configured `AllowHeaders`: a preflight naming only listed headers is granted 204 with `access-control-allow-origin`, `access-control-allow-methods` and `access-control-allow-headers`; header names compare case-insensitively. A preflight naming ANY header AllowHeaders does not list - alone or alongside a listed one - is answered 204 with NO CORS headers. Once UpdateApi widens AllowHeaders to include it, the same preflight is granted.
Emulator: a preflight whose `Access-Control-Request-Headers` names an unlisted header is still answered with a full grant - `{'access-control-allow-origin': 'https://app.example.com', 'access-control-allow-methods': 'POST', 'access-control-allow-headers': 'x-ledger-key'}` - instead of an empty CORS set. The requested headers are never compared against AllowHeaders.
Why: the browser sees a grant whose `access-control-allow-headers` does not cover the header it asked about, so client behaviour diverges from AWS; an AllowHeaders allow-list configured as a control has no effect in the emulator.
Fix: the Access-Control-Request-Headers check in the CORS preflight handler of the apigatewayv2 execute-api data plane (case-insensitive, all-requested-headers-must-be-listed).
Traces: apigatewayv2.http-api-preflight-header-outside-allow-headers-rejected.

--- Cause 4 of 4: Access-Control-Allow-Methods is emitted in the configured order, not sorted ---
AWS: recorded behavior only. The preflight's `access-control-allow-methods` lists the configured methods SORTED and comma-joined, whatever order `AllowMethods` was given in, while GetApi returns AllowMethods exactly as configured. For AllowMethods ['PUT','POST','GET','DELETE'] the header is `DELETE,GET,POST,PUT`.
Emulator: the header is `PUT,POST,GET,DELETE` - the configured order, unsorted.
Why: a client that compares the header against a canonical value, or caches/dedupes preflight answers by header content, sees a value AWS never emits for that configuration; the ordering is a stable property of the real service's answer.
Fix: the serialization of `access-control-allow-methods` in the CORS preflight handler of the apigatewayv2 execute-api data plane - sort before joining, and keep GetApi's stored order untouched.
Traces: apigatewayv2.http-api-preflight-lists-the-allowed-methods-in-sorted-order.

## Evidence
Cause 1 - API created with CorsConfiguration={'AllowOrigins': ['https://*'], 'AllowMethods': ['PUT'], 'MaxAge': -1}; a preflight from an https origin is expected to be (204, origin echoed, 'PUT', '-1'). Observed, polled to the deadline: "a CORS grant for an https origin never arrived; the last answer was (204, {})".

Cause 2 - API created with CorsConfiguration={'AllowOrigins': [<origin>], 'AllowMethods': ['DELETE']}; an OPTIONS carrying only Origin is expected to be answered 204 with no access-control-* headers. Observed: "a 204 answer with no Access-Control-Request-Method never arrived; the last answer was (404, {})".

Cause 3 - API created with AllowOrigins=[<origin>], AllowMethods=['POST'], AllowHeaders=['x-ledger-key']; a preflight asking for 'x-audit-trace' is expected to be answered 204 with cors == {}. Observed: "a preflight asking for 'x-audit-trace' still received CORS headers {'access-control-allow-origin': 'https://app.example.com', 'access-control-allow-methods': 'POST', 'access-control-allow-headers': 'x-ledger-key'}".

Cause 4 - "Access-Control-Allow-Methods must list the configured methods sorted, got 'PUT,POST,GET,DELETE' for AllowMethods ['PUT', 'POST', 'GET', 'DELETE']"; expected 'DELETE,GET,POST,PUT'.

## Steps to Reproduce
Common setup for each cause: CreateApi(ProtocolType='HTTP', CorsConfiguration=<as below>); CreateIntegration(IntegrationType='HTTP_PROXY', PayloadFormatVersion='1.0'); CreateRoute with a Target pointing at it; CreateStage(StageName='$default', AutoDeploy=True); then send OPTIONS to the stage URL.
1. Cause 1: CorsConfiguration={'AllowOrigins': ['https://*'], 'AllowMethods': ['PUT'], 'MaxAge': -1}; OPTIONS with Origin: https://<any-host> and Access-Control-Request-Method: PUT. Expect 204 + access-control-allow-origin echoing the Origin, allow-methods 'PUT', max-age '-1'; observe 204 with no CORS headers.
2. Cause 2: CorsConfiguration={'AllowOrigins': [<origin>], 'AllowMethods': ['DELETE']}; OPTIONS carrying only Origin (no Access-Control-Request-Method). Expect 204 with no CORS headers; observe 404. Repeat with an empty Access-Control-Request-Method and with no Origin.
3. Cause 3: CorsConfiguration={'AllowOrigins': [<origin>], 'AllowMethods': ['POST'], 'AllowHeaders': ['x-ledger-key']}; OPTIONS with Origin, Access-Control-Request-Method: POST and Access-Control-Request-Headers: x-audit-trace (then 'x-ledger-key,x-audit-trace'). Expect 204 with no CORS headers; observe a full grant.
4. Cause 4: CorsConfiguration with AllowMethods=['PUT','POST','GET','DELETE']; send a complete preflight and read access-control-allow-methods. Expect 'DELETE,GET,POST,PUT'; observe 'PUT,POST,GET,DELETE'.
