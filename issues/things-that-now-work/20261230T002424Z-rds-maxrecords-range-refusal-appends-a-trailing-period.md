Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-input-validation
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-input-validation rds-db-parameters-pagination rds-describe-db-engine-versions-invalid-paging-rejected rds-describe-engine-default-cluster-parameters rds-describe-engine-default-parameters rds-option-group-catalog-pagination-and-input-validation rds-refarch-aur-cluster-lookup-routes-on-an-absent-cluster
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeServerlessV2PlatformVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeSourceRegions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBParameters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBEngineVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeEngineDefaultClusterParameters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeEngineDefaultParameters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeOptionGroupOptions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBClusters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# rds MaxRecords range refusal appends a trailing period AWS does not emit (8 causes)

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServerlessV2PlatformVersions

## Description
Every RDS query-protocol read that bounds MaxRecords refuses an out-of-range value with the right HTTP status (400) and the right error Code, but the emulator's message ends with a full stop that AWS's message does not have. The message template AWS emits for this class is exactly:

  Invalid value <value> for MaxRecords. Must be between <min> and <max>

Fixed text: "Invalid value ", " for MaxRecords. Must be between ", " and " — and NO terminating period. Variable parts: <value> is the rejected MaxRecords from the request, <min>/<max> are that operation's modelled page-size bounds (20..100 for the parameter/catalog describes, 1..200 for DescribeServerlessV2PlatformVersions). The emulator emits the same sentence with a trailing "." appended. One shared root cause: the MaxRecords range validator's message formatter, which every one of these handlers routes through.

Cause 1 of 8: DescribeServerlessV2PlatformVersions, MaxRecords=201 (bounds 1..200).
AWS: 400, Code InvalidParameterValue, Message 'Invalid value 201 for MaxRecords. Must be between 1 and 200' (recorded behavior only for the wording; Smithy: DescribeServerlessV2PlatformVersions.MaxRecords is IntegerOptional with the bound enforced by the service, not by a @range trait).
Emulator: same status and code, Message 'Invalid value 201 for MaxRecords. Must be between 1 and 200.' — one extra '.'.
Why: a client that compares the refusal message (assertion, log-scrape, or test oracle) against AWS's text does not match.
Fix: the shared MaxRecords validation message formatter in the rds crate's request-validation layer.
Traces: rds-catalog-describe-input-validation#task#2.

Cause 2 of 8: DescribeSourceRegions, MaxRecords=19 (bounds 20..100). AWS: 400 InvalidParameterValue 'Invalid value 19 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-catalog-describe-input-validation#task#3.

Cause 3 of 8: DescribeDBParameters, MaxRecords=19. AWS: 400 InvalidParameterValue 'Invalid value 19 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-db-parameters-pagination#task#6.

Cause 4 of 8: DescribeDBEngineVersions, MaxRecords=19. AWS: 400 InvalidParameterValue 'Invalid value 19 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-describe-db-engine-versions-invalid-paging-rejected#task#1.

Cause 5 of 8: DescribeEngineDefaultClusterParameters, MaxRecords=5. AWS: 400 InvalidParameterValue 'Invalid value 5 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-describe-engine-default-cluster-parameters#task#3.

Cause 6 of 8: DescribeEngineDefaultParameters, MaxRecords=1000. AWS: 400 InvalidParameterValue 'Invalid value 1000 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-describe-engine-default-parameters#task#2.

Cause 7 of 8: DescribeOptionGroupOptions, MaxRecords=19. AWS: 400 InvalidParameterValue 'Invalid value 19 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-option-group-catalog-pagination-and-input-validation#task#1.

Cause 8 of 8: DescribeDBClusters, MaxRecords=10. AWS: 400 InvalidParameterValue 'Invalid value 10 for MaxRecords. Must be between 20 and 100'. Emulator: same with trailing '.'. Traces: rds-refarch-aur-cluster-lookup-routes-on-an-absent-cluster#task#5.

All eight are the same formatter defect, so one edit to the shared message template closes the bundle; re-replay all eight listed steps.

## Evidence
Replay of the wire corpus, 8 divergence clusters, all verdict=mismatch, all status 400 == expected 400, diverging only on $.ErrorResponse.Error.Message:
- expected 'Invalid value 201 for MaxRecords. Must be between 1 and 200', got 'Invalid value 201 for MaxRecords. Must be between 1 and 200.' (DescribeServerlessV2PlatformVersions)
- expected 'Invalid value 19 for MaxRecords. Must be between 20 and 100', got the same string with a trailing '.' (DescribeSourceRegions, DescribeDBParameters, DescribeDBEngineVersions, DescribeOptionGroupOptions)
- expected 'Invalid value 5 for MaxRecords. Must be between 20 and 100', got '... 100.' (DescribeEngineDefaultClusterParameters)
- expected 'Invalid value 1000 for MaxRecords. Must be between 20 and 100', got '... 100.' (DescribeEngineDefaultParameters)
- expected 'Invalid value 10 for MaxRecords. Must be between 20 and 100', got '... 100.' (DescribeDBClusters)

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Call any of the listed RDS reads with MaxRecords outside its bound, e.g. DescribeSourceRegions with MaxRecords=19, or DescribeServerlessV2PlatformVersions with MaxRecords=201.
3. Read ErrorResponse.Error.Message in the 400 body: it ends with '.', where AWS's message ends after the upper bound digits.
4. Re-replay fixtures rds-catalog-describe-input-validation (task#2, task#3), rds-db-parameters-pagination (task#6), rds-describe-db-engine-versions-invalid-paging-rejected (task#1), rds-describe-engine-default-cluster-parameters (task#3), rds-describe-engine-default-parameters (task#2), rds-option-group-catalog-pagination-and-input-validation (task#1), rds-refarch-aur-cluster-lookup-routes-on-an-absent-cluster (task#5).
