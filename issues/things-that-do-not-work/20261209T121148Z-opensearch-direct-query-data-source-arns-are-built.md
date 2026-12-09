Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-direct-query-cloudwatch-source-add-read-list-delete
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-direct-query-cloudwatch-source-add-read-list-delete
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|AddDirectQueryDataSource|2xx->2xx|$.DataSourceArn
Issue-Key: opensearch|GetDirectQueryDataSource|2xx->2xx|$.DataSourceArn
Issue-Key: opensearch|ListDirectQueryDataSources|2xx->2xx|$.DirectQueryDataSources[*]
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: direct-query data-source ARNs are built in the es namespace

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddDirectQueryDataSource

## Description
Every ARN the direct-query data-source surface returns is assembled with the legacy `es` service namespace instead of `opensearch`, on all three paths that publish it. 3 causes, one ARN builder.

AWS (common): a direct-query data source is identified by an ARN in the OpenSearch Service namespace: arn:<partition>:opensearch:<region>:<accountId>:datasource/<dataSourceName>. The fixed parts are the "arn:", the "opensearch" service namespace and the "datasource/" resource type; partition, region, account id and data-source name are taken from the request and the caller's context (recorded behavior — AddDirectQueryDataSource's output member DataSourceArn is modeled only as String, so the namespace is established by the recorded response).
Emulator (common): emits arn:aws:es:<region>:<accountId>:datasource/<dataSourceName> — the service namespace is "es".
Why (common): the ARN is the handle a caller passes to IAM and to tagging/resource-group APIs. A policy written against arn:aws:opensearch:*:*:datasource/* does not match the emulator's ARN, so an authorization decision taken against the returned handle differs from the one AWS would take, and a resource ARN stored by the client cannot be resolved later.
Fix (common): the ARN construction in the opensearch crate's direct-query data-source state/serializer — use the opensearch service namespace for the datasource resource type.

Cause 1 of 3 — AddDirectQueryDataSource.DataSourceArn. Traces: opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#6.
Cause 2 of 3 — GetDirectQueryDataSource.DataSourceArn. Traces: opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#7.
Cause 3 of 3 — ListDirectQueryDataSources.DirectQueryDataSources[].DataSourceArn, which makes the whole list element compare unequal. Traces: opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#9.

## Evidence
Cause 1: $.DataSourceArn expected 'arn:aws:opensearch:<region>:<account>:datasource/<name>', got 'arn:aws:es:<region>:<account>:datasource/<name>'.
Cause 2: $.DataSourceArn — same expected vs actual on the read path.
Cause 3: $.DirectQueryDataSources[0] compares unequal solely because its DataSourceArn is 'arn:aws:es:...' instead of 'arn:aws:opensearch:...'; DataSourceName, DataSourceType.CloudWatchLog.RoleArn, Description and OpenSearchArns all match.

## Steps to Reproduce
1. AddDirectQueryDataSource with a CloudWatchLog DataSourceType; read DataSourceArn (opensearch-direct-query-cloudwatch-source-add-read-list-delete#task#6).
2. GetDirectQueryDataSource for that name; read DataSourceArn (#task#7).
3. ListDirectQueryDataSources; read DirectQueryDataSources[0].DataSourceArn (#task#9).
In each case the service namespace between the partition and the region must be 'opensearch'.
