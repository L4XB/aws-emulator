Issue-Source: trace-sweep-divergence
Issue-Trace: deregister-targets-quic-server-id-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deregister-targets-quic-server-id-length-bound elbv2err-listener-create-rejections
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|DeregisterTargets|4xx->2xx|$.ErrorResponse
Issue-Key: elasticloadbalancing|DeregisterTargets|4xx->2xx|status
Issue-Key: elasticloadbalancing|CreateListener|2xx->4xx|$.CreateListenerResponse
Issue-Key: elasticloadbalancing|CreateListener|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 22d6cae3c899407f6fbf03ccf6052d07b4dbade2

# elasticloadbalancing ELBv2 request validation returns the wrong verdict on QuicServerId and CreateListener

> _Note: this issue was identified against the code base at commit `22d6cae3c899407f6fbf03ccf6052d07b4dbade2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeregisterTargets

## Description
2 causes, one family: ELBv2 request validation reaches the opposite verdict from AWS -- it accepts a request AWS rejects, and rejects a request AWS accepts. Each cause is in that operation's own validation.

Cause 1 of 2: DeregisterTargets accepts a QuicServerId that is not 18 characters.
AWS: Smithy TargetDescription.QuicServerId documents the format -- "The ID consists of the 0x prefix followed by 16 hexadecimal characters. Any letters must be lowercase." -- i.e. exactly 18 characters, and @length min 1 max 256 bounds it only loosely. A QUIC server ID of any other length is refused with HTTP 400, $.ErrorResponse.Error.Type 'Sender', Code 'ValidationError', Message "The QUIC server ID must be 18 characters" (the whole message is fixed text; it carries no request-derived values), plus a ResponseMetadata/RequestId.
Emulator: HTTP 200 with no ErrorResponse at all -- the deregistration is accepted.
Why: a client that relies on AWS validating the QUIC server ID silently gets a success for a target description AWS would never have accepted, so a malformed QUIC target id is written into state and no error path is ever exercised.
Fix: DeregisterTargets' input validation (the per-target QuicServerId length/format check), ahead of the target lookup.
Traces: deregister-targets-quic-server-id-length-bound#task#4.

Cause 2 of 2: CreateListener refuses a well-formed HTTP:80 forward listener.
AWS: Smithy CreateListener(LoadBalancerArn, DefaultActions required; Protocol -> ProtocolEnum, Port @range 1-65535) returns 200 with CreateListenerResult.Listeners.member carrying the new ListenerArn, the LoadBalancerArn, Protocol 'HTTP', Port '80' and the DefaultActions echoed back with the forward ForwardConfig (TargetGroups member with Weight and TargetGroupStickinessConfig.Enabled). None of the modeled refusals (InvalidConfigurationRequest, UnsupportedProtocol, TargetGroupNotFound, DuplicateListener, ...) apply to this request: the target group and load balancer exist and no listener occupies port 80.
Emulator: HTTP 400 with no CreateListenerResponse -- the create is refused. Hypothesis: the step runs after a sequence of deliberately invalid CreateListener attempts in the same fixture, so a rejection decision (or a port/listener reservation) from one of the refused attempts is leaking into the following valid create.
Why: the valid create after an error probe never succeeds, so no listener exists for the rest of the client's workflow and every dependent call (rules, target registration, traffic) fails -- an ALB cannot be stood up through this path.
Fix: CreateListener's handler/validation and the listener state it writes -- a refused create must leave no state behind and must not influence the next create.
Traces: elbv2err-listener-create-rejections#task#10.

## Evidence
- deregister-targets-quic-server-id-length-bound#task#4 (DeregisterTargets): expected HTTP 400 with $.ErrorResponse = {Error: {Type: 'Sender', Code: 'ValidationError', Message: 'The QUIC server ID must be 18 characters'}, RequestId: <shaped>}; got HTTP 200 and $.ErrorResponse missing.
- elbv2err-listener-create-rejections#task#10 (CreateListener): expected HTTP 200 with $.CreateListenerResponse.CreateListenerResult.Listeners.member {Protocol 'HTTP', Port '80', ListenerArn, LoadBalancerArn, DefaultActions.member.Type 'forward' with ForwardConfig.TargetGroups.member.Weight '1' and TargetGroupStickinessConfig.Enabled 'false'}; got HTTP 400 and $.CreateListenerResponse missing. (The ARNs and ids in the recording are per-run values; the required shape is a successful create echoing the requested protocol, port and forward action.)

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST ELBv2 awsQuery Action=DeregisterTargets&Version=2015-12-01 with a valid TargetGroupArn and Targets.member.1.QuicServerId of a length other than 18 (e.g. '0x0123'). Observe HTTP 200 instead of 400 ValidationError 'The QUIC server ID must be 18 characters'.
3. Create an application load balancer and a target group, issue a few invalid CreateListener calls against it (bad protocol/port/action), then issue a valid Action=CreateListener&Protocol=HTTP&Port=80 with a single forward DefaultAction to the target group. Observe HTTP 400 instead of a 200 CreateListenerResult.
4. Re-replay the fixture steps named in Issue-Step and Issue-Trace-Ids.
