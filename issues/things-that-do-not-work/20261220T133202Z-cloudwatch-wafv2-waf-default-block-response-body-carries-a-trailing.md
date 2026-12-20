Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule
Issue-Key: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule|run#15|AssertionError|assert body == _BLOCK_BODY, f"the blocked /deny request answered body {body!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: a188c5c6c053b55c08305e62a47c5cb922a61342

# WAF default Block response body carries a trailing newline on the metric-attribution block path: '{"message":"Forbidden"}\n' instead of '{"message":"Forbidden"}'

> _Note: this issue was identified against the code base at commit `a188c5c6c053b55c08305e62a47c5cb922a61342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BlockAction

## Description
Cause 1 of 1: on a request blocked by a named rule of a WebACL (the path whose CloudWatch metrics are attributed to the rule rather than the ACL), the WAF data plane appends a trailing newline (0x0A) to the body of WAF's own default Block response.

AWS: a rule action of BlockAction with no CustomResponse makes WAF serve its own default blocked response. Smithy: BlockAction.CustomResponse is the OPTIONAL member that "Defines a custom response for the web request" (com.amazonaws.wafv2#BlockAction); CustomResponse.ResponseCode is @required with @range min 200 max 599, so with CustomResponse absent nothing selects a status or body and WAF's documented default applies. That default (recorded behavior only — the body is a data-plane constant the Smithy model does not model) is HTTP 403 with the body exactly the 23 bytes `{"message":"Forbidden"}`: all fixed text, with no variable part taken from the request, the rule's Name or MetricName, the web ACL or the emulator's state, and NO trailing newline.

Emulator: the /deny request is blocked and answered 403, but the served body is `{"message":"Forbidden"}\n` — the same fixed text plus one 0x0A byte. The check asserted `body == _BLOCK_BODY` (that constant being `{"message":"Forbidden"}`) and reported the blocked /deny request answered body `'{"message":"Forbidden"}\n'`. The divergence is in the body constant itself, not in any value the rule or metric names contribute.

Why: a client distinguishing a WAF block from an origin 403 matches this exact body, and metric-attribution tooling that correlates a blocked response with the rule that produced it keys off it. Byte-exact comparison, Content-Length checks and strict equality over the raw payload all fail against the emulator, so code that correctly recognises a WAF block in AWS does not here, and Content-Length is one byte larger than AWS's on every blocked request.

Fix: the wafv2 data-plane Block-action response serializer — the branch rendering the default blocked response when BlockAction carries no CustomResponse should emit the body constant with no trailing newline. CustomResponse-driven bodies are a separate path and are not implicated by this check.

Traces: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule (assert at check line 190). Also observed under the wafv2 and apigateway__cloudformation__wafv2 headings, filed separately there because an issue carries one service token.

## Evidence
Expected (AWS): HTTP 403, body exactly `{"message":"Forbidden"}` (23 bytes, no trailing newline).
Actual (emulator): HTTP 403, body `{"message":"Forbidden"}\n` (24 bytes, trailing 0x0A).

Failing assertion, verbatim from the replay:
check_cloudwatch__wafv2_web_acl_metrics_name_allows_by_the_acl_metric_name_and_blocks_by_the_rule.py:190 — `assert body == _BLOCK_BODY, f"the blocked /deny request answered body {body!r}"` -> AssertionError: the blocked /deny request answered body '{"message":"Forbidden"}\n'

Fixed text vs variable parts: the entire body is fixed text. No rule name, metric name, timestamp or request id appears in it, so nothing in it may legitimately differ per run — the extra newline is the whole divergence. The 403 status and the block decision itself matched.

## Steps to Reproduce
1. Create a REGIONAL WebACL with DefaultAction Allow, its own VisibilityConfig MetricName, and one named rule with its own MetricName whose Action is {"Block":{}} (no CustomResponse), matching requests to the path /deny.
2. Associate the WebACL with a protected resource and wait for the association to take effect.
3. Request /deny through the protected resource.
4. Read the response status and the RAW response body bytes.
Expected: 403 with body exactly `{"message":"Forbidden"}`.
Observed: 403 with body `{"message":"Forbidden"}\n` — one extra trailing 0x0A byte.
