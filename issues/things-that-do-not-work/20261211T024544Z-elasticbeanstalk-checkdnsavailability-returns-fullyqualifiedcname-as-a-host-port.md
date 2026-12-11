Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-dns-availability-and-environment-discovery
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-dns-availability-and-environment-discovery
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|CheckDNSAvailability|2xx->2xx|$.CheckDNSAvailabilityResponse.CheckDNSAvailabilityResult.FullyQualifiedCNAME
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 200b5eea9d663e9ed9bd6ddba41bca7e4153265e

# elasticbeanstalk CheckDNSAvailability returns FullyQualifiedCNAME as a host:port/path URL instead of a DNS name (1 cause)

> _Note: this issue was identified against the code base at commit `200b5eea9d663e9ed9bd6ddba41bca7e4153265e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckDNSAvailability

## Description
ONE net-new root cause in the elasticbeanstalk emulator, grounded in the single wire divergence of this replay that the report marked neither stub-blocked nor OWNED (every other divergence in this sweep carries an owned_by pointing at an already-open issue). ONE cause must be closed before submitting.

Adjacent OPEN issues describe neighbouring ground but do NOT carry this replay key: 20261208T134727Z-elasticbeanstalk-checkdnsavailability-reports-a-cname-prefix-that-a.md is about the Available BOOLEAN being wrong (and FullyQualifiedCNAME being present at all) for a prefix that is still held after SwapEnvironmentCNAMEs, not about the FORM of the value when the prefix genuinely IS free; 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md, 20261204T112832Z-elasticbeanstalk-elastic-beanstalk-createenvironment-reports-a-cname-on-an.md, 20261209T002554Z-elasticbeanstalk-describe-responses-diverge-configuration-option-settings-and.md and 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md cover the CNAME/EndpointURL that CreateEnvironment / UpdateEnvironment / Describe* publish on an ENVIRONMENT resource, a different operation and a different serializer from the availability query. None of them covers the cause below.

Cause 1 of 1: CheckDNSAvailability answers HTTP 200 for a free prefix but serializes FullyQualifiedCNAME as a dialled authority plus an internal routing path rather than as a fully qualified domain name.

AWS: Smithy: CheckDNSAvailability input CheckDNSAvailabilityMessage{CNAMEPrefix -> DNSCnamePrefix, @required, @length 4..63}; output CheckDNSAvailabilityResultMessage{Available -> CnameAvailability (boolean), FullyQualifiedCNAME -> DNSCname @length 1..255}; errors: none modeled. The model documents FullyQualifiedCNAME as "The fully qualified CNAME to reserve when CreateEnvironment is called with the provided prefix" — i.e. the member is a DNS CNAME (a host name), which is also what makes it usable as the target CreateEnvironment will reserve. Recorded behavior: for an available prefix the response is HTTP 200 and FullyQualifiedCNAME is a dot-separated DNS name built as <CNAMEPrefix>.<region>.elasticbeanstalk.com — the fixed text is the literal ".elasticbeanstalk.com" suffix and the dot separators; the variable parts are the CNAMEPrefix taken verbatim from the request and the region the call was signed for. The particular prefix and region in the recording are per-run values and are not part of the requirement; the DNS-name SHAPE is.

Emulator: the step answers HTTP 200 (status matches) but FullyQualifiedCNAME is '127.0.0.1:35277/_aws/elasticbeanstalk/us-west-2/sim2real-probe-elasticbeanstalk-cname-cb581921' where AWS returns 'sim2real-probe-elasticbeanstalk-cname-cb581921.us-west-2.elasticbeanstalk.com'. The value is an <authority>:<port>/<path> URL fragment, not a host name: it carries a port, it carries path segments, and the prefix appears as the LAST path segment instead of the leftmost DNS label. The host/port digits themselves are per-environment and are not the finding — the finding is that the member is composed as an addressable URL instead of as a DNS name, so no value of this member in this environment can ever satisfy the member's contract in its current composition.

Why: FullyQualifiedCNAME is consumed as a DNS target. A client takes it and writes it into a Route 53 / external-DNS CNAME record, into a certificate SAN, or into an ingress/host config; a port and slashes make that record invalid and the write is rejected or silently wrong. Clients that pre-flight a prefix with CheckDNSAvailability and then compare the returned CNAME against the CNAME an environment later publishes (or against their own expected <prefix>.<region>.elasticbeanstalk.com) never match, so blue/green and DNS-cutover flows cannot confirm which hostname they are about to reserve. Code that merely splits the value on '.' to recover the prefix or the region gets the wrong labels.

Fix: the CheckDNSAvailability handler's response serializer must compose FullyQualifiedCNAME from the request's CNAMEPrefix and the request's region as a DNS name — leftmost label the prefix, then the region, then the elasticbeanstalk.com suffix — instead of reusing the emulator's data-plane endpoint builder that emits the dialled host:port and the internal /_aws/<service>/<region>/<name> routing path. Belongs in the CheckDNSAvailability handler/serializer of the elasticbeanstalk service, alongside whatever shared CNAME-composition helper the environment-publishing paths use (the sibling open issues above report the same host:port/path composition on the environment CNAME/EndpointURL members, so the helper is likely shared and fixing it in one place should be verified against both).

Traces: elasticbeanstalk-dns-availability-and-environment-discovery#task#2 (1 failing step).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 39 fixtures, 304 steps, 268 passed, 36 mismatched, 0 errored, 0 blocked, score 88.2%; emulator_up=true, bootstrap_signal=false. 21 divergence clusters, of which 20 carry a non-empty owned_by and were skipped; this is the 1 cluster with owned_by=[].

Cause 1 (1 step, affected_count=1).
[mismatch] fixture elasticbeanstalk-dns-availability-and-environment-discovery, step task#2, operation CheckDNSAvailability
  expected_status 200, actual_status 200
  $.CheckDNSAvailabilityResponse.CheckDNSAvailabilityResult.FullyQualifiedCNAME: value_mismatch
    expected 'sim2real-probe-elasticbeanstalk-cname-cb581921.us-west-2.elasticbeanstalk.com'
    got      '127.0.0.1:35277/_aws/elasticbeanstalk/us-west-2/sim2real-probe-elasticbeanstalk-cname-cb581921'

Expected (AWS): HTTP 200, FullyQualifiedCNAME = <CNAMEPrefix>.<region>.elasticbeanstalk.com — fixed text '.elasticbeanstalk.com' and the dot separators; CNAMEPrefix taken from the request, region from the signed request.
Actual (emulator): HTTP 200, FullyQualifiedCNAME = <dialled host>:<port>/_aws/elasticbeanstalk/<region>/<CNAMEPrefix>.

No other member of the response diverged and the status code matched on both sides, so this is purely the composition of the FullyQualifiedCNAME member. The host 127.0.0.1, the port 35277 and the generated prefix 'sim2real-probe-elasticbeanstalk-cname-cb581921' are per-run values and are NOT the requirement; the requirement is that the member is a dot-separated DNS name whose leftmost label is the requested prefix and which carries no port and no path segments. Smithy: CheckDNSAvailabilityResultMessage.FullyQualifiedCNAME -> DNSCname @length 1..255, documented "The fully qualified CNAME to reserve when CreateEnvironment is called with the provided prefix".

## Steps to Reproduce
Boot the emulator and point an AWS client at it (region us-west-2).

1. eb.check_dns_availability(CNAMEPrefix=P) for any prefix of length 4..63 that no environment currently holds (the fixture uses a freshly generated prefix).
2. Observe HTTP 200 with Available=true and FullyQualifiedCNAME='<emulator-host>:<port>/_aws/elasticbeanstalk/us-west-2/<P>'.
   Expected: HTTP 200 with FullyQualifiedCNAME='<P>.us-west-2.elasticbeanstalk.com' — a DNS name, no port, no '/' path segments, prefix as the leftmost label.
3. Assert the shape rather than one literal value: the returned value must contain no ':' and no '/', must end with '.elasticbeanstalk.com', and must start with '<P>.'; the region label must be the region the call was signed for.

Finally re-replay fixture elasticbeanstalk-dns-availability-and-environment-discovery, step task#2.
