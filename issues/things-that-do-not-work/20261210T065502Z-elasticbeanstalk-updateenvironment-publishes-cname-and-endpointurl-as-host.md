Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-environment-update-configuration-and-operations-role
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|UpdateEnvironment|2xx->2xx|$.UpdateEnvironmentResponse.UpdateEnvironmentResult.CNAME
Issue-Key: elasticbeanstalk|UpdateEnvironment|2xx->2xx|$.UpdateEnvironmentResponse.UpdateEnvironmentResult.EndpointURL
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56

# elasticbeanstalk UpdateEnvironment publishes CNAME and EndpointURL as host:port/path (1 cause)

> _Note: this issue was identified against the code base at commit `8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
ONE net-new cause in the elasticbeanstalk emulator. The cluster was reported with stub_path empty and owned_by empty, so no open issue carries its replay key.

Cause 1 of 1: the UpdateEnvironment response publishes the environment's CNAME and EndpointURL as a '<host>:<port>/<path>' string instead of a DNS-style address.
AWS: Smithy: UpdateEnvironment -> EnvironmentDescription, whose CNAME targets DNSCname ('The URL to the CNAME for this environment') alongside EndpointURL; CheckDNSAvailability's CNAMEPrefix is @length 4..63 and its FullyQualifiedCNAME is the name that prefix reserves. Recorded behavior (HTTP 200): CNAME is a dot-separated DNS name whose FIRST label is the CNAMEPrefix the environment was created with, followed by an environment label, the region and the Elastic Beanstalk domain — it contains no ':' and no '/', so the prefix is recoverable as CNAME.split('.')[0]. EndpointURL is likewise an address rather than a host:port plus a path (the fixture asserts its shape only).
Emulator: HTTP 200, but CNAME is '<host>:<port>/_aws/elasticbeanstalk/<region>/<cname-prefix>' — the prefix is the LAST path segment and the value carries a port separator and path separators a DNS name cannot hold — and EndpointURL is the same host:port/path form ('<host>:<port>/_aws/elasticbeanstalk/<region>/_environment/<environment-id>'). The loopback host, the port, and the generated prefix/environment id are per-run values and are NOT the requirement; the requirement is the dot-separated '<prefix>.<...>.<region>.<service-domain>' form, with port and path kept out of the published value and resolved at the listener instead.
Why: the CNAME is the environment's public identity and the only string a client has for building a DNS alias, setting a Host header, configuring a health check, or feeding the prefix back into CheckDNSAvailability/SwapEnvironmentCNAMEs. In host:port/path form the documented first dot-label is the first octet of a host literal, so every DNS and CNAME-swap workflow fails at its first step, and a client that treats EndpointURL as an endpoint host mis-parses it the same way. Because UpdateEnvironment is the response a client reads right after reconfiguring, it is also where the bad value is first cached.
Fix: the environment-address helper behind CreateEnvironment/UpdateEnvironment/SwapEnvironmentCNAMEs and the EnvironmentDescription serializer used by UpdateEnvironment must record and emit a dot-separated name whose first label is the request's CNAMEPrefix and that includes the region and the service domain, for both CNAME and EndpointURL; belongs in the elasticbeanstalk environment state module and the UpdateEnvironment response serializer. Related open issues name neighbouring ground but do not carry this step: 20261209T002554Z-elasticbeanstalk-describe-responses-diverge-configuration-option-settings-and.md covers the same form on the DescribeEnvironments keys only (the replay marked the DescribeEnvironments cluster owned by it and this UpdateEnvironment cluster owned_by: []), 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md is grounded in behavioral check ids, and 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md says EndpointURL is never published whereas here it IS published, in the wrong form.
Traces: elasticbeanstalk-environment-update-configuration-and-operations-role#task#22.

## Evidence
Fixture elasticbeanstalk-environment-update-configuration-and-operations-role, step task#22, UpdateEnvironment, expected status 200 / actual status 200, verdict mismatch:
- $.UpdateEnvironmentResponse.UpdateEnvironmentResult.CNAME: value_mismatch — expected a DNS name of the form '<cname-prefix>.<env-label>.<region>.elasticbeanstalk.com' (recorded: 'sim2real-probe-eb-c7c51993.eba-iy3pcxtf.us-west-2.elasticbeanstalk.com'), got '127.0.0.1:41409/_aws/elasticbeanstalk/us-west-2/sim2real-probe-eb-c7c51993'.
- $.UpdateEnvironmentResponse.UpdateEnvironmentResult.EndpointURL: value_mismatch — the fixture asserts shape only ('<shaped-not-asserted>'), and the emulator's value is '127.0.0.1:41409/_aws/elasticbeanstalk/us-west-2/_environment/e-9483c1eada', i.e. host:port plus a path rather than an address.
- The host, port, generated prefix/label and environment id above are per-run values; the diverging requirement is the dot-separated DNS form with no ':' or '/'.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>); eb.create_application_version(...); eb.create_environment(ApplicationName=<app>, EnvironmentName=<env>, CNAMEPrefix=<prefix>, SolutionStackName=<stack>, OptionSettings=[SingleInstance + IamInstanceProfile]); wait until Status='Ready'.
3. eb.update_environment(EnvironmentName=<env>, OptionSettings=[<any option change>]) -> 200.
4. Read CNAME and EndpointURL from the UpdateEnvironment response: both are '127.0.0.1:<port>/_aws/elasticbeanstalk/<region>/...' rather than a dot-separated DNS name; CNAME.split('.')[0] yields the first octet of the host literal instead of <prefix>.
5. Re-replay the wire corpus and confirm elasticbeanstalk-environment-update-configuration-and-operations-role#task#22 passes.
