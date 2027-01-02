Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones glue.put-attachment-iterable-form-name-out-of-bounds-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones|run#26|AssertionError|assert refused == ("InvalidInputException", "The connection type does not exist."), (
Issue-Key: glue.put-attachment-iterable-form-name-out-of-bounds-rejected|run#25|AssertionError|assert code == "EntityNotFoundException" and message.startswith("Item 'order_id' not found"), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# glue: 2 net-new causes — CreateConnection refuses a deleted custom connection type as a ValidationException enum violation, and PutAttachment's absent-item refusal is misworded

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnection

## Description
Two net-new root causes in the Glue (sdkId glue, com.amazonaws.glue#AWSGlue) control plane. Both replayed with verdict=mismatch and NEITHER was marked ALREADY FILED or OWNED by the replay, so neither is covered by an open issue. Each cause must be closed before this issue is submitted.

Cause 1 of 2 — CreateConnection refuses a connection whose ConnectionType was registered with RegisterConnectionType and then deleted with DeleteConnectionType as a model-level enum violation, with the wrong error code and the wrong message.
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): CreateConnection.ConnectionInput @required; the operation's modeled errors are AlreadyExistsException, GlueEncryptionException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (all client, httpError 400 defaulted) — ValidationException is NOT bound to CreateConnection at all. RegisterConnectionType.ConnectionType is a free NameString (@length 1..255), i.e. a custom connection type is an account-scoped registered entity, not a member of a closed enum. Recorded behavior only: once the custom type is deleted, DescribeConnectionType refuses it with HTTP 400, code InvalidInputException, Message exactly `The connection type does not exist.` (the emulator already gets that one right), and CreateConnection naming that same deleted type is refused the same way — HTTP 400, InvalidInputException, Message `The connection type does not exist.` That message is entirely fixed text: it interpolates nothing from the request.
Emulator: the request is refused with code ValidationException and the message `1 validation error detected: Value '<ConnectionInput.ConnectionType>' at 'connection.connectionType' failed to satisfy constraint: Member must satisfy enum value set: [GUSTO, SAPCONCUR, DOCUSIGNMONITOR, ... ]`, i.e. the connection type is checked against a hard-coded list of built-in connection types instead of being resolved against the account's registered connection types. (The same emulator ACCEPTED a CreateConnection of this very type while it was still registered, so only the post-delete path falls back to the enum check.)
Why: a client that registers its own REST connection type and then retires it keys its retire/recreate logic on InvalidInputException + `The connection type does not exist.`; it gets an error code that is not even in CreateConnection's modeled error set, so the SDK surfaces an unmodeled ValidationException, the client's "type is gone" branch never runs, and the enum-set prose wrongly tells an operator their custom type was never a legal value.
Fix: CreateConnection's ConnectionInput.ConnectionType validation in the Glue connection handler — resolve the type against the registered-connection-type store (built-ins plus anything RegisterConnectionType added and DeleteConnectionType has not removed) and refuse an unknown one with InvalidInputException and that fixed sentence, rather than matching it against a static enum value set. Related but NOT covering this: open issue 20261230T100120Z-glue-testconnection-refuses-a-non-unified-connection-type.md (TestConnection, opposite direction) and the DescribeConnectionType catalog issues 20261225T234145Z / 20261230T100120Z.
Traces: glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones.

Cause 2 of 2 — PutAttachment with a supported IterableFormName that names an item the asset does not have is refused with the wrong message.
AWS: Smithy: PutAttachment.AssetIdentifier @required (@length 1..1087), AttachmentName @required, Content @required, IterableFormName (@length 1..256, @pattern ^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$), ItemIdentifier (@length 1..1087); errors include EntityNotFoundException (client, 400). Recorded behavior only: when IterableFormName names an iterable form the service supports (e.g. `columns`) but ItemIdentifier names no item on that asset, the put is refused with HTTP 400, code EntityNotFoundException, and a message that BEGINS with the fixed text `Item '`, the request's ItemIdentifier value, and `' not found` — i.e. the refusal is about the missing ITEM and names it. The only variable part is the ItemIdentifier copied verbatim from the request; the item name in any single recording is that run's value, not part of the contract.
Emulator: the status (400) and code (EntityNotFoundException) are right, but the message is `Iterable form columns not found on asset <AssetIdentifier>` — it blames the iterable form (which IS supported) and names the asset instead of the absent item, so it never contains the `Item '<ItemIdentifier>' not found` text.
Why: a metadata writer distinguishes "this asset has no such item" (re-resolve the item, retry) from "this form is not supported on this asset" (stop) purely from this message, since both arrive as EntityNotFoundException/400. Getting the form-unsupported wording for an item-not-found makes the client abandon a retryable write, and the message names no item so the client cannot tell which of a batch of item identifiers was wrong.
Fix: PutAttachment's item-resolution path in the Glue business-metadata handler — after the iterable form is accepted, refuse an unresolvable ItemIdentifier with the item-not-found message naming the requested ItemIdentifier. (Note: open issue 20261230T190411Z-glue-asset-attachment-and-glossary-refusals-drop-the.md covers PutAttachment's UNKNOWN-ASSET message envelope; it does not touch this item-not-found wording, so it does not cover this cause.)
Traces: glue.put-attachment-iterable-form-name-out-of-bounds-rejected.

## Evidence
Behavioral replay (suite simparity-behavioral-aws-v1) against the booted emulator: 923/1033 checks passed; both checks below are verdict=mismatch and were listed under the `### glue` heading with no ALREADY FILED / OWNED marker.

