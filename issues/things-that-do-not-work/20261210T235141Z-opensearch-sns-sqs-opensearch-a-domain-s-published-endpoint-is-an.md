Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch__sns__sqs.alerting-monitor-trigger-publishes-the-rendered-count-to-sns-and-withholds-it-when-false
Issue-Key: opensearch__sns__sqs.alerting-monitor-trigger-publishes-the-rendered-count-to-sns-and-withholds-it-when-false|run#4|PublishedUrlRejected|base = ctx.endpoint_url(_wait_searchable(ctx, domain))
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: d93fa81ccf5954782f6194cb41a4539f7845f7a8

# opensearch: a domain's published Endpoint is an unserved '<domain>-<token>.<region>.es.localhost' host, so the alerting monitor check can never reach the data plane

> _Note: this issue was identified against the code base at commit `d93fa81ccf5954782f6194cb41a4539f7845f7a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: DescribeDomain (and CreateDomain) publish DomainStatus.Endpoint as a hostname the emulator does not serve, so no client can submit index/search requests to the domain and every data-plane-dependent scenario dies before it can be graded.

AWS: Smithy (opensearch, DomainStatus.Endpoint) documents the member as "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." On AWS the value is a resolvable host (search-<domain>-<token>.<region>.es.amazonaws.com) that answers SigV4-signed ('es') HTTPS requests on the OpenSearch REST data plane — GET /, POST /_bulk, POST /<index>/_search all complete against it. The endpoint a service publishes is a requirement: it must be an address a customer of that service can actually dial.

Emulator: DescribeDomain reports Processing=False and an Endpoint whose host ends in '.es.localhost' — recorded form 'https://search-<domain-name>-<token>.<region>.es.localhost' (the domain name, region and token come from the request and the emulator's state; the '.es.localhost' suffix and the absence of any port are the fixed, diverging part). That host is not one of the emulator's own serving hosts and no listener exists for it, so the signed data-plane request cannot complete. The harness rejects the published value outright: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-<domain>-<token>.<region>.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. The check never reaches an assertion about the alerting monitor at all.

Why: a client that follows DomainStatus.Endpoint, exactly as AWS tells it to, gets a name-resolution/connection failure instead of a data plane. Every workflow built on an OpenSearch domain — bulk load, search, alerting monitors that render a count from a query and publish it to SNS — is unreachable, and the emulator's SNS/SQS fan-out behind the monitor cannot be exercised or trusted.

Fix: the opensearch domain state/serializer that mints DomainStatus.Endpoint (and Endpoints/EndpointV2 where populated) must publish an authority the emulator actually serves — the emulator's own host and listener port (optionally with a per-resource listener or a per-domain path prefix) — and the domain REST data plane must be routed at that authority so signed 'es' requests on /, /_bulk and /<index>/_search are answered.

Traces: opensearch__sns__sqs.alerting-monitor-trigger-publishes-the-rendered-count-to-sns-and-withholds-it-when-false.

## Evidence
Expected: DescribeDomain returns DomainStatus.Endpoint naming a host the emulator serves, and a SigV4('es')-signed GET to that endpoint completes (HTTP 200 for '/', 200 with errors=false for POST /_bulk?refresh=true).
Actual: DescribeDomain returns Endpoint 'https://search-sim2real-behav-os-50a548e1f7-nespu0oolc93.us-west-2.es.localhost'. The host is served by nothing; the harness refuses it with PublishedUrlRejected ("its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener"). The generated domain name and token above are per-run values, not requirements — the requirement is that the published host be reachable.

## Steps to Reproduce
1. opensearch CreateDomain with EngineVersion OpenSearch_2.11, a single t3.small.search node, EBS gp3/10 GiB and an account-root AccessPolicies document.
2. Poll DescribeDomain until DomainStatus.Processing is false and DomainStatus.Endpoint is set.
3. Send a SigV4-signed ('es') HTTPS GET to https://<DomainStatus.Endpoint>/ .
4. Observe the published host cannot be resolved/connected to — it is a '*.es.localhost' name the emulator does not serve — so the bulk load, search and alerting-monitor-to-SNS legs never run.
