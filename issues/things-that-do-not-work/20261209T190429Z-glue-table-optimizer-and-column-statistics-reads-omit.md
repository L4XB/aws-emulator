Issue-Source: trace-sweep-divergence
Issue-Trace: glue-iceberg-compaction-optimizer-get-and-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-iceberg-compaction-optimizer-get-and-delete glue-table-retention-optimizer-lifecycle glue-update-table-optimizer-retention-round-trip glue-column-statistics-task-run-computes-table-statistics glue-column-statistics-task-run-stop
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTableOptimizer|2xx->2xx|$.TableOptimizer.configurationSource
Issue-Key: glue|GetTableOptimizer|2xx->2xx|$.TableOptimizer.configuration.retentionConfiguration.icebergConfiguration.runRateInHours
Issue-Key: glue|GetTableOptimizer|2xx->2xx|$.TableOptimizer.configuration.retentionConfiguration.icebergConfiguration.cleanExpiredFiles
Issue-Key: glue|GetTableOptimizer|2xx->2xx|$.TableOptimizer.configuration.retentionConfiguration.icebergConfiguration.numberOfSnapshotsToRetain
Issue-Key: glue|GetTableOptimizer|2xx->2xx|$.TableOptimizer.configuration.retentionConfiguration.icebergConfiguration.snapshotRetentionPeriodInDays
Issue-Key: glue|GetColumnStatisticsTaskRun|2xx->2xx|$.ColumnStatisticsTaskRun.ColumnNameList[*]
Issue-Key: glue|GetColumnStatisticsTaskRun|2xx->2xx|$.ColumnStatisticsTaskRun.NumberOfWorkers
Issue-Key: glue|GetColumnStatisticsTaskRun|2xx->2xx|$.ColumnStatisticsTaskRun.SampleSize
Issue-Key: glue|GetColumnStatisticsTaskRun|2xx->2xx|$.ColumnStatisticsTaskRun.WorkerType
Issue-Key: glue|GetColumnStatisticsForTable|2xx->2xx|$.ColumnStatisticsList[*]
Issue-Key: glue|GetColumnStatisticsTaskRuns|2xx->2xx|$.ColumnStatisticsTaskRuns[*].ColumnNameList[*]
Issue-Key: glue|GetColumnStatisticsTaskRuns|2xx->2xx|$.ColumnStatisticsTaskRuns[*].NumberOfWorkers
Issue-Key: glue|GetColumnStatisticsTaskRuns|2xx->2xx|$.ColumnStatisticsTaskRuns[*].SampleSize
Issue-Key: glue|GetColumnStatisticsTaskRuns|2xx->2xx|$.ColumnStatisticsTaskRuns[*].WorkerType
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue table optimizer and column-statistics reads omit modeled fields and ignore updates

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableOptimizer

## Description
Six causes across the two table-attached async features: the reads omit members the model declares, do not apply the configuration the request supplied, and order/type the statistics rows differently from AWS.

