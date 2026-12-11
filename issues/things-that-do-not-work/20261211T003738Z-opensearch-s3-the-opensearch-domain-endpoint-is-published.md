Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch__s3.snapshot-writes-objects-under-the-declared-base-path-and-delete-removes-them
Issue-Key: opensearch__s3.snapshot-writes-objects-under-the-declared-base-path-and-delete-removes-them|run#5|PublishedUrlRejected|base = ctx.endpoint_url(_wait_searchable(ctx, domain))
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# opensearch__s3: the OpenSearch domain Endpoint is published on an unserved '*.es.localhost' host, so the S3 snapshot-repository lifecycle cannot be driven

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the OpenSearch domain data-plane endpoint the emulator publishes is not an address the emulator serves, so the snapshot repository / snapshot / restore REST calls that live only on the domain data plane can never be issued.

AWS:      DomainStatus.Endpoint is documented in the Smithy model as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain" (Smithy: com.amazonaws.opensearch#DomainStatus$Endpoint -> ServiceUrl). Manual snapshots to S3 are registered and taken only through that data plane — PUT /_snapshot/<repo> with an s3 repository type and a base_path, PUT /_snapshot/<repo>/<snapshot>, DELETE /_snapshot/<repo>/<snapshot> — there is no control-plane API for them. So the published Endpoint host must resolve and be served. No error is modeled or recorded for this path; recorded behavior only for the refusal.

Emulator: Endpoint is minted as a synthetic host in the private 'es.localhost' namespace, of the form 'search-<domain-name>-<random-suffix>.<region>.es.localhost' (one run published 'https://search-sim2real-behav-os-e22314ad35-xpxbbuivxmrr.us-west-2.es.localhost'; labels and suffix vary per run and are not part of the requirement). Nothing listens on that host; the harness refuses the address before sending anything: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-<domain>-<suffix>.<region>.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'.

Why:    a client cannot register an S3 snapshot repository, take a snapshot, or verify that snapshot objects land under the declared base_path and are removed when the snapshot is deleted. The entire manual-snapshot-to-S3 integration is unreachable even though the control plane reports a healthy domain.

Fix:     the opensearch domain state and the DomainStatus serializer that mint Endpoint must publish a host the emulator serves, and a domain data-plane listener must answer the OpenSearch REST surface — including the _snapshot repository and snapshot endpoints — on that published address.

Traces:  the failing check under '### opensearch__s3' listed in trace_ids. The same symptom is filed under other service headings and those issues do not cover this one: 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md, 20261210T235357Z-kms-opensearch-opensearch-domainstatus-endpoint-is-published-on-an-es.md, 20261210T235141Z-opensearch-sns-sqs-opensearch-a-domain-s-published-endpoint-is-an.md.

## Evidence
Expected: DescribeDomain publishes an Endpoint host the emulator serves; PUT https://<Endpoint>/_snapshot/<repo> registers the s3 repository, PUT /_snapshot/<repo>/<snap> writes snapshot objects under the declared base_path in the bucket, and DELETE /_snapshot/<repo>/<snap> removes them.

Actual: Endpoint is 'search-<domain>-<suffix>.<region>.es.localhost' and is not served:
  simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-behav-os-e22314ad35-xpxbbuivxmrr.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:41893/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
(host labels and the loopback port differ per run; the requirement is that the published host is served.)

Failure raised at context.py endpoint_route -> _published_target, before any snapshot call.

## Steps to Reproduce
1. CreateDomain and wait until it is active; create an S3 bucket and a role the domain can assume for snapshots.
2. DescribeDomain and read DomainStatus.Endpoint.
3. PUT https://<Endpoint>/_snapshot/<repo> with {"type":"s3","settings":{"bucket":<bucket>,"base_path":<prefix>,"role_arn":<role>}}.
Observed: the published host is 'search-<domain>-<suffix>.<region>.es.localhost', which the emulator does not serve; the request has no reachable destination.
Expected: the published host is served and the _snapshot registration is answered.
