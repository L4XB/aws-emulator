Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-dataexchange service-quotas-catalog-list-aws-default-service-quotas-datapipeline service-quotas-catalog-list-aws-default-service-quotas-discovery service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-09B749AD"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-1FA7039C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-237CFF3D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2BA57A8A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-340ED0B2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-37C425C6"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4F23AFE3"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4F329808"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-50515269"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-514CB613"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-52E2E63A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-52FCAA8A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-60973A49"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-694A226E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7053BE85"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7878C4C3"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8EB7960E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-92FCD39C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9961D71E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9D7AE86C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A15CB065"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A1C96D1F"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A8722A7A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-B13AFAD0"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-68BE1CDF"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-69A30F0F"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7452F9F"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D0845C33"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-037D1B6C"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-50203861"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-853116AC"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BB69F419"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-CD416D24"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F0D8E837"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F8B4A9E6"].Description
Issue-Commit: 05d1dfe2e09407baf7935d9590ddcf3021f0398f

# service-quotas default-quota catalog group AB: dataexchange datapipeline discovery ec2-ipam rows omitted and Descriptions unpopulated

> _Note: this issue was identified against the code base at commit `05d1dfe2e09407baf7935d9590ddcf3021f0398f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas answers HTTP 200 for four further ServiceCodes but serves a default-quota catalog that is incomplete for each of them: whole ServiceQuota rows are absent from the Quotas list, and where a row IS present its Description member is unpopulated (null). This issue bundles FOUR causes, one per ServiceCode; all four clusters are reported by the replay as unowned (owned_by: []) and are NOT covered by the already-open group issues, which enumerate other service codes: group S (20261205T214345Z-...-group-s-apigateway-appconfig-athena), group T (20261206T074357Z-...-group-t-application-signals-cassandra), group U (20261206T150252Z-...-group-u-acm), group V (20261206T205827Z-...-group-v-docdb), group W (20261206T205827Z-...-group-w-gameliftstreams), group X (20261207T010029Z-...-group-x-cognito), group Y (20261207T073922Z-...-group-y-comprehendmedical), group Z (20261207T135404Z-...-group-z-sns), the group-P residue issue and the two residual-misbound-rows issues. None of them names dataexchange, datapipeline, discovery or ec2-ipam. A fixer must close all FOUR causes below before submitting.

Shared AWS grounding for all four causes. Smithy (model services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json, service com.amazonaws.servicequotas#ServiceQuotasV20190624): ListAWSDefaultServiceQuotas takes a required ServiceCode (@length 1..63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$), optional NextToken (@length 0..2048, @pattern ^[a-zA-Z0-9/+]*={0,2}$) and MaxResults (@range 1..100), and returns ListAWSDefaultServiceQuotasResponse { Quotas: ServiceQuotaListDefinition, NextToken }; it is @paginated (inputToken NextToken, outputToken NextToken, items Quotas, pageSize MaxResults). Modeled errors: AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), NoSuchResourceException(404), ServiceException(500), TooManyRequestsException(429). Each ServiceQuota row carries ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value, Unit, Adjustable, GlobalQuota, Description and — for rate quotas — Period and UsageMetric. The per-ServiceCode CONTENT of the default catalog is not in the model, so for the row sets themselves this is recorded behavior only: each recording returns 200 with one fully-populated ServiceQuota per quota code AWS defines for that ServiceCode, every row keyed under its own ServiceCode with that service's ServiceName and a QuotaArn of the documented form arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>. No status or error-code divergence is claimed anywhere in this bundle: both sides answered 200 and no error is involved, so the divergence is entirely in the response body.

Cause 1 of 4: ServiceCode "dataexchange" — the whole default-quota catalog is unserved. Fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1.
AWS: recorded behavior only (per the shared grounding above) — 200 with a Quotas row for every AWS Data Exchange quota code, each row carrying ServiceCode "dataexchange", ServiceName "AWS Data Exchange" and QuotaArn arn:aws:servicequotas:<region>::dataexchange/<quotaCode>, e.g. L-1FA7039C "Pending data grants per consumer" (Adjustable true, Unit "None", Value 20) and L-694A226E "Assets per import job from Amazon S3" (Adjustable false, Unit "None", Value 100).
Emulator: 200, but 24 quota codes are reported `missing` (the expected row is absent, `got None`): L-09B749AD, L-1FA7039C, L-237CFF3D, L-2BA57A8A, L-340ED0B2, L-37C425C6, L-4F23AFE3, L-4F329808, L-50515269, L-514CB613, L-52E2E63A, L-52FCAA8A, L-60973A49, L-694A226E, L-7053BE85, L-7878C4C3, L-8EB7960E, L-92FCD39C, L-9961D71E, L-9D7AE86C, L-A15CB065, L-A1C96D1F, L-A8722A7A, L-B13AFAD0. The emulator has no catalog rows bound to ServiceCode dataexchange at all.
Why: a client enumerating this service's default quotas (console Service Quotas pages, `aws service-quotas list-aws-default-service-quotas --service-code dataexchange`, or tooling that paginates Quotas to resolve a QuotaCode before GetAWSDefaultServiceQuota / RequestServiceQuotaIncrease) sees an empty catalog and concludes Data Exchange defines no quotas. Because the call succeeds with 200, the gap is silent: the client cannot tell "no quotas" from "catalog not served", reports no limit where hard limits exist, and ARN-keyed joins on arn:aws:servicequotas:<region>::dataexchange/<quotaCode> never match.
Fix: the service-quotas default-quota catalog seed/state that ListAWSDefaultServiceQuotas' handler reads, plus the per-ServiceCode keying of that table — the dataexchange row set must exist and be keyed under its own ServiceCode.
Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1.

Cause 2 of 4: ServiceCode "datapipeline" — the whole default-quota catalog is unserved. Fixture service-quotas-catalog-list-aws-default-service-quotas-datapipeline, step task#1.
AWS: recorded behavior only — 200 with rows ServiceCode "datapipeline", ServiceName "AWS Data Pipeline", QuotaArn arn:aws:servicequotas:<region>::datapipeline/<quotaCode>: L-68BE1CDF "Number of objects per pipeline" (Adjustable true, Unit "None", Value 100), L-A7452F9F "Number of UTF8 bytes per object" (Adjustable false, Unit "None", Value 15360), L-69A30F0F "Number of EC2 instances per Ec2Resource object" (Adjustable false, Unit "None", Value 1).
Emulator: 200, but all three rows are reported `missing` (`got None`): L-68BE1CDF, L-69A30F0F, L-A7452F9F — no row is served for ServiceCode datapipeline.
Why: same silent-empty-catalog failure as cause 1, for AWS Data Pipeline; a quota lookup for any of these three codes resolves to nothing instead of the modeled row.
Fix: same component — the default-quota catalog seed/state behind ListAWSDefaultServiceQuotas, keyed per ServiceCode.
Traces: service-quotas-catalog-list-aws-default-service-quotas-datapipeline#task#1.

Cause 3 of 4: ServiceCode "discovery" — a served row's Description member is unpopulated. Fixture service-quotas-catalog-list-aws-default-service-quotas-discovery, step task#1.
AWS: recorded behavior only — the ServiceQuota row for QuotaCode L-D0845C33 carries Description "The maximum number of deletions of import records per day. Each day starts at 00:00 UTC." (the member is modeled on ServiceQuota and present in the recording; Description is prose about that quota, not a per-run value).
Emulator: 200 and the row exists, but $.Quotas[QuotaCode="L-D0845C33"].Description is `missing` — expected that text, got None (the member is omitted/null).
Why: a client that renders or matches on the quota's Description — console quota pages, quota-governance reports, anything that surfaces why a limit exists — gets a blank description for an otherwise valid quota row, and text-based lookups over the catalog silently fail to match.
Fix: the row projection that fills ServiceQuota from the catalog seed (the Description column of the seed data for ServiceCode discovery) in the same ListAWSDefaultServiceQuotas state/serializer path.
Traces: service-quotas-catalog-list-aws-default-service-quotas-discovery#task#1.

Cause 4 of 4: ServiceCode "ec2-ipam" — five rows absent and two served rows have unpopulated Descriptions. Fixture service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam, step task#1.
AWS: recorded behavior only — 200 with rows ServiceCode "ec2-ipam", ServiceName "IPAM", QuotaArn arn:aws:servicequotas:<region>::ec2-ipam/<quotaCode>, including L-BB69F419 "Internet Registry Associations per IPAM" (Adjustable true, Unit "None", Value 20), L-853116AC "Prefix List Resolvers per IPAM" (Adjustable true, Unit "None", Value 10), L-50203861 "Max IPv6 Contig Blocks" (Adjustable true, Unit "None", Value 1), L-CD416D24 "Organizational unit exclusions per resource discovery" (Adjustable true, Unit "None", Value 10) and L-F0D8E837; and rows L-037D1B6C with Description "The maximum number of resource discoveries you can associate per IPAM." and L-F8B4A9E6 with Description "The maximum number of IPAMs you can create per AWS Region.".
Emulator: 200, but $.Quotas[QuotaCode="L-50203861"], ["L-853116AC"], ["L-BB69F419"], ["L-CD416D24"] and ["L-F0D8E837"] are reported `missing` (whole row absent, `got None`), while ["L-037D1B6C"].Description and ["L-F8B4A9E6"].Description are `missing` (expected the texts above, got None) on rows that are otherwise served.
Why: IPAM capacity tooling that enumerates these quotas sees a short catalog — five limits simply do not exist for it — and the two rows it does see carry no description, so a client both under-reports IPAM limits and cannot explain the ones it finds; again silently, because the call returns 200.
Fix: same component as the other causes — the per-ServiceCode default-quota catalog seed/state behind ListAWSDefaultServiceQuotas and its ServiceQuota row projection (missing rows are additive seed data; the empty Descriptions are an unfilled column on existing seed rows).
Traces: service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam#task#1.

Note on values: region segments of QuotaArn (us-west-2 in these recordings) and the concrete numeric Value/Unit of each row come from the recording and the request's region. The requirement is that a row exists for every QuotaCode AWS defines for the ServiceCode, keyed under that ServiceCode with that service's ServiceName, with QuotaArn following arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode> and every modeled member — Description included — populated.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; /__admin/health answered 200 and the data listener accepts). 89 divergence clusters, all service-quotas/ListAWSDefaultServiceQuotas; 85 are marked owned_by an open issue and skipped. The four clusters below are the net-new ones (owned_by [], stub_path empty), each verdict mismatch with expected_status 200 and actual_status 200.

1) fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1, affected_count 1.
Divergence key: service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200|keys=$.Quotas[QuotaCode="L-09B749AD"],$.Quotas[QuotaCode="L-1FA7039C"],$.Quotas[QuotaCode="L-237CFF3D"],$.Quotas[QuotaCode="L-2BA57A8A"],$.Quotas[QuotaCode="L-340ED0B2"],$.Quotas[QuotaCode="L-37C425C6"],$.Quotas[QuotaCode="L-4F23AFE3"],$.Quotas[QuotaCode="L-4F329808"],$.Quotas[QuotaCode="L-50515269"],$.Quotas[QuotaCode="L-514CB613"],$.Quotas[QuotaCode="L-52E2E63A"],$.Quotas[QuotaCode="L-52FCAA8A"],$.Quotas[QuotaCode="L-60973A49"],$.Quotas[QuotaCode="L-694A226E"],$.Quotas[QuotaCode="L-7053BE85"],$.Quotas[QuotaCode="L-7878C4C3"],$.Quotas[QuotaCode="L-8EB7960E"],$.Quotas[QuotaCode="L-92FCD39C"],$.Quotas[QuotaCode="L-9961D71E"],$.Quotas[QuotaCode="L-9D7AE86C"],$.Quotas[QuotaCode="L-A15CB065"],$.Quotas[QuotaCode="L-A1C96D1F"],$.Quotas[QuotaCode="L-A8722A7A"],$.Quotas[QuotaCode="L-B13AFAD0"]
Representative diffs (expected -> actual):
- $.Quotas[QuotaCode="L-1FA7039C"]: missing. Expected {Adjustable: true, Description: "The maximum number of pending data grants from a single data owner to a single consumer account.", GlobalQuota: false, QuotaArn: "arn:aws:servicequotas:us-west-2::dataexchange/L-1FA7039C", QuotaCode: "L-1FA7039C", QuotaName: "Pending data grants per consumer", ServiceCode: "dataexchange", ServiceName: "AWS Data Exchange", Unit: "None", Value: 20.0}; got None.
- $.Quotas[QuotaCode="L-7878C4C3"]: missing. Expected {Adjustable: false, Description: "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to create Amazon S3 data access assets from S3 buckets.", GlobalQuota: false, QuotaArn: "arn:aws:servicequotas:us-west-2::dataexchange/L-7878C4C3", QuotaCode: "L-7878C4C3", QuotaName: "Concurrent in progress jobs to create Amazon S3 data access assets from S3 buckets", ServiceCode: "dataexchange", ServiceName: "AWS Data Exchange", Unit: "None", Value: 5.0}; got None.
- $.Quotas[QuotaCode="L-694A226E"]: missing. Expected the "Assets per import job from Amazon S3" row (Adjustable false, Unit "None", Value 100.0); got None.
- $.Quotas[QuotaCode="L-52FCAA8A"]: missing. Expected "Concurrent in progress jobs to export assets to a signed URL" (Adjustable false, Unit "None", Value 10.0); got None.
- the remaining 20 QuotaCodes in the key list are reported the same way.

2) fixture service-quotas-catalog-list-aws-default-service-quotas-datapipeline, step task#1, affected_count 1.
Divergence key: ...|keys=$.Quotas[QuotaCode="L-68BE1CDF"],$.Quotas[QuotaCode="L-69A30F0F"],$.Quotas[QuotaCode="L-A7452F9F"]
- $.Quotas[QuotaCode="L-68BE1CDF"]: missing. Expected {Adjustable: true, Description: "The maximum number of objects that you can define per pipeline.", GlobalQuota: false, QuotaArn: "arn:aws:servicequotas:us-west-2::datapipeline/L-68BE1CDF", QuotaName: "Number of objects per pipeline", ServiceCode: "datapipeline", ServiceName: "AWS Data Pipeline", Unit: "None", Value: 100.0}; got None.
- $.Quotas[QuotaCode="L-A7452F9F"]: missing. Expected "Number of UTF8 bytes per object" (Adjustable false, Unit "None", Value 15360.0); got None.
- $.Quotas[QuotaCode="L-69A30F0F"]: missing. Expected "Number of EC2 instances per Ec2Resource object" (Adjustable false, Unit "None", Value 1.0); got None.

3) fixture service-quotas-catalog-list-aws-default-service-quotas-discovery, step task#1, affected_count 1.
Divergence key: ...|keys=$.Quotas[QuotaCode="L-D0845C33"].Description
- $.Quotas[QuotaCode="L-D0845C33"].Description: missing. Expected "The maximum number of deletions of import records per day. Each day starts at 00:00 UTC."; got None.

4) fixture service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam, step task#1, affected_count 1.
Divergence key: ...|keys=$.Quotas[QuotaCode="L-037D1B6C"].Description,$.Quotas[QuotaCode="L-50203861"],$.Quotas[QuotaCode="L-853116AC"],$.Quotas[QuotaCode="L-BB69F419"],$.Quotas[QuotaCode="L-CD416D24"],$.Quotas[QuotaCode="L-F0D8E837"],$.Quotas[QuotaCode="L-F8B4A9E6"].Description
- $.Quotas[QuotaCode="L-037D1B6C"].Description: missing. Expected "The maximum number of resource discoveries you can associate per IPAM."; got None.
- $.Quotas[QuotaCode="L-F8B4A9E6"].Description: missing. Expected "The maximum number of IPAMs you can create per AWS Region."; got None.
- $.Quotas[QuotaCode="L-BB69F419"]: missing. Expected {Adjustable: true, Description: "The maximum number of internet registry associations you can have per IPAM.", GlobalQuota: false, QuotaArn: "arn:aws:servicequotas:us-west-2::ec2-ipam/L-BB69F419", QuotaName: "Internet Registry Associations per IPAM", ServiceCode: "ec2-ipam", ServiceName: "IPAM", Unit: "None", Value: 20.0}; got None.
- $.Quotas[QuotaCode="L-853116AC"]: missing. Expected "Prefix List Resolvers per IPAM" (Adjustable true, Unit "None", Value 10.0); got None.
- $.Quotas[QuotaCode="L-50203861"]: missing. Expected "Max IPv6 Contig Blocks" (Adjustable true, Unit "None", Value 1.0); got None.
- $.Quotas[QuotaCode="L-CD416D24"]: missing. Expected "Organizational unit exclusions per resource discovery" (Adjustable true, Unit "None", Value 10.0); got None.
- $.Quotas[QuotaCode="L-F0D8E837"]: missing; got None.

No HTTP status or error-code divergence is claimed for any of the four: expected_status and actual_status are both 200 and no modeled error is involved. Hosts/ports/region segments and per-run ids are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout (during replay /__admin/health answered 200 and the data listener accepted connections).
2. For each ServiceCode in {dataexchange, datapipeline, discovery, ec2-ipam}, call ListAWSDefaultServiceQuotas (AWS JSON 1.1, target ServiceQuotasV20190624.ListAWSDefaultServiceQuotas; equivalently `aws service-quotas list-aws-default-service-quotas --service-code <code>`), paginating with NextToken/MaxResults until NextToken is absent so the whole catalog is collected.
3. Index the collected Quotas list by QuotaCode.
   - dataexchange: look for L-1FA7039C, L-694A226E, L-7878C4C3, L-52FCAA8A and the other 20 codes in the divergence key — every row is absent, so the catalog for this service code is empty.
   - datapipeline: look for L-68BE1CDF, L-A7452F9F, L-69A30F0F — all three rows are absent.
   - discovery: find the row for L-D0845C33 and read its Description — it is null/omitted instead of "The maximum number of deletions of import records per day. Each day starts at 00:00 UTC.".
   - ec2-ipam: L-BB69F419, L-853116AC, L-50203861, L-CD416D24 and L-F0D8E837 are absent, and the Description of L-037D1B6C and L-F8B4A9E6 is null/omitted.
4. Observe each response is HTTP 200, so the omissions are silent: a client cannot distinguish an empty catalog from one that was not served.
5. Equivalently, replay the wire corpus (trace set simparity-wire-aws-v1) and inspect fixtures service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1, -datapipeline#task#1, -discovery#task#1 and -ec2-ipam#task#1: each reports verdict mismatch with the $.Quotas[QuotaCode=...] diffs listed in the evidence.
