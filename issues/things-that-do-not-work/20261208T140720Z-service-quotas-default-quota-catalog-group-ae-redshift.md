Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-redshift
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-redshift service-quotas-catalog-list-aws-default-service-quotas-s3
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-01DE90DD"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2E428669"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-4D30B127"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-7C6A532D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A4D89F59"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D8ECCA81"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F9D462EE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BB883139"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DC2B2D3D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DEDCCF9D"]
Issue-Commit: 17f9a55bd55e8cac03384e6525f21c243c691262

# service-quotas default-quota catalog group AE: redshift rows omitted and re-worded while the s3 catalog omits two Glacier rows and serves one AWS does not

> _Note: this issue was identified against the code base at commit `17f9a55bd55e8cac03384e6525f21c243c691262`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas answers HTTP 200 for ServiceCodes 'redshift' and 's3' while the per-ServiceCode default-quota catalog it serves diverges from AWS's: rows AWS publishes are absent, two present rows carry a re-worded Description, and — unique to 's3' in this replay — the emulator serves a row under a QuotaCode that AWS does not return for that ServiceCode at all. Same single fault as groups AC and AD: the catalog data keyed by (ServiceCode, QuotaCode) that the handler reads, not the serializer.

AWS reference: Smithy ListAWSDefaultServiceQuotas (input ServiceCode required @length 1..63 pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$; output Quotas -> ServiceQuotaListDefinition; @paginated items=Quotas, pageSize=MaxResults; errors AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429) and shape ServiceQuota (ServiceCode, ServiceName, QuotaArn, QuotaCode @length 1..128 — doc 'Specifies the quota identifier', QuotaName, Value -> QuotaValue double @range 0..1e10, Unit, Adjustable default false, GlobalQuota default false, UsageMetric -> MetricInfo, Period -> QuotaPeriod, Description @length 0..350 — doc 'The quota description.'). The model fixes the row shape but never the catalog membership or text, so what follows is recorded behavior only, taken from the recorded 200 responses. The QuotaArn region segment and the emulator's host/port are per-environment and are not requirements.

There are 2 causes in this bundle. A fixer must close both before submitting.

=== Cause 1 of 2: ServiceCode 'redshift' — five rows absent, two Descriptions re-worded ===
AWS: Description on L-4D30B127 is 'The maximum size of a single row when loading by using the COPY command.' and on L-2E428669 'The maximum number of user snapshots for this account in the current AWS Region.' The recording also returns complete rows for L-01DE90DD, L-7C6A532D, L-A4D89F59, L-D8ECCA81 and L-F9D462EE, each with ServiceCode 'redshift', ServiceName 'Amazon Redshift', QuotaArn arn:aws:servicequotas:<region>::redshift/<QuotaCode>, QuotaName, Description, Unit 'None', Adjustable, GlobalQuota false and Value — e.g. L-D8ECCA81 'Tables for 8xlarge cluster node type' (Description 'The maximum number of tables for the 8xlarge cluster node type.', Adjustable false, Value 200000), L-F9D462EE 'Nodes' (Description 'The maximum number of nodes across all database instances for this account in the current AWS Region.', Adjustable true, Value 200), L-7C6A532D 'Cluster IAM roles for Amazon Redshift to access other AWS services' (Adjustable false, Value 50).
Emulator: the five QuotaCodes report `missing (expected {...}, got None)`; L-4D30B127's Description is served as 'The maximum allowed size of a single row when loading by using the COPY command.' and L-2E428669's as 'The maximum number of snapshots for this account in the current AWS Region.' — the latter drops 'user', which is what distinguishes user snapshots from automated ones.
Why: the node count, per-node-type table count and cluster IAM-role ceilings are the figures a Redshift provisioning client must read before scaling a cluster or attaching a role; none is discoverable from the 200 response. The dropped 'user' qualifier changes which snapshots the quota counts, so a snapshot-retention planner compares against the wrong population.
Fix: the per-ServiceCode default-quota catalog data behind the ListAWSDefaultServiceQuotas handler in the service-quotas crate — add the five 'redshift' rows and restore AWS's Description text on L-4D30B127 and L-2E428669.
Traces: service-quotas-catalog-list-aws-default-service-quotas-redshift#task#1.

