Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-data-exports-catalog-list-tables
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-data-exports-catalog-list-tables
Issue-Shape-Id: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Key: bcm-data-exports|ListTables|2xx->2xx|$.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties[*]
Issue-Finder-Service: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Trace-Services: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# bcm-data-exports ListTables omits the INCLUDE_STANDARDIZED_COST_AND_RATE table property of COST_AND_USAGE_REPORT

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTables

## Description
One cause.

=== Cause 1 of 1: the COST_AND_USAGE_REPORT property list is missing INCLUDE_STANDARDIZED_COST_AND_RATE ===

AWS: recorded behavior only for the property's content; the model gives the shape. `ListTables` answers 200 with `Tables: TableList`, each `Table{TableName, Description, TableProperties}` where `TableProperties` is a `TablePropertyDescriptionList` of `TablePropertyDescription{Name, ValidValues, DefaultValue, Description}` (smithy_query shapes `Table`, `TablePropertyDescription`, `TablePropertyDescriptionList`; `ListTables` output members `Tables`/`NextToken`, errors InternalServerException 500 / ThrottlingException 429 / ValidationException 400). The model carries no per-property text, so the identity, valid values, default and description of each published property are fixed catalog content of the AWS Data Exports table dictionary. For `COST_AND_USAGE_REPORT` that dictionary publishes a table property named `INCLUDE_STANDARDIZED_COST_AND_RATE`, whose `ValidValues` are the boolean pair `TRUE`, `FALSE`, whose `Description` is `Whether to include standardized cost and rate columns.`, and which publishes NO `DefaultValue` at all (the recorded entry carries only `Name`, `ValidValues` and `Description`) — i.e. it is in force only for a request that names it, the same way `INCLUDE_IAM_PRINCIPAL_DATA` already is in this catalog. Every part of that entry is fixed text/values per property: nothing in it comes from the request, from state, or from a per-run value, so it is content rather than an environment-specific value.

Emulator: on `bcm-data-exports-catalog-list-tables#task#1` the status (200), the table set, each `TableName` and each table `Description` match, and the `COST_AND_USAGE_REPORT` property list does not publish `INCLUDE_STANDARDIZED_COST_AND_RATE` anywhere. Replay reports it at the position AWS publishes it:

  $.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties[3]: missing
    (expected {'Name': 'INCLUDE_STANDARDIZED_COST_AND_RATE', 'ValidValues': ['TRUE','FALSE'],
               'Description': 'Whether to include standardized cost and rate columns.'},
     got     {'Name': 'INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY', 'ValidValues': ['TRUE','FALSE'],
               'DefaultValue': 'FALSE',
               'Description': 'Whether to simulate manual discounts for automated discount data.'})

The `got` entry is the fourth element of the emulator's own published order for that table — TIME_GRANULARITY, INCLUDE_CAPACITY_RESERVATION_DATA, BILLING_VIEW_ARN, INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY, INCLUDE_SPLIT_COST_ALLOCATION_DATA, INCLUDE_IAM_PRINCIPAL_DATA, INCLUDE_RESOURCES — so the defect is an ABSENT property in that list, not a mis-worded one: `INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY` is simply what occupies the index where the missing entry belongs.

Why: `ListTables` is the documented way a client discovers which table properties a table accepts before it writes an export definition ("To view the table properties available for each table, see the Data Exports table dictionary or use the ListTables API to get a response of all tables and their available properties"). Two things go wrong for a client relying on AWS's behavior. First, a client that generates a configuration UI, a schema/validation artifact or a table-property allow-list from `ListTables` cannot discover the property at all, so it never offers standardized cost and rate columns. Second, the SAME catalog list backs property resolution: `TableSpec::effective_properties` looks each requested key up with `TableSpec::property` and returns the modelled 400 `ValidationException` for a key the table does not publish, so a `CreateExport`/`UpdateExport`/`GetTable` request that legitimately sets `INCLUDE_STANDARDIZED_COST_AND_RATE` on `COST_AND_USAGE_REPORT` is refused with `Table property INCLUDE_STANDARDIZED_COST_AND_RATE is not supported for table COST_AND_USAGE_REPORT. Supported table properties: [<the published list>].` where AWS accepts it — a legal export definition rejected. (Hypothesis: AWS also gates cost and rate columns of the schema on the property's value; the recording for this step shows only the property entry, so this report requires only the published entry, not any column gating.)

Fix: this service's state DATA — the `COST_AND_USAGE_REPORT_PROPERTIES` list in the catalog, which is both what `ListTables` reports and what property validation resolves against. Add the missing `TablePropertySpec` at the position the dictionary publishes it (fourth, before `INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY`), with `valid_values` the boolean pair, `published_default: PropertyDefault::Unset` so the entry publishes no `DefaultValue`, and the published description text. No change is needed in the `ListTables` handler or the serializer: they already report whatever the catalog publishes, in the catalog's order, and `TablePropertySpec`/`PropertyDefault::Unset` already express an entry with no default. File and line citations are under Traces.

