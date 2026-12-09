Issue-Source: trace-sweep-divergence
Issue-Trace: route53-cidr-collection-change-invalid-cidr-input
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-cidr-collection-change-invalid-cidr-input route53-cidr-collection-delete-while-holding-location-in-use
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeCidrCollection|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ChangeCidrCollection|4xx->2xx|status
Issue-Key: route53|ChangeCidrCollection|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|ChangeCidrCollection|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListCidrBlocks|2xx->2xx|$.ListCidrBlocksResponse.CidrBlocks
Issue-Key: route53|ListCidrBlocks|2xx->2xx|$.ListCidrBlocksResponse.CidrBlocks.member
Issue-Key: route53|DeleteCidrCollection|2xx->4xx|status
Issue-Key: route53|DeleteCidrCollection|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 ChangeCidrCollection accepts invalid CIDR blocks and corrupts collection state

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeCidrCollection

## Description
ChangeCidrCollection performs no semantic validation of the CIDR blocks it is handed: a prefix whose mask or octets are out of range is stored instead of refused, which then poisons every downstream read and makes the collection undeletable. The CIDR-collection error surface diverges as well — a refusal that AWS classifies InvalidInput is served as CidrBlockInUseException with no message, and the in-use refusal of DeleteCidrCollection carries a message AWS does not send. 6 net-new causes, all in service route53.

Cause 1 of 6: ChangeCidrCollection accepts a CIDR block that is not a valid prefix.
AWS: Smithy: ChangeCidrCollection (POST /2013-04-01/cidrcollection/{Id}) takes `Changes` -> CidrCollectionChange{LocationName, Action, CidrList} and models InvalidInput (400). The recording shows AWS refusing the request with status 400 and body Error{Type=Sender, Code=InvalidInput, Message="Invalid CIDR Prefix: <cidr>"} — the fixed text is "Invalid CIDR Prefix: " and the variable part is the offending CIDR string taken verbatim from the request's CidrList (in the recording a /33 mask and an octet above 255 are both rejected this way).
Emulator: answers 200 with a ChangeCidrCollectionResponse and no error at all — replay reports `status: expected 400, got 200` and `$.ErrorResponse: missing`.
Why: a client gets a success for a change that AWS rejects, so malformed routing data is admitted into the collection. Geolocation/CIDR routing built on the collection is then configured from blocks that cannot exist, and the client has no signal that its input was wrong — the failure surfaces much later as unroutable records.
Fix: ChangeCidrCollection's input validation — each entry of CidrList must be parsed as an IPv4/IPv6 prefix (octet range and mask length) before any state is written, and a bad entry must raise InvalidInput with AWS's message template.
Traces: route53-cidr-collection-change-invalid-cidr-input#task#2 (cluster also covers task#3 and task#4).

Cause 2 of 6: a CIDR change refusal is classified CidrBlockInUseException with no message instead of InvalidInput with AWS's message.
AWS: Smithy: ChangeCidrCollection models both CidrBlockInUseException (400, documented "This CIDR block is already in use.") and InvalidInput (400). The recording shows that for a malformed prefix AWS answers Error{Type=Sender, Code=InvalidInput, Message="Invalid CIDR Prefix: <cidr>"} — the block being syntactically invalid is an input fault, not a conflict with an existing block.
Emulator: answers 400 but with Error.Code=CidrBlockInUseException and NO Error.Message at all (`$.ErrorResponse.Error.Message: missing`).
Why: the error code is the switch every SDK and retry wrapper branches on. A caller is told its block collides with an existing one when the block is simply unparseable, so it retries with a different location or deletes the "conflicting" block instead of fixing its input; and with no Message the caller cannot even see which CIDR was at fault.
Fix: the ChangeCidrCollection handler's error mapping — the validation path must raise InvalidInput carrying the "Invalid CIDR Prefix: <cidr>" message, and CidrBlockInUseException must be reserved for an actual already-in-use block.
Traces: route53-cidr-collection-change-invalid-cidr-input#task#6.

Cause 3 of 6: ListCidrBlocks reports the invalid blocks the collection should never have accepted.
AWS: Smithy: ListCidrBlocks (GET /2013-04-01/cidrcollection/{CollectionId}/cidrblocks) returns `CidrBlocks` -> CidrBlockSummaries. The recording shows the 200 body with an EMPTY CidrBlocks element after the malformed changes were refused — nothing was stored, so nothing is listed.
Emulator: returns three summaries, including blocks with an out-of-range mask and an out-of-range octet (`$.ListCidrBlocksResponse.CidrBlocks: type_mismatch (expected '', got {'member': [...]})`).
Why: this is the stored consequence of cause 1 — a client enumerating the collection sees blocks that AWS would never have persisted, so an inventory or drift check against the collection reports phantom entries and a reconciliation loop keeps trying to delete blocks the real service does not have.
Fix: follows from cause 1 — the collection state must not be mutated for a rejected change; ListCidrBlocks itself reads state correctly.
Traces: route53-cidr-collection-change-invalid-cidr-input#task#7.

Cause 4 of 6: after a valid change, ListCidrBlocks still returns the earlier invalid blocks alongside the new one.
AWS: Smithy: same operation; the recording shows the 200 body listing exactly the one block added by the accepted change.
Emulator: lists four blocks — the three invalid ones plus the valid one — and the fixture's poll never converges (`poll: 4 item(s), not 1 after 20 attempt(s)`).
Why: a client that waits for the collection to reach a known state never sees it; the poll burns its whole budget and then fails, so provisioning that gates on "collection now holds exactly these blocks" cannot complete.
Fix: follows from cause 1 (the rejected changes must leave no state behind); the pagination/listing path is otherwise correct.
Traces: route53-cidr-collection-change-invalid-cidr-input#task#9.

