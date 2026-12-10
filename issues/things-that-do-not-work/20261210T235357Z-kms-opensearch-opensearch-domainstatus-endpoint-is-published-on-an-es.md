Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__opensearch.xsvc-opensearch-3-cmk-domain-echoes-key-grants-and-serves-search
Issue-Key: kms__opensearch.xsvc-opensearch-3-cmk-domain-echoes-key-grants-and-serves-search|run#28|PublishedUrlRejected|base = ctx.endpoint_url(endpoint)
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# opensearch: DomainStatus.Endpoint is published on an es.localhost host the emulator does not serve, so the domain data plane is unreachable

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the domain endpoint the emulator publishes names a host it does not serve, so no client can reach the domain's search/index data plane. Failing check: kms__opensearch.xsvc-opensearch-3-cmk-domain-echoes-key-grants-and-serves-search.

AWS: Smithy (amazonopensearchservice): DomainStatus.Endpoint is documented as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." It is an address the service actually answers on: a SigV4-signed ('es') HTTPS request to it reaches the cluster (index a document, refresh, _search) and returns the cluster's JSON. CreateDomain/DescribeDomain publish it once the domain stops Processing.

Emulator: DescribeDomain publishes Endpoint as a synthetic AWS-shaped hostname in the es.localhost suffix (replay saw https://search-<domain>-<hash>.<region>.es.localhost), which is not one of the emulator's own hosts and resolves/serves nothing. The harness refuses the published value before any data-plane call is attempted: simparity.published.PublishedUrlRejected: "endpoint_url was given https://search-sim2real-xk-2636467c22af-q5642vqmq8v2.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The emulator announced an address other than the one it is reached on. (The concrete domain name, hash, region and port in that message are per-run values; the requirement is that the announced host is one the emulator serves.)

Why: a client that follows the Endpoint it was given — the only documented way to address the cluster — cannot connect at all, so the whole encrypted-at-rest domain story is unverifiable: the CMK grants a domain holds on its KMS key cannot be correlated with a working cluster, and no document can be indexed or searched.

Fix: the opensearch domain state/serializer that mints DomainStatus.Endpoint (CreateDomain/DescribeDomain), plus the domain data-plane route: publish an address the emulator actually serves (its own host and port, a per-resource listener, or a path-addressed form) and answer SigV4 'es' index/search requests on it.

Related open issues that do NOT cover this check (the suite marked it neither ALREADY FILED nor OWNED): 20261127T234518Z-ec2-elbv2-opensearch-an-internal-scheme-alb-s.md and 20261128T031516Z-ec2-elbv2-opensearch-an-internal-scheme-alb-s-406201.md (an ALB DNSName, not the OpenSearch domain endpoint), 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md (omitted members, not an unreachable endpoint).

## Evidence
Expected (AWS): DescribeDomain on an active domain returns DomainStatus.Endpoint; a SigV4-signed ('es') HTTPS PUT/POST/GET to https://<Endpoint>/<index>... is served by the cluster (2xx with the cluster's JSON body).

Actual (emulator): DomainStatus.Endpoint is https://search-<name>-<hash>.<region>.es.localhost — a host the emulator does not serve. Replay detail:
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-xk-2636467c22af-q5642vqmq8v2.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:33343/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
The check never gets to its grant/search assertions because the published endpoint cannot be dialled.

## Steps to Reproduce
1. KMS CreateKey for encryption at rest.
2. opensearch CreateDomain with EngineVersion=OpenSearch_2.11, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, EncryptionAtRestOptions naming the CMK, and an account AccessPolicies document.
3. Poll DescribeDomain until DomainStatus.Processing is false and DomainStatus.Endpoint is present.
4. Send a SigV4 ('es') signed HTTPS request (e.g. PUT a document, then POST /_search) to https://<DomainStatus.Endpoint>/...: on AWS the cluster answers; on the emulator the published host is not one the emulator serves and the request cannot be completed.
Replay: kms__opensearch.xsvc-opensearch-3-cmk-domain-echoes-key-grants-and-serves-search
