Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__opensearch__sns__sqs.obs-opensearch-2-searchable-documents-metric-crosses-threshold-and-alarm-notifies-sqs
Issue-Key: cloudwatch__opensearch__sns__sqs.obs-opensearch-2-searchable-documents-metric-crosses-threshold-and-alarm-notifies-sqs|run#6|PublishedUrlRejected|base = ctx.endpoint_url(_wait_searchable(ctx, domain))
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: d93fa81ccf5954782f6194cb41a4539f7845f7a8

# cloudwatch__opensearch: the OpenSearch domain Endpoint published to the alarm scenario is an unserved '*.es.localhost' host, so the SearchableDocuments alarm/notify lifecycle reaches no verdict

> _Note: this issue was identified against the code base at commit `d93fa81ccf5954782f6194cb41a4539f7845f7a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the OpenSearch domain read path publishes DomainStatus.Endpoint on a host the emulator does not serve, so the documents that are supposed to drive the SearchableDocuments metric can never be indexed and the CloudWatch alarm -> SNS -> SQS leg is never exercised.

AWS: Smithy (opensearch, DomainStatus.Endpoint) documents the member as "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On AWS that value is a resolvable host (search-<domain>-<token>.<region>.es.amazonaws.com) that answers SigV4-signed ('es') HTTPS requests on the OpenSearch REST data plane; indexing through it is what moves the AWS/ES SearchableDocuments metric that the alarm watches.

Emulator: once Processing=False, DescribeDomain publishes Endpoint as 'https://search-<domain-name>-<token>.<region>.es.localhost'. The variable parts (domain name, region, token) come from the request and emulator state; the fixed, diverging part is the '.es.localhost' suffix with no port — an authority no emulator listener owns. The replay fails before any assertion with 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-<domain>-<token>.<region>.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'.

Why: a client that dials the endpoint AWS tells it to dial gets a transport failure. No document can be loaded, so SearchableDocuments never crosses the threshold, the alarm never transitions to ALARM, and nothing is published to the SNS topic or delivered to the subscribed queue — the whole observability lifecycle is unobservable even if the alarm and notification code are correct.

Fix: the opensearch domain state/serializer that mints DomainStatus.Endpoint must publish the emulator's own serving authority (its host and listener port, or a per-resource listener), and the domain REST data plane must be routed there so signed 'es' requests to '/', '/_bulk' and '/<index>/_search' are answered and feed the AWS/ES metric stream.

Traces: cloudwatch__opensearch__sns__sqs.obs-opensearch-2-searchable-documents-metric-crosses-threshold-and-alarm-notifies-sqs.

## Evidence
Expected: DescribeDomain publishes an Endpoint host the emulator serves; a SigV4('es')-signed POST /_bulk?refresh=true to it returns HTTP 200 with errors=false, after which the AWS/ES SearchableDocuments datapoint crosses the alarm threshold and the alarm notifies the SNS topic, whose SQS subscriber receives the notification.
Actual: Endpoint is 'https://search-sim2real-xsvc-os-b2eed60f965-g20feykvbggb.us-west-2.es.localhost' — a host nothing serves. The harness refuses the published URL (PublishedUrlRejected, "its host is not one of the emulator's own hosts") and the check reaches no verdict. The specific generated name/token/port in this run are per-run values; the requirement is that the published host be one the emulator answers on.

## Steps to Reproduce
1. opensearch CreateDomain (OpenSearch_2.11, one t3.small.search node, EBS gp3/10 GiB, account-root AccessPolicies).
2. Poll DescribeDomain until Processing=false and Endpoint is published.
3. Attempt a SigV4-signed ('es') HTTPS POST of a bulk body to https://<Endpoint>/_bulk?refresh=true .
4. Observe the endpoint host ('*.es.localhost') is not served by the emulator, so no document is indexed and the CloudWatch alarm -> SNS -> SQS notification leg never runs.
