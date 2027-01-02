Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__s3.entities-job-input-format-splits-prefix-files-by-line-or-file
Issue-Key: comprehend__s3.entities-job-input-format-splits-prefix-files-by-line-or-file|run#22|AssertionError|assert seen == want, f"ONE_DOC_PER_LINE records are {seen!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Comprehend entities job records name the S3 keys without their prefix component

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartEntitiesDetectionJob

## Description
Cause 1 of 1: the output records of an entities-detection job over an S3 prefix identify each input document by a truncated file name.
AWS: for InputFormat ONE_DOC_PER_LINE the job writes one record per line of each object under the input S3Uri, and each record's File field is the object's name as it appears under the prefix — the full key component, not a shortened form. Smithy: InputDataConfig.S3Uri plus InputFormat (ONE_DOC_PER_LINE | ONE_DOC_PER_FILE); the record layout is recorded behavior only.
Emulator: the records name 'north.txt' and 'south.txt' where the objects under the prefix are 'memo-north.txt' and 'memo-south.txt', i.e. a leading portion of the key's file name is dropped.
Why: a client that joins the job output back to its input objects by the File field cannot find them, so every downstream mapping of entities to source documents breaks.
Fix: the entities-detection job's output writer in the comprehend handler/state — emit the object's key component verbatim.
Traces: comprehend__s3.entities-job-input-format-splits-prefix-files-by-line-or-file.

## Evidence
AssertionError: ONE_DOC_PER_LINE records are [('north.txt', 0), ('north.txt', 1), ('south.txt', 0), ('south.txt', 1)], expected [('memo-north.txt', 0), ('memo-north.txt', 1), ('memo-south.txt', 0), ('memo-south.txt', 1)].

## Steps to Reproduce
1. Upload two objects named memo-north.txt and memo-south.txt under one S3 prefix, each with two lines.
2. Start an entities-detection job with InputDataConfig.S3Uri pointing at the prefix and InputFormat ONE_DOC_PER_LINE.
3. Read the output records and compare their File field to the object names.
