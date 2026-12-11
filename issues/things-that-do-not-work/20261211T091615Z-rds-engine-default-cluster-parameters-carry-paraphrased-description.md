Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-parameter-group-lifecycle-and-engine-defaults
Issue-Step: task#11
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-parameter-group-lifecycle-and-engine-defaults
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].Description
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b

# RDS engine-default cluster parameters carry paraphrased Description text for the IAM-role parameters

> _Note: this issue was identified against the code base at commit `6d3d0e4ee7a7fa1477516a9bd616c15e7fb8596b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
One net-new cause on rds. DescribeEngineDefaultClusterParameters serves a built-in engine-default parameter catalog, and three of the IAM-role entries in it carry Description strings that were reworded rather than copied from the engine defaults AWS publishes.

Cause 1 of 1: three engine-default cluster parameters have the wrong Description text.
AWS: recorded behavior only — the Smithy model types EngineDefaults.Parameters[].Description as a free-form String and does not enumerate the catalog, so the requirement is the fixed description text AWS returns for each engine-default parameter name. In the recording the default-role parameters for the CloudWatch Logs, S3 and SageMaker integrations (entries 18, 19 and 20 of the returned Parameter list) carry exactly 'Arn for the role used to upload data to CloudWatch Logs', 'Default IAM role ARN used to access AWS S3' and 'Default IAM role ARN used for integration with AWS SageMaker'. These are fixed strings for a given parameter name — nothing in them comes from the request or from emulator state.
Emulator: returns 'Default IAM role ARN used to access AWS CloudWatch Logs Service', 'Default IAM role ARN used to access AWS S3 Service' and 'Default IAM role ARN used for integration with AWS Sagemaker' for the same three positions — a reworded first entry, a trailing ' Service' added to the second, and 'SageMaker' mis-cased as 'Sagemaker' in the third.
Why: a client that renders or diffs engine defaults (console-style parameter browsers, drift detection against a captured baseline, docs generation) sees text that never matches AWS, so every such comparison reports a spurious difference on these three parameters; the mis-cased 'Sagemaker' also breaks any exact-text match on the SageMaker integration parameter.
Fix: the static engine-default cluster-parameter catalog that backs the DescribeEngineDefaultClusterParameters handler — the Description of each catalog entry must be the exact published text for that parameter name, not a paraphrase.
Traces: rds-db-parameter-group-lifecycle-and-engine-defaults#task#11.

## Evidence
rds-db-parameter-group-lifecycle-and-engine-defaults#task#11 DescribeEngineDefaultClusterParameters (200/200), three value_mismatch keys on $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[17..19].Description:
[17] expected 'Arn for the role used to upload data to CloudWatch Logs', got 'Default IAM role ARN used to access AWS CloudWatch Logs Service'
[18] expected 'Default IAM role ARN used to access AWS S3', got 'Default IAM role ARN used to access AWS S3 Service'
[19] expected 'Default IAM role ARN used for integration with AWS SageMaker', got 'Default IAM role ARN used for integration with AWS Sagemaker'
All three expected strings are fixed text for the parameter name; no part of them is a per-run value. Status, parameter names, ordering and every other member of the envelope matched.

## Steps to Reproduce
Replay fixture rds-db-parameter-group-lifecycle-and-engine-defaults (task#11), call DescribeEngineDefaultClusterParameters for the recorded cluster parameter-group family and compare the Description of the CloudWatch Logs, S3 and SageMaker default-role parameters (entries 18-20 of the Parameter list) with the recorded response.
