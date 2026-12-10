Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-reserved-offering-filter-and-id-agreement
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-reserved-offering-filter-and-id-agreement elasticache-describe-service-updates-status-filter-count-limit elasticache-serverless-cache-data-storage-unit
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeReservedCacheNodesOfferings|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|DescribeReservedCacheNodes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261210T002839Z-elasticache-request-validation-returns-smithy-validationerror-instead-of.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# ElastiCache error messages diverge from AWS wording on correctly coded rejections

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedCacheNodesOfferings

## Description
Four distinct, net-new wire causes with one shared fault: the emulator refuses the request with the right HTTP status and the right ElastiCache error code, but with its own prose instead of the message AWS returns for that error class. An error message is part of the wire contract, so each of these is a divergence even though the code matches. The closest open issue, '20261209T195053Z-elasticache-7-net-new-causes-name-engine-validation.md', records the same KIND of defect for other operations (CreateUserGroup's DuplicateUserName text and ModifyServerlessCache's InvalidParameterCombination text) from the behavioral corpus; it does not cover any of the four operations below. All four causes must be closed before this issue is submitted.

Cause 1 of 4: DescribeReservedCacheNodesOfferings rejects an invalid Duration with the wrong message.
AWS: Smithy: DescribeReservedCacheNodesOfferings.Duration (String) with modeled error InvalidParameterValueException -> awsQueryError code `InvalidParameterValue`, HTTP 400. Recorded behavior: an unsupported Duration is refused with HTTP 400, code `InvalidParameterValue` and the message "The parameter Duration has an invalid value: " + <the rejected Duration from the request> + ".  Please use one of the following values: 31536000, 1y, p1y, 1, 94608000, 3y, p3y, 3" — the two sentences and the accepted-value list are fixed text (note AWS's two spaces after the first full stop, and that the list includes the 1y/p1y/3y/p3y aliases as well as the second-counts and the plain 1/3), and only the offending value is taken from the request.
Emulator: HTTP 400 and code `InvalidParameterValue` are right, but the message is "Invalid value <value> for Duration: must be one of 1 | 31536000 | 3 | 94608000." — different wording, pipe-separated, and it omits the year-form aliases AWS lists as accepted.
Why: a client matching or displaying the message does not recognise the refusal, and the emulator's list tells the caller that the documented '1y'/'p1y'/'3y'/'p3y' forms are not accepted when AWS accepts them — so a caller 'fixing' its request from this message writes something narrower than AWS allows.
Fix: the Duration validation message in the DescribeReservedCacheNodesOfferings handler in the elasticache crate (shared with DescribeReservedCacheNodes — see Cause 2).
Traces: elasticache-reserved-offering-filter-and-id-agreement#task#5.

Cause 2 of 4: DescribeReservedCacheNodes has the same wrong Duration message.
AWS: Smithy: DescribeReservedCacheNodes.Duration (String), modeled error InvalidParameterValueException -> `InvalidParameterValue`, HTTP 400. Recorded behavior: identical to Cause 1 — "The parameter Duration has an invalid value: <value>.  Please use one of the following values: 31536000, 1y, p1y, 1, 94608000, 3y, p3y, 3".
Emulator: same substitute message as Cause 1.
Why: as Cause 1.
Fix: the same shared Duration validator, reached from the DescribeReservedCacheNodes handler in the elasticache crate.
Traces: elasticache-reserved-offering-filter-and-id-agreement#task#6.

Cause 3 of 4: DescribeServiceUpdates reports an unknown status value instead of the status-filter rule AWS reports.
AWS: Smithy: DescribeServiceUpdates.ServiceUpdateStatus -> ServiceUpdateStatusList @length(min 0, max 3) over enum ServiceUpdateStatus (available | cancelled | expired); modeled error InvalidParameterValueException -> `InvalidParameterValue`, HTTP 400. Recorded behavior: for this request AWS answers HTTP 400, code `InvalidParameterValue` and the wholly fixed message "Too many values provided for service update status." — the count rule is what AWS reports; it does not name the offending value.
Emulator: HTTP 400 and code `InvalidParameterValue` are right, but the message is "The input service update status <value> is not valid." — it reports an unknown-value fault, naming a request value in a message AWS does not emit for this request.
Why: a client matching the documented message text does not recognise the refusal, and is pointed at one value's spelling rather than at the number of status filters it supplied.
Fix: the ServiceUpdateStatus validation message/precedence in the DescribeServiceUpdates handler in the elasticache crate.
Traces: elasticache-describe-service-updates-status-filter-count-limit#task#3.

Cause 4 of 4: CreateServerlessCache reports bad subnet ids instead of the serverless subnet-count rule.
AWS: Smithy: CreateServerlessCache.SubnetIds -> SubnetIdsList (no @length in the model), modeled error InvalidParameterValueException -> `InvalidParameterValue`, HTTP 400. Recorded behavior (recorded behavior only for the count rule — the model states no bound): a serverless cache created with fewer subnets than the service requires is refused with HTTP 400, code `InvalidParameterValue` and the wholly fixed message "Serverless Cache should have total subnetIds between 2 and 3." — the rule, and the 2..3 bounds in it, are fixed text.
Emulator: HTTP 400 and code `InvalidParameterValue` are right, but the message is "Some input subnets in :[<subnet id>] are invalid." — it claims the supplied subnet ids are invalid (and echoes them) instead of stating the cardinality rule.
Why: the message tells the caller its subnet ids are wrong when they are fine and it simply gave too few, so the caller debugs the wrong thing; message-matching clients also miss the refusal.
Fix: the SubnetIds validation in the CreateServerlessCache handler in the elasticache crate — the subnet-count rule must be checked and reported with AWS's sentence before/instead of the per-id validity message.
Traces: elasticache-serverless-cache-data-storage-unit#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator, service elasticache, awsQuery protocol. In all four causes the HTTP status (400) and $.ErrorResponse.Error.Code matched; only $.ErrorResponse.Error.Message diverged.

Cause 1 — elasticache-reserved-offering-filter-and-id-agreement#task#5 (DescribeReservedCacheNodesOfferings): Message expected 'The parameter Duration has an invalid value: 2.  Please use one of the following values: 31536000, 1y, p1y, 1, 94608000, 3y, p3y, 3', got 'Invalid value 2 for Duration: must be one of 1 | 31536000 | 3 | 94608000.' ('2' is the fixture's rejected Duration — a request value filling the template, not part of it).

Cause 2 — elasticache-reserved-offering-filter-and-id-agreement#task#6 (DescribeReservedCacheNodes): same expected and actual message pair as Cause 1.

Cause 3 — elasticache-describe-service-updates-status-filter-count-limit#task#3: Message expected 'Too many values provided for service update status.', got 'The input service update status <value> is not valid.' (the actual message echoed the fixture's generated status token).

Cause 4 — elasticache-serverless-cache-data-storage-unit#task#2 (CreateServerlessCache): Message expected 'Serverless Cache should have total subnetIds between 2 and 3.', got 'Some input subnets in :[subnet-0123456789abcdef0] are invalid.' (the echoed subnet id is the fixture's request value).

## Steps to Reproduce
Boot the emulator from this checkout and replay the elasticache wire fixtures (replay_wire_corpus, trace set simparity-wire-aws-v1). Each cause is one signed awsQuery POST:

Cause 1: Action=DescribeReservedCacheNodesOfferings&Duration=2. Expect 400 / InvalidParameterValue / 'The parameter Duration has an invalid value: 2.  Please use one of the following values: 31536000, 1y, p1y, 1, 94608000, 3y, p3y, 3'. Replay elasticache-reserved-offering-filter-and-id-agreement#task#5.

Cause 2: Action=DescribeReservedCacheNodes&Duration=2. Same expectation. Replay elasticache-reserved-offering-filter-and-id-agreement#task#6.

Cause 3: Action=DescribeServiceUpdates with a ServiceUpdateStatus list containing an unknown value (as recorded). Expect 400 / InvalidParameterValue / 'Too many values provided for service update status.' Replay elasticache-describe-service-updates-status-filter-count-limit#task#3.

Cause 4: Action=CreateServerlessCache&ServerlessCacheName=<any>&Engine=valkey with a single SubnetIds.member.1. Expect 400 / InvalidParameterValue / 'Serverless Cache should have total subnetIds between 2 and 3.' Replay elasticache-serverless-cache-data-storage-unit#task#2.
