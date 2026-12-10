Issue-Source: trace-sweep-divergence
Issue-Trace: deregister-targets-quic-server-id-length-bound
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deregister-targets-quic-server-id-length-bound elbv2-add-tags-value-length-bound elbv2-create-load-balancer-coip-pool-length-bound elbv2-create-load-balancer-ipam-pool-id-length-bound elbv2-target-group-attribute-key-length-bound elbv2-modify-load-balancer-attributes-count-bound
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|DeregisterTargets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|AddTags|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|CreateLoadBalancer|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|ModifyTargetGroupAttributes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|ModifyLoadBalancerAttributes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 22d6cae3c899407f6fbf03ccf6052d07b4dbade2

# elasticloadbalancing ValidationError messages replace the offending value with a placeholder

> _Note: this issue was identified against the code base at commit `22d6cae3c899407f6fbf03ccf6052d07b4dbade2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTags

## Description
5 causes, one mechanism: the ELBv2 constraint-violation message formatter does not render the offending request value verbatim. For scalar members it emits a shortened stand-in of the form "<first 252 chars>... [<n> bytes]"; for list members it emits "<n> items" instead of the element-by-element rendering. AWS's constraint-violation message for an awsQuery service has a fixed template -- "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>" -- in which <value> is the value the request actually sent, <member path> is the Smithy member path and <max> the modeled bound. Only the fixed text is a requirement together with the rule that the value is reproduced in full; the concrete strings in the recordings are examples. Every cause below is the same formatter and should be fixed once, but each operation's step must be re-replayed. Status (400) and error code/type (Sender / ValidationError) already match; only Message diverges.

Cause 1 of 5: DeregisterTargets, a 257-character Targets[].QuicServerId.
AWS: Smithy TargetDescription.QuicServerId @length min 1 max 256 -> 400 Sender/ValidationError with Message "1 validation error detected: Value '<the 257-char value in full>' at 'targets.1.member.quicServerId' failed to satisfy constraint: Member must have length less than or equal to 256". Fixed text is everything outside the quoted value; the variable parts are the value from the request, the member path and the bound 256.
Emulator: same status and code, but Message quotes "<252 chars>... [257 bytes]" in place of the value.
Why: a client (or an SDK test) that parses the quoted value out of the message, or compares the message to the AWS one, sees a value it never sent, and the byte-count suffix is text AWS never emits.
Fix: the shared constraint-violation message formatter used by ELBv2's input validation (no value elision, no byte-count suffix).
Traces: deregister-targets-quic-server-id-length-bound#task#5.

Cause 2 of 5: AddTags, a 257-character Tags[].Value.
AWS: Smithy Tag.Value @length min 0 max 256 -> 400 ValidationError, same template at member path 'tags.1.member.value' with the full value.
Emulator: value replaced by "<252 chars>... [257 bytes]".
Why: as cause 1, on the tagging path.
Fix: same formatter, reached from AddTags' input validation.
Traces: elbv2-add-tags-value-length-bound#task#12.

Cause 3 of 5: CreateLoadBalancer, a 257-character CustomerOwnedIpv4Pool.
AWS: Smithy CreateLoadBalancer.CustomerOwnedIpv4Pool @length min 0 max 256, @pattern ^(ipv4pool-coip-)[a-zA-Z0-9]+$ -> 400 ValidationError, same template at member path 'customerOwnedIpv4Pool' with the full value.
Emulator: value replaced by "<252 chars>... [257 bytes]". The same cluster also covers the CreateLoadBalancer IpamPools pool-id length bound.
Why: as cause 1, on the load-balancer create path.
Fix: same formatter, reached from CreateLoadBalancer's input validation.
Traces: elbv2-create-load-balancer-coip-pool-length-bound#task#1 (cluster of 3, also elbv2-create-load-balancer-ipam-pool-id-length-bound#task#7 and #task#8).

Cause 4 of 5: ModifyTargetGroupAttributes, a 257-character Attributes[].Key.
AWS: Smithy TargetGroupAttribute.Key @length min 0 max 256, @pattern ^[a-zA-Z0-9._]+$ -> 400 ValidationError, same template at member path 'attributes.1.member.key' with the full value.
Emulator: value replaced by "<252 chars>... [257 bytes]".
Why: as cause 1, on the target-group attribute path.
Fix: same formatter, reached from ModifyTargetGroupAttributes' input validation.
Traces: elbv2-target-group-attribute-key-length-bound#task#2.

Cause 5 of 5: ModifyLoadBalancerAttributes with 21 attributes -- a list-valued member rendered as a count.
AWS: Smithy ModifyLoadBalancerAttributes.Attributes (LoadBalancerAttributes) @length min 0 max 20 -> 400 ValidationError with Message "1 validation error detected: Value '[LoadBalancerAttribute(key=<k>, value=<v>), ...]' at 'attributes' failed to satisfy constraint: Member must have length less than or equal to 20": the quoted value is the whole list, each element rendered as LoadBalancerAttribute(key=<key>, value=<value>) with the keys and values from the request, comma-separated inside square brackets.
Emulator: Message quotes "21 items" instead of the rendered list.
Why: the message no longer tells a client which attributes it sent, and the text differs from AWS for every over-limit call.
Fix: list rendering in the same constraint-violation formatter (render members, do not summarise as a count).
Traces: elbv2-modify-load-balancer-attributes-count-bound#task#1.

Note: the open issue 20261023T060746Z-elasticloadbalancing-elbv2-trust-store-revocation-ca-bundle-target.md covers ELBv2 actions that answer 400 InvalidAction; it does not cover these steps, which already reach validation and diverge only in message text.

## Evidence
All five steps: HTTP 400 with $.ErrorResponse.Error.Code 'ValidationError' / Type 'Sender' as expected; only $.ErrorResponse.Error.Message diverges.
- deregister-targets-quic-server-id-length-bound#task#5 (DeregisterTargets): expected "...Value 'aaaa...a' (all 257 chars) at 'targets.1.member.quicServerId' failed to satisfy constraint: Member must have length less than or equal to 256"; got the same sentence with the value rendered "aaaa...a... [257 bytes]".
- elbv2-add-tags-value-length-bound#task#12 (AddTags, 'tags.1.member.value'), elbv2-create-load-balancer-coip-pool-length-bound#task#1 (CreateLoadBalancer, 'customerOwnedIpv4Pool'), elbv2-target-group-attribute-key-length-bound#task#2 (ModifyTargetGroupAttributes, 'attributes.1.member.key'): identical pattern -- expected the full value, got "...<truncated>... [257 bytes]".
- elbv2-modify-load-balancer-attributes-count-bound#task#1 (ModifyLoadBalancerAttributes): expected the 21 attributes rendered as '[LoadBalancerAttribute(key=deletion_protection.enabled, value=false), ...]' at 'attributes'; got Value '21 items'.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST an ELBv2 awsQuery request with Action=DeregisterTargets&Version=2015-12-01, a valid TargetGroupArn and Targets.member.1.QuicServerId set to 257 characters. Observe 400 ValidationError whose Message quotes a shortened value ending '... [257 bytes]' instead of the 257-character value.
3. Repeat with Action=AddTags (Tags.member.1.Value 257 chars), Action=CreateLoadBalancer (CustomerOwnedIpv4Pool 257 chars) and Action=ModifyTargetGroupAttributes (Attributes.member.1.Key 257 chars).
4. POST Action=ModifyLoadBalancerAttributes with 21 Attributes.member.N entries and observe Value '21 items' instead of the rendered attribute list.
5. Re-replay the fixture steps named in Issue-Step and Issue-Trace-Ids.
