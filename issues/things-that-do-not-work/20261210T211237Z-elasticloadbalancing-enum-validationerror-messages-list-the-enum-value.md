Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-describe-ssl-policies-load-balancer-type-enum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-describe-ssl-policies-load-balancer-type-enum elbv2-modify-listener-protocol-enum
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|DescribeSSLPolicies|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticloadbalancing|ModifyListener|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 22d6cae3c899407f6fbf03ccf6052d07b4dbade2

# elasticloadbalancing enum ValidationError messages list the enum value set in the wrong order

> _Note: this issue was identified against the code base at commit `22d6cae3c899407f6fbf03ccf6052d07b4dbade2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSSLPolicies

## Description
2 causes, one mechanism: when an enum-typed input member carries an unmodelled value, the emulator builds the "Member must satisfy enum value set: [...]" clause by listing the enum's members in Smithy declaration order. AWS emits a fixed, service-specific order per enum that is not the model's declaration order, so the message text diverges on every rejected enum value even though status (400) and code (Sender/ValidationError) match. The order is recorded behavior only -- the Smithy model carries no ordering trait -- so the recordings are the specification of the order; the rest of the sentence ("1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<set>]") is fixed text with the value and member path taken from the request.

Cause 1 of 2: DescribeSSLPolicies with LoadBalancerType outside the enum.
AWS: Smithy DescribeSSLPolicies.LoadBalancerType -> LoadBalancerTypeEnum (model order: application, network, gateway). Recorded behavior only: AWS lists the set as [gateway, network, application], i.e. 400 Sender/ValidationError "1 validation error detected: Value '<value>' at 'loadBalancerType' failed to satisfy constraint: Member must satisfy enum value set: [gateway, network, application]".
Emulator: same status and code, but the set is rendered [application, network, gateway] (declaration order).
Why: a client or SDK conformance check that compares the validation message, or parses the permitted set out of it, disagrees with AWS for every bad load-balancer type.
Fix: the enum-value-set rendering used by ELBv2 input validation needs the per-enum wire order, not the model order.
Traces: elbv2-describe-ssl-policies-load-balancer-type-enum#task#2 (cluster of 3, also #task#3 and #task#4).

Cause 2 of 2: ModifyListener with Protocol outside the enum.
AWS: Smithy ModifyListener.Protocol -> ProtocolEnum (model order: HTTP, HTTPS, TCP, TLS, UDP, TCP_UDP, GENEVE, QUIC, TCP_QUIC). Recorded behavior only: AWS lists the set as [UDP, TCP, TCP_UDP, GENEVE, HTTP, HTTPS, TLS, TCP_QUIC, QUIC] at member path 'protocol'.
Emulator: the set is rendered in model declaration order [HTTP, HTTPS, TCP, TLS, UDP, TCP_UDP, GENEVE, QUIC, TCP_QUIC].
Why: as cause 1, on the listener-modify path.
Fix: same enum-value-set rendering, reached from ModifyListener's input validation.
Traces: elbv2-modify-listener-protocol-enum#task#1.

Note: the same defect also shows on DescribeTargetHealth.Include (expected set [All, AnomalyDetection] and the list-member wrapper "Value '[Everything]' at 'include' ... Member must satisfy constraint: [Member must satisfy enum value set: [...]]"), but that cluster is already owned by the open issue 20261023T060746Z-elasticloadbalancing-elbv2-trust-store-revocation-ca-bundle-target.md, so it is not re-filed here.

## Evidence
- elbv2-describe-ssl-policies-load-balancer-type-enum#task#2: HTTP 400 both sides; $.ErrorResponse.Error.Message expected "1 validation error detected: Value 'classic' at 'loadBalancerType' failed to satisfy constraint: Member must satisfy enum value set: [gateway, network, application]", got "...enum value set: [application, network, gateway]". ('classic' is the request's value; the set is the requirement.)
- elbv2-modify-listener-protocol-enum#task#1: HTTP 400 both sides; expected "...Value 'SCTP' at 'protocol' ... enum value set: [UDP, TCP, TCP_UDP, GENEVE, HTTP, HTTPS, TLS, TCP_QUIC, QUIC]", got "...[HTTP, HTTPS, TCP, TLS, UDP, TCP_UDP, GENEVE, QUIC, TCP_QUIC]".

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST ELBv2 awsQuery Action=DescribeSSLPolicies&Version=2015-12-01&LoadBalancerType=classic. Observe 400 ValidationError whose enum value set is listed [application, network, gateway] instead of [gateway, network, application].
3. POST Action=ModifyListener&Version=2015-12-01 with a valid ListenerArn and Protocol=SCTP. Observe the set listed in model order instead of [UDP, TCP, TCP_UDP, GENEVE, HTTP, HTTPS, TLS, TCP_QUIC, QUIC].
4. Re-replay the fixture steps named in Issue-Step and Issue-Trace-Ids.
