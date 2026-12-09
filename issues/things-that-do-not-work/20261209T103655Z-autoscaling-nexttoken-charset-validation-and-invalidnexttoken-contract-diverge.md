Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-describe-notifications-next-token-character-range-edge
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-describe-notifications-next-token-character-range-edge autoscaling-describe-tags-next-token-pattern-edge autoscaling-traffic-sources-forged-next-token-on-own-group-refused autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups describe-groups-page-token-control-character-refused describe-instances-page-token-control-character-refused describe-load-balancers-page-token-on-own-group
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeNotificationConfigurations|4xx->4xx|$
Issue-Key: autoscaling|DescribeTags|4xx->4xx|$
Issue-Key: autoscaling|DescribeTrafficSources|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: autoscaling|DescribeTrafficSources|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeTrafficSources|2xx->2xx|$.DescribeTrafficSourcesResponse.DescribeTrafficSourcesResult.NextToken
Issue-Key: autoscaling|DescribeAutoScalingGroups|4xx->4xx|$
Issue-Key: autoscaling|DescribeAutoScalingInstances|4xx->4xx|$
Issue-Key: autoscaling|DescribeLoadBalancers|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: autoscaling|DescribeLoadBalancers|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# nextToken charset validation and InvalidNextToken contract diverge

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNotificationConfigurations

## Description
Seven causes in the pagination-token contract. Two distinct rules are inverted: a token that is not even a legal string must fail member validation with Code ValidationError, while a well-formed but unissued/forged token must fail with the modeled error Code InvalidNextToken. The emulator does the opposite in each case, and additionally emits tokens that decode to an internal offset.

AWS. Smithy: every paginated autoscaling operation's NextToken targets `XmlString` with @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$"; DescribeAutoScalingGroups, DescribeTrafficSources, DescribeLoadBalancers (and the other paginated ops) additionally model error `InvalidNextToken` (awsQueryError code InvalidNextToken, HTTP 400). So: (a) a token containing a C0 control character is a member-validation failure -> HTTP 400 Code ValidationError Message "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*" (all fixed text except the member path 'nextToken'); (b) a legal string that this service never issued -> HTTP 400 Code InvalidNextToken Message "The token '<token>' is invalid", whose only variable part is the rejected token echoed from the request.

Cause 1 of 7: DescribeNotificationConfigurations, control-character NextToken. Emulator: 400 Code InvalidNextToken Message "The token '<token>' is invalid" — the right code for the wrong rule; AWS fails this at member validation with Code ValidationError and the pattern message. Traces: autoscaling-describe-notifications-next-token-character-range-edge#task#3.
Cause 2 of 7: DescribeTags, control-character NextToken. Emulator: 400 Code ValidationError but Message 'NextToken: <token>' — a bare label, not AWS's validation sentence. Traces: autoscaling-describe-tags-next-token-pattern-edge#task#2.
Cause 3 of 7: DescribeAutoScalingGroups, control-character NextToken. Emulator: 400 Code InvalidNextToken Message "The token '<token>' was invalid" (note also 'was' for AWS's 'is'). Expected the pattern ValidationError. Traces: describe-groups-page-token-control-character-refused#task#2.
Cause 4 of 7: DescribeAutoScalingInstances, control-character NextToken. Emulator: 400 Code InvalidNextToken instead of the pattern ValidationError. Traces: describe-instances-page-token-control-character-refused#task#1.
Cause 5 of 7: DescribeTrafficSources with a well-formed forged token. AWS: 400 Code InvalidNextToken, Message "The token '<token>' is invalid". Emulator: 400 Code ValidationError, Message 'NextToken: <token>'. Traces: autoscaling-traffic-sources-forged-next-token-on-own-group-refused#task#9.
Cause 6 of 7: DescribeLoadBalancers with a well-formed unissued token. Same inversion: expected Code InvalidNextToken / "The token '<token>' is invalid"; got Code ValidationError / 'NextToken: <token>'. Traces: describe-load-balancers-page-token-on-own-group#task#7.
Cause 7 of 7: DescribeTrafficSources page-one-at-a-time emits NextToken 'YXV0b3NjYWxpbmc6b2Zmc2V0OjE', i.e. base64 of 'autoscaling:offset:1' — an opaque-token requirement violated by publishing a decodable internal cursor. AWS's token is opaque (recorded as shape-asserted, not a readable offset). The same root cause is already filed for DescribeScalingActivities in open issue 20261208T052826Z-autoscaling-describescalingactivities-nexttoken-is-a-decodable-internal-offset.md, which does not cover DescribeTrafficSources. Traces: autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11.

Why this matters: SDK and client retry logic switches on the error code — InvalidNextToken is a 'restart pagination' signal, ValidationError is 'fix your request'. Swapping them makes paginators either loop or abort incorrectly, and a client that sees ValidationError for an expired token will treat a recoverable condition as a bug in its own code. A decodable token invites clients to synthesise offsets that AWS would reject.

Fix: autoscaling pagination-token handling — run the NextToken member's modeled @pattern in the request-validation layer first (ValidationError), reserve InvalidNextToken for well-formed tokens the service did not issue, use AWS's exact message texts, and make issued tokens opaque (e.g. an unguessable handle stored server-side) rather than base64 of 'autoscaling:offset:N'.

Traces: autoscaling-describe-notifications-next-token-character-range-edge#task#3, autoscaling-describe-tags-next-token-pattern-edge#task#2, describe-groups-page-token-control-character-refused#task#2, describe-instances-page-token-control-character-refused#task#1, autoscaling-traffic-sources-forged-next-token-on-own-group-refused#task#9, describe-load-balancers-page-token-on-own-group#task#7, autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11

## Evidence
Cause 1: expected Error {Code: ValidationError, Message: "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]"}; actual <Code>InvalidNextToken</Code><Message>The token '...\u0003' is invalid</Message>. Cause 2: actual Message 'NextToken: sim2real-probe-dtag-token-...'. Cause 3: actual <Code>InvalidNextToken</Code> ... 'was invalid'. Cause 5/6: expected Code InvalidNextToken + "The token 'X' is invalid"; actual Code ValidationError + 'NextToken: X'. Cause 7: expected NextToken shape-asserted opaque; actual 'YXV0b3NjYWxpbmc6b2Zmc2V0OjE' (base64 'autoscaling:offset:1'). Model: smithy_query operation=DescribeTrafficSources,DescribeLoadBalancers,DescribeAutoScalingGroups -> NextToken target XmlString with the XmlString pattern; errors include InvalidNextToken {awsQueryError code InvalidNextToken, httpError 400}.

## Steps to Reproduce
1. Replay autoscaling-describe-notifications-next-token-character-range-edge#task#3: a NextToken with U+0003 returns Code InvalidNextToken instead of the pattern ValidationError. 2. Replay describe-load-balancers-page-token-on-own-group#task#7 and autoscaling-traffic-sources-forged-next-token-on-own-group-refused#task#9: a well-formed unissued token returns Code ValidationError 'NextToken: <token>' instead of Code InvalidNextToken "The token '<token>' is invalid". 3. Replay autoscaling-traffic-sources-page-one-at-a-time-over-own-target-groups#task#11 and base64-decode the returned NextToken to see 'autoscaling:offset:1'. 4. Replay the remaining traces in trace_ids.
