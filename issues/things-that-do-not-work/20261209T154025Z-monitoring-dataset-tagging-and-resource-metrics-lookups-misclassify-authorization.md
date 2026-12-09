Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-dataset-identifier-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-dataset-identifier-length-bounds cloudwatch-get-dataset-identifier-forms cloudwatch-resource-metrics-configuration-absent-replication-group-not-found cloudwatch-tag-resource-arn-length-edge cloudwatch-untag-resource-arn-length-edge
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|AssociateDatasetKmsKey|4xx->4xx|$.Message
Issue-Key: monitoring|GetDataset|4xx->4xx|$.Message
Issue-Key: monitoring|GetDataset|4xx->4xx|$.__type
Issue-Key: monitoring|GetDataset|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->4xx|$.Message
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->4xx|$.__type
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->4xx|status
Issue-Key: monitoring|TagResource|4xx->4xx|$.__type
Issue-Key: monitoring|TagResource|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|TagResource|4xx->4xx|status
Issue-Key: monitoring|UntagResource|4xx->4xx|$.__type
Issue-Key: monitoring|UntagResource|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|UntagResource|4xx->4xx|status
Issue-Related: 20261209T154025Z-monitoring-empty-string-and-over-long-members-raise-missingrequiredparameter.md
Issue-Related: 20261209T154025Z-monitoring-validationexception-messages-truncate-the-offending-value-and-omit.md
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Dataset, tagging and resource-metrics lookups misclassify authorization and not-found refusals

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateDatasetKmsKey

## Description
When a request names a resource by ARN, CloudWatch decides between 'this ARN is not mine' (403 AccessDeniedException), 'this ARN is malformed' (400 InvalidParameterValueException) and 'this ARN is well-formed but absent' (404 ResourceNotFoundException). The emulator picks the wrong branch in five places, and in two of them the HTTP status itself is wrong. 5 causes are bundled here; all 5 must be closed.

Cause 1 of 5 - AssociateDatasetKmsKey with an ARN in a foreign partition: right status, wrong error identity.
AWS: Smithy: DatasetIdentifier @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$ - the partition field is a free token, so a bogus partition passes the pattern and is refused at authorization instead. Recorded: 403 with __type 'com.amazon.coral.service#AccessDeniedException', header x-amzn-query-error 'AccessDenied;Sender', and a Message that names the request's partition token and says it does not match the current one ('Resource ARN partition <partition-from-the-ARN> ...'). Fixed text: the 'Resource ARN partition ' lead-in; variable part: the partition token taken from the request ARN and the emulator's own partition.
Emulator: 403 but __type 'AccessDenied' - a bare code, not the Coral-qualified shape id - and a different Message.
Why: AWS SDKs map __type to a modelled exception class; a bare 'AccessDenied' does not resolve to AccessDeniedException, so the client surfaces an unmodeled/unknown error and loses its retry and credential-refresh behavior.
Fix: the error serializer for the dataset operations - emit the fully-qualified 'com.amazon.coral.service#AccessDeniedException' and CloudWatch's partition-mismatch message.
Traces: cloudwatch-dataset-identifier-length-bounds#task#1

Cause 2 of 5 - GetDataset with an ARN in another region: wrong error identity, wrong message class, and the query-error header is omitted.
AWS: Smithy: GetDataset.DatasetIdentifier @required with the same ARN pattern; the only modeled error is ResourceNotFoundException, so the 403 is a service-common error - recorded behavior. Recorded: 403, __type 'com.amazon.coral.service#AccessDeniedException', header x-amzn-query-error 'AccessDenied;Sender', Message 'Resource ARN region <region-from-the-ARN> does not match the current region <endpoint-region>'. Fixed text: 'Resource ARN region ' and ' does not match the current region '; variable parts: the two region tokens, one from the request ARN and one from the endpoint being called.
Emulator: __type 'AccessDenied', NO x-amzn-query-error header at all, and a generic IAM-policy sentence of the form 'User: <principal-arn> is not authorized to perform: cloudwatch:GetDataset on resource: <arn> because no identity-based policy allows the cloudwatch:GetDataset action'.
Why: the emulator blames IAM policy for what is actually a cross-region ARN mistake, so the caller's remediation (grant the action) is wrong - the fix is to address the right region. The missing x-amzn-query-error header also breaks Query-protocol clients that read the error code from the header.
Fix: GetDataset's ARN resolution and the dataset error serializer - region mismatch must produce the region-mismatch AccessDeniedException with the header set.
Traces: cloudwatch-get-dataset-identifier-forms#task#3

Cause 3 of 5 - GetResourceMetricsConfiguration for an absent ElastiCache replication group returns 400 instead of 404.
AWS: recorded: 404, __type 'com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException', header x-amzn-query-error 'ResourceNotFoundException;Sender', Message "Resource with ARN '<resourceArn>' not found". Fixed text: "Resource with ARN '" and "' not found"; variable part: the ResourceARN exactly as sent. The ARN names a supported resource type (an ElastiCache replication group), so the only thing wrong with it is that no such resource exists.
Emulator: 400, __type 'com.amazon.coral.validate#ValidationException', header 'ValidationError;Sender', Message 'Unsupported resource type'.
Why: the status class flips from 'not found' to 'bad request', so a caller's create-if-absent flow (look up, then create on 404) never takes its create branch; and the message asserts the resource TYPE is unsupported, which would make the caller abandon a type CloudWatch does support.
Fix: GetResourceMetricsConfiguration's resource resolution - recognise the elasticache replicationgroup ARN type and raise ResourceNotFoundException for an absent instance.
Traces: cloudwatch-resource-metrics-configuration-absent-replication-group-not-found#task#2

