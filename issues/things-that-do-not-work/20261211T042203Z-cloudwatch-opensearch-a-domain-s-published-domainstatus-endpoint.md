Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__opensearch.obs-opensearch-1-domain-metrics-track-cluster-health-and-documents cloudwatch__opensearch.obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only
Issue-Key: cloudwatch__opensearch.obs-opensearch-1-domain-metrics-track-cluster-health-and-documents|run#9|PublishedUrlRejected|base = ctx.endpoint_url(endpoint)
Issue-Key: cloudwatch__opensearch.obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only|run#9|PublishedUrlRejected|base = ctx.endpoint_url(endpoint)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 452fa99ea45ece474da47cb642b9ded43b8c1f5e

# cloudwatch__opensearch: a domain's published DomainStatus.Endpoint is an unserved 'search-<domain>-<id>.<region>.es.localhost' host, so neither AWS/ES metric check can reach the domain data plane

> _Note: this issue was identified against the code base at commit `452fa99ea45ece474da47cb642b9ded43b8c1f5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
1 cause (shared by 2 failing checks).

Cause 1 of 1: DescribeDomain/CreateDomain publish DomainStatus.Endpoint on a fabricated AWS-shaped DNS host that the emulator does not answer on, so every signed data-plane request to the domain is refused before it leaves the client.
Failing check ids: cloudwatch__opensearch.obs-opensearch-1-domain-metrics-track-cluster-health-and-documents, cloudwatch__opensearch.obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only

AWS: Smithy (opensearch, DomainStatus$Endpoint): "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On AWS the published Endpoint is a host that actually serves the OpenSearch REST API for that domain: a SigV4-signed ('es') GET https://<Endpoint>/_cluster/health answers 200 with the cluster-health document, and index/search/_count requests against it are served and are what move the AWS/ES metrics (ClusterStatus.green/.yellow/.red, Nodes, SearchableDocuments) the two checks then read from CloudWatch under dimensions ClientId=<account> and DomainName=<domain>. The requirement is reachability, not a particular hostname: whatever address the emulator publishes in Endpoint must be an address the emulator itself serves the domain's REST API on.

Emulator: the domain is reported Processing=false with Endpoint = search-<domain-name>-<random-suffix>.<region>.es.localhost. That host is not one of the emulator's own hosts, so the replay client refuses the request before any HTTP is attempted: `simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-xsvc-cwos-<id>.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. Both checks die at their first data-plane hop (_cluster/health), so no document is ever indexed and the AWS/ES cluster-health, Nodes and SearchableDocuments series are never exercised at all.

Why: a client follows DomainStatus.Endpoint to use the domain — that is the only address the API gives it. Pointed at a host nothing serves, every index, search, _count, _cluster/health and bulk request fails with a connection/name error, so the whole OpenSearch data plane is unusable and anything downstream of it (AWS/ES metric publication, alarms built on SearchableDocuments or ClusterStatus) never happens. The control plane reporting the domain as settled and active makes this indistinguishable from a healthy domain until the first data-plane call.

Fix: the opensearch domain state/serializer that mints DomainStatus.Endpoint (and the per-domain REST listener behind it) — Endpoint must be published as an address the emulator serves this domain's REST API on, and that listener must handle the SigV4 'es' data-plane requests. The same root cause is already filed for other service combinations, e.g. 20261210T235141Z-cloudwatch-opensearch-sns-sqs-...-the-opensearch-domain-endpoint-published-to.md (which owns the cloudwatch__opensearch__sns__sqs check), 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md and 20261211T001921Z-lambda-opensearch-s3-....md; none of them carries these two cloudwatch__opensearch replay keys, so this issue exists to cover them.

Traces: cloudwatch__opensearch.obs-opensearch-1-domain-metrics-track-cluster-health-and-documents, cloudwatch__opensearch.obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only.

## Evidence
Both checks: verdict mismatch, failing at the first signed data-plane hop.

Setup (both): CreateDomain(EngineVersion=OpenSearch_2.11, ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, AccessPolicies allowing es:* to arn:aws:iam::<account>:root), then poll DescribeDomain until Processing=false and Endpoint is present.

Expected (AWS): the returned Endpoint serves the domain; SigV4('es')-signed GET https://<Endpoint>/_cluster/health -> HTTP 200 with a body whose "status" is green/yellow/red; subsequent index/search requests succeed, and AWS/ES metrics ClusterStatus.green/.yellow/.red, Nodes and SearchableDocuments appear at period 60 under dimensions ClientId=<account>, DomainName=<domain>.

Actual (emulator), check obs-opensearch-1-domain-metrics-track-cluster-health-and-documents:
  File "context.py", line 724, in _published_target
  simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-xsvc-cwos-fe4904e06-ds1g9yi3lm65.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37043/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Actual (emulator), check obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only:
  simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-xsvc-cwos-aa18b1bb1-39fkagqg5di9.us-west-2.es.localhost (... same message, loopback port 45543 for that run)

The domain names, random suffixes and loopback ports are per-run values; the invariant is the published host pattern search-<domain>-<id>.<region>.es.localhost, which the emulator never serves.

## Steps to Reproduce
1. opensearch CreateDomain(DomainName=<name>, EngineVersion="OpenSearch_2.11", ClusterConfig={"InstanceType":"t3.small.search","InstanceCount":1}, EBSOptions={"EBSEnabled":true,"VolumeType":"gp3","VolumeSize":10}, AccessPolicies=<allow es:* to arn:aws:iam::<account>:root>).
2. Poll DescribeDomain(DomainName=<name>) until DomainStatus.Processing is false and DomainStatus.Endpoint is set. Observe Endpoint = search-<name>-<suffix>.<region>.es.localhost.
3. Send a SigV4-signed ('es', <region>) GET https://<Endpoint>/_cluster/health.
   Observed: the host is not an address the emulator serves — the request is refused before it is sent (PublishedUrlRejected / name-resolution failure).
   Expected: HTTP 200 with a cluster-health document.
4. Replay cloudwatch__opensearch.obs-opensearch-1-domain-metrics-track-cluster-health-and-documents and cloudwatch__opensearch.obs-opensearch-domain-metrics-listed-under-client-id-and-domain-name-only to confirm: once the Endpoint is served, both proceed to index documents and assert the AWS/ES series under ClientId/DomainName.
