Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-dataexchange service-quotas-catalog-list-aws-default-service-quotas-datapipeline service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-09B749AD"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-237CFF3D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2BA57A8A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-340ED0B2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-37C425C6"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4F23AFE3"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4F329808"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-50515269"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-514CB613"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-52E2E63A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-60973A49"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7053BE85"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8EB7960E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-92FCD39C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9961D71E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9D7AE86C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A15CB065"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A1C96D1F"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A8722A7A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-B13AFAD0"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F0D8E837"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7452F9F"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-CD416D24"].Description

# service-quotas default-quota catalog group AB residue: the dataexchange and ec2-ipam codes whose quota no available source names, and two sentences no available source states

> _Filed as the replay keys left open after the group-AB fix
> (`issues/things-that-now-work/20261208T004620Z-service-quotas-default-quota-catalog-group-ab-dataexchange.md`),
> which closed that report's discovery cause outright, its datapipeline cause but for one
> sentence, and its ec2-ipam cause but for one code and one sentence. This is the same kind of
> report as
> `issues/things-that-now-work/20261205T091500Z-service-quotas-default-quota-catalog-group-p-residue-unsourced-codes.md`
> and
> `issues/things-that-now-work/20261208T000000Z-service-quotas-default-quota-catalog-group-w-residue-unsourced-codes.md`._

## Operation
ListAWSDefaultServiceQuotas

## Description
TWO causes, both about catalog DATA rather than the protocol layer: every call below answers
HTTP 200 with a well-formed, correctly paginated envelope, and no modelled error is involved.

Shared model grounding (Smithy, `com.amazonaws.servicequotas#ServiceQuotasV20190624`,
ListAWSDefaultServiceQuotas): required input `ServiceCode` (@length 1..63, @pattern
`^[a-zA-Z][a-zA-Z0-9-]{1,63}$`), optional `NextToken` and `MaxResults` (@range 1..100);
output `{Quotas: ServiceQuotaListDefinition, NextToken}`; `@paginated(items="Quotas")`.
`ServiceQuota` members: `ServiceCode`, `ServiceName`, `QuotaArn`, `QuotaCode`, `QuotaName`,
`Value`, `Unit`, `Adjustable`, `GlobalQuota`, `UsageMetric`, `Period`, `QuotaContext`,
`Description` (@length 0..350). The model does not fix catalog CONTENT, so per row the
requirement is recorded behaviour only: the row served for a `QuotaCode` is that quota's row,
with every member AWS populates present.

WHAT THIS ISSUE NEEDS THAT THE GROUP-AB REPORT DID NOT CARRY. Which quota a service publishes
under a code — and, for a code already served, the exact sentence AWS publishes under it — is
registry data: no Smithy model states it, the group-AB report named these codes without naming
the quota behind any of them, and the replay withholds the recorded values. A row cannot be
written for such a code without minting a `QuotaName` and a `Value`, which would resolve the
code to a quota AWS never published there (the misbinding fault
`src/state/quota_rows.rs` exists to avoid). So each cause below needs the recorded
`ListAWSDefaultServiceQuotas` response of its `ServiceCode`, and nothing in the checkout can
substitute for it.

Cause 1 of 2 — the `dataexchange` rows whose quota no available source names, plus the one
`ec2-ipam` code of the same kind. Twenty-one codes resolve to no row: the twenty
`dataexchange` codes `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`,
`L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`,
`L-7053BE85`, `L-8EB7960E`, `L-92FCD39C`, `L-9961D71E`, `L-9D7AE86C`, `L-A15CB065`,
`L-A1C96D1F`, `L-A8722A7A` and `L-B13AFAD0`, and `ec2-ipam` `L-F0D8E837`. The group-AB fix
publishes every row whose name, limit and adjustability that report states — `dataexchange`
`L-1FA7039C`, `L-52FCAA8A`, `L-694A226E` and `L-7878C4C3`, and `ec2-ipam` `L-50203861`,
`L-853116AC`, `L-BB69F419` and `L-CD416D24` — and the AWS Data Exchange catalog is deep
(job-concurrency planes per job kind and per destination, asset planes per revision and per
job, data-set, product and event-action planes), so a code whose quota is unknown cannot be
told from its neighbours: a row minted for it would publish another plane's name, limit and
sentence under it. `ec2-ipam` `L-F0D8E837` is the same gap: the group-AB report lists the code
with no name, limit or adjustability beside it.
Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1,
service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam#task#1.

