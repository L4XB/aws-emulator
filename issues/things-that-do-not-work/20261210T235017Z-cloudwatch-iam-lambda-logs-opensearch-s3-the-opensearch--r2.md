Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow
Issue-Key: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow|_os_request#21|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Key: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow|_os_request#21|PublishedUrlRejected|url = f"{ctx.endpoint_url(endpoint)}{path}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: ee72dda0a057c09511212070a358a902872f4e43

# cloudwatch__iam__lambda__logs__opensearch__s3: the OpenSearch domain endpoint a stack publishes as DomainEndpoint is an unserved '*.es.localhost' host, so the S3 -> Lambda -> OpenSearch indexing pipeline cannot be exercised at all

> _Note: this issue was identified against the code base at commit `ee72dda0a057c09511212070a358a902872f4e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
REOPENS 20261209T142226Z-opensearch-route53-a-domain-s-domainstatus-endpoint-is.md: its fix left the call refused. That issue required DomainStatus$Endpoint/$EndpointV2 and the hosts in $Endpoints to each carry "a port-less host name the emulator also resolves/serves". The published value is now a port-less AWS-shaped host name, but not a host the emulator answers on, so a client that dials the published endpoint — as the member documents — reaches nothing. Same publication defect, new symptom.

Cause 1 of 1: the domain data-plane address published by the control plane (and handed to a CloudFormation consumer as the Fn::GetAtt DomainEndpoint stack output) is an AWS-shaped host name in the `.es.localhost` namespace, while the emulator serves that domain's REST plane only on its own loopback authority 127.0.0.1:<per-run port>. The announced address and the served address are different, so no signed index or _search request ever reaches the domain.

AWS: Smithy (com.amazonaws.opensearch): DomainStatus$Endpoint targets `ServiceUrl`, documented as "The domain endpoint to which index and search requests are submitted. For example, search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com"; the member is the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain". AWS::OpenSearchService::Domain exposes the same value as the DomainEndpoint attribute, so a stack output built from Fn::GetAtt carries that host. The contract is that the value is a port-less, path-less DNS host name AND that index/search/data-upload requests for the domain are accepted at it. The labels and the opaque per-domain suffix are per-domain values, never part of the contract.

Emulator: the stack deploys and its DomainEndpoint output is, in form, `search-<domain-name>-<opaque-suffix>.<region>.es.localhost` (replay examples: search-sim2real-xsvc-a7803c269360-s2t26jy6j7df.us-west-2.es.localhost, search-sim2real-xsvc-e0dc1725e635-cinu4h9dyazc.us-west-2.es.localhost — the labels and suffix are per-run values; the unserved `.es.localhost` namespace is the defect). Using it as the data-plane base URL is refused before any request is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given https://search-...us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. Both 11-leg pipeline checks stop there, so neither the signed GET / _search verdicts, nor the es:ESHttpPut-less negative leg, nor the one-minute alarm's declared-configuration echo is ever evaluated.

Why: a client of the pipeline — and the Lambda indexer the stack deploys — takes DomainEndpoint as the host to sign and dial. With the published host unserved, documents cannot be indexed, _search finds nothing, SigV4 is computed for a host that answers nothing, and every assertion layered on data-plane traffic (the DocumentsIndexed custom metric, its alarm, the role-without-es:ESHttpPut contrast, teardown stopping delivery) becomes unobservable. Nothing in the pipeline can be trusted end to end.

Fix: the opensearch crate's domain endpoint publication must name the address the per-domain data-plane listener actually serves (or that listener must be reachable under the published `search-<domain>-<suffix>.<region>.es.localhost` host), keeping the published member port-less and path-less; the CloudFormation AWS::OpenSearchService::Domain DomainEndpoint attribute must carry that same host.

Traces: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow, cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow.

## Evidence
Expected (AWS): the domain stack's DomainEndpoint output is a port-less DNS host name (ServiceUrl form) and a SigV4 ('es') HTTPS request to `https://<that host>/<index>/_doc/<id>` or `/<index>/_search` is served by the domain with 2xx, so an object uploaded to the bucket is indexed by the Lambda and found by a signed GET and by _search.

Actual (emulator): the published DomainEndpoint host is in the `.es.localhost` namespace and is not one of the emulator's own hosts, so the request is refused before it is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-xsvc-a7803c269360-s2t26jy6j7df.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40051/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener` (second check: host search-sim2real-xsvc-e0dc1725e635-cinu4h9dyazc.us-west-2.es.localhost, own authority 127.0.0.1:41143). The fixed text is "its host is not one of the emulator's own hosts"; the published host, the port and the domain labels are per-run values. Both checks therefore grade 0 of 11 legs.

## Steps to Reproduce
1. Deploy the search-domain.yaml stack (AWS::OpenSearchService::Domain, DomainName 3-28 chars, EngineVersion OpenSearch_2.11) and read its DomainEndpoint output; equivalently call opensearch.DescribeDomain and read DomainStatus.Endpoint.
2. The value is a port-less host name of the form search-<domain>-<suffix>.<region>.es.localhost.
3. Sign ('es') and send an HTTPS PUT of a document to `https://<that host>/orders-v1/_doc/1`, then a POST to `https://<that host>/orders-v1/_search`. On AWS both are served by the domain; against the emulator the host is not served, so neither request reaches the domain (the harness reports PublishedUrlRejected naming the emulator's real authority 127.0.0.1:<port>).
4. Re-replay cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow and cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow to confirm the published endpoint is served and the 11 pipeline legs then run.
