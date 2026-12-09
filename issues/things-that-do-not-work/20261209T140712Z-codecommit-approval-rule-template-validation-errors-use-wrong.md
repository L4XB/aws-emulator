Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-approval-rule-template-associate-name-required
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-approval-rule-template-associate-name-required codecommit-approval-rule-template-create-content-required codecommit-approval-rule-template-delete-name-refusals codecommit-approval-rule-template-disassociate-name-required codecommit-approval-rule-template-get-name-refusals codecommit-batch-associate-template-name-required codecommit-batch-disassociate-template-name-required
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|AssociateApprovalRuleTemplateWithRepository|4xx->4xx|$.message
Issue-Key: codecommit|CreateApprovalRuleTemplate|4xx->4xx|$.message
Issue-Key: codecommit|DeleteApprovalRuleTemplate|4xx->4xx|$.message
Issue-Key: codecommit|DisassociateApprovalRuleTemplateFromRepository|4xx->4xx|$.message
Issue-Key: codecommit|GetApprovalRuleTemplate|4xx->4xx|$.message
Issue-Key: codecommit|BatchAssociateApprovalRuleTemplateWithRepositories|4xx->4xx|$.message
Issue-Key: codecommit|BatchAssociateApprovalRuleTemplateWithRepositories|4xx->4xx|$.__type
Issue-Key: codecommit|BatchDisassociateApprovalRuleTemplateFromRepositories|4xx->4xx|$.message
Issue-Key: codecommit|BatchDisassociateApprovalRuleTemplateFromRepositories|4xx->4xx|$.__type
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeCommit approval-rule-template validation errors use wrong message text and error code (9 causes)

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateApprovalRuleTemplateWithRepository

## Description
This bundle carries 9 distinct causes, all in the codecommit approval-rule-template input-validation path. Every approval-rule-template operation rejects a missing or blank template name (and CreateApprovalRuleTemplate a blank content) with its own invented message text, and on a *present but empty* name it also raises the wrong exception type. All 9 causes must be closed before this issue is submitted.

Cause 1 of 9: AssociateApprovalRuleTemplateWithRepository, approvalRuleTemplateName absent.
AWS: Smithy: AssociateApprovalRuleTemplateWithRepository.approvalRuleTemplateName @required, @length min 1 max 100; modeled error ApprovalRuleTemplateNameRequiredException (client, httpError 400). Recorded response: HTTP 400, __type ApprovalRuleTemplateNameRequiredException, message "An approval rule template name is required, but no approval rule template name was provided." — that whole string is fixed text for this error class; it has no variable parts.
Emulator: HTTP 400 and __type ApprovalRuleTemplateNameRequiredException (both correct) but message "An approval rule template name is required, but was not specified."
Why: clients and test suites that assert on the service's error message (and humans reading CLI output) see wording AWS never emits, so message-matching error handling and golden-output tests fail against the emulator.
Fix: the message template for ApprovalRuleTemplateNameRequiredException in the codecommit error/validation layer shared by the approval-rule-template handlers.
Traces: codecommit-approval-rule-template-associate-name-required#task#3.

Cause 2 of 9: CreateApprovalRuleTemplate, approvalRuleTemplateContent blank.
AWS: Smithy: CreateApprovalRuleTemplate.approvalRuleTemplateContent @required, @length min 1 max 3000; modeled error ApprovalRuleTemplateContentRequiredException (client, 400). Recorded response: HTTP 400, message "Content for an approval rule template is required, but no content was provided." (entirely fixed text).
Emulator: HTTP 400 with message "The content for the approval rule template is empty. You must provide some content for an approval rule template. The content cannot be null."
Why: same as cause 1 — a message AWS does not produce for this error class.
Fix: the message template for ApprovalRuleTemplateContentRequiredException in CreateApprovalRuleTemplate's validation.
Traces: codecommit-approval-rule-template-create-content-required#task#1.

Cause 3 of 9: DeleteApprovalRuleTemplate, approvalRuleTemplateName absent.
AWS: Smithy: DeleteApprovalRuleTemplate.approvalRuleTemplateName @required; modeled error ApprovalRuleTemplateNameRequiredException (client, 400). Recorded message: the fixed text given in cause 1.
Emulator: the same "...but was not specified." wording.
Fix: as cause 1 (shared template), verified through DeleteApprovalRuleTemplate.
Traces: codecommit-approval-rule-template-delete-name-refusals#task#2 (cluster also covers #task#3).

Cause 4 of 9: DisassociateApprovalRuleTemplateFromRepository, approvalRuleTemplateName absent.
AWS: Smithy: DisassociateApprovalRuleTemplateFromRepository.approvalRuleTemplateName @required; ApprovalRuleTemplateNameRequiredException (client, 400); recorded message is the cause-1 fixed text.
Emulator: the "...but was not specified." wording.
Fix: as cause 1, verified through DisassociateApprovalRuleTemplateFromRepository.
Traces: codecommit-approval-rule-template-disassociate-name-required#task#4.

Cause 5 of 9: GetApprovalRuleTemplate, approvalRuleTemplateName absent.
AWS: Smithy: GetApprovalRuleTemplate.approvalRuleTemplateName @required; ApprovalRuleTemplateNameRequiredException (client, 400); recorded message is the cause-1 fixed text.
Emulator: the "...but was not specified." wording.
Fix: as cause 1, verified through GetApprovalRuleTemplate.
Traces: codecommit-approval-rule-template-get-name-refusals#task#1 (cluster also covers #task#2).

