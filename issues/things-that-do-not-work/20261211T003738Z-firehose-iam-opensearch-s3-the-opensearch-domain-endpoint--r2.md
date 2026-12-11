Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-indexes-only-conforming-documents firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3 firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-indexes-only-conforming-documents|_native_request#18|PublishedUrlRejected|url, _ = ctx.endpoint_route(host)
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3|_native_request#18|PublishedUrlRejected|url, _ = ctx.endpoint_route(host)
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3|_native_request#20|PublishedUrlRejected|url, _ = ctx.endpoint_route(host)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# firehose__iam__opensearch__s3: the OpenSearch domain Endpoint is published on an unserved '*.es.localhost' host, so no Firehose-to-OpenSearch delivery check can read the index

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the OpenSearch domain data-plane endpoint the emulator publishes is not an address the emulator serves, so the Firehose FGAC delivery checks cannot verify what was indexed or what was routed to the S3 backup.

AWS:      DomainStatus.Endpoint is documented in the Smithy model as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain" (Smithy: com.amazonaws.opensearch#DomainStatus$Endpoint -> ServiceUrl). On AWS that host resolves and serves the OpenSearch REST data plane, so a client reads Endpoint from DescribeDomain and then queries '/<index>/_search' and '/<index>/_mapping' over SigV4 to observe which documents a Firehose delivery stream indexed. The model and the recording state no error for this path — the only requirement is that the published address is one the service answers on (recorded behavior only for the refusal).

Emulator: Endpoint is minted as a synthetic host in the private 'es.localhost' namespace of the form 'search-<domain-name>-<random-suffix>.<region>.es.localhost' (observed values such as 'https://search-sim2real-x1-f9e0da3d6872-l63ypg1r104a.us-west-2.es.localhost' — the labels and suffix vary per run and are not part of the requirement). No listener answers on that host, and the replay harness refuses it before any request leaves: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-<domain>-<suffix>.<region>.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'.

Why:    a client that configures a Firehose delivery stream with an AmazonopensearchserviceDestinationConfiguration and then reads the domain to confirm delivery cannot reach the domain at all. Strict-mapping behavior (conforming documents indexed, mapping conflicts routed to the S3 backup prefix) and the fine-grained-access-control denial path (an unmapped role delivering everything to S3) are all unobservable, and a genuine authorization refusal cannot be distinguished from an unreachable address.

Fix:     the opensearch domain state and the DomainStatus serializer that mint Endpoint must publish a host the emulator serves, and a domain data-plane listener must answer the OpenSearch REST surface (_search, _mapping, _bulk) on that published address.

Traces:  the 3 failing checks under '### firehose__iam__opensearch__s3' listed in trace_ids. The same symptom is filed under other service headings and those issues do not cover this one: 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md, 20261210T235357Z-kms-opensearch-opensearch-domainstatus-endpoint-is-published-on-an-es.md, 20261210T235017Z-cloudwatch-iam-lambda-logs-opensearch-s3-the-opensearch--r2.md.

## Evidence
Expected: DescribeDomain publishes an Endpoint host the emulator serves; GET https://<Endpoint>/<index>/_search returns the documents Firehose indexed, and GET /<index>/_mapping returns the strict mapping that caused non-conforming records to be routed to the S3 backup prefix.

Actual: Endpoint is 'search-<domain>-<suffix>.<region>.es.localhost'. The harness refuses the address:
  simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-x1-f9e0da3d6872-l63ypg1r104a.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40907/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
(host labels and the loopback port differ per run; the requirement is that the published host is served.)

Same failure, same stack frame (context.py endpoint_route -> _published_target), on all 3 checks.

## Steps to Reproduce
1. CreateDomain (OpenSearch_2.11, single t3.small.search node, FGAC enabled) and wait until it is active.
2. DescribeDomain and read DomainStatus.Endpoint.
3. Create a Firehose delivery stream with an OpenSearch destination pointing at that domain plus an S3 backup, PutRecordBatch a mix of conforming and mapping-conflicting documents.
4. GET https://<Endpoint>/<index>/_search to see which documents were indexed.
Observed: step 4 has no reachable host — the published 'search-...es.localhost' name is not served by the emulator.
Expected: the published host is served and answers the _search query.