Related but NOT covering this: the open issue `20261124T090000Z-bcm-data-exports-gettable-forty-cost-and-usage-column-descriptions-still-the-emulators-own-text.md` owns the `GetTable#task#3` column-`Description` cluster of the same table; it is about column text, names no table property, and carries no replay key for this `ListTables` step.

Traces: bcm-data-exports-catalog-list-tables#task#1. Catalog data: services/service-com-amazonaws-bcmdataexports-awsbillingandcostmanagementdataexports/src/state/catalog.rs lines 588-623 (`COST_AND_USAGE_REPORT_PROPERTIES`), lines 202-234 (`TablePropertySpec`, `accepts`, `default_value`), lines 149-170 (`PropertyDefault`, incl. `Unset`), lines 431-459 (`TableSpec::effective_properties`), lines 525-543 (`unknown_table_property`, the refusal above).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 13 fixtures replayed, 83 steps, 81 passed, 2 mismatched, 0 errored, 0 blocked, score 97.6%, bootstrap_signal false, emulator_up true.

Divergence (verdict mismatch), fixture bcm-data-exports-catalog-list-tables, step task#1, service bcm-data-exports, operation ListTables, expected_status 200, actual_status 200, affected_count 1:

```
$.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties[3]: missing
  (expected {'Description': 'Whether to include standardized cost and rate columns.',
             'Name': 'INCLUDE_STANDARDIZED_COST_AND_RATE',
             'ValidValues': ['TRUE', 'FALSE']},
   got      {'Name': 'INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY',
             'ValidValues': ['TRUE', 'FALSE'],
             'DefaultValue': 'FALSE',
             'Description': 'Whether to simulate manual discounts for automated discount data.'})
```

divergence_key: service=bcm-data-exports|ListTables|status=200->200|keys=$.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties[3]

Expected (AWS): the COST_AND_USAGE_REPORT property list contains an entry Name=INCLUDE_STANDARDIZED_COST_AND_RATE, ValidValues=[TRUE, FALSE], Description="Whether to include standardized cost and rate columns.", and NO DefaultValue member.
Actual (emulator): that entry is absent from the list entirely; the published order for the table is TIME_GRANULARITY, INCLUDE_CAPACITY_RESERVATION_DATA, BILLING_VIEW_ARN, INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY, INCLUDE_SPLIT_COST_ALLOCATION_DATA, INCLUDE_IAM_PRINCIPAL_DATA, INCLUDE_RESOURCES (src/state/catalog.rs:588-623).

Fixed text vs variable parts of the downstream refusal this omission causes (src/state/catalog.rs:525-543): the fixed text is "Table property ", " is not supported for table ", ". Supported table properties: [", "]."; the variable parts are the rejected property name (from the request) and the table name plus the comma-joined published property list (from the catalog). No part of it is a per-run value.

Model evidence (smithy_query, services/service-com-amazonaws-bcmdataexports-awsbillingandcostmanagementdataexports/smithy-model/com-amazonaws-bcmdataexports-awsbillingandcostmanagementdataexports.json):
- ListTables: output {Tables: TableList, NextToken: NextPageToken}, readonly, paginated(items=Tables); errors InternalServerException(500), ThrottlingException(429), ValidationException(400).
- Table: {TableName, Description, TableProperties: TablePropertyDescriptionList}.
- TablePropertyDescription: {Name: GenericString, ValidValues: GenericStringList, DefaultValue: GenericString, Description: GenericString} — no per-property content is modelled, so the entry's text and valid values are catalog content taken from the recording.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1 against it.
3. Replay fixture bcm-data-exports-catalog-list-tables step task#1 and read the recorded response: in $.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties, the fourth entry is Name=INCLUDE_STANDARDIZED_COST_AND_RATE with ValidValues [TRUE, FALSE], Description "Whether to include standardized cost and rate columns." and no DefaultValue; the emulator's response has INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY there and no INCLUDE_STANDARDIZED_COST_AND_RATE entry anywhere in the list.
4. Add that TablePropertySpec to COST_AND_USAGE_REPORT_PROPERTIES in services/service-com-amazonaws-bcmdataexports-awsbillingandcostmanagementdataexports/src/state/catalog.rs, in the published position (immediately before INCLUDE_MANUAL_DISCOUNT_COMPATIBILITY), with valid_values: BOOLEAN_PROPERTY_VALUES and published_default: PropertyDefault::Unset so no DefaultValue is serialized. Pin the entry in the catalog's published-text tests.
5. Re-replay task#1: $.Tables[TableName="COST_AND_USAGE_REPORT"].TableProperties must carry no diverging path, and every other step of the bcm-data-exports fixtures that passes today must stay clean.
6. Confirm the discovery/validation link: call GetTable (and CreateExport) for COST_AND_USAGE_REPORT with TableProperties INCLUDE_STANDARDIZED_COST_AND_RATE=TRUE — it must no longer be refused 400 with "Table property INCLUDE_STANDARDIZED_COST_AND_RATE is not supported for table COST_AND_USAGE_REPORT."
