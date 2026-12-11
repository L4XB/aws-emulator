Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden
Issue-Key: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden|_native_request#11|PublishedUrlRejected|url, _ = ctx.endpoint_route(host)
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 11cfc0441a9b9ee04223c0117f46ea9af8831efc

# iam__opensearch__sts: the domain Endpoint published to the unmapped-IAM-role check is an unserved '*.es.localhost' host, so the data-plane authorization verdict is never reached

> _Note: this issue was identified against the code base at commit `11cfc0441a9b9ee04223c0117f46ea9af8831efc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: CreateDomain/DescribeDomain publish DomainStatus.Endpoint on a host the emulator does not serve, so the SigV4 data-plane search that is supposed to be refused for an unmapped IAM role can never be sent. Failing check: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden.

AWS: Smithy (com-amazonaws-opensearch-amazonopensearchservice) models DomainStatus$Endpoint as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On real AWS that host resolves and answers the OpenSearch REST protocol over HTTPS with SigV4 (service 'es'). A role that is not mapped on the domain is refused there by the domain itself, not by the control plane: HTTP 403 with an OpenSearch error body whose error.type is 'security_exception' (the check's ERROR_TYPE), the reason naming the principal that was refused and the permission/index it lacked — fixed text from OpenSearch's security plugin, variable parts taken from the signing principal and the requested index. Whatever host the provider announces must be the host that serves the domain.

Emulator: Endpoint is published as 'search-<domain-name>-<id>.<region>.es.localhost' (recorded example 'search-sim2real-x1-2d6d641b7081-qymtjzg9wme8.us-west-2.es.localhost'; 'search-' prefix plus '<region>.es.localhost' suffix is the template, the per-run name and id are not). The emulator does not serve that host, so opening a TLS socket to it is refused before any request: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-x1-2d6d641b7081-qymtjzg9wme8.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. No 403, no security_exception, no verdict.

Why: a client cannot distinguish "authorized" from "refused" on this emulator, because it cannot reach the domain at all. Fine-grained/IAM access control on the OpenSearch data plane is untestable, and an application that wires an IAM role to a domain endpoint and expects a 403 for an unmapped role instead gets a name-resolution/connect failure, which is a different and unhandled error class.

Fix: the endpoint computation behind CreateDomain/DescribeDomain in the opensearch service handler must publish one of the emulator's own serving addresses (host:port, or a per-resource listener), and an OpenSearch REST data-plane route must be bound behind it that authorizes the SigV4 principal against the domain's access policy and refuses an unmapped role with 403 / error.type 'security_exception'. Related already-filed instances of the same endpoint defect under other service headings: 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md and 20261211T001921Z-lambda-opensearch-s3-opensearch-every-lambda-opensearch-s3-check-is-cut.md; neither carries this check's replay key.

Traces: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden, cut at ctx.endpoint_route on the published host (context.py:708 -> _published_target, context.py:724).

## Evidence
Expected (AWS): after CreateDomain, DescribeDomain's DomainStatus.Endpoint serves the domain; a SigV4 search signed by an IAM role that is not mapped on the domain returns HTTP 403 with an OpenSearch error body of error.type 'security_exception' naming the refused principal and the index.

Actual (emulator): Endpoint = 'search-sim2real-x1-2d6d641b7081-qymtjzg9wme8.us-west-2.es.localhost'; routing to it is refused — 'simparity.published.PublishedUrlRejected: ... its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37713/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. No HTTP status or error body is produced at all. (The host, port, domain name and id differ per run and are not requirements; the 'search-...<region>.es.localhost' shape is.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Create an IAM role with es:ESHttp* on arn:aws:es:<region>:<account>:domain/<domain>/*, and CreateDomain (OpenSearch_2.11, t3.small.search x1, gp3 10GiB, EnforceHTTPS).
3. Read DomainStatus.Endpoint from DescribeDomain once Processing=false.
4. AssumeRole the unmapped role and send a SigV4-signed (service 'es') GET/POST search to https://<Endpoint>/<index>/_search.
5. Observe the published host 'search-<domain>-<id>.<region>.es.localhost' is not served by the emulator, so the socket cannot be opened and no 403/security_exception is ever returned.
