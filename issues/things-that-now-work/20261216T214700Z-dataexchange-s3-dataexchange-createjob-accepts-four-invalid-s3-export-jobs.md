Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dataexchange__s3.export-assets-aes256-with-kms-key-arn-rejected dataexchange__s3.export-assets-kms-type-without-key-arn-rejected dataexchange__s3.export-assets-two-assets-to-one-key-rejected dataexchange__s3.export-revisions-of-owned-data-set-rejected
Issue-Key: dataexchange__s3.export-assets-aes256-with-kms-key-arn-rejected|_refusal#31|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: dataexchange__s3.export-assets-kms-type-without-key-arn-rejected|_refusal#28|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: dataexchange__s3.export-assets-two-assets-to-one-key-rejected|_refusal#22|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: dataexchange__s3.export-revisions-of-owned-data-set-rejected|_refusal#22|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.dataexchange#DataExchange
Issue-Trace-Services: com.amazonaws.dataexchange#DataExchange com.amazonaws.s3#AmazonS3
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# DataExchange CreateJob accepts four invalid S3 export jobs that AWS refuses with ValidationException (AES256+KmsKeyArn, aws:kms without key, duplicate destination keys, EXPORT_REVISIONS_TO_S3 on an OWNED data set)

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
CreateJob (Smithy: POST /v1/jobs, success code 201, modeled error ValidationException @httpError 400) performs no semantic validation of S3 export job details in the emulator: four request classes AWS refuses at CreateJob time are all accepted with HTTP 201 and a job in State 'WAITING'. Each is a separate validation rule.

Cause 1 of 4: Encryption Type='AES256' combined with KmsKeyArn. AWS: ExportServerSideEncryption.KmsKeyArn is documented '<p>...This parameter is required if you choose aws:kms as an encryption type.</p>' and is meaningless for AES256, so CreateJob is refused with HTTP 400 ValidationException, message "The following parameter(s) are not valid: Unsupported request parameter(s) were found." (entirely fixed text), and no job is created. Emulator: HTTP 201, job State 'WAITING', Details.ExportAssetsToS3.Encryption echoing {'KmsKeyArn': <arn>, 'Type': 'AES256'}. Failing check ids: dataexchange__s3.export-assets-aes256-with-kms-key-arn-rejected.

Cause 2 of 4: Encryption Type='aws:kms' with no KmsKeyArn. AWS: the key is required for that type (same model documentation), so CreateJob is refused with HTTP 400 ValidationException, message 'The following parameter(s) are not valid: "KmsKeyArn" is required.' — fixed text with the member name KmsKeyArn as its variable part — and no job is created. Emulator: HTTP 201, job State 'WAITING', Encryption {'Type': 'aws:kms'}. Failing check ids: dataexchange__s3.export-assets-kms-type-without-key-arn-rejected.

Cause 3 of 4: two distinct assets exported to the same Bucket+Key. AWS: CreateJob is refused with HTTP 400 ValidationException, message "The request was rejected because it attempted to export distinct assets to the same target Amazon S3 object. When no key is specified in the request, Asset name is used as the default target key." (fixed text), nothing is written to the bucket and no job is recorded for the revision. Emulator: HTTP 201 with AssetDestinations holding two different AssetIds under one identical Bucket/Key, job State 'WAITING'. Failing check ids: dataexchange__s3.export-assets-two-assets-to-one-key-rejected.

Cause 4 of 4: EXPORT_REVISIONS_TO_S3 against a data set whose Origin is OWNED. AWS: revision exports are only compatible with ENTITLED data sets, so CreateJob is refused with HTTP 400 ValidationException, message "Cannot start the requested Job. Jobs with Type EXPORT_REVISIONS_TO_S3 are not compatible with Data Sets where the value for Origin is OWNED." — fixed text whose variable parts are the job Type and the Origin value — and no job is recorded. Emulator: HTTP 201, job Type 'EXPORT_REVISIONS_TO_S3', State 'WAITING', over a data set the emulator itself reported as Origin 'OWNED'. Failing check ids: dataexchange__s3.export-revisions-of-owned-data-set-rejected.

