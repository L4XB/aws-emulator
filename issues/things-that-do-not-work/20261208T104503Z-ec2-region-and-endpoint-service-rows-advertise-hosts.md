Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-mr-inv-describe-regions-enumerates-scenario-regions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-mr-inv-describe-regions-enumerates-scenario-regions ec2-mr-inv-describe-regions-rejects-unknown-region-name ec2-trajwire-lia-regions-name-mistakes-then-opt-in-route ec2-catalog-describe-vpc-endpoint-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeRegions|2xx->2xx|$.DescribeRegionsResponse.regionInfo.item[*].regionEndpoint
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.privateDnsNameSet.item.privateDnsName
Issue-Related: 20261127T205235Z-ec2-describevpcendpointservices-rows-carry-minted-serviceids-and-omitted.md
Issue-Related: 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# ec2 region and endpoint-service rows advertise hosts the emulator does not serve

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRegions

## Description
Four net-new clusters, all 200 -> 200, in which ec2 read paths put a hostname in the response that the emulator does not answer on. The replay classifies each as host_not_own: the emulator announced an address other than the one it is reached on, so a client that follows the advertised host leaves the emulator entirely. All four report owned_by=[] and stub_path="". The open issue 20261111T001230Z-ec2-describe-and-create-responses-omit-modeled-members.md covers the same class of fault and owns a different DescribeRegions cluster (ec2-account-and-instance-type-metadata#task#2), and 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md plus 20261128T004145Z-ec2-describevpcendpointservices-serves-a-divergent-aws-managed-endpoint.md describe the endpoint-service catalog; none of them carries the replay keys below.

Cause 1 of 4: DescribeRegions fills regionEndpoint with the public AWS host for every row.
AWS: Smithy Region.Endpoint (xmlName regionEndpoint, ec2QueryName RegionEndpoint) is documented "The Region service endpoint" - the host a client should then call for that region. The recording does not pin a literal host for these rows (the fixture marks the value shaped-not-asserted), so the requirement is structural: the endpoint must be an address the responder actually serves for that region.
Emulator: it emits the real AWS service hosts - ec2.ap-northeast-1.amazonaws.com, ec2.ap-northeast-2.amazonaws.com, ec2.ap-northeast-3.amazonaws.com and so on - which the emulator does not serve and cannot be reached on.
Why: regionEndpoint is a redirect. A client that enumerates regions and then addresses each region's endpoint is sent to the real AWS (or to a name that does not resolve in the test environment) instead of back to the emulator, so every follow-up call escapes the emulated account or fails outright.
Fix: the DescribeRegions handler's row projection - derive regionEndpoint from the endpoint the emulator is serving on for that region rather than from a hard-coded amazonaws.com template.
Traces: ec2-mr-inv-describe-regions-enumerates-scenario-regions#task#1 (cluster also covers that fixture's task#3 and ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#1 and #task#5, and ec2-trajwire-lia-regions-name-mistakes-then-opt-in-route#task#4).

Cause 2 of 4: the same operation emits regionEndpoint on a projection where the recording carries none.
AWS: in this step the recorded rows have no regionEndpoint member at all (expected None for all 17 rows) - the response shape for this request carries the region name and opt-in status without an endpoint.
Emulator: every row still gets ec2.<regionName>.amazonaws.com, so 17 members appear that the recording does not have, each one a host the emulator does not serve.
Why: a client reading an endpoint that AWS omits will route to it; here that routing target is both unasserted by AWS and unreachable on the emulator.
Fix: the DescribeRegions handler's row projection must only emit regionEndpoint where the operation's recorded projection includes it, and then with its own reachable host.
Traces: ec2-mr-inv-describe-regions-enumerates-scenario-regions#task#2.

Cause 3 of 4: the endpoint is taken from the request's region instead of each row's region.
AWS: Region.Endpoint belongs to the row it sits in, so the endpoint for the ap-southeast-7 row is that region's own service endpoint (recorded as ec2.ap-southeast-7.amazonaws.com).
Emulator: the ap-southeast-7 row carries ec2.us-west-2.amazonaws.com - the endpoint of the region the request was addressed to - so the row is internally inconsistent: its regionName and its endpoint name different regions.
Why: a client that picks a region from the list and dials its endpoint is silently sent to a different region's service, which is worse than an unreachable host because the call appears to succeed against the wrong region.
Fix: the DescribeRegions handler's row projection - compute the endpoint per row from that row's region name (and from the emulator's own serving host, per cause 1).
Traces: ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#4.

Cause 4 of 4: DescribeVpcEndpointServices publishes PrivateLink DNS names under a '.vpce.localhost' suffix.
AWS: Smithy ServiceDetail.BaseEndpointDnsNames (xmlName baseEndpointDnsNameSet) is documented "The DNS names for the service"; the recording shows the AWS-managed service's base endpoint DNS name as <service-cell>.<region>.vpce.amazonaws.com - fixed suffix '.vpce.amazonaws.com' with the service-cell and region taken from the service's catalog row.
Emulator: it serves <service-cell>.<region>.vpce.localhost, replacing the public suffix with 'localhost'; the same row's privateDnsName / privateDnsNameSet entries are also flagged as hosts the emulator does not serve.
Why: these names are what a client resolves or validates when creating an interface endpoint; a '.localhost' suffix neither matches the service's real DNS contract (so endpoint-name validation and TLS/SNI checks fail) nor points at the emulator's own data listener, so PrivateLink wiring built from this response cannot work either way. (The serviceId difference in the same cluster is a minted per-run identifier and is not claimed as a requirement here.)
Fix: the DescribeVpcEndpointServices handler's serviceDetail projection / endpoint-service catalog data - emit the modeled DNS-name suffix for the service and region instead of substituting localhost.
Traces: ec2-catalog-describe-vpc-endpoint-services#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1, all four clusters expected_status 200 / actual_status 200, verdict mismatch with per-field classification host_not_own:

Cause 1 - ec2-mr-inv-describe-regions-enumerates-scenario-regions#task#1 (DescribeRegions, affected_count 5):
  $.DescribeRegionsResponse.regionInfo.item[0].regionEndpoint: host_not_own (expected '<shaped-not-asserted>', got 'ec2.ap-northeast-1.amazonaws.com')
  item[1]: got 'ec2.ap-northeast-2.amazonaws.com'; item[2]: got 'ec2.ap-northeast-3.amazonaws.com'
  other members of the cluster: ec2-mr-inv-describe-regions-enumerates-scenario-regions#task#3, ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#1 and #task#5, ec2-trajwire-lia-regions-name-mistakes-then-opt-in-route#task#4

Cause 2 - ec2-mr-inv-describe-regions-enumerates-scenario-regions#task#2 (DescribeRegions):
  $.DescribeRegionsResponse.regionInfo.item[0..16].regionEndpoint: host_not_own (expected None, got 'ec2.ap-northeast-1.amazonaws.com', 'ec2.ap-northeast-2.amazonaws.com', ... 'ec2.us-east-1.amazonaws.com', 'ec2.us-east-2.amazonaws.com', ...) - 17 members emitted where the recording has none

Cause 3 - ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#4 (DescribeRegions):
  $.DescribeRegionsResponse.regionInfo.item[33].regionEndpoint: host_not_own (expected 'ec2.ap-southeast-7.amazonaws.com', got 'ec2.us-west-2.amazonaws.com') - the row's endpoint names the request's region, not the row's

Cause 4 - ec2-catalog-describe-vpc-endpoint-services#task#3 (DescribeVpcEndpointServices):
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item: host_not_own (expected 'emr-service-cell01.us-west-2.vpce.amazonaws.com', got 'emr-service-cell01.us-west-2.vpce.localhost')
  $...serviceDetailSet.item.privateDnsName and privateDnsNameSet.item.privateDnsName: host_not_own ('emr-service-cell01.us-west-2.api.aws')
  (the same cluster also reports a serviceId difference, a minted per-run id, not claimed here)

Model references used: Smithy com.amazonaws.ec2#Region.Endpoint (xmlName regionEndpoint, doc "The Region service endpoint"); com.amazonaws.ec2#ServiceDetail.BaseEndpointDnsNames (xmlName baseEndpointDnsNameSet, doc "The DNS names for the service"), ServiceDetail.PrivateDnsName / PrivateDnsNames. Neither DescribeRegions nor DescribeVpcEndpointServices declares modeled errors.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1 (representative): fixture ec2-mr-inv-describe-regions-enumerates-scenario-regions step task#1 - DescribeRegions; every regionInfo row's regionEndpoint is an ec2.<region>.amazonaws.com host the emulator does not serve.
4. Cause 2: same fixture, task#2 - the recorded rows carry no regionEndpoint; the emulator emits one per row.
5. Cause 3: ec2-mr-inv-describe-regions-rejects-unknown-region-name#task#4 - the ap-southeast-7 row carries the us-west-2 endpoint.
6. Cause 4: ec2-catalog-describe-vpc-endpoint-services#task#3 - DescribeVpcEndpointServices baseEndpointDnsNameSet ends in '.vpce.localhost' instead of the service's modeled DNS suffix.
