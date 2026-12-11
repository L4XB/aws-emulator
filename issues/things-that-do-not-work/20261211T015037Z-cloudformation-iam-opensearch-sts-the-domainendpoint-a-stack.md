Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__opensearch__sts.deploy-opensearch-1-changeset-swaps-allowed-and-denied-roles-in-place
Issue-Key: cloudformation__iam__opensearch__sts.deploy-opensearch-1-changeset-swaps-allowed-and-denied-roles-in-place|run#15|PublishedUrlRejected|base = ctx.endpoint_url(before["Endpoint"])
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 11cfc0441a9b9ee04223c0117f46ea9af8831efc

# cloudformation__iam__opensearch__sts: the DomainEndpoint a stack publishes via !GetAtt Domain.DomainEndpoint is an unserved '*.es.localhost' host, so the AccessPolicies change-set swap can never be verified

> _Note: this issue was identified against the code base at commit `11cfc0441a9b9ee04223c0117f46ea9af8831efc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: an AWS::OpenSearchService::Domain deployed by CloudFormation publishes its DomainEndpoint attribute (and the underlying DescribeDomain DomainStatus.Endpoint) on a host the emulator does not serve, so the data-plane half of the change-set check — proving the two roles' SigV4 verdicts reverse when the domain's AccessPolicies Allow/Deny are swapped — can never be exercised. Failing check: cloudformation__iam__opensearch__sts.deploy-opensearch-1-changeset-swaps-allowed-and-denied-roles-in-place.

AWS: Smithy (com-amazonaws-opensearch-amazonopensearchservice) models DomainStatus$Endpoint as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain"; CloudFormation surfaces the same value as the Domain resource's DomainEndpoint attribute. On real AWS that host resolves and answers the OpenSearch REST protocol over HTTPS with SigV4 (service 'es'), and the domain's resource policy decides each principal's verdict there: the role the AccessPolicies document Allows is served (2xx on an index/search/_doc request) and the role it explicitly Denies is refused by the domain with HTTP 403 and an OpenSearch error body of error.type 'security_exception' — fixed text from the security plugin, with the principal ARN, action and resource taken from the request and the stored policy. An in-place update that only swaps the two Effects keeps the same DomainId, ARN and endpoint and reverses exactly those two verdicts.

Emulator: the published DomainEndpoint is 'search-<domain-name>-<id>.<region>.es.localhost' (recorded example 'search-sim2real-os1-5d0f47eccc57-jgeu8lioym37.us-west-2.es.localhost'; the 'search-' prefix and '<region>.es.localhost' suffix are the template, the per-run name/id are not). That host is not one of the emulator's own hosts, so routing to it is refused outright: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-os1-5d0f47eccc57-jgeu8lioym37.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. No data-plane request is issued before or after the change set, so no 2xx and no 403/security_exception is observed.

Why: a client that deploys a domain by stack and feeds the DomainEndpoint output to an OpenSearch client cannot connect at all, so the whole point of a resource-policy change set — that the swap takes effect on the data plane while the domain is updated in place — is unobservable. The stack reports UPDATE_COMPLETE while the resource it manages has no reachable address.

Fix: the endpoint computation behind CreateDomain/DescribeDomain in the opensearch service handler (and therefore the DomainEndpoint attribute the CloudFormation AWS::OpenSearchService::Domain resource reads from it) must publish an address the emulator serves — its own host and port, or a per-resource listener — with an OpenSearch REST data-plane route bound behind it that evaluates the domain's stored AccessPolicies for the SigV4 principal and refuses a Denied principal with 403 / error.type 'security_exception'. Two open issues describe the authorization behaviour behind this same endpoint for this service heading (20261201T094813Z-cloudformation-iam-opensearch-sts-the-role-a-cloudformation.md and 20261201T101526Z-cloudformation-iam-opensearch-sts-a-stack-deployed-fgac.md); neither carries this check's replay key, and the defect reported here is the unserved published host that precedes any authorization decision.

Traces: cloudformation__iam__opensearch__sts.deploy-opensearch-1-changeset-swaps-allowed-and-denied-roles-in-place, cut at ctx.endpoint_route on the published host (context.py:708 -> _published_target, context.py:724).

## Evidence
Expected (AWS): the stack's DomainEndpoint output is a host that serves the domain; the role AccessPolicies Allows gets 2xx on a SigV4 index/search request and the Denied role gets HTTP 403 with error.type 'security_exception', and after a change set that swaps the two Effects the verdicts reverse with the DomainId, ARN and endpoint unchanged.

Actual (emulator): DomainEndpoint = 'search-sim2real-os1-5d0f47eccc57-jgeu8lioym37.us-west-2.es.localhost'; the harness cannot route to it — 'simparity.published.PublishedUrlRejected: endpoint_url was given https://search-sim2real-os1-5d0f47eccc57-jgeu8lioym37.us-west-2.es.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:41203/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. No HTTP status or OpenSearch error body is produced for either role, before or after the swap. (Host, port, domain name and id are per-run values, not requirements.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. CreateStack with RoleA and RoleB (both granted es:ESHttpGet/Head/Post/Put on arn:aws:es:<region>:<account>:domain/<domain>/*) and an AWS::OpenSearchService::Domain (OpenSearch_2.11, t3.small.search x1, gp3 10GiB, EnforceHTTPS) whose AccessPolicies Allow RoleA and Deny RoleB; output !GetAtt Domain.DomainEndpoint.
3. Read the DomainEndpoint stack output.
4. AssumeRole each role and send SigV4-signed (service 'es') requests to https://<DomainEndpoint>/<index>/_doc/... .
5. Observe the endpoint host is 'search-<domain>-<id>.<region>.es.localhost', which the emulator does not serve, so no request reaches the domain and neither the allowed 2xx nor the denied 403/security_exception can be observed — before or after the change set that swaps the Effects.