Cause 1 — glue.deleted-connection-type-keeps-its-connections-and-refuses-new-ones:
  AssertionError: creating a connection of the deleted type was answered ('ValidationException', "1 validation error detected: Value 'REST-SIM2REAL-STOCK-<suffix>' at 'connection.connectionType' failed to satisfy constraint: Member must satisfy enum value set: [GUSTO, SAPCONCUR, DOCUSIGNMONITOR, STATUSPAGE, PORT, ... ]")
  Expected: ('InvalidInputException', 'The connection type does not exist.')
  Earlier steps of the same check passed: RegisterConnectionType succeeded, a CreateConnection of that custom type succeeded and read back with its type/URL/auth, DeleteConnectionType succeeded, and DescribeConnectionType afterwards correctly answered ('InvalidInputException', 'The connection type does not exist.'). Only CreateConnection diverges. (The type name in the trace is this run's generated value; the requirement is the code and the fixed sentence.)

Cause 2 — glue.put-attachment-iterable-form-name-out-of-bounds-rejected:
  AssertionError: a supported IterableFormName naming an absent item answered ('EntityNotFoundException', 'Iterable form columns not found on asset sim2real-formname-bounds-<suffix>')
  Expected: code 'EntityNotFoundException' with a message starting "Item '<ItemIdentifier>' not found" (the check sent ItemIdentifier='order_id').
  The preceding bounds assertions in the same check (257-byte name, digit-leading name, empty name, 256-byte name answered 'Unknown iterable form...') all passed, so only the item-resolution message diverges. The asset id and item name shown are this run's values.

## Steps to Reproduce
Cause 1:
1. glue.register_connection_type(ConnectionType='REST-MYTYPE', IntegrationType='REST', ConnectionProperties={'Url': {...}}, ConnectorAuthenticationConfiguration={...}, RestConfiguration={...}).
2. glue.create_connection(ConnectionInput={'Name':'c1','ConnectionType':'REST-MYTYPE','ConnectionProperties':{'Url':'https://inventory.example.com'},'AuthenticationConfiguration':{'AuthenticationType':'BASIC','BasicAuthenticationCredentials':{...}},'ValidateCredentials':False}) — succeeds.
3. glue.delete_connection_type(ConnectionType='REST-MYTYPE'); poll glue.describe_connection_type until it refuses with InvalidInputException 'The connection type does not exist.'
4. glue.create_connection(ConnectionInput={... 'Name':'c1-late', 'ConnectionType':'REST-MYTYPE' ...}) — AWS answers HTTP 400 InvalidInputException 'The connection type does not exist.'; the emulator answers ValidationException with the enum-value-set prose.

Cause 2:
1. glue.put_form_type(Name='SimTriage', Schema='structure SimTriage { priority: String }').
2. glue.put_asset(AssetTypeIdentifier='amazon::ReferenceLink', Identifier='asset-1', Name='asset-1', Forms={'amazon::ReferenceLink': {'FormTypeIdentifier':'amazon::ReferenceLink','Content':'{"uri":"https://example.com/triage"}'}}).
3. glue.put_attachment(AssetIdentifier='asset-1', AttachmentName='itemNote', IterableFormName='columns', ItemIdentifier='order_id', FormTypeIdentifier='SimTriage', Content='{"priority":"high"}') — AWS answers HTTP 400 EntityNotFoundException with a message beginning "Item 'order_id' not found"; the emulator answers 'Iterable form columns not found on asset asset-1'.
4. Re-replay both check ids in trace_ids to confirm.