AWS (general): GetTableOptimizer returns the full TableOptimizer structure (Smithy: com.amazonaws.glue#TableOptimizer declares type, configuration, lastRun and configurationSource targeting the ConfigurationSource enum — "Specifies the source of the optimizer configuration"), with the retention configuration echoed as submitted including runRateInHours. The column-statistics task run reports the run's declared inputs (Smithy: ColumnStatisticsTaskRun declares ColumnNameList — "If none is supplied, all column names for the table will be used by default", SampleSize @range 0..100, NumberOfWorkers @range min 1 with the doc "preconfigured to autoscale up to 25 instances", and WorkerType with the doc "the default is g.1x"); GetColumnStatisticsForTable returns the rows in AWS's order with AWS's ColumnType spelling.

Emulator (general): configurationSource is never emitted, runRateInHours is dropped, UpdateTableOptimizer's values are not stored, the task run reports the defaults as literal zeros instead of the effective values, echoes the column list AWS leaves empty, and returns statistics rows in its own order.

Why: a client cannot tell whether an optimizer was configured at the table or at the catalog, cannot read back the run rate it set, and sees an update it just made reflected nowhere. A client reading a column-statistics task run sees NumberOfWorkers 0 and SampleSize 0.0, which are not legal effective values (NumberOfWorkers @range min 1), and WorkerType absent; a client indexing ColumnStatisticsList positionally reads the wrong column, and one whose schema mapping keys on ColumnType sees 'long' where AWS says 'integer'.

Fix: the GetTableOptimizer serializer (configurationSource) and the table-optimizer state/UpdateTableOptimizer write path (retain runRateInHours and the updated retention values); the column-statistics task-run state and serializer (effective SampleSize/NumberOfWorkers/WorkerType, ColumnNameList only when supplied) and the GetColumnStatisticsForTable ordering/ColumnType mapping.

Cause 1 of 6: GetTableOptimizer on an Iceberg compaction optimizer omits TableOptimizer.configurationSource (AWS: 'table'). Trace: glue-iceberg-compaction-optimizer-get-and-delete#task#7.
Cause 2 of 6: GetTableOptimizer on a retention optimizer omits both configurationSource and configuration.retentionConfiguration.icebergConfiguration.runRateInHours. Trace: glue-table-retention-optimizer-lifecycle#task#7.
Cause 3 of 6: after UpdateTableOptimizer, GetTableOptimizer still reports the PRE-update retention configuration (cleanExpiredFiles, numberOfSnapshotsToRetain, snapshotRetentionPeriodInDays all stale) and still omits runRateInHours and configurationSource. Trace: glue-update-table-optimizer-retention-round-trip#task#8.
Cause 4 of 6: GetColumnStatisticsTaskRun reports NumberOfWorkers 0 and SampleSize 0.0 instead of the effective 25 / 100.0, omits WorkerType (AWS: 'G.1X') and echoes a ColumnNameList AWS leaves empty when the request supplied none. Trace: glue-column-statistics-task-run-computes-table-statistics#task#10.
Cause 5 of 6: GetColumnStatisticsForTable returns the ColumnStatisticsList in a different order from AWS and spells the integer column's ColumnType 'long' where AWS returns 'integer'. Trace: glue-column-statistics-task-run-computes-table-statistics#task#11.
Cause 6 of 6: GetColumnStatisticsTaskRuns repeats cause 4 inside the list element. Trace: glue-column-statistics-task-run-computes-table-statistics#task#12.

## Evidence
Cause 1: $.TableOptimizer.configurationSource missing (expected 'table').
Cause 2: $.TableOptimizer.configuration.retentionConfiguration.icebergConfiguration.runRateInHours missing (expected 24); $.TableOptimizer.configurationSource missing (expected 'table').
Cause 3: cleanExpiredFiles expected True got False; numberOfSnapshotsToRetain expected 2 got 3; snapshotRetentionPeriodInDays expected 9 got 5; runRateInHours missing (expected 24); configurationSource missing (expected 'table').
Cause 4: $.ColumnStatisticsTaskRun.NumberOfWorkers expected 25 got 0; SampleSize expected 100.0 got 0.0; WorkerType missing (expected 'G.1X'); ColumnNameList[0..2] extra ('id','city','score') where AWS returns none.
Cause 5: $.ColumnStatisticsList[0] / [2] swapped relative to the recording, and the id column's ColumnType is 'long' where AWS returns 'integer'.
Cause 6: $.ColumnStatisticsTaskRuns[0] shows the same NumberOfWorkers/SampleSize/WorkerType/ColumnNameList divergences.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-iceberg-compaction-optimizer-get-and-delete#task#7; glue-table-retention-optimizer-lifecycle#task#7; glue-update-table-optimizer-retention-round-trip#task#8; glue-column-statistics-task-run-computes-table-statistics#task#10, #task#11 and #task#12.
