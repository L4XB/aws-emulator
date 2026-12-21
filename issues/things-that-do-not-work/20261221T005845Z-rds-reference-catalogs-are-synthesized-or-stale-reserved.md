Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-reserved-db-instances-offerings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-reserved-db-instances-offerings rds-postgres18-log-connections-list-parameter-values
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.Description
Issue-Related: 20261216T232132Z-rds-the-postgres-log-connections-parameter-is-served.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: d70231281ffb3872d4e5f77ce9d3bfc50e8929b4

# rds reference catalogs are synthesized or stale: reserved-DB-instance offerings and the postgres 18 log_connections parameter

> _Note: this issue was identified against the code base at commit `d70231281ffb3872d4e5f77ce9d3bfc50e8929b4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedDBInstancesOfferings

## Description
4 causes, one defect family: the emulator answers the RDS read-only reference surfaces with rows it generates or with a stale engine definition instead of the catalog AWS publishes. The reserved-DB-instance offering catalog is synthesized per (product, class) from the emulator's own pricing formula and omits a whole reservation term, and the postgres 18 parameter catalog still carries log_connections' pre-18 boolean definition, which then also corrupts the value read back after a modify.

This is ADJACENT TO, but NOT covered by, the open issues 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md (other describe catalogs; its Issue-Keys name DescribeDBMajorEngineVersions / DescribeEngineDefaultParameters / DescribeOrderableDBInstanceOptions / DescribeServerlessV2PlatformVersions / DescribeOptionGroupOptions and a different DescribeDBParameters key) and 20261216T232132Z-rds-the-postgres-log-connections-parameter-is-served.md (same parameter, but its DescribeDBParameters Issue-Keys cover only the AllowedValues, DataType, Parameters and ParameterValue members, not the Description member that diverges here). The replay reports all four clusters below with an empty owned_by and an empty stub_path, i.e. unowned and not stub-blocked. The resolved issue 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md is no longer open and does not cover them either.

Cause 1 of 4: DescribeReservedDBInstancesOfferings serves a generated offering catalog — every offering id and every price on the aurora-mysql db.r5.large page is the emulator's own.
AWS: Smithy: DescribeReservedDBInstancesOfferings{ReservedDBInstancesOfferingId, DBInstanceClass, Duration, ProductDescription, OfferingType, MultiAZ, Filters, MaxRecords, Marker} -> ReservedDBInstancesOfferingMessage{Marker, ReservedDBInstancesOfferings}, @paginated (inputToken Marker / outputToken Marker / items ReservedDBInstancesOfferings / pageSize MaxRecords), single modeled error ReservedDBInstancesOfferingNotFoundFault (404, awsQueryError ReservedDBInstancesOfferingNotFound). Row contents are recorded behavior only: each ReservedDBInstancesOffering is a row of AWS's published reserved-instance price list, so for a given (ProductDescription, DBInstanceClass, Duration, OfferingType, MultiAZ) tuple the ReservedDBInstancesOfferingId, FixedPrice, UsagePrice, CurrencyCode and RecurringCharges.RecurringCharge.RecurringChargeAmount are fixed published values, identical on every call and in every account. The recording's first aurora-mysql db.r5.large row is a 1-year (Duration 31536000) 'Partial Upfront' offering with UsagePrice 0.0, MultiAZ false, an hourly RecurringChargeAmount and a FixedPrice from that price list; the second is the matching 'All Upfront' offering with RecurringChargeAmount 0.0 and a higher FixedPrice.
Emulator: answers 200 with rows whose tuple keys (DBInstanceClass, Duration, OfferingType, MultiAZ, ProductDescription, CurrencyCode, UsagePrice) match but whose ReservedDBInstancesOfferingId is a per-row synthesized UUID that is not in the published catalog, and whose FixedPrice and RecurringChargeAmount are computed by the emulator rather than taken from the price list — on the recorded page they come out roughly 40% below the published figures. All 25 row indices on the page (ReservedDBInstancesOffering[0]..[24]) diverge.
Why: a client that enumerates offerings to cost a reservation, or that stores an offering id and later passes it to PurchaseReservedDBInstancesOffering / DescribeReservedDBInstancesOfferings(ReservedDBInstancesOfferingId=...), gets prices that are not AWS's and an id that exists nowhere else, so cost estimates are wrong by a large margin and an id round-trip resolves to nothing.
Fix: the DescribeReservedDBInstancesOfferings handler's backing offering catalog — it must be the published reserved-instance price-list table keyed by product/class/duration/offering-type/MultiAZ, with the published offering ids and prices, instead of a generator.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (+3 affected steps: task#2, task#6, task#7).

Cause 2 of 4: the same generated catalog publishes no 3-year reservation term at all, so a filtered page is short one whole Duration.
AWS: as cause 1. AWS publishes both reservation terms for these products — Duration 31536000 (1 year) and Duration 94608000 (3 years). The recording's mariadb db.r5.large page interleaves them: a 1-year 'Partial Upfront' row followed by a 3-year 'All Upfront' row whose FixedPrice is the published 3-year figure.
Emulator: answers 200 with every row carrying Duration 31536000 — where the recording has the 94608000 (3-year) offering the emulator serves another 1-year row, again with a synthesized offering id and its own FixedPrice/RecurringChargeAmount. All 12 row indices on that page (ReservedDBInstancesOffering[0]..[11]) diverge.
Why: a client comparing 1-year against 3-year reservations, or filtering with Duration=94608000 / '3y', sees no 3-year offering for the product and concludes the term is unavailable, so the whole long-term reservation path is unreachable.
Fix: same component as cause 1 — the offering catalog must carry a row per published (duration, offering-type) combination, and the Duration filter must select over them.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (+2 affected steps: task#4, task#5).

Cause 3 of 4: DescribeDBParameters describes postgres 18 log_connections with its pre-18 boolean definition, including a Description the published parameter no longer has.
AWS: Smithy: DescribeDBParameters(DBParameterGroupName required, Source, Filters, MaxRecords, Marker) -> DBParameterGroupDetails{Parameters, Marker}, @paginated (items Parameters), single modeled error DBParameterGroupNotFoundFault (404, awsQueryError DBParameterGroupNotFound). Per-parameter metadata is recorded behavior only: reading back a postgres 18 parameter group, the recording reports log_connections with DataType 'list', AllowedValues 'receipt, authentication, authorization, setup_durations, all' and Description 'Logs specified aspects of connection establishment and setup'. Those three member values are the published definition of that parameter in the postgres 18 family; the parameter name and the group name are the request's, the three metadata values come from the engine family catalog.
Emulator: answers 200 with DataType 'boolean', AllowedValues '0,1' and Description 'Logs each successful connection.' — the PostgreSQL 17-and-earlier definition.
Why: a client that reads the group to render a parameter editor or to validate a value before ModifyDBParameterGroup is shown an on/off toggle with the legal values '0' and '1', so it refuses every value AWS actually accepts for the parameter and the connection-logging aspects cannot be configured at all.
Fix: the per-family parameter-definition catalog behind the DescribeDBParameters handler — the postgres 18 family entry for log_connections must carry the list type, the published allowed-value set and the published description.
Traces: rds-postgres18-log-connections-list-parameter-values#task#3.

Cause 4 of 4: after a modify, the group read-back coerces the stored list value to a boolean as well as repeating the stale metadata.
AWS: recorded behavior only. Having set log_connections to the aggregate member of its allowed-value list, the recording's DescribeDBParameters read-back reports ParameterValue as exactly the string that was submitted, alongside the list metadata of cause 3. The value is whatever the request wrote; the metadata is the catalog's.
Emulator: answers 200 reporting ParameterValue '1' — the submitted list value normalized through the stale boolean type — together with DataType 'boolean', AllowedValues '0,1' and Description 'Logs each successful connection.'.
Why: the configuration a client wrote is not the configuration it reads back, so a converging configuration loop (read, diff, write) never converges and a drift detector reports a permanent difference it can never resolve.
Fix: the parameter-value store/serializer behind DescribeDBParameters must retain the submitted string for non-boolean parameters instead of normalizing to 0/1; it is downstream of the catalog fix in cause 3, so re-replay this step after fixing that.
Traces: rds-postgres18-log-connections-list-parameter-values#task#9 (+1 affected step: task#11).

## Evidence
Trace set simparity-wire-aws-v1, service rds. All four clusters replayed 200 vs 200 (no status divergence); each is reported with stub_path '' and owned_by [] — unowned and not stub-blocked.

Cause 1 — rds-catalog-describe-reserved-db-instances-offerings#task#1, DescribeReservedDBInstancesOfferings, expected 200 / actual 200 (affected_count 4: task#1, task#2, task#6, task#7):
  ReservedDBInstancesOffering[0] expected {'Duration': '31536000', 'UsagePrice': '0.0', 'MultiAZ': 'false', 'OfferingType': 'Partial Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.081'}}, 'DBInstanceClass': 'db.r5.large', 'ReservedDBInstancesOfferingId': '059c43ef-0c5d-4d1c-b35b-818cc1639929', 'CurrencyCode': 'USD', 'FixedPrice': '707.0', 'ProductDescription': 'aurora-mysql'}; got the same tuple with 'ReservedDBInstancesOfferingId': '4a9ff21e-6a6d-5554-40ad-0d675d13bcba', 'FixedPrice': '423.84' and 'RecurringChargeAmount': '0.04838'.
  ReservedDBInstancesOffering[1] expected OfferingType 'All Upfront' with 'FixedPrice': '1385.0', 'RecurringChargeAmount': '0.0' and 'ReservedDBInstancesOfferingId': '2f2dc729-cdb0-4071-9edf-f9931fbc4803'; got 'FixedPrice': '812.37' and 'ReservedDBInstancesOfferingId': 'ecca10e5-d7ba-5d39-f6c7-e19a00be96b9'.
  divergence_key: service=rds|DescribeReservedDBInstancesOfferings|status=200->200|keys=...ReservedDBInstancesOffering[0] .. [24] (25 row indices).

Cause 2 — rds-catalog-describe-reserved-db-instances-offerings#task#3, DescribeReservedDBInstancesOfferings, expected 200 / actual 200 (affected_count 3: task#3, task#4, task#5):
  ReservedDBInstancesOffering[0] expected {'Duration': '31536000', 'OfferingType': 'Partial Upfront', 'FixedPrice': '578.0', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.066'}}, 'DBInstanceClass': 'db.r5.large', 'ReservedDBInstancesOfferingId': '217f6eda-ba90-4826-85bd-ac31c5453a4f', 'ProductDescription': 'mariadb', 'CurrencyCode': 'USD', 'UsagePrice': '0.0', 'MultiAZ': 'false'}; got 'FixedPrice': '353.2', 'RecurringChargeAmount': '0.04032', 'ReservedDBInstancesOfferingId': '60b385a5-c42e-e4e0-650d-03fac63ee1b9'.
  ReservedDBInstancesOffering[1] expected {'Duration': '94608000', 'OfferingType': 'All Upfront', 'FixedPrice': '2287.0', 'RecurringChargeAmount': '0.0', 'ReservedDBInstancesOfferingId': '28114f05-75f4-474d-8ee6-909196e456e2', 'ProductDescription': 'mariadb'} — i.e. the 3-year term; got 'Duration': '31536000' with 'FixedPrice': '676.97' and 'ReservedDBInstancesOfferingId': '8650c285-8e58-fc13-a458-472ebdecd010'. No row on the page carries Duration 94608000.
  divergence_key keys span ReservedDBInstancesOffering[0] .. [11] (12 row indices).

Cause 3 — rds-postgres18-log-connections-list-parameter-values#task#3, DescribeDBParameters, expected 200 / actual 200:
  Parameters.Parameter.DataType: expected 'list', got 'boolean'.
  Parameters.Parameter.AllowedValues: expected 'receipt, authentication, authorization, setup_durations, all', got '0,1'.
  Parameters.Parameter.Description: expected 'Logs specified aspects of connection establishment and setup', got 'Logs each successful connection.'.

Cause 4 — rds-postgres18-log-connections-list-parameter-values#task#9, DescribeDBParameters, expected 200 / actual 200 (affected_count 2: task#9, task#11):
  Parameters.Parameter.ParameterValue: expected 'all', got '1'.
  Plus the same three metadata divergences as cause 3 (DataType 'list'->'boolean', AllowedValues 'receipt, authentication, authorization, setup_durations, all'->'0,1', Description 'Logs specified aspects of connection establishment and setup'->'Logs each successful connection.').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1 — replay fixture rds-catalog-describe-reserved-db-instances-offerings, step task#1: call DescribeReservedDBInstancesOfferings for the recorded aurora-mysql db.r5.large filter and compare each ReservedDBInstancesOffering's ReservedDBInstancesOfferingId, FixedPrice and RecurringCharges.RecurringCharge.RecurringChargeAmount against the recorded page. Steps task#2, task#6 and task#7 of the same fixture are in the cluster.
3. Cause 2 — replay the same fixture, step task#3: call DescribeReservedDBInstancesOfferings for the recorded mariadb db.r5.large filter and check whether ANY returned row carries Duration '94608000'; also compare the ids and prices as in step 2. Steps task#4 and task#5 are in the cluster.
4. Cause 3 — replay fixture rds-postgres18-log-connections-list-parameter-values, step task#3: create/read a postgres 18 DB parameter group and call DescribeDBParameters, then inspect the log_connections row's DataType, AllowedValues and Description.
5. Cause 4 — replay the same fixture, step task#9: after the modify that sets log_connections to the aggregate list member, call DescribeDBParameters and inspect ParameterValue (expect the submitted string, observe '1') together with the same three metadata members. Step task#11 is in the cluster.
6. Re-replay all four steps after the fix; cause 4 is downstream of cause 3's catalog entry, so fix the catalog first.
