Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-audit-logging-and-catalog-registration
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-audit-logging-and-catalog-registration
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareAssociations.member.Status
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 2c9a07c1f4c3dc38544843ba57f7d5e0f4418bc9

# redshift: a namespace registered with the Data Catalog produces no producer datashare, so DescribeDataSharesForProducer stays empty

> _Note: this issue was identified against the code base at commit `2c9a07c1f4c3dc38544843ba57f7d5e0f4418bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataSharesForProducer

## Description
Cause 1 of 1: after a cluster namespace is registered with a Data Catalog consumer, DescribeDataSharesForProducer never reports the internal datashare that registration creates (fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12).

AWS: Smithy (com.amazonaws.redshift, RedshiftServiceVersion20121201): RegisterNamespace takes a required NamespaceIdentifier and a required ConsumerIdentifiers list (@length min 1, max 1) and returns Status (NamespaceRegistrationStatus); its errors are ClusterNotFoundFault (404), InvalidClusterStateFault (400) and InvalidNamespaceFault (400). DescribeDataSharesForProducer(ProducerArn, Status, MaxRecords, Marker) returns DataShares (DataShareList) + Marker, and is paginated on items=DataShares. Smithy documents DataShare.DataShareType as "The type of the datashare created by RegisterNamespace", and DataShare.DataShareAssociations as the association between the producer and its data consumers, where DataShareAssociation carries ConsumerIdentifier, Status (DataShareStatus), CreatedDate, StatusChangeDate and ProducerAllowedWrites. So AWS's contract is that registering a namespace with a consumer CREATES a producer datashare, and that datashare is then visible to DescribeDataSharesForProducer for that producer namespace ARN. Recorded behavior for the catalog-registration flow: once registration settles, DescribeDataSharesForProducer returns one DataShare for the producer namespace whose DataShareType is INTERNAL, whose ProducerArn/ProducerNamespaceArn are the registered namespace ARN (arn:aws:redshift:<region>:<account>:namespace:<namespace-uuid>), whose AllowPubliclyAccessibleConsumers is false, and which carries exactly one DataShareAssociation whose ConsumerIdentifier is the Data Catalog consumer the registration named (recorded form "DataCatalog/<account-id>"), ProducerAllowedWrites true, and Status AUTHORIZED, with CreatedDate/StatusChangeDate timestamps. The recording also shows DataShareId and DataShareInternalType (recorded value SageMakerLakehouse) on that datashare; those two members are not in the on-disk Smithy model, so they are recorded behavior only. The datashare is created asynchronously, which is why the fixture polls DataShareAssociations[].Status until it is AUTHORIZED.

Emulator: DescribeDataSharesForProducer answers 200 but with an EMPTY DataShares value — the replayed body is {"DescribeDataSharesForProducerResponse": {"DescribeDataSharesForProducerResult": {"DataShares": ""}, "ResponseMetadata": {...}}}. Replay reports "$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares: type_mismatch (expected a DataShare member, got '')" and "$...DataShares.member.DataShareAssociations.member.Status: poll: not in ['AUTHORIZED'] after 19 attempt(s)", with the step's poll capped at 180s. The list never becomes non-empty, so no datashare, no association, and no status transition is ever observable: the namespace registration leaves no datashare in emulator state at all. (The earlier steps of this fixture that diverge on audit-logging members are owned by the open issue 20261209T094824Z-redshift-audit-logging-responses-omit-logexports-logdestinationtype-and.md; no open issue covers the datashare read, and the related open redshift issues listed under list_existing_issues concern Endpoint.Port, catalogs, validation wording and the Data API rather than namespace registration.)

Why: a client that registers a cluster namespace with a Data Catalog consumer and then waits for the resulting producer datashare to reach AUTHORIZED — the documented way to confirm that catalog registration took effect, and the way the AWS console and the SDK waiters/polling loops do it — waits forever against the emulator and then times out. Any workflow that enumerates producer datashares (to authorize, deauthorize, deregister, or to list what a namespace shares) sees a namespace with nothing shared, so the registration appears to have silently done nothing and downstream datashare operations cannot be driven. Pagination over DataShares can never be exercised either.

Fix: Redshift namespace-registration state plus the DescribeDataSharesForProducer handler. RegisterNamespace must record, for the registered namespace, an internal producer datashare bound to the consumer identifier(s) supplied in ConsumerIdentifiers (ARN/ID derived from the namespace and consumer, DataShareType INTERNAL, AllowPubliclyAccessibleConsumers false, one association per consumer with ProducerAllowedWrites reflecting the request and Status progressing to AUTHORIZED, with CreatedDate/StatusChangeDate set from the clock). DescribeDataSharesForProducer must then project those stored datashares for the requested ProducerArn (honouring the Status filter and the Marker/MaxRecords paging the model declares) instead of serialising an empty DataShares value.

Traces: redshift-cluster-audit-logging-and-catalog-registration#task#12 (DescribeDataSharesForProducer, expected 200 with one INTERNAL datashare AUTHORIZED for the Data Catalog consumer, got 200 with DataShares empty; poll exhausted after 19 attempts / 180s).

## Evidence
Fixture redshift-cluster-audit-logging-and-catalog-registration, step task#12, operation DescribeDataSharesForProducer, verdict mismatch, expected_status 200 / actual_status 200.

Expected (recorded AWS response):
  DescribeDataSharesForProducerResult.DataShares.member = {DataShareType: INTERNAL, DataShareId: <id>, ProducerArn/ProducerNamespaceArn: arn:aws:redshift:<region>:<account>:namespace:<namespace-uuid>, AllowPubliclyAccessibleConsumers: false, DataShareInternalType: SageMakerLakehouse (recorded only; not in the Smithy model), DataShareArn: <shaped>, DataShareAssociations.member = {ConsumerIdentifier: DataCatalog/<account-id>, ProducerAllowedWrites: true, Status: AUTHORIZED, CreatedDate/StatusChangeDate: <shaped>}}

Actual (emulator):
  {"DescribeDataSharesForProducerResponse": {"DescribeDataSharesForProducerResult": {"DataShares": ""}, "ResponseMetadata": {"RequestId": "<per-run>"}}}

Replay detail:
  $.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares: type_mismatch (expected the DataShare member shown above, got '')
  $...DataShares.member.DataShareAssociations.member.Status: poll: not in ['AUTHORIZED'] after 19 attempt(s)
  $: poll capped at 180s

Model grounding: RegisterNamespace (NamespaceIdentifier required, ConsumerIdentifiers required @length 1..1, output Status: NamespaceRegistrationStatus); DescribeDataSharesForProducer output DataShares: DataShareList, paginated items=DataShares; DataShare.DataShareType documented as "The type of the datashare created by RegisterNamespace"; DataShareAssociation.{ConsumerIdentifier, Status, CreatedDate, StatusChangeDate, ProducerAllowedWrites}.

## Steps to Reproduce
1. Replay fixture redshift-cluster-audit-logging-and-catalog-registration against the emulator (trace set simparity-wire-aws-v1).
2. Steps 1..11 create/settle the cluster and register the cluster namespace with its Data Catalog consumer (RegisterNamespace with one ConsumerIdentifier), all of which answer 200.
3. Step task#12 calls DescribeDataSharesForProducer with the producer namespace ARN and polls DataShares[].DataShareAssociations[].Status until AUTHORIZED.
4. Observe the emulator returns 200 with DescribeDataSharesForProducerResult.DataShares empty on every attempt; the poll exhausts 19 attempts (capped at 180s) and the step diverges, where AWS returns one INTERNAL producer datashare whose single association for the Data Catalog consumer reaches Status AUTHORIZED.
