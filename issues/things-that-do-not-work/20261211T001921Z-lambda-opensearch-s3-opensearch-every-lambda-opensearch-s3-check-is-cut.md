Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__opensearch__s3.cli-lambda-role-policy-detach-blocks-opensearch-access-negative lambda__opensearch__s3.cli-s3-put-object-triggers-lambda-opensearch-index-verify lambda__opensearch__s3.cli-update-lambda-env-opensearch-endpoint-verify lambda__opensearch__s3.deploy-lambda-opensearch-s3-stack-positive lambda__opensearch__s3.deploy-lambda-role-missing-opensearch-policy-denied lambda__opensearch__s3.deploy-opensearch-domain-policy-restricts-lambda-denied lambda__opensearch__s3.deploy-s3-notification-lambda-opensearch-pipeline-positive lambda__opensearch__s3.lambda-sdk-opensearch-bulk-index-positive lambda__opensearch__s3.lambda-sdk-opensearch-delete-index-positive lambda__opensearch__s3.lambda-sdk-opensearch-domain-access-policy-denies-negative lambda__opensearch__s3.lambda-sdk-opensearch-index-document-positive lambda__opensearch__s3.lambda-sdk-opensearch-missing-permission-negative lambda__opensearch__s3.lambda-sdk-opensearch-search-query-positive lambda__opensearch__s3.lambda-sdk-opensearch-update-document-positive lambda__opensearch__s3.s3-event-triggers-lambda-search-index-update-positive lambda__opensearch__s3.s3-notification-filter-suffix-positive lambda__opensearch__s3.s3-notification-lambda-indexes-object-metadata-opensearch-positive lambda__opensearch__s3.s3-notification-lambda-opensearch-write-failure-negative lambda__opensearch__s3.s3-notification-triggers-lambda-opensearch-index-positive
Issue-Key: lambda__opensearch__s3.cli-lambda-role-policy-detach-blocks-opensearch-access-negative|_signed_es_request#20|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.cli-s3-put-object-triggers-lambda-opensearch-index-verify|_signed_es_request#26|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.cli-update-lambda-env-opensearch-endpoint-verify|_signed_es_request#26|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.deploy-lambda-opensearch-s3-stack-positive|_os_request#16|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.deploy-lambda-role-missing-opensearch-policy-denied|_os_request#20|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.deploy-opensearch-domain-policy-restricts-lambda-denied|_os_request#24|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.deploy-s3-notification-lambda-opensearch-pipeline-positive|_os_request#19|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}{path}"
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-bulk-index-positive|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-delete-index-positive|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-domain-access-policy-denies-negative|run#8|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-index-document-positive|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-missing-permission-negative|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-search-query-positive|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.lambda-sdk-opensearch-update-document-positive|run#9|PublishedUrlRejected|endpoint = ctx.endpoint_url(domain["endpoint"])
Issue-Key: lambda__opensearch__s3.s3-event-triggers-lambda-search-index-update-positive|_os_signed_request#14|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Key: lambda__opensearch__s3.s3-notification-filter-suffix-positive|_os_signed_request#16|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Key: lambda__opensearch__s3.s3-notification-lambda-indexes-object-metadata-opensearch-positive|_os_signed_request#16|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Key: lambda__opensearch__s3.s3-notification-lambda-opensearch-write-failure-negative|_os_signed_request#18|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Key: lambda__opensearch__s3.s3-notification-triggers-lambda-opensearch-index-positive|_os_signed_request#14|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# opensearch: every lambda__opensearch__s3 check is cut at the domain's published Endpoint — a search-<domain>-<id>.<region>.es.localhost host the emulator does not serve

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the OpenSearch domain these checks create announces a data-plane Endpoint whose host the emulator does not serve, so all nineteen checks under this heading — the positive indexing/search flows, the S3-notification pipelines and the IAM/access-policy denial flows alike — fail on the published address and none of their behavior is ever graded.

AWS: Smithy: opensearch DomainStatus member Endpoint — "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On AWS a client reads Endpoint from CreateDomain/DescribeDomain and sends SigV4-signed index, bulk, update, delete and _search requests directly to it; the announced endpoint is an address the service answers on. The requirement is that property, not a particular host spelling.

Emulator: the announced host follows the real DNS form (recorded values are of the shape search-<domain-name>-<12-char-id>.<region>.es.localhost) but nothing listens there. Every check is refused at the published value with simparity.published.PublishedUrlRejected: "endpoint_url was given https://search-<domain>-<id>.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The failure happens before any index, search or denial assertion runs, so this one cause hides the entire OpenSearch data-plane surface of this family.

Why: the documented way to use a domain is to follow Endpoint; a client that does so cannot reach the domain at all, and an emulator-hosted Lambda given OPENSEARCH_ENDPOINT from the same value fails the same way. Both arms of every negative check (an under-permissioned role, a restrictive domain access policy) are equally unobservable, so an absent denial cannot be distinguished from an unreachable endpoint.

Fix: the opensearch domain state/serializer that mints DomainStatus.Endpoint (and Endpoints/EndpointV2 where populated) must publish an address the emulator answers on — its own host and port, or a per-resource listener stood up for that domain — and the domain's data plane must be served there. Open issues under this same heading describe other causes and do NOT cover this one: 20261024T055421Z-lambda-opensearch-s3-lambda-invoke-cannot-execute-a-deployment-package-so.md, 20261025T121424Z-lambda-opensearch-s3-an-s3-objectcreated-notification-with.md and 20261105T111951Z-lambda-opensearch-s3-the-lambda-python-runtime-has.md.

Traces: all nineteen failing checks listed in trace_ids, each cut with the same PublishedUrlRejected on the published endpoint.

## Evidence
Expected (AWS): DescribeDomain reports an Endpoint that serves the domain; a SigV4-signed PUT https://<Endpoint>/<index>/_doc/<id>, POST /_bulk, POST /<index>/_search and DELETE /<index> are answered by OpenSearch, and a role lacking es:* or a domain access policy that excludes the caller produces a 403 from that same endpoint.

Actual: every check ends in simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2rd4y0w5f91e-tf1mxkka8uti.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:33937/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener. (Host, id and port vary per run; the invariant defect is that the announced host is not a served address.)

## Steps to Reproduce
1. opensearch CreateDomain for a single-node domain and wait for it to be described.
2. Read DomainStatus.Endpoint from DescribeDomain.
3. Send a SigV4-signed PUT to https://<Endpoint>/<index>/_doc/1 with a small JSON document: the host is not one the emulator serves, so the request cannot be delivered and the harness refuses the published endpoint_url.
4. Repeat through a Lambda given that endpoint in its environment (the S3-notification pipelines) — same outcome, no document is ever indexed.
5. Contrast with the emulator's own serving address http://127.0.0.1:<port>, the only address that answers.