=== Cause 2 of 2: ServiceCode 's3' — two S3 Glacier rows absent and an unpublished 'General purpose buckets' row served ===
AWS: for ServiceCode 's3' the recording returns rows for L-BB883139 ('S3 Glacier: Number of random restore requests.', Description 'The number of random restore requests from S3 Glacier storage class per PiB stored per day.', Adjustable false, Unit 'None', Value 35) and L-DEDCCF9D ('S3 Glacier: Provisioned capacity units', Description 'The maximum number of S3 Glacier storage class provisioned capacity units available to purchase per account.', Adjustable false, Unit 'None', Value 2), both with ServiceName 'Amazon Simple Storage Service (Amazon S3)' and QuotaArn arn:aws:servicequotas:<region>::s3/<QuotaCode>; and it returns NO row for QuotaCode L-DC2B2D3D.
Emulator: L-BB883139 and L-DEDCCF9D are absent, and an EXTRA row is served for L-DC2B2D3D ('General purpose buckets', Description 'The maximum number of general purpose buckets.', Value 10000, Adjustable true, Unit 'None', GlobalQuota false) that the recorded catalog does not contain.
Why: a client enumerating S3's defaults cannot discover the Glacier restore-request rate or the provisioned-capacity-unit ceiling at all, so restore-throughput planning has no quota to check against; and the extra row makes a quota-drift auditor report a quota that does not exist on AWS for this ServiceCode, which fails a catalog-equality check from the other direction — the catalog is wrong in membership, not only in content.
Fix: same catalog data — add the two 's3' Glacier rows and remove the L-DC2B2D3D row from the 's3' row set (or re-key it onto whatever ServiceCode AWS publishes it under, which this recording does not state).
Traces: service-quotas-catalog-list-aws-default-service-quotas-s3#task#1.

Relation to open issues: both clusters are net-new — the replay reports stub_path empty and owned_by empty for each. The open issue 'Default-quota catalog group T: application-signals cassandra chime cloudtrail codedeploy codepipeline monitoring quicksight redshift rows omitted and ...' (20261206T074357Z-service-quotas-default-quota-catalog-group-t-application-signals-cassandra.md) names the 'redshift' ServiceCode and the same handler, but it does not carry these replay keys, so it does not cover these divergences; resolved issues that previously named 'redshift' and 's3' (20261201T050222Z group F, 20261204T155554Z group P, 20261205T091500Z group P residue) cover nothing. No open issue mentions the extra L-DC2B2D3D row.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; /__admin/health answered 200). Summary: 249 fixtures replayed, 270 steps, 98 passed, 172 mismatched, 0 errored, 0 blocked, score 36.3%, bootstrap_signal false, 89 divergence clusters. Both clusters: service service-quotas, operation ListAWSDefaultServiceQuotas, verdict mismatch, expected_status 200, actual_status 200, stub_path "", owned_by [] (net-new), step_key task#1, affected_count 1.

1) fixture service-quotas-catalog-list-aws-default-service-quotas-redshift, step task#1 — 7 diverging paths:
   $.Quotas[QuotaCode="L-4D30B127"].Description: expected 'The maximum size of a single row when loading by using the COPY command.', got 'The maximum allowed size of a single row when loading by using the COPY command.'
   $.Quotas[QuotaCode="L-2E428669"].Description: expected 'The maximum number of user snapshots for this account in the current AWS Region.', got 'The maximum number of snapshots for this account in the current AWS Region.'
   $.Quotas[QuotaCode="L-D8ECCA81"]: missing — expected {'Adjustable': False, 'Description': 'The maximum number of tables for the 8xlarge cluster node type.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::redshift/L-D8ECCA81', 'QuotaCode': 'L-D8ECCA81', 'QuotaName': 'Tables for 8xlarge cluster node type', 'ServiceCode': 'redshift', 'ServiceName': 'Amazon Redshift', 'Unit': 'None', 'Value': 200000.0}, got None
   $.Quotas[QuotaCode="L-F9D462EE"]: missing — expected {'Adjustable': True, 'Description': 'The maximum number of nodes across all database instances for this account in the current AWS Region.', 'QuotaName': 'Nodes', 'Unit': 'None', 'Value': 200.0}, got None
   $.Quotas[QuotaCode="L-7C6A532D"]: missing — expected {'Adjustable': False, 'Description': 'The maximum number of IAM roles that you can associate with a cluster to authorize Amazon Redshift to access other AWS services for the user that owns the cluster and IAM roles.', 'QuotaName': 'Cluster IAM roles for Amazon Redshift to access other AWS services', 'Unit': 'None', 'Value': 50.0}, got None
   $.Quotas[QuotaCode="L-A4D89F59"]: missing (got None)
   $.Quotas[QuotaCode="L-01DE90DD"]: missing (got None)

