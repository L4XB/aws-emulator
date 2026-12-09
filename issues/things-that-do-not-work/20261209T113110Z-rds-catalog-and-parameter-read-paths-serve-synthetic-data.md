Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-reserved-db-instances-offerings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-reserved-db-instances-offerings rds-engine-default-parameters-filtered-pages-by-marker rds-reset-db-parameter-group-by-name-then-deleted-group-not-found
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Marker
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.AllowedValues
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.Description
Issue-Related: 20261208T011211Z-rds-7-catalog-reads-serve-emulator-authored-parameter.md
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Catalog and parameter read paths serve synthetic data instead of the service's own catalog

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedDBInstancesOfferings

## Description
Four net-new causes on one service (rds). Each is a read-only catalog surface where the emulator generates its own data rather than serving the service's catalog, so no value a client reads is the one AWS reports. An open issue already owns this fault for DescribeDBEngineVersions (20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md); the four causes below are different operations and are not covered by it.

Cause 1 of 4: DescribeReservedDBInstancesOfferings returns generated offerings rather than the service's offering catalog.
AWS: Smithy: DescribeReservedDBInstancesOfferings returns ReservedDBInstancesOfferings, each with ReservedDBInstancesOfferingId, DBInstanceClass, Duration, FixedPrice, UsagePrice, CurrencyCode, ProductDescription, OfferingType, MultiAZ and RecurringCharges. The recorded catalog for a given product description contains specific offering ids, durations (1-year and 3-year), fixed prices and hourly recurring charges, and the set of offerings per product is fixed by the service.
Emulator: emits offerings with emulator-generated ReservedDBInstancesOfferingIds, different FixedPrice and RecurringChargeAmount values, and a different Duration mix (it offers no 3-year term where the recording has one), so the whole list diverges element by element.
Why: a client that prices a reservation, or that selects an offering id to pass to PurchaseReservedDBInstancesOffering, gets a price and an id that do not exist in the service.
Fix: the DescribeReservedDBInstancesOfferings handler must serve the recorded offering catalog from static data keyed by product description / instance class / term, not synthesise it.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1.

Cause 2 of 4: the same operation diverges for a second engine's product description, confirming the catalog is generated per request rather than looked up.
AWS: as Cause 1, for another ProductDescription filter.
Emulator: as Cause 1 — generated ids, prices and term mix.
Why: as Cause 1, for every engine a client prices.
Fix: same component; the fix must cover each ProductDescription the corpus filters on.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3.

Cause 3 of 4: DescribeEngineDefaultParameters serves a different parameter set and never issues a pagination Marker.
AWS: Smithy: DescribeEngineDefaultParameters returns EngineDefaults with Parameters and a Marker for the next page; each Parameter carries AllowedValues, Description, ApplyType, DataType and so on. The recording shows the engine's own parameters (with their documented AllowedValues and Descriptions) and a Marker on the first page.
Emulator: omits EngineDefaults.Marker entirely and returns parameters that do not match the recorded set at several positions.
Why: a client that pages the engine defaults terminates after one page and never sees the rest, and a client reading a parameter's AllowedValues gets values the engine does not accept.
Fix: the DescribeEngineDefaultParameters handler's parameter catalog and its pagination (emit a Marker while more parameters remain).
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#1.

Cause 4 of 4: DescribeDBParameters reports emulator-authored AllowedValues and Description for an engine parameter.
AWS: Smithy: Parameter.AllowedValues is the range of permitted values and Parameter.Description is the engine's own documentation of the parameter; both come from the engine's parameter catalog. The recording carries the engine's range and its documented description text.
Emulator: reports a wider AllowedValues range (its lower bound is below the engine's) and a one-line description of its own authorship.
Why: a client that validates a ModifyDBParameterGroup value against AllowedValues accepts values the engine rejects, and a client surfacing Description to a user shows text AWS does not publish.
Fix: the DB-parameter catalog backing DescribeDBParameters must carry each parameter's real AllowedValues and Description.
Traces: rds-reset-db-parameter-group-by-name-then-deleted-group-not-found#task#3.

## Evidence
rds-catalog-describe-reserved-db-instances-offerings#task#1 and #task#3 DescribeReservedDBInstancesOfferings: every ReservedDBInstancesOffering element diverges — ReservedDBInstancesOfferingId, FixedPrice, RecurringCharges.RecurringCharge.RecurringChargeAmount and Duration all emulator-generated (e.g. the recorded 3-year/94608000s term is served as a 1-year/31536000s term).
rds-engine-default-parameters-filtered-pages-by-marker#task#1 DescribeEngineDefaultParameters: EngineDefaults.Marker missing (recording carries one), and Parameters.Parameter entries at several indices do not match the recorded parameter set.
rds-reset-db-parameter-group-by-name-then-deleted-group-not-found#task#3 DescribeDBParameters: Parameter.AllowedValues expected '16777216-1073741824', got '1024-1073741824'; Parameter.Description expected the engine's documented text, got emulator-authored prose.

## Steps to Reproduce
Replay fixtures rds-catalog-describe-reserved-db-instances-offerings (task#1, task#3), rds-engine-default-parameters-filtered-pages-by-marker (task#1) and rds-reset-db-parameter-group-by-name-then-deleted-group-not-found (task#3), and compare the returned catalog elements, the pagination Marker and the parameter AllowedValues/Description against the recorded responses.
