Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record
Issue-Key: rds__rds-data|ExecuteStatement|DatabaseErrorException
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.rdsdata#RdsDataService
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# rds-data: ExecuteStatement on an Aurora PostgreSQL writer answers DatabaseErrorException 'unrecognized configuration parameter "pgaudit.log"', so no pgaudit statement-class behavior can be exercised

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: the Aurora PostgreSQL engine behind the Data API does not know the pgaudit.log configuration parameter.
AWS: an Aurora PostgreSQL cluster whose cluster parameter group loads pgaudit exposes pgaudit.log as a session-readable configuration parameter — SHOW pgaudit.log (and current_setting('pgaudit.log')) returns the configured class list, and with pgaudit.log set to 'none' the misc audit record is withheld from the exported log while the statement itself still succeeds. Smithy (services/service-com-amazonaws-rdsdata-rdsdataservice/...): ExecuteStatement declares DatabaseErrorException for an error the database itself raises, so the exception class here is the engine's verdict, not the Data API's — i.e. the defect is the served engine's parameter surface, not the wire shape. Recorded behavior only for the pgaudit semantics.
Emulator: ExecuteStatement is refused with DatabaseErrorException and the engine text 'ERROR: unrecognized configuration parameter "pgaudit.log"; SQLState: 42704' (PostgreSQL's undefined_object SQLState), so the scenario cannot read the parameter at all and the audit-record behavior is unreachable.
Why: a client that configures pgaudit through the cluster parameter group and verifies it through the Data API gets a hard database error instead of the parameter's value; nothing about audit-class filtering can be observed.
Fix: the served Aurora PostgreSQL engine's configuration-parameter surface (pgaudit must be loadable and pgaudit.log readable/settable per session, fed from the cluster parameter group state). This is the data-plane counterpart of the missing pgaudit.log engine default reported for the control plane in the companion rds issue filed in this same sweep.
Traces: rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record.

## Evidence
Behavioral suite replay against the emulator built from this checkout. Failing check rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record (verdict: error):

  botocore.errorfactory.DatabaseErrorException: An error occurred (DatabaseErrorException) when calling the ExecuteStatement operation: ERROR: unrecognized configuration parameter "pgaudit.log"; SQLState: 42704

Expected: the statement resolves pgaudit.log to the class list configured on the cluster parameter group (the check sets it to 'none' and then asserts the misc audit record is withheld), with no DatabaseErrorException.

## Steps to Reproduce
1. git_clone this repo and boot the emulator from the checkout.
2. Create an aurora-postgresql cluster with a Data API writer and a cluster parameter group that sets pgaudit.log.
3. Call rds-data ExecuteStatement with a statement that reads the parameter (e.g. SHOW pgaudit.log / SELECT current_setting('pgaudit.log')).
4. Observe DatabaseErrorException 'ERROR: unrecognized configuration parameter "pgaudit.log"; SQLState: 42704' instead of the configured value.
5. Or replay the behavioral check rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record.
