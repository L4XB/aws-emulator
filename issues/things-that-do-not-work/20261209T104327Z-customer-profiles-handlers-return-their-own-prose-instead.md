Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted customer-profiles-object-types-and-recommenders-list-what-the-domain-holds customer-profiles-profile-object-type-get-list-and-delete customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile recommender-schemas-list-a-fresh-domain-empty
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|DeleteDomain|2xx->2xx|$.Message
Issue-Key: customer-profiles|DeleteProfileObjectType|2xx->2xx|$.Message
Issue-Key: customer-profiles|MergeProfiles|2xx->2xx|$.Message
Issue-Key: customer-profiles|CreateRecommenderSchema|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListRecommenderSchemas|4xx->4xx|$.Message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Customer Profiles handlers return their own prose instead of AWS response messages

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDomain

## Description
Five Customer Profiles operations return the right status and shape but a Message whose text the emulator authored itself rather than the sentence AWS sends. Three are fixed success literals that AWS does not parameterise at all; two are error sentences with the wrong fixed text. The shared fault is per-handler message construction. 5 causes.

Cause 1 of 5: DeleteDomain success Message is not the fixed literal AWS returns.
AWS: Smithy: DeleteDomain returns DeleteDomainResponse with a single @required member Message (target message). Recorded behavior: AWS answers 200 with the constant text "Deleted" - the message has NO variable part, in particular it does not name the domain.
Emulator: 200 with "Domain <domainName> deleted", i.e. its own sentence with the domain name interpolated.
Why: the Message member is the whole payload of this operation, so a client that asserts the documented acknowledgement, or that compares it across operations, sees an unrecognised string; nothing else in the response can be used to confirm the delete.
Fix: the DeleteDomain handler's success-response construction - emit the fixed literal.
Traces: customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted#task#6.

Cause 2 of 5: DeleteProfileObjectType success Message is not the fixed literal AWS returns.
AWS: Smithy: DeleteProfileObjectTypeResponse carries @required Message. Recorded behavior: AWS answers 200 with the constant text "Deleted", with no variable part and no mention of the object type.
Emulator: 200 with "Object type <objectTypeName> deleted".
Why: same as Cause 1, on object-type deletion.
Fix: the DeleteProfileObjectType handler's success-response construction.
Traces: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#8.

Cause 3 of 5: MergeProfiles success Message is not the fixed literal AWS returns.
AWS: Smithy: MergeProfilesResponse has a single member Message (target message). Recorded behavior: on a successful merge AWS answers 200 with the constant text "Success!", with no variable part.
Emulator: 200 with "Merge completed successfully".
Why: MergeProfiles' only output is this Message, so success detection by message comparison - the only signal the API gives - fails against the emulator.
Fix: the MergeProfiles handler's success-response construction.
Traces: customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#4.

Cause 4 of 5: CreateRecommenderSchema refuses a domain with no default encryption key using the wrong error sentence.
AWS: Smithy: CreateRecommenderSchema reports client refusals through BadRequestException (httpError 400) carrying a Message member. Recorded behavior: for a domain created without a DefaultEncryptionKey, AWS refuses the recommender with the fixed text "Domain DefaultEncryptionKey is required to create Recommender" - the sentence has no variable part. The recorded refusal is about the domain's missing encryption key, not about data tables.
Emulator: 400, but the Message is a multi-sentence paragraph about a missing data table ("Unable to create recommender: Required data table for _webAnalytics is missing. Before creating a recommender, please ensure you have: 1. Ingested ... 2. Uploaded ... Refer documentation for details: <url>"), so it also diagnoses a different precondition than the one AWS checks first.
Why: the client is told to ingest interaction and catalog data when the actual blocker is that the domain has no default encryption key; acting on the emulator's message cannot make the call succeed, and message-matching clients do not recognise the refusal.
Fix: the CreateRecommenderSchema handler's precondition checks - validate the domain's DefaultEncryptionKey first and emit AWS's fixed sentence for that refusal.
Traces: recommender-schemas-list-a-fresh-domain-empty#task#5.

Cause 5 of 5: ListRecommenderSchemas not-found Message omits the account qualification AWS uses.
AWS: Smithy: ListRecommenderSchemas has modeled error ResourceNotFoundException (httpError 404) with a Message member. Recorded behavior: for an absent domain AWS answers 404 with the fixed text "DomainName " <domain> " is not found in account " <accountId> - i.e. "DomainName <name> is not found in account <account-id>", whose variable parts are the domain name from the request and the account id the request is authenticated for.
Emulator: 404 with "Domain <name> is not found" - different fixed text and the account id dropped.
Why: the status and error type are right, so the divergence is silent: clients that match AWS's not-found sentence (or parse the account id out of it, e.g. to report a cross-account mistake) do not recognise the error.
Fix: the ListRecommenderSchemas handler's domain-lookup-miss branch where the ResourceNotFoundException message is built; the account id must come from the request's credentials/state, not be hard-coded.
Traces: recommender-schemas-list-a-fresh-domain-empty#task#7.

## Evidence
Every cluster replayed the expected status; only the message text diverged.
Cause 1 customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted#task#6 DeleteDomain: 200/200; $.Message expected 'Deleted', got 'Domain <domainName> deleted' (recorded actual named the probe domain).
Cause 2 customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#8 DeleteProfileObjectType: 200/200; $.Message expected 'Deleted', got 'Object type <objectTypeName> deleted'. Also affects customer-profiles-profile-object-type-get-list-and-delete#task#6.
Cause 3 customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#4 MergeProfiles: 200/200; $.Message expected 'Success!', got 'Merge completed successfully'.
Cause 4 recommender-schemas-list-a-fresh-domain-empty#task#5 CreateRecommenderSchema: 400/400; $.Message expected 'Domain DefaultEncryptionKey is required to create Recommender', got 'Unable to create recommender: Required data table for _webAnalytics is missing. Before creating a recommender, please ensure you have: 1. Ingested user interaction data ... 2. Uploaded your product/item catalog data. ... Refer documentation for details: <docs url>'.
Cause 5 recommender-schemas-list-a-fresh-domain-empty#task#7 ListRecommenderSchemas: 404/404; $.Message expected 'DomainName <name> is not found in account <accountId>', got 'Domain <name> is not found'.
Model basis: Smithy MergeProfilesResponse.Message (message), DeleteDomainResponse/DeleteProfileObjectTypeResponse @required Message, BadRequestException httpError 400 and ResourceNotFoundException httpError 404 on these operations.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: DELETE /domains/{DomainName} for an existing domain; the 200 body's Message is the emulator's own sentence instead of 'Deleted'. Fixture customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted, step task#6.
3. Cause 2: DELETE /domains/{d}/object-types/{t}; Message is 'Object type <t> deleted' instead of 'Deleted'. Fixture customer-profiles-object-types-and-recommenders-list-what-the-domain-holds, step task#8.
4. Cause 3: POST /domains/{d}/profiles/objects/merge with a main profile and one duplicate; Message is 'Merge completed successfully' instead of 'Success!'. Fixture customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile, step task#4.
5. Cause 4: on a domain created with no DefaultEncryptionKey, call CreateRecommenderSchema; the 400 message blames a missing data table instead of the domain's missing DefaultEncryptionKey. Fixture recommender-schemas-list-a-fresh-domain-empty, step task#5.
6. Cause 5: call ListRecommenderSchemas for a domain name that does not exist; the 404 message omits ' in account <accountId>'. Fixture recommender-schemas-list-a-fresh-domain-empty, step task#7.
