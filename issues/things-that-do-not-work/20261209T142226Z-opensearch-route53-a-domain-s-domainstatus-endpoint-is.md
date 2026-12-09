Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain
Issue-Key: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain|run#17|AssertionError|assert re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", endpoint), (
Issue-Commit: de71afc6a04dccee2df36a0e919437496f95575b

# opensearch__route53: a domain's DomainStatus.Endpoint is published as a bare "host:port" address instead of a DNS host name, so the custom-endpoint CNAME lifecycle cannot be built on it

> _Note: this issue was identified against the code base at commit `de71afc6a04dccee2df36a0e919437496f95575b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the control plane publishes the domain's data-plane address in DomainStatus$Endpoint as an "address:port" pair rather than as a host name.
AWS: Smithy: DomainStatus$Endpoint targets ServiceUrl, documented as "The domain endpoint to which index and search requests are submitted. For example, search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com or doc-imdb-movies-oopcnjfn6u.eu-west-1.es.amazonaws.com" — a fully qualified DNS host name, with no port and no path; the same holds for the hosts in Endpoints and for EndpointV2. The requirement is the FORM (a dotted host name of ^[a-z0-9-]+(\.[a-z0-9-]+)+$, which a client can hand to a resolver, use as a CNAME record value and join an absolute request path onto); the particular labels and the opaque per-domain suffix are per-domain values, never part of the contract.
Emulator: publishes a bare host:port, e.g. '127.0.0.1:37845' — the authority of the per-domain listener it opened (see src/state/domains.rs, Domain::published_endpoint / plane_authority, and src/state/projections.rs published_domain_address, which deliberately publish the emulator's own authority instead of the AWS-shaped host).
Why: a client uses this member as the HOST it is documented to be. A value carrying a port cannot be used where AWS's contract puts it: it is not a legal CNAME/alias target, so a Route 53 record pointing a custom endpoint at the domain cannot be created at all; it cannot be placed in a URL host or an SRV/host header; a signer that derives the signing host from it signs the wrong host; and TLS/SNI against it is impossible. In this check the whole custom-endpoint DNS lifecycle (CNAME answers the domain endpoint, an unpublished name is NXDOMAIN) stops before its first DNS query.
Same family as the already-open ELBv2 findings 20261127T234518Z-ec2-elbv2-opensearch-an-internal-scheme-alb-s.md and 20261128T031516Z-ec2-elbv2-opensearch-an-internal-scheme-alb-s-406201.md (a load balancer's DNSName published as a bare host:port); neither of those covers the OpenSearch domain endpoint, which is a different service and member.
Fix: the endpoint publication in the opensearch crate's domain projection (Domain::published_endpoint and to_status in src/state/domains.rs, with the address builders in src/state/projections.rs) — DomainStatus$Endpoint, $EndpointV2 and the hosts in $Endpoints must each carry a port-less host name the emulator also resolves/serves, keeping listener ports and path-style addressing out of those members.
Traces: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain.

## Evidence
AssertionError: the domain endpoint '127.0.0.1:37845' is not a host name — the check read DomainStatus.Endpoint of a provisioned domain and held it to ^[a-z0-9-]+(\.[a-z0-9-]+)+$, the form ServiceUrl documents (search-<domain>-<suffix>.<region>.es.amazonaws.com). Expected: a dotted host name with no port. Got: a bare host:port authority (the host and port themselves vary per run and are not the requirement; the presence of a port and the absence of a host name are).

## Steps to Reproduce
1. CreateDomain a public domain (EngineVersion OpenSearch_2.19, one t3.small.search data node, 10 GiB gp3) and poll DescribeDomain until the domain is Created and not Processing.
2. Read DomainStatus.Endpoint: it must be a fully qualified host name with no port, as ServiceUrl documents, so that it can be used as the target of a Route 53 CNAME for the domain's custom endpoint.
3. Replay opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain to confirm the rest of the custom-endpoint DNS lifecycle then runs.