Cause 5 of 6: DeleteCidrCollection refuses to delete a collection AWS deletes.
AWS: Smithy: DeleteCidrCollection (DELETE /2013-04-01/cidrcollection/{Id}) returns 200 with an empty body, and models CidrCollectionInUseException (400) for a collection that still holds blocks. The recording shows status 200 for the teardown delete, because the blocks that were legitimately added had been removed and the refused ones were never stored.
Emulator: answers 400 (`status: expected 200, got 400`).
Why: teardown cannot complete — the collection is permanently undeletable because it holds entries AWS never accepted. A client's cleanup path fails, leaking the resource and, in a test estate, leaving the next run to collide on the same name.
Fix: follows from cause 1; the DeleteCidrCollection emptiness check is evaluating state that should not exist.
Traces: route53-cidr-collection-change-invalid-cidr-input#teardown#11.

Cause 6 of 6: DeleteCidrCollection's in-use refusal carries an Error.Message AWS does not send.
AWS: Smithy: CidrCollectionInUseException (400) has member `Message` -> ErrorMessage and the shape doc reads "This CIDR collection is in use, and isn't empty.". Recorded behavior only: for this refusal AWS serializes the Error element WITHOUT a Message child — replay expects None for $.ErrorResponse.Error.Message on the 400.
Emulator: emits Message="This CIDR collection is in use, and isn't empty." (the shape's documentation sentence) where AWS emits no Message element.
Why: a client that keys on the presence of Error.Message, or that surfaces it verbatim, sees a field the service does not populate for this error; XML consumers that treat Error as a fixed-shape struct read a different document than AWS returns. Hypothesis: the handler uses the Smithy shape doc string as a default message for errors AWS leaves message-less.
Fix: the DeleteCidrCollection handler's error serializer — CidrCollectionInUseException must be serialized with Code and Type only, no Message child.
Traces: route53-cidr-collection-delete-while-holding-location-in-use#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 6 bundled clusters are verdict=mismatch on route53:

1) route53-cidr-collection-change-invalid-cidr-input#task#2 (ChangeCidrCollection, cluster also covers task#3, task#4): status: expected 400, got 200; $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid CIDR Prefix: 198.51.100.0/33'}, 'RequestId': '<shaped-not-asserted>'}, got None).
2) route53-cidr-collection-change-invalid-cidr-input#task#6 (ChangeCidrCollection, 400->400): $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidInput', got 'CidrBlockInUseException'); $.ErrorResponse.Error.Message: missing (expected 'Invalid CIDR Prefix: 198.51.100.0/33', got None).
3) route53-cidr-collection-change-invalid-cidr-input#task#7 (ListCidrBlocks, 200->200): $.ListCidrBlocksResponse.CidrBlocks: type_mismatch (expected '', got {'member': [{'CidrBlock': '198.51.100.0/33', 'LocationName': 'edge_a'}, {'CidrBlock': '198.51.100.17/24', 'LocationName': 'edge_a'}, {'CidrBlock': '198.51.100.300/24', 'LocationName': 'edge_a'}]}).
4) route53-cidr-collection-change-invalid-cidr-input#task#9 (ListCidrBlocks, 200->200): expected a single member {'CidrBlock': '203.0.113.0/24', 'LocationName': 'edge_a'}; got that member plus the three invalid blocks, and `$.ListCidrBlocksResponse.CidrBlocks: poll: 4 item(s), not 1 after 20 attempt(s)`.
5) route53-cidr-collection-change-invalid-cidr-input#teardown#11 (DeleteCidrCollection): status: expected 200, got 400.
6) route53-cidr-collection-delete-while-holding-location-in-use#task#4 (DeleteCidrCollection, 400->400): $.ErrorResponse.Error.Message: unexpected_present (expected None, got "This CIDR collection is in use, and isn't empty.").

Model evidence: ChangeCidrCollection errors = CidrBlockInUseException(400), CidrCollectionVersionMismatchException(409), ConcurrentModification(400), InvalidInput(400), LimitsExceeded(400), NoSuchCidrCollectionException(404); CidrCollectionChange.CidrList is a required list of CIDR strings with @length 1..1000; DeleteCidrCollection errors = CidrCollectionInUseException(400), ConcurrentModification(400), InvalidInput(400), NoSuchCidrCollectionException(404), success 200 with an empty output.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1, fixture route53-cidr-collection-change-invalid-cidr-input.
3. Cause 1: step task#2 — POST /2013-04-01/cidrcollection/<uuid> with a CidrList entry whose mask is out of range (e.g. a /33 on an IPv4 prefix); the emulator answers 200 instead of 400 InvalidInput "Invalid CIDR Prefix: <cidr>".
4. Cause 2: step task#6 — the same change against a collection where the refusal is reached; the 400 carries Code CidrBlockInUseException and no Message.
5. Cause 3: step task#7 — GET /2013-04-01/cidrcollection/<uuid>/cidrblocks; the invalid blocks are listed where the recorded body lists none.
6. Cause 4: step task#9 — add one valid block, then list; four blocks come back and the fixture's poll for exactly one never converges.
7. Cause 5: step teardown#11 — DELETE /2013-04-01/cidrcollection/<uuid>; the emulator answers 400 where the recording is 200.
8. Cause 6: replay fixture route53-cidr-collection-delete-while-holding-location-in-use, step task#4 — DELETE on a non-empty collection; the 400 body contains an Error.Message element the recorded body does not have.
