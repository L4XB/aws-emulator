Issue-Source: trace-sweep-divergence
Issue-Trace: create-web-acl-inserted-header-value-line-break
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-web-acl-inserted-header-value-line-break wafv2-web-acl-block-custom-response-header-value-line-break wafv2-webacl-data-protection-ddos-and-analytics-read-back regex-pattern-set-regex-string-line-break
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateWebACL|4xx->2xx|$.__type
Issue-Key: wafv2|CreateWebACL|4xx->2xx|$.message
Issue-Key: wafv2|CreateWebACL|4xx->2xx|status
Issue-Key: wafv2|UpdateWebACL|4xx->4xx|$.__type
Issue-Key: wafv2|UpdateWebACL|4xx->4xx|$.message
Issue-Key: wafv2|CreateRegexPatternSet|4xx->2xx|$.__type
Issue-Key: wafv2|CreateRegexPatternSet|4xx->2xx|$.message
Issue-Key: wafv2|CreateRegexPatternSet|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# wafv2 accepts header and regex values containing line breaks that AWS refuses against pattern .*

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
3 net-new causes, all the same root fault: the emulator never applies the modeled `.*` member pattern to free-text string members, so a value carrying a line terminator (which `.*` does NOT match, because AWS applies these patterns as an anchored full match where `.` excludes line terminators) is stored instead of refused. A fixer must close all three before submitting.

Cause 1 of 3: CreateWebACL accepts a custom-request-handling header value containing a line break.
AWS: Smithy: CustomHTTPHeader.Value targets CustomHTTPHeaderValue, required, @length min 1 max 255, @pattern ".*"; reachable from DefaultAction.Allow.CustomRequestHandling.InsertHeaders (and the equivalent rule-action members). A value containing a newline fails that pattern and AWS refuses with HTTP 400, __type ValidationException and the message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: .*". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: .*". Variable parts taken from the request: the rejected value as sent (line break included) and the member path with 1-based list indices, e.g. defaultAction.allow.customRequestHandling.insertHeaders.1.member.value.
Emulator: answers HTTP 200 and creates the web ACL — no __type, no message at all.
Why: a client that builds a header value by concatenating lines (a very common templating bug) sees the web ACL created and believes the insertion is configured; AWS rejects the identical request, so the failure only appears on the first real deploy, and the emulator's stored state holds a header value WAF cannot hold.
Fix: the string-member validation shared by the CreateWebACL request validator — apply each member's modeled @pattern (anchored, line terminators excluded) to CustomHTTPHeader.Value on every custom request/response handling path.
Traces: create-web-acl-inserted-header-value-line-break#task#1 (also wafv2-web-acl-block-custom-response-header-value-line-break#task#3, wafv2-webacl-data-protection-ddos-and-analytics-read-back#task#1).

Cause 2 of 3: UpdateWebACL likewise skips the pattern check, and the refusal that does arrive is the wrong class entirely.
AWS: same member and same ValidationException message as cause 1, with the path rooted at the UpdateWebACL request (defaultAction.allow.customRequestHandling.insertHeaders.1.member.value). AWS validates the request shape BEFORE it looks the resource up, so a request that is both shape-invalid and names a resource gets the ValidationException, not a lookup failure.
Emulator: answers HTTP 400 with __type WAFNonexistentItemException and message "AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist." (apostrophe U+2019) — i.e. it skipped validation, went straight to the resource lookup, and reported the lookup result.
Why: a caller catching ValidationException to fix its own payload instead sees a nonexistent-resource error and goes hunting for a missing web ACL; worse, retry logic keyed on WAFNonexistentItemException ("wait for propagation and retry") retries forever on a request that can never succeed.
Fix: the UpdateWebACL handler must run the same pattern validation as cause 1, and run it before the state lookup.
Traces: create-web-acl-inserted-header-value-line-break#task#2.

