Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst service-quotas-catalog-list-aws-default-service-quotas-dataexchange service-quotas-catalog-list-aws-default-service-quotas-datapipeline service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam service-quotas-catalog-list-aws-default-service-quotas-kms
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-109E3AB2"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-45B15694"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-66F8F842"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-09B749AD"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-237CFF3D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2BA57A8A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4F329808"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-50515269"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-52E2E63A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-60973A49"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7053BE85"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-8EB7960E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9961D71E"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9D7AE86C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A8722A7A"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7452F9F"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BE3D23C2"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DC14942D"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DC14942D"].UsageMetric.MetricDimensions.Resource
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FCE4492D"].Value
Issue-Related: 20261217T091354Z-service-quotas-listawsdefaultservicequotas-binds-a-quota-row-s-name-value.md
Issue-Related: 20261217T091613Z-service-quotas-listawsdefaultservicequotas-omits-every-healthlake-elasticmapreduce-kms-iotthingsgraph-row.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 8cadfbf86a4f4d2f17613b7fba07a6eced1c2245

# ListAWSDefaultServiceQuotas catalog omits quota rows and re-words Descriptions for codecatalyst dataexchange datapipeline ec2-ipam kms

> _Note: this issue was identified against the code base at commit `8cadfbf86a4f4d2f17613b7fba07a6eced1c2245`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
The emulator's seeded default-quota catalog for ListAWSDefaultServiceQuotas is incomplete and partly mis-worded for five ServiceCodes. Every call answers HTTP 200, so the defect is entirely in the body: rows that AWS publishes for the requested ServiceCode are absent from $.Quotas, some rows that are present have no Description at all, and a few carry re-worded Descriptions or a wrong Value / UsageMetric dimension. This bundle carries FIVE separate causes, one per ServiceCode; all five must be closed before submitting.

Smithy (shared by all five causes): ListAWSDefaultServiceQuotas takes a required ServiceCode (@length 1-63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$) and returns Quotas: ServiceQuotaListDefinition plus NextToken; it is @paginated (items=Quotas, pageSize=MaxResults, max 100). Each ServiceQuota member carries QuotaCode, QuotaName, Description, Value, Unit, Adjustable, GlobalQuota, Period, UsageMetric, QuotaArn, ServiceCode, ServiceName. The model does not enumerate catalog contents, so the contents below are recorded behavior only: the expected rows, Descriptions, Values and metric dimensions are those the recorded AWS responses for each ServiceCode return. Modelled errors are AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429 — none is involved here, as every diverging step returned 200.

