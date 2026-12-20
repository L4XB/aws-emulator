Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.deploy-ipset-cloudformation-membership-enforced wafv2.deploy-webacl-cfn-blocks-matching-request wafv2.deploy-webacl-cloudformation-enforces-block-rule
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.deploy-ipset-cloudformation-membership-enforced|run#20|AssertionError|assert member_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {member_body!r}"
Issue-Key: wafv2.deploy-webacl-cfn-blocks-matching-request|run#19|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Key: wafv2.deploy-webacl-cloudformation-enforces-block-rule|run#17|AssertionError|assert blocked_body == '{"message":"Forbidden"}', f"expected WAF's default block body, got {blocked_body!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: a188c5c6c053b55c08305e62a47c5cb922a61342

# WAF default Block response body carries a trailing newline: data plane answers '{"message":"Forbidden"}\n' instead of '{"message":"Forbidden"}'

> _Note: this issue was identified against the code base at commit `a188c5c6c053b55c08305e62a47c5cb922a61342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BlockAction

## Description
Cause 1 of 1: the WAF data plane appends a trailing newline (0x0A) to the body of WAF's own default Block response.

AWS: a rule action or web ACL DefaultAction of BlockAction with no CustomResponse member makes WAF serve its own default blocked response. Smithy: BlockAction.CustomResponse is the OPTIONAL member that "Defines a custom response for the web request" (com.amazonaws.wafv2#BlockAction); CustomResponse.ResponseCode is @required with @range min 200 max 599, so when CustomResponse is absent nothing in the request selects a status or body and WAF's documented default applies. That default (recorded behavior only — the body is a data-plane constant the Smithy model does not model) is HTTP 403 with the response body exactly the 23 bytes `{"message":"Forbidden"}` — all fixed text, with no variable part taken from the request, the web ACL, the rule or the emulator's state, and NO trailing newline or other trailing whitespace.

Emulator: the status is right (403) but the served body is `{"message":"Forbidden"}\n` — the same fixed text with one extra 0x0A byte appended. Replay shows this on every default-Block path exercised in this service: an IPSet-membership Block rule (deploy-ipset-cloudformation-membership-enforced, assert at check line 109) and two header-match Block rules provisioned via CloudFormation (deploy-webacl-cfn-blocks-matching-request line 94, deploy-webacl-cloudformation-enforces-block-rule line 99). Each asserted `body == '{"message":"Forbidden"}'` and got `'{"message":"Forbidden"}\n'`. It is not a per-run value: the divergence is the constant's own bytes, identical across all three checks and independent of which rule, ACL or resource produced the block.

Why: a client that distinguishes a WAF block from an origin or gateway 403 does so by matching this exact body — WAF's documented default blocked response is the signal. Byte-exact comparisons (`body == '{"message":"Forbidden"}'`), hash/length checks, and strict JSON-document equality over the raw payload all fail against the emulator, so code that correctly identifies a WAF block in AWS misclassifies it here. Content-Length also disagrees with AWS by one byte for every blocked request.

Fix: the wafv2 data-plane Block-action response serializer — the branch that renders the default blocked response when BlockAction carries no CustomResponse should emit the body constant with no trailing newline. The same constant must stay newline-free wherever it is shared (default action blocks, rule action blocks, and managed-rule-group blocks that fall back to the default response). CustomResponse-driven bodies are a separate path and are not implicated by these checks.

Traces: wafv2.deploy-ipset-cloudformation-membership-enforced; wafv2.deploy-webacl-cfn-blocks-matching-request; wafv2.deploy-webacl-cloudformation-enforces-block-rule.

## Evidence
Expected (AWS): HTTP 403, body exactly `{"message":"Forbidden"}` (23 bytes, no trailing newline).
Actual (emulator): HTTP 403, body `{"message":"Forbidden"}\n` (24 bytes, trailing 0x0A).

Failing assertions, verbatim from the replay:
- check_wafv2_deploy_ipset_cloudformation_membership_enforced.py:109 — `assert member_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'
- check_wafv2_deploy_webacl_cfn_blocks_matching_request.py:94 — `assert blocked_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'
- check_wafv2_deploy_webacl_cloudformation_enforces_block_rule.py:99 — `assert blocked_body == '{"message":"Forbidden"}'` -> AssertionError: expected WAF's default block body, got '{"message":"Forbidden"}\n'

Fixed text vs variable parts: the entire body is fixed text. No name, id, value, limit, member name, timestamp or request id appears in it, so there is nothing here that may legitimately differ per run — the extra newline is the whole divergence.

## Steps to Reproduce
1. Create a REGIONAL WebACL whose DefaultAction is Allow and that carries one rule with Action={"Block":{}} (no CustomResponse) — e.g. an IPSet-membership statement, or a ByteMatchStatement on a request header. Provision it directly or via a CloudFormation AWS::WAFv2::WebACL/AWS::WAFv2::IPSet stack.
2. Associate the WebACL with a protected resource and wait for the association to take effect.
3. Send a request that matches the Block rule (a source address inside the IPSet, or the matching header value).
4. Read the response status and the RAW response body bytes.
Expected: 403 with body exactly `{"message":"Forbidden"}`.
Observed: 403 with body `{"message":"Forbidden"}\n` — one extra trailing 0x0A byte.
