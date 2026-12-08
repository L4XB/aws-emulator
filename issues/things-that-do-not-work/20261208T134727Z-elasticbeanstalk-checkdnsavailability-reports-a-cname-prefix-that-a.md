Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.e2e-swap-cnames-then-dns-check-flips
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.e2e-swap-cnames-then-dns-check-flips|run#30|AssertionError|assert dns1["Available"] is False, (
Issue-Commit: 7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9

# elasticbeanstalk CheckDNSAvailability reports a CNAME prefix that a live environment holds as Available=true (and still returns FullyQualifiedCNAME) after SwapEnvironmentCNAMEs (1 cause)

> _Note: this issue was identified against the code base at commit `7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckDNSAvailability

## Description
ONE net-new root cause in the elasticbeanstalk emulator, grounded in the single failing behavioral check of this replay that the suite marked neither ALREADY FILED nor OWNED. ONE cause must be closed before submitting.

Adjacent OPEN issues describe neighbouring ground but do NOT carry this check (the suite marked it neither ALREADY FILED nor OWNED, so no filed replay key matches it): 20261208T081338Z-elasticbeanstalk-4-net-new-causes-the-cname-in.md — its Cause 1 is about the VALUE of the fully qualified CNAME (CheckDNSAvailability/refusal-message composition disagreeing with the CNAME environments publish) and about a prefix that has been FREED by TerminateEnvironment correctly reporting Available=true; the cause below is the orthogonal defect that the Available BOOLEAN itself is wrong for a prefix that is still HELD, and that FullyQualifiedCNAME is emitted in the not-available case. 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md and 20261204T112832Z-elasticbeanstalk-elastic-beanstalk-createenvironment-reports-a-cname-on-an.md cover the published CNAME's shape and its premature publication, not the availability query. None of them covers the cause below.

Cause 1 of 1: after SwapEnvironmentCNAMEs exchanges the CNAMEs of two Ready environments, CheckDNSAvailability answers Available=true for BOTH swapped prefixes even though each is still held — now by the other environment — and it also returns FullyQualifiedCNAME in that not-available case.
AWS: Smithy: CheckDNSAvailability input CheckDNSAvailabilityMessage{CNAMEPrefix -> DNSCnamePrefix, @required, @length 4..63}; output CheckDNSAvailabilityResultMessage{Available -> CnameAvailability (boolean), FullyQualifiedCNAME -> DNSCname @length 1..255}; no modeled errors. The model documents Available as "Indicates if the specified CNAME is available: true: The CNAME is available. false: The CNAME is not available.", and FullyQualifiedCNAME as "The fully qualified CNAME to reserve when CreateEnvironment is called with the provided prefix". SwapEnvironmentCNAMEs(SourceEnvironmentName, DestinationEnvironmentName) -> Unit; it exchanges the two environments' CNAMEs, so each prefix stays held, only by the other environment. Recorded behavior: with two environments Ready on prefixes P1 and P2 and their CNAMEs swapped, CheckDNSAvailability(P1) and CheckDNSAvailability(P2) each answer HTTP 200 with Available=false, and the FullyQualifiedCNAME key is ABSENT from the response (measured on real AWS: absent, not empty, once a prefix is taken) — both members are modeled optional, so the not-available answer carries only Available=false.
Emulator: both calls answer HTTP 200 with Available=true and a populated FullyQualifiedCNAME, i.e. the response claims a prefix that a Ready environment is currently serving under is free to reserve. The swap itself is applied correctly — DescribeEnvironments reports each environment under the other's former CNAME, which is what the check asserts immediately before this — so the environments do hold both prefixes when CheckDNSAvailability says they are available. The status code is 200 on both sides; the divergence is the inverted Available boolean plus the presence of the FullyQualifiedCNAME member. The prefix strings, hostnames, ports and request ids in the replay are per-run values; the requirement is that a prefix held by any non-terminated environment answers Available=false with no FullyQualifiedCNAME member, and that SwapEnvironmentCNAMEs leaves both prefixes held. Hypothesis (neither the model nor the recording states which): either CheckDNSAvailability never consults the CNAME-reservation state and answers Available=true unconditionally, or SwapEnvironmentCNAMEs releases the reservation rows as it exchanges the CNAMEs — CreateEnvironment on an already-held prefix IS refused 400 InvalidParameterValue elsewhere in this replay, so reservation state does exist and is consulted on the create path.
Why: CheckDNSAvailability is the pre-flight a client runs before committing to a prefix. A client told a prefix is available writes it into DNS, certificates or deploy config and then issues CreateEnvironment, which refuses it as taken — the pre-flight and the create contradict each other. Blue/green flows that swap CNAMEs and then re-check both prefixes to decide which side is live read both as free and conclude neither environment holds its hostname. A client that reads FullyQualifiedCNAME only when Available is false-vs-true, or that branches on the member's presence as AWS's signal that a prefix is taken, takes the wrong branch every time.
Fix: the CheckDNSAvailability handler must resolve the prefix against the CNAME-reservation/environment state — any environment not in a terminated state holding that prefix makes it unavailable — and must serialize Available=false while OMITTING the FullyQualifiedCNAME member in that case; SwapEnvironmentCNAMEs must re-point the two reservations at the other environment rather than releasing them. Belongs in the CheckDNSAvailability handler and its serializer, and in the SwapEnvironmentCNAMEs handler and the shared environment/CNAME-reservation state module of the elasticbeanstalk service.
Traces: elasticbeanstalk.e2e-swap-cnames-then-dns-check-flips (1 failing check).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 173/184 passed; elasticbeanstalk 166/175 (9 failed, of which this 1 was marked neither ALREADY FILED nor OWNED).

Cause 1 (1 check).
[mismatch] elasticbeanstalk.e2e-swap-cnames-then-dns-check-flips
  check line 91: assert dns1["Available"] is False, (
  AssertionError: swapped CNAME prefix 'ebswc1-32ae6df104' reports available even though env2 now uses it: {'Available': True, 'FullyQualifiedCNAME': 'ebswc1-32ae6df104.us-west-2.elasticbeanstalk.com', 'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}

Expected (AWS): HTTP 200 with Available=false and NO FullyQualifiedCNAME member, for each of the two swapped prefixes.
Actual (emulator): HTTP 200 with Available=true and FullyQualifiedCNAME populated.

The check reached this assertion only after the preceding steps PASSED: both environments reached Status='Ready' with distinct CNAMEs, SwapEnvironmentCNAMEs returned successfully, and DescribeEnvironments then reported env1 under env2's former CNAME and env2 under env1's former CNAME. So both prefixes were demonstrably still held by Ready environments at the moment CheckDNSAvailability called them available. The second assertion of the same step (`assert "FullyQualifiedCNAME" not in dns1`) is unreached but is part of the same cause: the member must be absent whenever Available is false. The prefix 'ebswc1-32ae6df104' and the region/domain in the returned hostname are per-run/environment values and are not part of the requirement; the inverted boolean and the extra member are.

## Steps to Reproduce
Boot the emulator and point an AWS client at it (region us-west-2).

1. eb.create_application(ApplicationName=A).
2. Pick a solution stack from eb.list_available_solution_stacks(); provision (or adopt) an instance profile and service role.
3. eb.create_environment(ApplicationName=A, EnvironmentName=E1, SolutionStackName=<stack>, CNAMEPrefix=P1, OptionSettings=[aws:elasticbeanstalk:environment/EnvironmentType=SingleInstance, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, IamInstanceProfile, ServiceRole]) and the same for E2 with CNAMEPrefix=P2.
4. Poll eb.describe_environments until both E1 and E2 report Status='Ready'; record cname1 and cname2 (they must differ).
5. eb.swap_environment_cnames(SourceEnvironmentName=E1, DestinationEnvironmentName=E2) and poll until describe_environments reports E1 with cname2 and E2 with cname1 (this part already works).
6. eb.check_dns_availability(CNAMEPrefix=P1) -> observed 200 {'Available': True, 'FullyQualifiedCNAME': '<P1>...'}. Expected: 200 with Available=False and no 'FullyQualifiedCNAME' key.
7. eb.check_dns_availability(CNAMEPrefix=P2) -> same divergence. Expected: Available=False, no 'FullyQualifiedCNAME' key.

Also check the pre-swap state for the same defect: with E1 Ready on P1 and before any swap, eb.check_dns_availability(CNAMEPrefix=P1) must already answer Available=False with no FullyQualifiedCNAME — that distinguishes "CheckDNSAvailability ignores reservations" from "SwapEnvironmentCNAMEs releases them".

Finally re-replay elasticbeanstalk.e2e-swap-cnames-then-dns-check-flips.