Cause 1 of 5 — ServiceCode 'codecatalyst' (fixture service-quotas-catalog-list-aws-default-service-quotas-codecatalyst, step task#1).
AWS: ListAWSDefaultServiceQuotas(ServiceCode='codecatalyst') returns the full published CodeCatalyst catalog, every row fully populated, including L-00323126, L-06773CC7, L-079FC7E0 ('References per push', Adjustable false, Unit None, Value 4000), L-0F96E861, L-16D06E6F ('Repositories per space', Adjustable true, Unit None, Value 5000), L-1964BB1A, L-28BEA8AE, L-2B1585B9, L-2C23F8E7, L-2F636CA3, L-404F8380, L-42024A83, L-4B8F3B5A, L-50650A24, L-5E730E2F, L-78EDDBFF, L-8177EC67, L-825141EA, L-83827088, L-892ED829, L-8DC0AB7E, L-95D173D3, L-9C8DC0AC, L-A53531FB, L-A5E929A0, L-AEA4AEDB, L-BEEE9217, L-C026D5A5, L-C2FE829E, L-CD08C7EB, L-DED22179, L-E32C40D7, L-E446046E, L-E44B2A17, L-ECD3D7C5, L-ED5AD0F3, L-F1F2445C, L-F6E274FB, L-FA908705 and L-FBC5DFC5; and each of L-109E3AB2, L-3A718BEC, L-401675F7, L-45B15694, L-54710612, L-66F8F842, L-D7D81B65 carries its published Description ('The maximum number of projects per space.', 'The maximum size (in KiB) of a workflow definition file.', 'The maximum number of (open or otherwise) pull requests per space.', 'The maximum number of Slack channels per space', 'The maximum number of secrets per space.', 'The maximum size (in MiB) of the combined metadata per commit.', 'The maximum number of workflows per space.' respectively).
Emulator: answers 200 but $.Quotas contains none of the 40 QuotaCodes listed above (each compares as missing/None), and the seven rows that are present are served with Description absent.
Why: a client enumerating CodeCatalyst default quotas sees a catalog roughly a seventh of its real size, so quota-code lookups (GetAWSDefaultServiceQuota-style flows, console quota pages, capacity-planning tooling) report 'no such quota' for codes that exist, and the rows that do come back cannot be rendered because Description is null where the client expects a non-empty string.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'codecatalyst' and the ListAWSDefaultServiceQuotas handler that projects it into ServiceQuota members — the rows must be seeded and the Description member populated for every row.
Traces: service-quotas-catalog-list-aws-default-service-quotas-codecatalyst#task#1.

Cause 2 of 5 — ServiceCode 'dataexchange' (fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1).
AWS: the AWS Data Exchange catalog includes L-09B749AD, L-237CFF3D, L-2BA57A8A, L-4F329808 ('Amazon API Gateway API assets per revision', Adjustable true, Unit None, Value 20), L-50515269 ('Concurrent in progress jobs to import assets from a signed URL', Adjustable false, Unit None, Value 10), L-52E2E63A ('Data sets per account', Adjustable true, Unit None, Value 3000), L-60973A49 ('Amazon S3 data access assets per revision', Adjustable true, Unit None, Value 5), L-7053BE85, L-8EB7960E, L-9961D71E, L-9D7AE86C and L-A8722A7A, each with QuotaArn arn:aws:servicequotas:<region>::dataexchange/<QuotaCode>, ServiceCode 'dataexchange' and ServiceName 'AWS Data Exchange'.
Emulator: answers 200 with a Quotas list in which all twelve of those QuotaCodes are missing.
Why: the dataexchange default-quota catalog is still short of its published rows, so a client cannot discover or request increases for asset/revision/job quotas that AWS does publish. Open issue 20261219T120013Z-service-quotas-dataexchange-default-quota-catalog-omits-sixteen.md covers an earlier set of dataexchange omissions; the twelve codes above are NOT in its replay key and are still omitted after it, so they need closing separately.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'dataexchange'.
Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1.

Cause 3 of 5 — ServiceCode 'datapipeline' (fixture service-quotas-catalog-list-aws-default-service-quotas-datapipeline, step task#1).
AWS: row L-A7452F9F carries Description 'The maximum number of UTF8 bytes per object (including field names).' — the parenthetical scope qualifier is part of the published text.
Emulator: serves the same row with Description 'The maximum number of UTF8 bytes per object.', dropping '(including field names)'.
Why: the Description is the user-facing definition of what the limit measures; a client (or a human reading a console/quota report) is told the limit applies to object bytes generally rather than to object bytes including field names, which changes how the limit is computed against a pipeline definition.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'datapipeline' — restore the published Description text for L-A7452F9F verbatim.
Traces: service-quotas-catalog-list-aws-default-service-quotas-datapipeline#task#1.

Cause 4 of 5 — ServiceCode 'ec2-ipam' (fixture service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam, step task#1).
AWS: row L-BE3D23C2 carries Description 'The maximum number of allocations you can have in an IPAM pool.'
Emulator: serves 'The maximum number of allocations you can have per IPAM pool.' ('per' in place of 'in an').
Why: Description is compared verbatim by clients that snapshot or diff the quota catalog, so a re-worded row reads as a changed quota definition.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'ec2-ipam' — restore the published Description text for L-BE3D23C2 verbatim.
Traces: service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam#task#1.

Cause 5 of 5 — ServiceCode 'kms' (fixture service-quotas-catalog-list-aws-default-service-quotas-kms, step task#1).
AWS: the AWS KMS catalog includes, among others, L-0428A42E, L-08932E37, L-1233BF9B, L-16B46EF0, L-19C26D0A, L-1D966DA0, L-32B67F4A, L-340F62FB, L-3B372FA9, L-3C995F2B, L-635264CC, L-6B8C93BD, L-6E3AF000, L-705B9E79, L-74021A59, L-77042783, L-7851D255, L-79E0D0AB, L-7D6DE447, L-99631835, L-9D770618, L-9DDDE6CA, L-9F1FCF6D, L-A2A30EC6 ('GetKeyPolicy request rate', Adjustable true, Period 1 SECOND, Unit None, UsageMetric AWS/Usage CallCount with MetricDimensions Resource 'GetKeyPolicy', Service 'KMS', Type 'API', Value 1000), L-A3828E1F, L-BE799B67, L-BF3F8F1D, L-C2F1777E, L-D2EEB5E0, L-D39AB822, L-D594A657, L-DB3BF542, L-E20AA94C, L-E99520CB, L-F20EBCB7, L-F33DCFEB, L-F7504F73, L-F83AC7F7 and L-FAE8F084. It also returns L-2AC98190 with Description 'Maximum requests for cryptographic operations with RSA CMKs per second. This shared quota applies to Encrypt, Decrypt, ReEncrypt, Sign, and Verify requests using RSA CMKs. When you reach this quota, KMS rejects this type of request for the remainder of the interval.'; L-DC14942D with Description 'Maximum DeriveSharedSecret, Sign, and Verify requests with ECC KMS keys and Decrypt, DeriveSharedSecret, Encrypt, Sign, and Verify requests with SM2 (China Regions only) KMS keys per second. When you reach this quota, KMS rejects this type of request for the remainder of the interval.' and UsageMetric.MetricDimensions.Resource 'CryptographicOperationsEcc'; and L-FCE4492D with Value 1.
Emulator: answers 200 with all 39 QuotaCodes above missing from $.Quotas; L-2AC98190.Description re-worded to 'Maximum requests per second for cryptographic operations with RSA KMS keys. This shared quota applies to Encrypt, Decrypt, ReEncrypt, Sign and Verify requests with RSA KMS keys. When you reach this quota, KMS rejects this type of request for the remainder of the interval.'; L-DC14942D served with Description absent and UsageMetric.MetricDimensions.Resource 'CryptographicOperationsEccSm2'; L-FCE4492D.Value 4 instead of 1.
Why: KMS request-rate quotas drive client-side throttling and capacity planning. Missing rows make whole operation rate limits undiscoverable, a wrong Value (4 vs 1) misstates the limit by a factor of four, and a wrong UsageMetric MetricDimensions.Resource points CloudWatch AWS/Usage CallCount lookups at a dimension that does not exist, so usage-vs-quota dashboards resolve nothing. Open issue 20261217T091613Z-service-quotas-listawsdefaultservicequotas-omits-every-healthlake-elasticmapreduce-kms-iotthingsgraph-row.md names the kms fixture among its trace ids, but the QuotaCodes above are not in its replay key and still diverge, so this residual set is net-new and must be closed on its own.
Fix: the service-quotas default-quota catalog seed data for ServiceCode 'kms' and the row projection in the ListAWSDefaultServiceQuotas handler (missing rows, Description population, Value, and the UsageMetric MetricDimensions mapping).
Traces: service-quotas-catalog-list-aws-default-service-quotas-kms#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (/__admin/health 200, data listener up): 277 steps, 115 passed, 162 mismatched, score 41.5%. Five divergence clusters carry no owning issue and no stub; all five are service=service-quotas, operation=ListAWSDefaultServiceQuotas, verdict=mismatch, expected_status 200 / actual_status 200 (body-only divergence).

1) fixture service-quotas-catalog-list-aws-default-service-quotas-codecatalyst, step task#1 — detail: '$.Quotas[QuotaCode="L-3A718BEC"].Description: missing (expected \'The maximum size (in KiB) of a workflow definition file.\', got None)', '$.Quotas[QuotaCode="L-401675F7"].Description: missing (expected \'The maximum number of (open or otherwise) pull requests per space.\', got None)', '$.Quotas[QuotaCode="L-54710612"].Description: missing', '$.Quotas[QuotaCode="L-D7D81B65"].Description: missing', '$.Quotas[QuotaCode="L-45B15694"].Description: missing', '$.Quotas[QuotaCode="L-66F8F842"].Description: missing', '$.Quotas[QuotaCode="L-109E3AB2"].Description: missing', '$.Quotas[QuotaCode="L-16D06E6F"]: missing (expected {Adjustable: True, Description: \'The maximum number of source repositories per space.\', QuotaName: \'Repositories per space\', Unit: \'None\', Value: 5000.0}, got None)', '$.Quotas[QuotaCode="L-079FC7E0"]: missing (expected {Adjustable: False, QuotaName: \'References per push\', Value: 4000.0}, got None)', '$.Quotas[QuotaCode="L-8DC0AB7E"]: missing'. divergence_key lists 47 diverging paths, of which 40 are whole-row misses.

2) fixture service-quotas-catalog-list-aws-default-service-quotas-dataexchange, step task#1 — detail: '$.Quotas[QuotaCode="L-4F329808"]: missing (expected {... QuotaName: \'Amazon API Gateway API assets per revision\', Value: 20.0}, got None)', '$.Quotas[QuotaCode="L-60973A49"]: missing (... \'Amazon S3 data access assets per revision\', Value: 5.0)', '$.Quotas[QuotaCode="L-50515269"]: missing (... \'Concurrent in progress jobs to import assets from a signed URL\', Value: 10.0)', '$.Quotas[QuotaCode="L-52E2E63A"]: missing (... \'Data sets per account\', Value: 3000.0)', '$.Quotas[QuotaCode="L-237CFF3D"]: missing'. divergence_key: L-09B749AD, L-237CFF3D, L-2BA57A8A, L-4F329808, L-50515269, L-52E2E63A, L-60973A49, L-7053BE85, L-8EB7960E, L-9961D71E, L-9D7AE86C, L-A8722A7A (12 rows).

3) fixture service-quotas-catalog-list-aws-default-service-quotas-datapipeline, step task#1 — detail: '$.Quotas[QuotaCode="L-A7452F9F"].Description: value_mismatch (expected \'The maximum number of UTF8 bytes per object (including field names).\', got \'The maximum number of UTF8 bytes per object.\')'.

4) fixture service-quotas-catalog-list-aws-default-service-quotas-ec2-ipam, step task#1 — detail: '$.Quotas[QuotaCode="L-BE3D23C2"].Description: value_mismatch (expected \'The maximum number of allocations you can have in an IPAM pool.\', got \'The maximum number of allocations you can have per IPAM pool.\')'.