Cause 4 of 5 - TagResource with a malformed ARN returns 404 instead of 400.
AWS: Smithy: TagResource.ResourceARN @required @length 1..1024; modeled errors include InvalidParameterValueException (awsQueryError InvalidParameterValue, 400) and ResourceNotFoundException (404) - AWS distinguishes them. Recorded for a syntactically invalid ARN: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message 'ARN is invalid.' (entirely fixed text).
Emulator: 404, __type 'com.amazon.coral.service#ResourceNotFoundException', header 'ResourceNotFoundException;Sender', and NO message member at all.
Why: a malformed ARN is a client bug that must never be retried, while a 404 invites a create-then-retry loop; and the absent message leaves the caller with nothing to log.
Fix: TagResource's ARN parsing - reject an unparseable ARN with InvalidParameterValueException before the resource lookup.
Traces: cloudwatch-tag-resource-arn-length-edge#task#3

Cause 5 of 5 - UntagResource with a malformed ARN returns 404 instead of 400.
AWS: recorded: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message 'resourceARN is invalid.' - fixed text, and note the member is spelled in lower camel case here, unlike TagResource's 'ARN is invalid.'
Emulator: 404 ResourceNotFoundException with no message.
Why: as cause 4, on the untag path.
Fix: UntagResource's ARN parsing - same pre-lookup validation, with this operation's own wording.
Traces: cloudwatch-untag-resource-arn-length-edge#task#3

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%).

Cause 1 - cloudwatch-dataset-identifier-length-bounds#task#1, AssociateDatasetKmsKey, 403 -> 403, divergence_key keys=$.Message,$.__type,$headers.x-amzn-query-error. $.__type: expected 'com.amazon.coral.service#AccessDeniedException', got 'AccessDenied'. $.Message: expected the 'Resource ARN partition <partition> ...' sentence, got a different text.

Cause 2 - cloudwatch-get-dataset-identifier-forms#task#3 (cluster also covers #task#4), GetDataset, 403 -> 403. $.__type: expected 'com.amazon.coral.service#AccessDeniedException', got 'AccessDenied'. $.Message: expected 'Resource ARN region us-east-1 does not match the current region us-west-2', got 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: cloudwatch:GetDataset on resource: arn:aws:cloudwatch:us-east-1:000000000000:dataset/default because no identity-based policy allows the cloudwatch:GetDataset action'. $headers.x-amzn-query-error: expected 'AccessDenied;Sender', got None (header absent).

Cause 3 - cloudwatch-resource-metrics-configuration-absent-replication-group-not-found#task#2, GetResourceMetricsConfiguration. status: expected 404, got 400. $.__type: expected 'com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException', got 'com.amazon.coral.validate#ValidationException'. $.Message: expected "Resource with ARN 'arn:aws:elasticache:us-west-2:000000000000:replicationgroup:sim2real-probe-cw-rg-27bd46d4' not found", got 'Unsupported resource type'. $headers.x-amzn-query-error: expected 'ResourceNotFoundException;Sender', got 'ValidationError;Sender'.

Cause 4 - cloudwatch-tag-resource-arn-length-edge#task#3, TagResource. status: expected 400, got 404. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#ResourceNotFoundException'. $.message: expected 'ARN is invalid.', got None. $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ResourceNotFoundException;Sender'.

Cause 5 - cloudwatch-untag-resource-arn-length-edge#task#3, UntagResource. status: expected 400, got 404. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#ResourceNotFoundException'. $.message: expected 'resourceARN is invalid.', got None. $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ResourceNotFoundException;Sender'.

Model citations: smithy_query operation=TagResource (errors InvalidParameterValueException/InvalidParameterValue/400 and ResourceNotFoundException/404) and GetDataset (DatasetIdentifier @required @length 1..2048 @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$; only ResourceNotFoundException modeled) on the CloudWatch model.

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. Call AssociateDatasetKmsKey with a dataset ARN whose partition is not the endpoint's -> expect 403, __type 'com.amazon.coral.service#AccessDeniedException', x-amzn-query-error 'AccessDenied;Sender', partition-mismatch Message.
4. Call GetDataset with a dataset ARN in another region -> expect 403 with the same __type/header and Message 'Resource ARN region <arn-region> does not match the current region <endpoint-region>'.
5. Call GetResourceMetricsConfiguration with a well-formed but absent elasticache replicationgroup ARN -> expect 404 ResourceNotFoundException "Resource with ARN '<arn>' not found".
6. Call TagResource and UntagResource with an unparseable ARN -> expect 400 InvalidParameterValueException with message 'ARN is invalid.' / 'resourceARN is invalid.' respectively.
