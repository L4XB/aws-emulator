Issue-Source: trace-sweep-divergence
Issue-Trace: glue-update-table-targets-the-table-its-table-input-names
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-update-table-targets-the-table-its-table-input-names glue-cflog-get-tables-paginated-and-filtered
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateTable|2xx->4xx|$
Issue-Key: glue|UpdateTable|2xx->4xx|status
Issue-Key: glue|GetTable|2xx->2xx|$.Table.Description
Issue-Key: glue|GetTable|2xx->2xx|$.Table.VersionId
Issue-Key: glue|UpdateTable|4xx->4xx|$.Message
Issue-Key: glue|UpdateTable|4xx->4xx|$.__type
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue table reads and UpdateTable mishandle TableInput targeting, VersionId and page boundaries

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Four causes in the Glue table catalog: the emulator invents a cross-check that UpdateTable's Name and TableInput.Name must match, so a legal rename-style update is refused and an absent-table update gets the wrong error class; the table version counter is off; and GetTables' second page returns a row AWS does not place there.

AWS: UpdateTable targets the table named by TableInput.Name; the request's Name and TableInput.Name are NOT required to be equal, and the update applies to the table TableInput names, answering 200 with an empty body. If that table does not exist, the refusal is 400 EntityNotFoundException with Message "Table <tableName> not found." — fixed text with the table name from the request (Smithy: EntityNotFoundException and InvalidInputException are both bound to UpdateTable with httpError 400 and a `Message` member). A table's VersionId advances on each successful update. GetTables pages by the pageSize the request gives and places each table on exactly one page.

Emulator: UpdateTable refuses with 400 InvalidInputException "Name <a> and TableInput.Name <b> must name the same table" — a check AWS does not perform — so the update never lands, the target table keeps its old Description and VersionId, and the absent-table case is reported as this invented InvalidInputException instead of EntityNotFoundException. Separately, GetTables' second page omits NextToken but carries an extra TableList entry.

Why: a client performing the documented TableInput-targeted update gets a 400 it cannot act on, and after working around it reads stale Description/VersionId; a client branching on EntityNotFoundException to create-on-missing instead sees InvalidInputException and takes the wrong branch; and a paginating client either double-processes or misses a table because the page boundary differs from AWS's.

Fix: the UpdateTable handler — drop the Name/TableInput.Name equality check, target TableInput.Name, raise EntityNotFoundException with Glue's message when that table is absent, and bump VersionId on success; and the GetTables pagination slicing.

Cause 1 of 4: UpdateTable whose Name and TableInput.Name differ is refused — AWS answers 200 with an empty body. Trace: glue-update-table-targets-the-table-its-table-input-names#task#4.
Cause 2 of 4: consequence of cause 1 plus a version-counter defect — GetTable reports the pre-update Description and VersionId '0' where AWS reports the updated Description and VersionId '1'. Trace: glue-update-table-targets-the-table-its-table-input-names#task#6.
Cause 3 of 4: UpdateTable naming a TableInput.Name that does not exist — AWS: 400 EntityNotFoundException "Table <name> not found."; emulator: 400 InvalidInputException with its invented must-name-the-same-table sentence. Trace: glue-update-table-targets-the-table-its-table-input-names#task#7.
Cause 4 of 4: GetTables' second page omits NextToken (AWS still returns one) and includes an extra table that AWS placed on a different page. Trace: glue-cflog-get-tables-paginated-and-filtered#task#7.

## Evidence
Cause 1: status expected 200 with empty body, got 400 {__type: 'InvalidInputException', Message: 'Name <src> and TableInput.Name <dst> must name the same table'}.
Cause 2: $.Table.Description expected 'ledger written through the input name', got 'occupied ledger'; $.Table.VersionId expected '1', got '0'.
Cause 3: $.__type expected 'EntityNotFoundException', got 'InvalidInputException'; $.Message expected 'Table <name> not found.', got 'Name <src> and TableInput.Name <name> must name the same table'.
Cause 4: $.NextToken missing (expected a token); $.TableList[1] extra (a second table AWS does not return on this page).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-update-table-targets-the-table-its-table-input-names#task#4, #task#6 and #task#7, and glue-cflog-get-tables-paginated-and-filtered#task#7.