5) fixture service-quotas-catalog-list-aws-default-service-quotas-kms, step task#1 — detail: '$.Quotas[QuotaCode="L-2AC98190"].Description: value_mismatch (expected \'Maximum requests for cryptographic operations with RSA CMKs per second. ...\', got \'Maximum requests per second for cryptographic operations with RSA KMS keys. ...\')', '$.Quotas[QuotaCode="L-DC14942D"].Description: missing (expected \'Maximum DeriveSharedSecret, Sign, and Verify requests with ECC KMS keys and Decrypt, DeriveSharedSecret, Encrypt, Sign, and Verify requests with SM2 (China Regions only) KMS keys per second. ...\', got None)', '$.Quotas[QuotaCode="L-DC14942D"].UsageMetric.MetricDimensions.Resource: value_mismatch (expected \'CryptographicOperationsEcc\', got \'CryptographicOperationsEccSm2\')', '$.Quotas[QuotaCode="L-FCE4492D"].Value: value_mismatch (expected 1.0, got 4.0)', '$.Quotas[QuotaCode="L-A2A30EC6"]: missing (expected {QuotaName: \'GetKeyPolicy request rate\', Period: {SECOND,1}, Value: 1000.0, UsageMetric.MetricDimensions.Resource: \'GetKeyPolicy\'}, got None)'. divergence_key lists 39 whole-row misses plus the four field-level paths above.

