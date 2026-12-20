Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Step: task#21
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-update-configuration-and-operations-role elasticbeanstalk-python-environment-runs-uploaded-version
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeEnvironments|2xx->2xx|$.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.EndpointURL
Issue-Key: elasticbeanstalk|UpdateEnvironment|2xx->2xx|$.UpdateEnvironmentResponse.UpdateEnvironmentResult.EndpointURL
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# EnvironmentDescription EndpointURL is published as a loopback host:port rather than a DNS endpoint

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironments

## Description
2 causes sharing one fault: every operation that returns an EnvironmentDescription publishes EndpointURL as a bare loopback address with a port instead of the DNS endpoint shape AWS returns. The fixture asserts the shape of this member (not a literal value), and the shape is what diverges — a host:port authority where AWS always returns a resolvable DNS name (the load balancer's DNS name for a load-balanced environment, or the instance's public DNS name for a single-instance one), with no port component.

Cause 1 of 2 — DescribeEnvironments.
AWS: Smithy: DescribeEnvironments returns EnvironmentDescriptionsMessage.Environments of EnvironmentDescription, whose EndpointURL member targets the EndpointURL string. Recorded behavior only: the recorded value is a DNS endpoint, which is why the fixture asserts it by shape rather than by literal value; the loopback-with-port form fails that shape assertion.
Emulator: EndpointURL is the emulator's own listener authority in <ipv4>:<port> form.
Why: a client that builds a request URL by concatenating a scheme and EndpointURL, or that resolves EndpointURL through DNS or puts it in a Host header, gets an unusable target: the IPv4 literal is not routable from outside the emulator host and the embedded port breaks any consumer that appends its own. Health checks and smoke tests that hit the published endpoint therefore cannot reach the environment at all.
Fix: the EnvironmentDescription serializer / the environment state that records the published endpoint — EndpointURL must be a DNS name with no port, consistent with the environment's CNAME.
Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#21 (cluster also covers task#23, task#27, task#29 of the same fixture and elasticbeanstalk-python-environment-runs-uploaded-version#task#24, task#25).

Cause 2 of 2 — UpdateEnvironment.
AWS: Smithy: UpdateEnvironment's output shape is EnvironmentDescription, carrying the same EndpointURL member. Recorded behavior only: a DNS endpoint, asserted by shape.
Emulator: the same <ipv4>:<port> authority in UpdateEnvironmentResult.EndpointURL.
Why: as cause 1 — and because UpdateEnvironment is the response a deploy pipeline reads immediately after a change, this is the first endpoint value most callers see.
Fix: the same EnvironmentDescription serializer path, so one change fixes both operations.
Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#22.

Note: open issues 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md, 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md, 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md and 20261215T212729Z-elasticbeanstalk-updateenvironment-publishes-an-environment-cname-on-an-elasticbeanstalk.md all discuss the CNAME/endpoint area, but the replay reports these two clusters as unowned (owned_by empty) — no open issue carries their replay key, so they are filed here with the fixture steps that exercise them.

## Evidence
Cause 1 (HTTP 200 vs 200) — $.DescribeEnvironmentsResponse.DescribeEnvironmentsResult.Environments.member.EndpointURL: value_mismatch, expected '<shaped-not-asserted>' (a DNS endpoint, shape-asserted), got '127.0.0.1:36101'. 6 steps affected across 2 fixtures.
Cause 2 (HTTP 200 vs 200) — $.UpdateEnvironmentResponse.UpdateEnvironmentResult.EndpointURL: value_mismatch, expected '<shaped-not-asserted>', got '127.0.0.1:36101'.
Smithy: EnvironmentDescription.EndpointURL -> com.amazonaws.elasticbeanstalk#EndpointURL (string); it is returned by CreateEnvironment, UpdateEnvironment, TerminateEnvironment and DescribeEnvironments, all of which share the EnvironmentDescription output shape.

## Steps to Reproduce
1. Replay elasticbeanstalk-environment-update-configuration-and-operations-role step task#21 — DescribeEnvironments for a Ready environment and inspect Environments.member.EndpointURL; it is an <ipv4>:<port> authority, not a DNS endpoint.
2. Replay the same fixture's step task#22 — UpdateEnvironment and inspect UpdateEnvironmentResult.EndpointURL; same form.
3. Confirm the value has no DNS name component and carries a port, which no AWS-returned EndpointURL does.