Why: in all four cases a client that relies on CreateJob rejecting a malformed or incompatible export gets a 201 and a job id instead of an error. Validation that AWS performs synchronously at request time is skipped, so bad configurations (wrong encryption, colliding target keys, a job type the data set cannot support) are queued rather than refused; a client sees success, must then poll, and never receives the ValidationException its error handling is written against. Accepting a duplicate-key export in particular means the emulator would let two assets overwrite one object.

Fix: CreateJob's request validation for the S3 export details — ExportAssetsToS3 encryption consistency (Type vs KmsKeyArn, both directions), AssetDestinations target uniqueness (Bucket+Key, defaulting Key to the asset name), and ExportRevisionsToS3 compatibility with the named data set's Origin — must reject before any job is recorded, returning 400 ValidationException with the wording above and leaving ListJobs for the revision unchanged.

Traces: the four failing checks named per cause above.

## Evidence
Cause 1 — Expected: ClientError with Code 'ValidationException', Message 'The following parameter(s) are not valid: Unsupported request parameter(s) were found.'. Actual: HTTPStatusCode 201, {'Id': '<job id>', 'State': 'WAITING', 'Type': 'EXPORT_ASSETS_TO_S3', 'Details': {'ExportAssetsToS3': {..., 'Encryption': {'KmsKeyArn': '<kms key arn>', 'Type': 'AES256'}}}}.
Cause 2 — Expected: Code 'ValidationException', Message 'The following parameter(s) are not valid: "KmsKeyArn" is required.'. Actual: HTTPStatusCode 201, Details.ExportAssetsToS3.Encryption {'Type': 'aws:kms'}, State 'WAITING'.
Cause 3 — Expected: Code 'ValidationException', Message 'The request was rejected because it attempted to export distinct assets to the same target Amazon S3 object. When no key is specified in the request, Asset name is used as the default target key.'; bucket prefix empty; ListJobs for the revision shows only the IMPORT job. Actual: HTTPStatusCode 201 with AssetDestinations=[{'AssetId': '<a>', 'Bucket': '<b>', 'Key': 'combined/stores.csv'}, {'AssetId': '<b2>', 'Bucket': '<b>', 'Key': 'combined/stores.csv'}], State 'WAITING'.
Cause 4 — Expected: Code 'ValidationException', Message 'Cannot start the requested Job. Jobs with Type EXPORT_REVISIONS_TO_S3 are not compatible with Data Sets where the value for Origin is OWNED.'; no EXPORT_REVISIONS_TO_S3 job in ListJobs. Actual: HTTPStatusCode 201, {'Type': 'EXPORT_REVISIONS_TO_S3', 'State': 'WAITING', 'Details': {'ExportRevisionsToS3': {'DataSetId': '<id>', 'RevisionDestinations': [{'Bucket': '<b>', 'KeyPattern': '${Revision.Id}/${Asset.Name}', 'RevisionId': '<rev>'}]}}}.

## Steps to Reproduce
Common setup: create an S3 bucket, put an object in it, create_data_set(AssetType='S3_SNAPSHOT'), create_revision, create_job(Type='IMPORT_ASSETS_FROM_S3', Details.ImportAssetsFromS3={DataSetId, RevisionId, AssetSources=[{Bucket, Key}]}), run it to COMPLETED, then update_revision(Finalized=True).
1. create_job(Type='EXPORT_ASSETS_TO_S3', Details.ExportAssetsToS3={DataSetId, RevisionId, Encryption={'Type':'AES256','KmsKeyArn': <a KMS key ARN>}, AssetDestinations=[{AssetId, Bucket, Key}]}) -> expect ValidationException; observe 201.
2. Same call with Encryption={'Type':'aws:kms'} and no KmsKeyArn -> expect ValidationException; observe 201.
3. Import two objects into one revision, then create_job(Type='EXPORT_ASSETS_TO_S3', ...) with two AssetDestinations sharing one Bucket and Key -> expect ValidationException; observe 201.
4. create_job(Type='EXPORT_REVISIONS_TO_S3', Details.ExportRevisionsToS3={DataSetId: <OWNED data set>, RevisionDestinations=[{Bucket, RevisionId, KeyPattern:'${Revision.Id}/${Asset.Name}'}]}) -> expect ValidationException; observe 201.
