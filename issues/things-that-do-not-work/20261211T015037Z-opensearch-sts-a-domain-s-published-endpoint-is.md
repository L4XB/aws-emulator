Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch__sts.index-scoped-multi-get-against-missing-index-rejected opensearch__sts.multi-get-answers-found-and-missing-ids-in-request-order
Issue-Key: opensearch__sts.index-scoped-multi-get-against-missing-index-rejected|run#2|PublishedUrlRejected|base = ctx.endpoint_url(_wait_searchable(ctx, domain))
Issue-Key: opensearch__sts.multi-get-answers-found-and-missing-ids-in-request-order|run#2|PublishedUrlRejected|base = ctx.endpoint_url(_wait_searchable(ctx, domain))
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 11cfc0441a9b9ee04223c0117f46ea9af8831efc

# opensearch__sts: a domain's published Endpoint is an unserved 'search-<domain>-<id>.<region>.es.localhost' host, so no _mget data-plane check can reach the domain

> _Note: this issue was identified against the code base at commit `11cfc0441a9b9ee04223c0117f46ea9af8831efc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: CreateDomain/DescribeDomain publish DomainStatus.Endpoint as a hostname the emulator does not serve, so every OpenSearch REST data-plane request against a created domain is refused before a byte is sent. Failing checks: opensearch__sts.index-scoped-multi-get-against-missing-index-rejected, opensearch__sts.multi-get-answers-found-and-missing-ids-in-request-order.

AWS: Smithy (com-amazonaws-opensearch-amazonopensearchservice) models DomainStatus$Endpoint as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On real AWS the value DescribeDomain/CreateDomain returns is a resolvable host that answers the OpenSearch REST protocol over HTTPS with SigV4 (service name 'es'): a GET/POST of '/<index>/_mget' or '/_mget' on that host returns an OpenSearch JSON body — 200 with a 'docs' array in request order, each entry carrying 'found': true/false, and 404 with an 'error' object of type 'index_not_found_exception' when the named index does not exist. The published endpoint is therefore part of the contract: whatever host the provider announces must be the host that serves the domain.

Emulator: the published Endpoint is of the form 'search-<domain-name>-<id>.<region>.es.localhost' (recorded examples: 'search-sim2real-mget-3db5216a7304-yhzll7vyb3kd.us-west-2.es.localhost', 'search-sim2real-mgetx-6a7bdae6d115-ahns0hbafhvz.us-west-2.es.localhost'; the 'search-' prefix, the '<region>.es.localhost' suffix and the per-run name/id are the template, the literal names are not requirements). That host is not one of the emulator's own hosts and resolves to nothing the emulator listens on, so the harness refuses to route to it: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-...-....us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. No _mget request is ever issued, so neither the found/missing ordering nor the missing-index refusal reaches a verdict.

Why: a client that does exactly what the API tells it to — take DomainStatus.Endpoint and send index/search/_mget/_bulk traffic there — cannot talk to the domain at all. Every OpenSearch data-plane behaviour on the emulator is unreachable, not merely wrong, and the control plane looks healthy while the domain is a dead address.

Fix: the endpoint computation behind CreateDomain/DescribeDomain in the opensearch service handler (DomainStatus.Endpoint, and Endpoints/EndpointV2 where populated) must publish an address the emulator actually serves — its own host and port, or a per-resource listener — and an OpenSearch REST data-plane route must be bound behind it so '/<index>/_doc/<id>', '/<index>/_mget' and '/_mget' answer. This is the same root cause already filed for other service combinations (e.g. 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md, 20261210T235357Z-kms-opensearch-opensearch-domainstatus-endpoint-is-published-on-an-es.md, 20261211T003738Z-opensearch-s3-the-opensearch-domain-endpoint-is-published.md); none of those carries these two replay keys.

Traces: the two checks named above, both cut at ctx.endpoint_route on the published host (context.py:708 -> _published_target, context.py:724).

## Evidence
Expected (AWS): DescribeDomain/CreateDomain return a DomainStatus.Endpoint that serves the domain's REST API; a SigV4-signed POST to 'https://<endpoint>/<index>/_mget' returns 200 with a 'docs' array in request order (each entry 'found': true or false), and an _mget scoped to a non-existent index returns 404 with error.type 'index_not_found_exception'.

Actual (emulator): Endpoint is published as 'search-sim2real-mget-3db5216a7304-yhzll7vyb3kd.us-west-2.es.localhost' / 'search-sim2real-mgetx-6a7bdae6d115-ahns0hbafhvz.us-west-2.es.localhost' — a host the emulator does not serve. Routing to it is refused: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-mget-3db5216a7304-yhzll7vyb3kd.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42245/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. Zero data-plane bytes exchanged; no status, docs array or error object is ever produced. (Host/port/name/id values differ per run and are not requirements.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. CreateDomain with EngineVersion OpenSearch_2.11, ClusterConfig {t3.small.search, InstanceCount 1, DedicatedMasterEnabled false, ZoneAwarenessEnabled false}, EBSOptions {EBSEnabled true, gp3, 10}.
3. Wait for Processing=false and read DomainStatus.Endpoint from DescribeDomain.
4. SigV4-sign (service 'es') and send POST https://<Endpoint>/<index>/_mget and POST https://<Endpoint>/_mget.
5. Observe the Endpoint host is 'search-<domain>-<id>.<region>.es.localhost', which the emulator does not serve, so the request cannot be routed and no OpenSearch response is returned.