Cause 2 of 2 — the two SENTENCES of rows that are now served. `datapipeline` `L-A7452F9F`
("Number of UTF8 bytes per object", 15 360, not adjustable) and `ec2-ipam` `L-CD416D24`
("Organizational unit exclusions per resource discovery", 10, adjustable) both answer with
every other member AWS publishes, and diverge only on `Description`: the recording carries a
sentence under each code and no source available here states it. The UTF-8 byte-size row
therefore carries the sentence of its CLASS (the form its two sourced field rows publish) and
the exclusion row carries none; three candidate wordings were tried against the replay and
none is the recorded one, so neither row is served with an invented sentence.
Traces: service-quotas-catalog-list-aws-default-service-quotas-datapipeline#task#1,
service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from the group-AB fix:
verdict failed, 4 units graded, `other_causes` 0; the `discovery` unit passes. Each remaining
unit answers HTTP 200 and diverges only at the paths above — `dataexchange` at
`$.Quotas[QuotaCode="L-09B749AD"]` and the nineteen sibling codes, `datapipeline` at
`$.Quotas[QuotaCode="L-A7452F9F"].Description` alone, and `ec2-ipam` at
`$.Quotas[QuotaCode="L-CD416D24"].Description` and `$.Quotas[QuotaCode="L-F0D8E837"]`. The
recorded values are withheld by the replay, which is why the recorded listing itself is what
this issue needs.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Call `ServiceQuotasV20190624.ListAWSDefaultServiceQuotas` with `{"ServiceCode":
   "dataexchange"}`, then `datapipeline` and `ec2-ipam`, following `NextToken` to the end.
3. Index the returned `Quotas` by `QuotaCode` and diff every `ServiceQuota` member against the
   recorded AWS response for that `ServiceCode`.
4. Observed: the twenty-one codes of cause 1 resolve to no row, and the two rows of cause 2
   differ on `Description`.
5. Fix the seeded rows in
   `services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/state/quota_rows/{dataexchange,datapipeline,ec2_ipam}.rs`,
   one row per code, each carrying the members AWS publishes under that code; each
   `ServiceCode` is an independent cause.

## Resolution

RESOLVED IN PART, and the rest DECLINED for want of registry data.

Served now, because a sibling report states, member by member, what the recorded listing
publishes under the code:

* `dataexchange` `L-37C425C6` ("Concurrent in progress jobs to export assets to Amazon S3",
  10, fixed), `L-340ED0B2` ("Concurrent in progress jobs to delete data grants", 5, fixed),
  `L-514CB613` ("Asset size in GB", 100, `Gigabytes`, fixed) and `L-4F23AFE3` ("Active and
  pending data grants", 25 000, fixed), each with the sentence stated under its own code, and
  `L-A15CB065` republished at the limit the recording states (20) rather than its sibling
  plane's figure — all from
  `issues/things-that-do-not-work/20261219T120013Z-service-quotas-dataexchange-default-quota-catalog-omits-sixteen.md`.
* `ec2-ipam` `L-F0D8E837` ("Resource discoveries per Region", 1), published by the per-Region
  class the Region's sourced IPAM plane words, and `L-CD416D24`'s own published sentence —
  both from
  `issues/things-that-do-not-work/20261217T091354Z-service-quotas-default-quota-catalog-drops-published-quota-rows-for.md`,
  which also states `L-BE3D23C2` ("Allocations per IPAM pool", 550 000), now published too.

The rule is pinned by
`services/service-com-amazonaws-servicequotas-servicequotasv20190624/tests/all/catalog_group_ab_residue_rows.rs`.

DECLINED, and left to the default-quota-set gap until the recorded listing itself is
available: the twelve remaining `dataexchange` codes of cause 1 (`L-09B749AD`, `L-237CFF3D`,
`L-2BA57A8A`, `L-4F329808`, `L-50515269`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`,
`L-8EB7960E`, `L-9961D71E`, `L-9D7AE86C` and `L-A8722A7A`), whose quota — the plane, its limit
and its adjustability — no Smithy model states and no source in this checkout names, so a row
for one of them would resolve the code to a quota AWS never published there; and the
`datapipeline` `L-A7452F9F` sentence of cause 2, which no available source states and which
the row therefore carries in the form of its own CLASS.
