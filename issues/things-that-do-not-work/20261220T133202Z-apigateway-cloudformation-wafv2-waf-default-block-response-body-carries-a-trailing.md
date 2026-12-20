Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it
Issue-Key: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it|run#23|AssertionError|assert blocked_body == '{"message":"Forbidden"}', (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: a188c5c6c053b55c08305e62a47c5cb922a61342

# WAF default Block response body carries a trailing newline at an API Gateway stage association: '{"message":"Forbidden"}\n' instead of '{"message":"Forbidden"}'

> _Note: this issue was identified against the code base at commit `a188c5c6c053b55c08305e62a47c5cb922a61342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BlockAction

## Description
Cause 1 of 1: when a WebACL associated with an API Gateway REST API stage blocks a request, the WAF data plane appends a trailing newline (0x0A) to the body of WAF's own default Block response.

AWS: a rule action of BlockAction with no CustomResponse makes WAF serve its own default blocked response at the protected resource. Smithy: BlockAction.CustomResponse is the OPTIONAL member that "Defines a custom response for the web request" (com.amazonaws.wafv2#BlockAction); CustomResponse.ResponseCode is @required with @range min 200 max 599, so with CustomResponse absent nothing in the configuration selects a status or body and WAF's documented default applies. That default (recorded behavior only — the body is a data-plane constant the Smithy model does not model) is HTTP 403 with the body exactly the 23 bytes `{"message":"Forbidden"}`: all fixed text, with no variable part taken from the request, the stage, the web ACL or the emulator's state, and NO trailing newline. This body is also what distinguishes a WAF block from API Gateway's own 403, whose body is a different fixed document.

Emulator: the request is correctly blocked and the status is 403, but the served body is `{"message":"Forbidden"}\n` — the same fixed text plus one 0x0A byte. The check asserted `blocked_body == '{"message":"Forbidden"}'` and reported `got '{"message":"Forbidden"}\n'`. Nothing about the divergence depends on the stack, the API id, the stage name or the generated WebACL name: it is the body constant's own bytes.

Why: a client at an API Gateway stage tells a WAF block from the gateway's own 403 and from an integration 403 by matching this exact body. Byte-exact comparison, Content-Length checks and strict equality over the raw payload all fail against the emulator, so code that correctly attributes a block to WAF in AWS misattributes it here, and the Content-Length on every blocked stage request is one byte larger than AWS's.

Fix: the wafv2 data-plane Block-action response serializer — the branch rendering the default blocked response when BlockAction carries no CustomResponse should emit the body constant with no trailing newline, including on the API Gateway stage association path. CustomResponse-driven bodies are a separate path and are not implicated by this check.

Traces: apigateway__cloudformation__wafv2.deploy-webacl-association-blocks-a-matching-request-at-the-stage-then-stack-delete-removes-it (assert at check line 274). Also observed under the wafv2 and cloudwatch__wafv2 headings, filed separately there because an issue carries one service token.

## Evidence
Expected (AWS): HTTP 403, body exactly `{"message":"Forbidden"}` (23 bytes, no trailing newline).
Actual (emulator): HTTP 403, body `{"message":"Forbidden"}\n` (24 bytes, trailing 0x0A).

Failing assertion, verbatim from the replay:
check_apigateway__cloudformation__wafv2_deploy_webacl_association_blocks_a_matching_request_at_the_stage_then_stack_delete_removes_it.py:274 — `assert blocked_body == '{"message":"Forbidden"}'` -> AssertionError: a Block rule with no CustomResponse answers {"message":"Forbidden"}; got '{"message":"Forbidden"}\n'

Fixed text vs variable parts: the entire body is fixed text. No API id, stage name, WebACL name, timestamp or request id appears in it, so nothing in it may legitimately differ per run — the extra newline is the whole divergence. The 403 status itself matched.

## Steps to Reproduce
1. Deploy a CloudFormation stack with a REGIONAL AWS::ApiGateway::RestApi (MOCK method), a deployed stage, and a REGIONAL AWS::WAFv2::WebACL whose DefaultAction is Allow and which carries one rule with Action={"Block":{}} (no CustomResponse) matching a request header value, plus an AWS::WAFv2::WebACLAssociation binding the WebACL to the stage.
2. Wait for CREATE_COMPLETE and for the stage to serve.
3. Invoke the stage URL with the header value the Block rule matches.
4. Read the response status and the RAW response body bytes.
Expected: 403 with body exactly `{"message":"Forbidden"}`.
Observed: 403 with body `{"message":"Forbidden"}\n` — one extra trailing 0x0A byte.
