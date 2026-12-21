// SPDX-License-Identifier: CC0-1.0

//! What a refusal says when a value is LONGER than the request may carry.
//!
//! CodeCommit words a refusal about length differently from every other refusal about
//! the same member: a name that breaks the character-set rule and a name that is merely
//! too long share an error code, and only the sentence tells them apart. So the message
//! STATES the ceiling the value passed — a caller that reads "not valid" strips
//! characters, where it should have truncated.
//!
//! Each message is worded here once, for the request boundary
//! (`crate::service::refusal_for`, which refuses the modelled `@length` and reads the
//! bound off it) and for every handler that reaches a value the model admits, so no two
//! operations can state the same ceiling differently.

/// The branch-name limit CodeCommit's refusal STATES, which is the limit the CodeCommit
/// User Guide publishes for a branch name rather than the `BranchName` length the
/// request boundary measures against (`@length` 1..256 —
/// `smithy_query(query="operation",operation="CreateBranch")` reports `len 1..256`).
///
/// The two differ, and this is deliberately only the TEXT of the refusal: the service
/// accepts a branch name between the published figure and the modelled maximum — a
/// `CreateBranch` of such a name is served — and refuses one past the modelled maximum
/// with the sentence below. Nothing in this crate measures a branch name against this
/// number.
const PUBLISHED_BRANCH_NAME_LIMIT: usize = 100;

/// `InvalidBranchNameException`'s message for a branch name LONGER than the member
/// admits: one sentence stating the branch-name limit CodeCommit publishes
/// ([`PUBLISHED_BRANCH_NAME_LIMIT`]), carrying no value from the request.
///
/// The ONE place this crate words that case, for every member that carries a branch
/// name — the name a write creates or addresses, the default branch, and the target a
/// merge is applied to — so no two operations state it differently. The other ways a
/// branch name can be unusable keep their own sentences: a name carrying no character
/// (`crate::state::EMPTY_BRANCH_NAME_MESSAGE`) and a name that is no git reference name
/// at all.
#[must_use]
pub fn branch_name_too_long_message() -> String {
    format!("Branch name cannot exceed {PUBLISHED_BRANCH_NAME_LIMIT} characters.")
}

/// `MaximumRepositoryNamesExceededException`'s message: the member that carried too
/// many names, then the maximum the operation it was sent to admits.
///
/// The three batch operations that take a `repositoryNames` list share this one class,
/// so the template is worded here once for all of them; the MAXIMUM in its slot is the
/// one the operation publishes for itself, which is not the same for all three (it is
/// also not the figure the error shape's prose states for the class —
/// `smithy_query(query="shape",shape="MaximumRepositoryNamesExceededException")` — which
/// is documentation about the class rather than the sentence the service answers).
/// Nothing else of the request reaches the text: not how many names it listed, and not
/// the names themselves.
///
/// The TWO spaces between the sentences are the service's own, and are part of the fixed
/// text: a client matching this refusal matches what the service sends.
#[must_use]
pub fn maximum_repository_names_exceeded_message(maximum: usize) -> String {
    format!("repositoryNames has too many repository names.  Maximum allowed is {maximum}")
}

/// `InvalidRepositoryNameException`'s message for a repository name LONGER than
/// `RepositoryName` admits: the sentence that names the LENGTH violation, and then the
/// naming rule IN FULL — the same statement of the character set, the bounds and case
/// sensitivity that the other repository-name refusals end with, because all of them are
/// about the same rule. FIXED text carrying no value from the request.
///
/// It is the leading sentence that separates this class from a name that breaks the
/// character-set rule (`crate::state::INVALID_REPOSITORY_NAME_MESSAGE`) and from a name
/// the request did not carry at all
/// (`crate::state::REPOSITORY_NAME_REQUIRED_MESSAGE`): a caller told only that its name
/// "is not valid" cannot choose between stripping characters and truncating.
pub const REPOSITORY_NAME_TOO_LONG_MESSAGE: &str =
    "The repository name exceeds the maximum number of allowed characters. Repository names can \
     be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and \
     100 characters in length. Names are case sensitive. For more information, see Limits in the \
     AWS CodeCommit User Guide.";