Cause 3 of 3: CreateRegexPatternSet accepts a RegexString containing a line break.
AWS: Smithy: Regex.RegexString targets RegexPatternString, @length min 1 max 512, @pattern ".*"; RegularExpressionList is a required member of CreateRegexPatternSet. A pattern string containing a newline fails the member pattern and AWS refuses with HTTP 400, __type ValidationException, message "1 validation error detected: Value '<value>' at 'regularExpressionList.1.member.regexString' failed to satisfy constraint: Member must satisfy regular expression pattern: .*" — same fixed text as cause 1, with the path and the echoed value taken from the request.
Emulator: answers HTTP 200 and creates the regex pattern set.
Why: the stored pattern set then contains a multi-line regex that AWS would never accept, so capacity/ruleset work done against the emulator diverges from production, and the client never learns that its pattern is malformed.
Fix: RegexString pattern validation in the CreateRegexPatternSet handler (and the matching UpdateRegexPatternSet path), in the same shared member-pattern validator.
Traces: regex-pattern-set-regex-string-line-break#task#1.

## Evidence
Wire corpus simparity-wire-aws-v1: 196 fixtures replayed, 988/1036 steps passed, 48 mismatched; these three clusters are net-new (no stub_path, no owned_by).

Cause 1 — fixture create-web-acl-inserted-header-value-line-break, step task#1, CreateWebACL: expected HTTP 400 with __type 'ValidationException' and message "1 validation error detected: Value 'first-part\nsecond-part' at 'defaultAction.allow.customRequestHandling.insertHeaders.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"; actual HTTP 200 with no __type and no message. Same cluster: wafv2-web-acl-block-custom-response-header-value-line-break#task#3, wafv2-webacl-data-protection-ddos-and-analytics-read-back#task#1 (3 steps).

Cause 2 — fixture create-web-acl-inserted-header-value-line-break, step task#2, UpdateWebACL: expected __type 'ValidationException' with the same pattern message; actual __type 'WAFNonexistentItemException', message 'AWS WAF couldn\u2019t perform the operation because your resource doesn\u2019t exist.' (status 400 in both).

Cause 3 — fixture regex-pattern-set-regex-string-line-break, step task#1, CreateRegexPatternSet: expected HTTP 400, __type 'ValidationException', message "1 validation error detected: Value '^order\nid=[0-9]+$' at 'regularExpressionList.1.member.regexString' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"; actual HTTP 200, no __type, no message.

The emulator was serving throughout (emulator_up true, /__admin/health 200, 988 steps passed), so each of these is a response-content divergence rather than a transport or bootstrap failure. The literal strings 'first-part\nsecond-part' and '^order\nid=[0-9]+$' are the recordings' own inputs: the requirement is that ANY value containing a line terminator is refused with the message template above, echoing the value as sent.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point a botocore wafv2 client (Scope=REGIONAL) at it.
2. Cause 1: CreateWebACL(Name=..., Scope='REGIONAL', DefaultAction={'Allow': {'CustomRequestHandling': {'InsertHeaders': [{'Name': 'trace', 'Value': 'first-part\nsecond-part'}]}}}, VisibilityConfig=...) -> emulator answers 200 and creates the ACL; AWS answers 400 ValidationException "... at 'defaultAction.allow.customRequestHandling.insertHeaders.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: .*".
3. Cause 2: issue the same payload through UpdateWebACL (Name/Id/LockToken of an existing ACL) -> emulator answers 400 WAFNonexistentItemException; AWS answers the ValidationException of step 2.
4. Cause 3: CreateRegexPatternSet(Name=..., Scope='REGIONAL', RegularExpressionList=[{'RegexString': '^order\nid=[0-9]+$'}]) -> emulator answers 200; AWS answers 400 ValidationException naming 'regularExpressionList.1.member.regexString'.
5. Re-replay create-web-acl-inserted-header-value-line-break#task#1, create-web-acl-inserted-header-value-line-break#task#2 and regex-pattern-set-regex-string-line-break#task#1 to confirm.