2) fixture service-quotas-catalog-list-aws-default-service-quotas-s3, step task#1 — 3 diverging paths:
   $.Quotas[QuotaCode="L-BB883139"]: missing — expected {'Adjustable': False, 'Description': 'The number of random restore requests from S3 Glacier storage class per PiB stored per day.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::s3/L-BB883139', 'QuotaCode': 'L-BB883139', 'QuotaName': 'S3 Glacier: Number of random restore requests.', 'ServiceCode': 's3', 'ServiceName': 'Amazon Simple Storage Service (Amazon S3)', 'Unit': 'None', 'Value': 35.0}, got None
   $.Quotas[QuotaCode="L-DEDCCF9D"]: missing — expected {'Adjustable': False, 'Description': 'The maximum number of S3 Glacier storage class provisioned capacity units available to purchase per account.', 'QuotaName': 'S3 Glacier: Provisioned capacity units', 'Unit': 'None', 'Value': 2.0}, got None
   $.Quotas[QuotaCode="L-DC2B2D3D"]: extra — expected None, got {'ServiceCode': 's3', 'ServiceName': 'Amazon Simple Storage Service (Amazon S3)', 'QuotaArn': 'arn:aws:servicequotas:us-west-2::s3/L-DC2B2D3D', 'QuotaCode': 'L-DC2B2D3D', 'QuotaName': 'General purpose buckets', 'Value': 10000.0, 'Unit': 'None', 'Adjustable': True, 'GlobalQuota': False, 'Description': 'The maximum number of general purpose buckets.'}

Smithy consulted (model services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json): ListAWSDefaultServiceQuotas signature/errors and shape ServiceQuota as quoted in the description. The model fixes the row shape, not the catalog membership, so the present/absent row sets and the texts above come from the recorded responses.

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm /__admin/health answers 200.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). The two fixtures to re-run after a fix are:
   - service-quotas-catalog-list-aws-default-service-quotas-redshift, step task#1
   - service-quotas-catalog-list-aws-default-service-quotas-s3, step task#1
3. Equivalently by hand against the emulator's data listener:
   aws --endpoint-url http://<emulator-host>:<port> service-quotas list-aws-default-service-quotas --service-code redshift
   aws --endpoint-url http://<emulator-host>:<port> service-quotas list-aws-default-service-quotas --service-code s3
   paginating with --next-token until NextToken is absent so the whole catalog is collected.
4. For redshift: index Quotas by QuotaCode and look up L-D8ECCA81, L-F9D462EE, L-7C6A532D, L-A4D89F59 and L-01DE90DD — each is absent. Read Description on L-4D30B127 (extra word 'allowed') and on L-2E428669 (the word 'user' dropped before 'snapshots').
5. For s3: look up L-BB883139 and L-DEDCCF9D — both absent. Then look up L-DC2B2D3D — a 'General purpose buckets' row with Value 10000 IS served, although the recorded AWS catalog for ServiceCode 's3' contains no such row; this is a membership error in the opposite direction and is only visible by diffing the full returned QuotaCode set against the recording.
6. Status is 200 on both sides, so only a body comparison reveals either divergence.
