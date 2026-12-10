Issue-Source: trace-sweep-divergence
Issue-Trace: elb-catalog-describe-load-balancer-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-catalog-describe-load-balancer-policies
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elb|DescribeLoadBalancerPolicies|2xx->2xx|$.DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[*]
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: a40d0d14a83021f9ea55ac38122b25048f247ec1

# elb DescribeLoadBalancerPolicies returns an empty PolicyDescriptions list for the sample-policy catalog

> _Note: this issue was identified against the code base at commit `a40d0d14a83021f9ea55ac38122b25048f247ec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancerPolicies

## Description
Cause 1 of 1: a DescribeLoadBalancerPolicies call made WITHOUT a LoadBalancerName (the sample/predefined policy catalog query) answers HTTP 200 with an empty PolicyDescriptions list instead of the service's built-in sample policies. Fixture elb-catalog-describe-load-balancer-policies, step task#1.

AWS: Smithy (com.amazonaws.elasticloadbalancing, DescribeLoadBalancerPolicies) documents the operation as: "If you specify a load balancer name, the action returns the descriptions of all policies created for the load balancer. If you specify a policy name associated with your load balancer, the action returns the description of that policy. If you don't specify a load balancer name, the action returns descriptions of the specified sample policies, or descriptions of all sample policies. The names of the sample policies have the ELBSample- prefix." Input DescribeLoadBalancerPoliciesInput has both LoadBalancerName (AccessPointName) and PolicyNames optional; output DescribeLoadBalancerPoliciesOutput carries PolicyDescriptions, a list of PolicyDescription {PolicyName, PolicyTypeName, PolicyAttributeDescriptions: list of PolicyAttributeDescription {AttributeName, AttributeValue}}. So with no LoadBalancerName and no PolicyNames, AWS answers 200 with the FULL catalog of service-owned sample policies — the ELB-predefined SSLNegotiationPolicyType entries (the ELBSecurityPolicy-* predefined security policies plus the ELBSample-* cipher policies), each one carrying its PolicyAttributeDescriptions: one AttributeName/AttributeValue pair per protocol, per cipher and for Server-Defined-Cipher-Order, with AttributeValue the string "true" or "false" according to whether that policy enables that protocol/cipher. Modelled errors are AccessPointNotFoundException (awsQueryError LoadBalancerNotFound, 400) and PolicyNotFoundException (awsQueryError PolicyNotFound, 400); neither applies to a catalog query with no names, which is why the correct answer is 200 with a populated list. The recorded response is 200 and contains the catalog.

Emulator: the replay reports status 200 -> 200 (status matches) but EVERY member of the expected list is absent: $.DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[0] through member[10] are all reported "missing" — 11 expected PolicyDescription entries, zero served. The expected member[0] is a sample SSL-negotiation policy whose PolicyAttributeDescriptions.member list pairs AttributeName values such as Protocol-TLSv1, Protocol-SSLv3, Protocol-TLSv1.1, Protocol-TLSv1.2, Server-Defined-Cipher-Order and the individual cipher suite names (ECDHE-ECDSA-AES128-GCM-SHA256, ECDHE-RSA-AES128-GCM-SHA256, AES256-SHA, DHE-RSA-AES128-SHA, CAMELLIA128-SHA, ...) with AttributeValue "true"/"false". The emulator serializes the wrapper (response -> result -> PolicyDescriptions) but with no members at all, i.e. it has no sample-policy catalog seeded and treats the no-LoadBalancerName form as "nothing to return" rather than "all sample policies".

Why: a client cannot discover which predefined/sample policies the service offers. Tooling that lists the available SSL negotiation policies to pick one (consoles, CDK/Terraform-style providers resolving a reference policy name, scripts that read a predefined policy's attributes to copy its protocol/cipher set into CreateLoadBalancerPolicy) gets an empty catalog and either fails outright or silently proceeds with no policy. Because the status is 200 and the list is well-formed, there is no error for the client to react to: the absence looks like "this account/region has no policies", which on AWS is never true for the sample set. Any later SetLoadBalancerPoliciesOfListener driven by a name read out of this catalog then has nothing to reference.

Fix: the DescribeLoadBalancerPolicies handler and the elb service state that backs it. The service needs a static, service-owned sample-policy catalog (the ELB predefined SSLNegotiationPolicyType policies with their full PolicyAttributeDescriptions) held in state at startup, and the handler must branch on the input: no LoadBalancerName -> return the sample catalog (all of it when PolicyNames is empty, otherwise the named sample policies, with PolicyNotFound/400 for a name that is not in the catalog); LoadBalancerName present -> return the policies created on that load balancer (AccessPointNotFoundException/LoadBalancerNotFound 400 for an unknown load balancer). The serializer already emits the correct envelope, so only the catalog and the branch are missing.

Traces: elb-catalog-describe-load-balancer-policies#task#1 (DescribeLoadBalancerPolicies, verdict mismatch, expected 200 / actual 200, 11 PolicyDescriptions members missing).

## Evidence
Fixture elb-catalog-describe-load-balancer-policies, step task#1, operation DescribeLoadBalancerPolicies, verdict mismatch.

Expected (recorded AWS response): HTTP 200 with DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[0..10] — 11 sample PolicyDescription entries, each with PolicyName, PolicyTypeName and a PolicyAttributeDescriptions.member list of AttributeName/AttributeValue pairs, e.g. member[0] carries {AttributeName: Protocol-TLSv1, AttributeValue: 'true'}, {AttributeName: Protocol-SSLv3, AttributeValue: 'false'}, {AttributeName: Protocol-TLSv1.1, AttributeValue: 'true'}, {AttributeName: Protocol-TLSv1.2, AttributeValue: 'true'}, {AttributeName: Server-Defined-Cipher-Order, AttributeValue: 'true'}, plus one pair per cipher suite (ECDHE-ECDSA-AES128-GCM-SHA256 'true', DHE-RSA-AES128-SHA 'false', CAMELLIA128-SHA 'false', ...).

Actual (emulator): HTTP 200, but the replay reports member[0], member[1], member[2], member[3], member[4], member[5], member[6], member[7], member[8], member[9] and member[10] all 'missing' — PolicyDescriptions is served empty.

Replay detail: "$.DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[0]: missing (expected {'PolicyAttributeDescriptions': {'member': [{'AttributeValue': 'true', 'AttributeName': 'Protocol-TLSv1'}, ...]}})". Divergence key: service=elb|DescribeLoadBalancerPolicies|status=200->200|keys=...PolicyDescriptions.member[0..10].

No status or error-code divergence here: the status matches and no error is involved. The requirement being missed is the response payload — the presence of the sample-policy catalog and each entry's attribute pairs. The attribute NAMES (Protocol-*, Server-Defined-Cipher-Order, cipher suite names) and the 'true'/'false' value domain are the fixed part; which specific policy names and which ciphers are enabled is service-owned catalog data, not per-request or per-run data.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture elb-catalog-describe-load-balancer-policies, step task#1 — or issue the equivalent query-protocol POST to the elasticloadbalancing (Classic ELB) endpoint: Action=DescribeLoadBalancerPolicies&Version=2012-06-01 with NO LoadBalancerName and NO PolicyNames.member.N parameters (equivalently: aws elb describe-load-balancer-policies).
3. Observe HTTP 200 whose body is DescribeLoadBalancerPoliciesResponse/DescribeLoadBalancerPoliciesResult/PolicyDescriptions with no member elements.
4. AWS answers 200 with the full sample-policy catalog: 11 PolicyDescription members (the ELB predefined SSLNegotiationPolicyType policies and the ELBSample-* cipher policies), each with PolicyName, PolicyTypeName and its PolicyAttributeDescriptions pairs.
5. Narrow it: repeat with PolicyNames.member.1 set to one sample policy name — the emulator still returns nothing, where AWS returns that one description (and PolicyNotFound/400 for a name not in the catalog).
