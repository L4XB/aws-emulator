Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-vpc-endpoint-services
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-vpc-endpoint-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.privateDnsName
Issue-Related: 20261124T114924Z-ec2-describevpcendpointservices-servicedetailset-rows-are-minted-locally-missing.md
Issue-Related: 20261127T205235Z-ec2-describevpcendpointservices-rows-carry-minted-serviceids-and-omitted.md
Issue-Related: 20261128T004145Z-ec2-describevpcendpointservices-serves-a-divergent-aws-managed-endpoint.md
Issue-Commit: 05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4

# ec2 DescribeVpcEndpointServices answers a non-AWS DNS suffix and an incomplete service catalog

> _Note: this issue was identified against the code base at commit `05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEndpointServices

## Description
DescribeVpcEndpointServices answers 200 but the ServiceDetail records it serves are wrong in three independent ways. Three replay clusters, all on service=ec2|DescribeVpcEndpointServices|status=200->200, none owned by an open issue.

Cause 1 of 3: baseEndpointDnsNameSet announces a hostname in a domain the emulator does not own.
AWS: Smithy: ServiceDetail.BaseEndpointDnsNames -> ValueStringList (xmlName baseEndpointDnsNameSet, ec2QueryName BaseEndpointDnsNameSet), documented "The DNS names for the service." For an AWS-owned interface endpoint service the base endpoint DNS name is <service>.<region>.vpce.amazonaws.com - the fixed text is the ".<region>.vpce.amazonaws.com" suffix and the variable part is the service's short name taken from the serviceName the catalog entry describes.
Emulator: emits <service>.<region>.vpce.localhost, i.e. it substitutes the suffix ".vpce.localhost" for ".vpce.amazonaws.com" and so announces an address other than the one it is reached on (replay classifies this host_not_own).
Why: a client that builds an endpoint-specific DNS name from baseEndpointDnsName - which is the documented way to address an interface endpoint - resolves a localhost name and the connection goes nowhere, or worse, to the caller's own machine.
Fix: the DescribeVpcEndpointServices handler/serializer where the base endpoint DNS suffix is composed; it must keep the AWS suffix rather than rewriting it to the emulator's local host.
Traces: ec2-catalog-describe-vpc-endpoint-services#task#1 (cassandra-streams), ec2-catalog-describe-vpc-endpoint-services#task#3 (emr-service-cell01).

Cause 2 of 3: ServiceDetail omits payerResponsibility.
AWS: Smithy: ServiceDetail.PayerResponsibility -> enum PayerResponsibility (xmlName payerResponsibility, ec2QueryName PayerResponsibility), documented "The payer responsibility." The recording shows AWS returning payerResponsibility = ServiceOwner for an AWS-owned service.
Emulator: the member is absent from the serviceDetailSet item (missing, expected 'ServiceOwner', got None).
Why: a client that reports or branches on who pays for the endpoint's data processing reads a null for every service and cannot distinguish ServiceOwner from the alternative.
Fix: the DescribeVpcEndpointServices projection of a ServiceDetail (populate payerResponsibility from the catalog entry).
Traces: ec2-catalog-describe-vpc-endpoint-services#task#3.

Cause 3 of 3: the VPC endpoint service catalog is incomplete - whole services are absent from serviceNameSet/serviceDetailSet.
AWS: DescribeVpcEndpointServices with no filter returns the AWS-owned endpoint services available in the Region; the recording lists entries such as com.amazonaws.<region>.oam and com.amazonaws.<region>.observabilityadmin with their full ServiceDetail (availabilityZoneSet/availabilityZoneIdSet, serviceType Interface, supportedIpAddressTypeSet, privateDnsNameSet, vpcEndpointPolicySupported). Recorded behavior only for which services exist.
Emulator: returns neither the serviceNameSet entries nor the serviceDetailSet items for eight of the recorded services (serviceDetailSet.item[0]..item[7] and serviceNameSet.item[0]..item[7] all missing, got None).
Why: a client enumerating available endpoint services to let a user pick one, or asserting a service is endpoint-capable before CreateVpcEndpoint, concludes the service has no endpoint in the Region.
Fix: the static VPC endpoint service catalog behind the DescribeVpcEndpointServices handler (and the paging/filtering over it).
Traces: ec2-catalog-describe-vpc-endpoint-services#task#28.

Not filed: the serviceId values differ between the recording and the emulator (vpce-svc-0ee30985e06084f10 vs vpce-svc-2fd9d201a4db8d072). Both are well-formed generated ids, so that is a per-environment value and not a requirement.

## Evidence
Replay of simparity-wire-aws-v1; three unowned clusters, verdict mismatch, expected 200 / actual 200.

Fixture ec2-catalog-describe-vpc-endpoint-services step task#1 (representative):
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item: host_not_own (expected 'cassandra-streams.us-west-2.vpce.amazonaws.com', got 'cassandra-streams.us-west-2.vpce.localhost')

Fixture ec2-catalog-describe-vpc-endpoint-services step task#3:
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.payerResponsibility: missing (expected 'ServiceOwner', got None)
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item: host_not_own (expected 'emr-service-cell01.us-west-2.vpce.amazonaws.com', got 'emr-service-cell01.us-west-2.vpce.localhost')

Fixture ec2-catalog-describe-vpc-endpoint-services step task#28:
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[0]: missing (expected the full ServiceDetail for com.amazonaws.us-west-2.oam, got None)
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[1]: missing (expected the full ServiceDetail for com.amazonaws.us-west-2.observabilityadmin, got None)
  $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[2..7] and serviceNameSet.item[0..7]: missing

Smithy consulted: ServiceDetail.BaseEndpointDnsNames (ValueStringList, xmlName baseEndpointDnsNameSet), ServiceDetail.PayerResponsibility (enum PayerResponsibility, xmlName payerResponsibility).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
3. Representative: fixture ec2-catalog-describe-vpc-endpoint-services, step task#1 - POST / with Action=DescribeVpcEndpointServices (ec2Query) selecting the cassandra-streams service, and read $.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item: it ends in .vpce.localhost instead of .vpce.amazonaws.com.
4. Step task#3 of the same fixture: payerResponsibility is absent from the serviceDetailSet item.
5. Step task#28 of the same fixture: the unfiltered listing omits eight recorded services (oam, observabilityadmin, ...) from both serviceNameSet and serviceDetailSet.
