Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-schedule-stop-and-restart-round-trip
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-schedule-stop-and-restart-round-trip glue-crawler-start-stop-and-crawl-history
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetCrawler|2xx->2xx|$.Crawler.Version
Issue-Key: glue|StartCrawler|4xx->4xx|$.Message
Issue-Key: glue|GetCrawler|2xx->2xx|$.Crawler.LastCrawl.LogGroup
Issue-Key: glue|GetCrawler|2xx->2xx|$.Crawler.LastCrawl.LogStream
Issue-Key: glue|GetCrawler|2xx->2xx|$.Crawler.LastCrawl.MessagePrefix
Issue-Key: glue|GetCrawler|2xx->2xx|$.Crawler.LastCrawl.Status
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Key: glue|ListCrawls|2xx->2xx|$.Crawls[*].CrawlId
Issue-Key: glue|ListCrawls|2xx->2xx|$.Crawls[*].LogGroup
Issue-Key: glue|ListCrawls|2xx->2xx|$.Crawls[*].LogStream
Issue-Key: glue|ListCrawls|2xx->2xx|$.Crawls[*].MessagePrefix
Issue-Key: glue|GetTable|2xx->2xx|$.Table.LastAccessTime
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Owner
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Parameters.CRAWL_RUN_ID
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Parameters.areColumnsQuoted
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Parameters.averageRecordSize
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Parameters.columnsOrdered
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Parameters.recordCount
Issue-Key: glue|GetTable|2xx->2xx|$.Table.StorageDescriptor.BucketColumns
Issue-Key: glue|GetTable|2xx->2xx|$.Table.StorageDescriptor.NumberOfBuckets
Issue-Key: glue|GetTable|2xx->2xx|$.Table.StorageDescriptor.Parameters
Issue-Key: glue|ListCrawls|2xx->2xx|$.Crawls[*].Summary
Issue-Related: 20261209T190429Z-glue-table-reads-and-updatetable-mishandle-tableinput-targeting.md
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue crawler lifecycle omits crawl log bindings and rewrites crawler refusal messages

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCrawler

## Description
Eight causes in the Glue crawler surface: crawl records carry no CloudWatch log binding, the crawler's Version never advances, a stopped-then-rerun crawl lands in the wrong terminal status with a non-AWS Summary encoding, the crawler-written table lacks the parameters a Glue crawler always writes, and both state refusals are reworded.

AWS (general): every crawl is bound to CloudWatch Logs — LastCrawlInfo and ListCrawls entries carry LogGroup "/aws-glue/crawlers", LogStream = the crawler's name, and MessagePrefix = the crawl id (Smithy: com.amazonaws.glue#LastCrawlInfo declares Status, ErrorMessage, LogGroup, LogStream, MessagePrefix and StartTime; Crawl declares LogGroup and LogStream). A crawler's Version advances on each definition update. A crawl that completes reports LastCrawlInfo.Status SUCCEEDED, and ListCrawls' Summary is Glue's per-entity change document keyed by entity type and action (e.g. a TABLE/ADD entry naming the tables added), not a flat counter object. A crawler that writes a CSV table sets Owner, the recordCount/averageRecordSize/columnsOrdered/areColumnsQuoted/CRAWL_RUN_ID table parameters and the full StorageDescriptor.Parameters set (classification, delimiter, compressionType, sizeKey, objectCount, UPDATED_BY_CRAWLER, CrawlerSchemaSerializerVersion/DeserializerVersion, typeOfData, skip.header.line.count), with StorageDescriptor.NumberOfBuckets -1 and BucketColumns [].

Emulator (general): LogGroup/LogStream/MessagePrefix are never emitted, Version stays 1, the completed crawl is reported CANCELLED, Summary is a flat {"TablesCreated":...} counter, the crawler-written table gets none of the crawler parameters, and the two refusal messages are the emulator's own.

Why: a client that follows a crawl into CloudWatch Logs has nothing to follow; a client polling for SUCCEEDED never sees it; a client parsing Summary cannot read it; an Athena/ETL consumer that depends on the crawler-written table parameters (header skipping, classification, record counts) reads a table AWS would never have produced; and message-matching clients see non-AWS refusal text.