Smithy (services/service-com-amazonaws-servicequotas-servicequotasv20190624): ListAWSDefaultServiceQuotas input ServiceCode required, output Quotas: ServiceQuotaListDefinition + NextToken, @paginated(items=Quotas). No status or error-code divergence in any of the five clusters — all five are 200/200 body divergences.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Or reproduce each cause directly against the running emulator:
   a. POST ServiceQuotas.ListAWSDefaultServiceQuotas with {"ServiceCode":"codecatalyst"} and compare $.Quotas against the recorded response for fixture service-quotas-catalog-list-aws-default-service-quotas-codecatalyst step task#1: 40 QuotaCodes (L-00323126, L-079FC7E0, L-16D06E6F, L-8DC0AB7E, ... L-FBC5DFC5) are absent and L-109E3AB2, L-3A718BEC, L-401675F7, L-45B15694, L-54710612, L-66F8F842, L-D7D81B65 come back with no Description.
   b. {"ServiceCode":"dataexchange"} — L-09B749AD, L-237CFF3D, L-2BA57A8A, L-4F329808, L-50515269, L-52E2E63A, L-60973A49, L-7053BE85, L-8EB7960E, L-9961D71E, L-9D7AE86C, L-A8722A7A are absent (fixture ...-dataexchange step task#1).
   c. {"ServiceCode":"datapipeline"} — read $.Quotas[QuotaCode='L-A7452F9F'].Description; it omits '(including field names)' (fixture ...-datapipeline step task#1).
   d. {"ServiceCode":"ec2-ipam"} — read $.Quotas[QuotaCode='L-BE3D23C2'].Description; it says 'per IPAM pool' instead of 'in an IPAM pool' (fixture ...-ec2-ipam step task#1).
   e. {"ServiceCode":"kms"} — 39 QuotaCodes including L-A2A30EC6 are absent; L-DC14942D has no Description and MetricDimensions.Resource 'CryptographicOperationsEccSm2'; L-FCE4492D.Value is 4 not 1; L-2AC98190.Description is re-worded (fixture ...-kms step task#1).
3. Each call returns HTTP 200 in all five cases, so diff the JSON body, not the status.