Cause 6 of 9: BatchAssociateApprovalRuleTemplateWithRepositories, approvalRuleTemplateName absent.
AWS: Smithy: BatchAssociateApprovalRuleTemplateWithRepositories.approvalRuleTemplateName @required; ApprovalRuleTemplateNameRequiredException (client, 400); recorded message is the cause-1 fixed text.
Emulator: the "...but was not specified." wording.
Fix: as cause 1, verified through the batch-associate handler.
Traces: codecommit-batch-associate-template-name-required#task#1.

Cause 7 of 9: BatchAssociateApprovalRuleTemplateWithRepositories with approvalRuleTemplateName PRESENT but empty — wrong error code, not just wrong text.
AWS: Smithy models both ApprovalRuleTemplateNameRequiredException and InvalidApprovalRuleTemplateNameException (client, 400) on this operation, and @length min 1 makes an empty-but-present name a *validation* failure. Recorded response: HTTP 400, __type InvalidApprovalRuleTemplateNameException, message "A name for an approval rule is required, but the value for the name was either empty or null." (fixed text).
Emulator: HTTP 400 with __type ApprovalRuleTemplateNameRequiredException and message "An approval rule template name is required, but was not specified."
Why: __type is what SDKs map to a typed exception, so a client catching InvalidApprovalRuleTemplateNameException gets an unhandled ApprovalRuleTemplateNameRequiredException instead and the distinction between "omitted" and "present but invalid" is lost.
Fix: the approval-rule-template name validation must distinguish absent from present-but-empty and select the matching error type and message.
Traces: codecommit-batch-associate-template-name-required#task#2.

Cause 8 of 9: BatchDisassociateApprovalRuleTemplateFromRepositories, approvalRuleTemplateName absent.
AWS: Smithy: BatchDisassociateApprovalRuleTemplateFromRepositories.approvalRuleTemplateName @required; ApprovalRuleTemplateNameRequiredException (client, 400); recorded message is the cause-1 fixed text.
Emulator: the "...but was not specified." wording.
Fix: as cause 1, verified through the batch-disassociate handler.
Traces: codecommit-batch-disassociate-template-name-required#task#2.

Cause 9 of 9: BatchDisassociateApprovalRuleTemplateFromRepositories with approvalRuleTemplateName PRESENT but empty — wrong error code.
AWS: as cause 7: HTTP 400, __type InvalidApprovalRuleTemplateNameException, message "A name for an approval rule is required, but the value for the name was either empty or null."
Emulator: HTTP 400, __type ApprovalRuleTemplateNameRequiredException, message "An approval rule template name is required, but was not specified."
Fix: as cause 7, in the batch-disassociate validation path.
Traces: codecommit-batch-disassociate-template-name-required#task#3.

Related open issue (does NOT cover these): "CodeCommit: PutCommentReaction is a 501 stub, CMK disablement is not enforced, and two error-message templates diverge" (20261022T213415Z-codecommit-putcommentreaction-is-a-501-stub-cmk-disablement.md) names two other message templates, not the approval-rule-template ones above.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, 844 steps, 44 mismatched):
- codecommit-approval-rule-template-associate-name-required#task#3 (AssociateApprovalRuleTemplateWithRepository) 400->400, $.message: expected 'An approval rule template name is required, but no approval rule template name was provided.', got 'An approval rule template name is required, but was not specified.'
- codecommit-approval-rule-template-create-content-required#task#1 (CreateApprovalRuleTemplate) 400->400, $.message: expected 'Content for an approval rule template is required, but no content was provided.', got 'The content for the approval rule template is empty. You must provide some content for an approval rule template. The content cannot be null.'
- codecommit-approval-rule-template-delete-name-refusals#task#2,#task#3 (DeleteApprovalRuleTemplate) 400->400, same $.message divergence as the first entry
- codecommit-approval-rule-template-disassociate-name-required#task#4 (DisassociateApprovalRuleTemplateFromRepository) 400->400, same $.message divergence
- codecommit-approval-rule-template-get-name-refusals#task#1,#task#2 (GetApprovalRuleTemplate) 400->400, same $.message divergence
- codecommit-batch-associate-template-name-required#task#1 (BatchAssociateApprovalRuleTemplateWithRepositories) 400->400, same $.message divergence
- codecommit-batch-associate-template-name-required#task#2 400->400, $.__type: expected 'InvalidApprovalRuleTemplateNameException', got 'ApprovalRuleTemplateNameRequiredException'; $.message: expected 'A name for an approval rule is required, but the value for the name was either empty or null.', got 'An approval rule template name is required, but was not specified.'
- codecommit-batch-disassociate-template-name-required#task#2 (BatchDisassociateApprovalRuleTemplateFromRepositories) 400->400, same $.message divergence as the first entry
- codecommit-batch-disassociate-template-name-required#task#3 400->400, same $.__type + $.message divergence as the batch-associate empty-name step
Smithy model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json (approvalRuleTemplateName @required @length 1..100; errors ApprovalRuleTemplateNameRequiredException / InvalidApprovalRuleTemplateNameException / ApprovalRuleTemplateContentRequiredException, all client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Representative: fixture codecommit-approval-rule-template-associate-name-required, step task#3 — call AssociateApprovalRuleTemplateWithRepository omitting approvalRuleTemplateName and compare $.message against the recorded response.
3. Replay each fixture#step listed in trace_ids for the other eight causes: CreateApprovalRuleTemplate with blank content; DeleteApprovalRuleTemplate / DisassociateApprovalRuleTemplateFromRepository / GetApprovalRuleTemplate / BatchAssociateApprovalRuleTemplateWithRepositories / BatchDisassociateApprovalRuleTemplateFromRepositories with the name omitted; and the two batch calls with approvalRuleTemplateName present but empty, where $.__type must be InvalidApprovalRuleTemplateNameException.