Fix: the crawler state and GetCrawler/ListCrawls serializers (log bindings, Version, terminal Status, Summary document), the crawler's table-writing path (table and storage-descriptor parameters, NumberOfBuckets -1, BucketColumns, Owner, VersionId), and the StartCrawler/StopCrawler refusal messages.

Cause 1 of 8: GetCrawler reports Crawler.Version 1 after the schedule/stop/restart round trip where AWS reports 2. Trace: glue-crawler-schedule-stop-and-restart-round-trip#task#7.
Cause 2 of 8: StartCrawler on a running crawler. AWS Message: "Crawler is already running." (fixed text, no names). Emulator: "Crawler with name <name> has already started". Trace: glue-crawler-start-stop-and-crawl-history#task#9.
Cause 3 of 8: GetCrawler after the first crawl omits LastCrawl.LogGroup/LogStream/MessagePrefix and reports LastCrawl.Status CANCELLED where AWS reports SUCCEEDED. Trace: glue-crawler-start-stop-and-crawl-history#task#11.
Cause 4 of 8: StopCrawler on a crawler that is not running. AWS Message: "Crawler is not running." (fixed text). Emulator: "Crawler with name <name> is not running". Trace: glue-crawler-start-stop-and-crawl-history#task#12.
Cause 5 of 8: ListCrawls omits Crawls[].LogGroup/LogStream/MessagePrefix, and its CrawlId is not the id the fixture's stopped crawl was issued. Trace: glue-crawler-start-stop-and-crawl-history#task#13.
Cause 6 of 8: GetCrawler on the second crawl again omits LastCrawl.LogGroup/LogStream/MessagePrefix. Trace: glue-crawler-start-stop-and-crawl-history#task#16.
Cause 7 of 8: GetTable on the crawler-written table omits Owner, LastAccessTime, all five crawler table parameters and the whole StorageDescriptor.Parameters map, omits StorageDescriptor.BucketColumns, reports NumberOfBuckets 0 instead of -1, and reports VersionId '1' where AWS reports '0'. Trace: glue-crawler-start-stop-and-crawl-history#task#17.
Cause 8 of 8: ListCrawls for the completed crawl omits the log bindings and encodes Summary as a flat counter object instead of Glue's TABLE/ADD change document. Trace: glue-crawler-start-stop-and-crawl-history#task#18.

## Evidence
Cause 1: $.Crawler.Version expected 2, got 1.
Cause 2: $.Message expected 'Crawler is already running.', got 'Crawler with name <name> has already started'.
Cause 3: $.Crawler.LastCrawl.LogGroup missing (expected '/aws-glue/crawlers'); LogStream missing (expected the crawler name); MessagePrefix missing; Status expected 'SUCCEEDED', got 'CANCELLED'.
Cause 4: $.Message expected 'Crawler is not running.', got 'Crawler with name <name> is not running'.
Cause 5: $.Crawls[0].LogGroup/LogStream/MessagePrefix missing; $.Crawls[0].CrawlId is not the stopped crawl's id.
Cause 6: $.Crawler.LastCrawl.LogGroup/LogStream/MessagePrefix missing.
Cause 7: $.Table.Owner, .LastAccessTime, .Parameters.recordCount/.averageRecordSize/.columnsOrdered/.areColumnsQuoted/.CRAWL_RUN_ID, .StorageDescriptor.BucketColumns and .StorageDescriptor.Parameters all missing; NumberOfBuckets expected -1 got 0; VersionId expected '0' got '1'.
Cause 8: $.Crawls[0].LogGroup/LogStream/MessagePrefix missing; $.Crawls[0].Summary expected the '{"TABLE":{"ADD":"{\\"Details\\":{\\"names\\":[...]},\\"Count\\":1}"}}' document, got '{"TablesCreated":0,"TablesUpdated":1,...}'.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-crawler-schedule-stop-and-restart-round-trip#task#7 and glue-crawler-start-stop-and-crawl-history#task#9, #task#11, #task#12, #task#13, #task#16, #task#17 and #task#18.