/// `InvalidRepositoryNameException`'s message for a name a HANDLER judged: the length
/// sentence where the only rule the name breaks is the maximum length, and the
/// character-set sentence otherwise.
///
/// The request boundary reads the class off the violated constraint instead
/// (`crate::service::refusal_for`), so this is for a name that arrives where the model
/// states no constraint — inside a resource ARN, or where a handler applies the part of
/// the rule the model cannot express — and both answer the same two sentences.
#[must_use]
pub fn invalid_repository_name_message(name: &str) -> &'static str {
    if name.chars().count() > super::REPOSITORY_NAME_MAX_LENGTH
        && super::has_repository_name_characters(name)
    {
        REPOSITORY_NAME_TOO_LONG_MESSAGE
    } else {
        super::INVALID_REPOSITORY_NAME_MESSAGE
    }
}

/// `InvalidRepositoryDescriptionException`'s message for a description LONGER than the
/// maximum `RepositoryDescription` declares: a sentence stating the number of
/// characters a description may not exceed.
///
/// The bound in the sentence is the MODELLED maximum, handed in by whoever rejected the
/// description (the request boundary reads it off the violated `@length`), so the text
/// cannot state a limit the model does not declare. The one place this crate words a
/// description past that bound, for the operation that creates a repository with one
/// and the operation that replaces it alike.
#[must_use]
pub fn repository_description_too_long_message(max_characters: i64) -> String {
    format!("The repository description cannot exceed {max_characters} characters.")
}

/// `InvalidApprovalRuleTemplateDescriptionException`'s message for a description LONGER
/// than the maximum `ApprovalRuleTemplateDescription` declares: that the description is
/// not valid, and then the number of characters an approval rule description may not
/// exceed.
///
/// The bound in the sentence is the MODELLED maximum, handed in by whoever rejected the
/// description (the request boundary reads it off the violated `@length`), so the text
/// cannot state a limit the model does not declare. The one place this crate words a
/// template description past that bound, for the operation that creates a template with
/// one and the operation that replaces it alike.
#[must_use]
pub fn approval_rule_template_description_too_long_message(max_characters: i64) -> String {
    format!(
        "The description of the approval rule template is not valid. Approval rule descriptions \
         cannot exceed following number of characters: {max_characters}"
    )
}

/// `InvalidTitleException`'s message: the sentence pair the service answers that code
/// with — that the title is not valid, and then the rule a title has to satisfy: at
/// least one valid character, and no more than the maximum `Title` declares.
///
/// The bound in the sentence is the MODELLED maximum, handed in by whoever rejected the
/// title (the request boundary reads it off the violated `@length`), so the text cannot
/// state a limit the model does not declare. A title carrying NO character is a
/// different class — the title the service requires
/// (`crate::state::TITLE_REQUIRED_MESSAGE`) — and keeps its own sentence.
#[must_use]
pub fn invalid_title_message(max_characters: i64) -> String {
    format!(
        "The title of the pull request is not valid. Titles must contain at least one valid \
         character, and cannot exceed {max_characters} valid characters."
    )
}

/// `InvalidDescriptionException`'s message: the sentence pair the service answers that
/// code with — that the description is not valid, and then the length a description is
/// limited to, which is the maximum `Description` declares.
///
/// The bound comes from whoever rejected the description (the request boundary reads it
/// off the violated `@length`), written the way CodeCommit writes a limit of more than a
/// thousand in a message ([`grouped_digits`]), so the text cannot state a limit the
/// model does not declare.
#[must_use]
pub fn invalid_description_message(max_characters: i64) -> String {
    format!(
        "The pull request description is not valid. Descriptions are limited to {} characters in \
         length.",
        grouped_digits(max_characters)
    )
}

/// `value`'s digits grouped in threes by commas, which is how this service's messages
/// write a limit of more than a thousand ("10,240 characters").
fn grouped_digits(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    if value < 0 {
        grouped.push('-');
    }
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::grouped_digits;

    /// A limit is written with its digits grouped in threes, whatever its magnitude:
    /// the rows below span a bound below the first group, one exactly at it, the
    /// modelled maxima this crate states in a message, and a negative value (which no
    /// `@length` carries, but which must not lose its sign here).
    #[test]
    fn a_limit_is_written_with_its_digits_grouped_in_threes() {
        for (value, expected) in [
            (0_i64, "0"),
            (150, "150"),
            (1_000, "1,000"),
            (10_240, "10,240"),
            (6_291_456, "6,291,456"),
            (-10_240, "-10,240"),
        ] {
            let grouped = grouped_digits(value);
            assert_eq!(
                grouped, expected,
                "case {value}: expected {expected:?}, got {grouped:?}"
            );
        }
    }
}
