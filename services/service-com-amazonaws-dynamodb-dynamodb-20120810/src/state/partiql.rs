// SPDX-License-Identifier: CC0-1.0

//! The PartiQL statements `ExecuteStatement` runs, parsed into the primitives the
//! classic item API already works in.
//!
//! DynamoDB serves "reads and singleton writes on data stored in DynamoDB, using
//! PartiQL" (the `ExecuteStatement` doc) over the SAME item store the classic API
//! reads and writes: a `SELECT` reports the stored items, and `INSERT`, `UPDATE` and
//! `DELETE` mutate them, so a statement's effect is visible to every later `GetItem`,
//! `Query` or statement and a classic write is visible to every later `SELECT`.
//!
//! Beside those four verbs the language states two forms that manipulate no data, and
//! both are parsed here so each surface can answer for the one it serves: the CHECK
//! statement `EXISTS(<select>)` ([`PartiqlStatement::Exists`]), which guards the writes of
//! a transaction and is refused everywhere else
//! ([`EXISTS_ONLY_IN_TRANSACTION_MESSAGE`]), and the TYPE TEST `operand IS <type>`, which
//! is a predicate of a `WHERE` clause ([`IS_OPERATOR_TYPES`]) and, standing alone, an
//! operation this surface does not run.
//!
//! This module is the dialect's front end only. A statement is lexed and parsed here
//! into
//!
//! * the table (and optional index) it addresses,
//! * the item an `INSERT` carries,
//! * the `WHERE` predicate, RENDERED back into the `ConditionExpression` grammar
//!   [`super::ParsedCondition`] already parses and evaluates, and
//! * the `SET`/`REMOVE` clauses, rendered into the `UpdateExpression` grammar
//!   [`super::ParsedUpdate`] already applies,
//!
//! so the VALUE semantics (which comparison holds between which two attribute values,
//! what an update action does to an item) have exactly one implementation in this
//! crate, shared with `UpdateItem`, `PutItem` and `DeleteItem`. Rendering goes through
//! `#name` aliases and `:value` placeholders, so no attribute name or value is ever
//! spliced into expression text.
//!
//! Why the dialect is lexed here rather than taken from a crate: `partiql-parser`
//! (the PartiQL reference implementation for Rust, 0.15) parses the query language but
//! NOT the parts DynamoDB's dialect is made of — it rejects `INSERT INTO t VALUE
//! {'a': 1}`, `UPDATE`/`DELETE` statements, the `?` parameter marker every
//! `Parameters` entry fills, and numeric literals past what `i64`/`Decimal` hold,
//! while DynamoDB's `N` carries 38 significant digits. What is left of the dialect
//! once those are gone is not the dialect, so this grammar — DynamoDB's own, like the
//! `ConditionExpression` grammar in [`super`] and the `KeyConditionExpression` grammar
//! in the `Query` handler — is parsed here, and everything a statement cannot say is
//! refused with a `ValidationException` rather than guessed at.
//!
//! A refusal states the DEFECT CLASS, not one catch-all sentence: a parse defect
//! carries the parser's phrase for the position the parse stopped at
//! ([`ParseDefect`]), a call names the function it called
//! ([`unrecognized_function`], [`requires_document_path`],
//! [`incorrect_operand_count`]), and a refusal about a run of the statement text
//! reports where the statement spells it ([`Position`]) — so a client can tell a
//! quoting mistake from an unknown function, and nothing but the request's own text
//! appears in the message.
//!
//! What the GRAMMAR reads and what this surface SERVES are two different things, and the
//! refusals say which is which: the grammar's `FROM` clause reads from an expression and
//! may bind a name to it, while this surface reads from "data stored in DynamoDB" (the
//! `ExecuteStatement` doc), so text that parses as the language and asks for something
//! this surface does not serve is refused for THAT — the binding
//! ([`aliasing_unsupported`]), the source that names no table
//! ([`unexpected_from_source`]), a clause it does not read ([`unsupported_clause`],
//! [`unsupported_clause_named`]), a token standing where it reads a projection
//! ([`unsupported_token_in_expression`]) — and not as a defect of the text. Those
//! requirements are therefore applied once the whole statement has READ, so text that is
//! no statement of the language still reports its own parse defect.
//!
//! Every bound the walk uses is this module's own constant
//! ([`MAX_STATEMENT_TOKENS`], [`MAX_STATEMENT_DEPTH`]), so neither the token vector
//! nor the parser's stack is a function of what a caller sends.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use super::*;

/// Rendering a parsed statement back into the condition and update expressions this service
/// evaluates it through lives in `partiql/rendering.rs`: it is one concern, used only from
/// here, so what it exports stays visible to this module alone. The SCAN of a statement's own
/// text lives in `partiql/lexer.rs` for the same reason. What RANGE of a source's keys a
/// clause bounds the plan to lives in `partiql/key_range.rs`, and is read from outside this
/// module by the reader that serves the plan. What a parsed statement DENOTES against the
/// table it is served on — the one item its clause pins, the attributes an order may be taken
/// over, the entries a projection reports — lives in `partiql/plans.rs`, and is read from
/// outside this module by the handlers that serve those statements.
mod key_range;
mod lexer;
mod plans;
mod rendering;
pub use key_range::*;
pub use plans::*;
use lexer::*;
use rendering::*;

/// The most bytes one statement may hold: `PartiQLStatement` is modelled at most
/// 8192 bytes, named here so the bound the lexer enforces is this module's own — the
/// text is refused BEFORE it is collected, the way
/// [`MAX_EXPRESSION_BYTES`] bounds an expression member.
pub const MAX_STATEMENT_BYTES: usize = 8192;

/// The most tokens one statement may hold.
///
/// `PartiQLStatement` is modelled at most 8192 bytes, and the shortest token a
/// statement can spell takes a byte and a separator, so this is that ceiling named:
/// it bounds the token vector before any parsing starts, the way
/// [`MAX_EXPRESSION_TOKENS`] bounds an expression's.
pub const MAX_STATEMENT_TOKENS: usize = 4096;

/// How deeply one statement's GRAMMAR may nest — a parenthesised predicate, a `NOT`,
/// a `list_append`: the same ceiling an expression's parse tree is held to
/// ([`MAX_EXPRESSION_DEPTH`]), for the same reason — nesting is the caller's choice, so
/// the parser's stack use must not be. The VALUES a statement carries are held to the
/// DOCUMENTED [`MAX_ATTRIBUTE_DEPTH`] instead, the ceiling every other write path holds
/// an attribute value to, so the statement surface and the classic item API accept the
/// same items.
pub const MAX_STATEMENT_DEPTH: usize = 16;

/// Where in the statement text one token sits.
///
/// A refusal that reports a position reports it as `<line>:<column>:<length>` — the
/// line and column the statement spells the TOKEN the refused construct opens at,
/// counted in characters from 1, and how many characters that token takes — so every
/// part of it is a fact of the text the request sent. A construct spelled over SEVERAL
/// tokens (a source path and its qualifier, a call and its operands) is reported at the
/// token it opens with, with that token's own width, which is what every positioned
/// sentence of this surface states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    line: usize,
    column: usize,
    width: usize,
}

impl Position {
    /// This position as a refusal reports it.
    fn stated(&self) -> String {
        format!("{}:{}:{}", self.line, self.column, self.width)
    }
}

/// Which defect a statement that does not parse carries, as the phrase the parser
/// reports for the position it stopped at.
///
/// DynamoDB states a parse defect as ONE fixed sentence
/// ([`statement_parse_error`]) whose tail is the parser's phrase for what was wrong
/// there, so a client can tell a statement that is no data manipulation from a name
/// that is not a name from text that carries on past a complete statement. Each phrase
/// below is the PartiQL parser's own for that position.
///
/// The phrases this surface is RECORDED answering with are
/// [`Self::NotDataManipulation`], [`Self::Identifier`], [`Self::TrailingToken`],
/// [`Self::UnexpectedTerm`], [`Self::UnexpectedKeyword`], [`Self::UnexpectedOperator`],
/// [`Self::InfixRightHandSide`], [`Self::FromAfterSelectList`],
/// [`Self::AfterSemicolon`] and
/// the EMPTY phrase of [`Self::Unterminated`]. [`Self::Keyword`] covers the keyword
/// positions no recorded answer names, with the reference parser's own phrase, so the
/// class a client sees is still the class that failed; a recording that names one of those
/// positions is what would settle its wording, the way the `FROM` of a `SELECT` list has
/// its own phrase above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseDefect {
    /// The text read as ONE COMPLETE expression — a query of the language — and states none
    /// of the verbs that read or write items, so it manipulates no data whatever else it
    /// spells: a bare name, a literal, a predicate. Text that opens with no such verb and is
    /// no complete expression either keeps this defect as well, while text with a token left
    /// over past the expression stopped at that token
    /// ([`Self::TrailingToken`]), and text whose leading keywords name one of the language's
    /// other operations is reported as that operation instead
    /// ([`unsupported_statement_operation`]).
    NotDataManipulation,
    /// A NAME was required there — a table, an index, an attribute or an alias — and the
    /// statement does not spell one: a token that is no name (a string literal, say), and the
    /// position the text RUNS OUT at before the name, which spells no name either. A position
    /// that admits a TERM rather than a name is the other case
    /// ([`Self::UnexpectedTerm`]), and the component a DOCUMENT path spells after a `.` is
    /// reported as the path component it is not ([`Self::InvalidPathDotComponent`]).
    Identifier,
    /// The token a DOCUMENT path spells after a `.` is no component of a path: the step names
    /// an attribute of the item, so a reserved word of the dialect — or anything else that is
    /// no name — standing there states no step. The components of a SOURCE path (the table and
    /// the index a clause reads through) are names of the store rather than steps into an item,
    /// so one of those keeps the phrase for the name it is not.
    InvalidPathDotComponent,
    /// A keyword the grammar requires at that position is not there.
    Keyword,
    /// The `FROM` a `SELECT` list must be followed by is not there — the one keyword
    /// position the parser phrases by naming the keyword and the clause it follows.
    FromAfterSelectList,
    /// Text carries on past the `;` that ended the one query a statement states.
    AfterSemicolon,
    /// One complete statement of the dialect — a data-manipulation statement, or the one
    /// expression a query is — and the text carries on past it with a token nothing in the
    /// dialect can follow an expression with.
    TrailingToken,
    /// The token at that position is not one the grammar admits there — and the position the
    /// text RUNS OUT at where a TERM belongs, there being nothing there to be the wrong kind
    /// of thing. A position that needs a NAME is the other case ([`Self::Identifier`]),
    /// whether the token standing there is no name or no token stands there at all.
    UnexpectedTerm,
    /// An INFIX operator — one of the boolean connectives, or a comparison — is the last
    /// thing the statement spells, so the expression it relates its left side TO is not
    /// there at all.
    InfixRightHandSide,
    /// A TYPE NAME was required there — the language's `IS` test names the type it tests
    /// for ([`STATEMENT_TYPE_NAMES`]) — and what the statement spells is not one.
    TypeName,
    /// A bare word at a position where only a NAME may stand is one of the dialect's
    /// keywords: a name that collides with a keyword is spelled `"quoted"`, so the
    /// unquoted word is read as the keyword it is and the grammar has no place for it
    /// there.
    UnexpectedKeyword,
    /// The token at that position is one of the dialect's OPERATORS — spelled as a symbol
    /// or as a word — standing where the grammar admits none.
    UnexpectedOperator,
    /// The text STOPS inside a run it never closes — a string literal, a quoted name or a
    /// `/* … */` comment — so there is no token at the position to name and the parser
    /// reports no phrase for it at all.
    Unterminated,
    /// A LEXEME the scanner cannot read at all: a numeric literal whose exponent marker
    /// carries no exponent, a character the language spells nothing with. The text never
    /// became tokens, so there is no grammar position to name and the parser reports no
    /// phrase — the same empty tail an unterminated run earns.
    Lexeme,
    /// The `}` that closes a tuple literal is not there.
    ExpectedRightCurly,
    /// The `]` that closes a list literal is not there.
    ExpectedRightBracket,
    /// The `>>` that closes a bag literal is not there.
    ExpectedRightDoubleAngleBracket,
}

impl ParseDefect {
    /// The parser's phrase for this defect, which is EMPTY where it reports none.
    fn phrase(self) -> &'static str {
        match self {
            Self::NotDataManipulation => "Expected data manipulation",
            Self::Identifier => "Expected identifier for simple path",
            Self::InvalidPathDotComponent => "Invalid path dot component",
            Self::Keyword => "Expected keyword",
            Self::FromAfterSelectList => "Expected FROM after SELECT list",
            Self::AfterSemicolon => "Unexpected token after semicolon. (Only one query is allowed.)",
            Self::TrailingToken => "Unexpected token after expression",
            Self::UnexpectedTerm => "Unexpected term",
            Self::InfixRightHandSide => "Missing right-hand side expression of infix operator",
            Self::TypeName => "Expected type name",
            Self::UnexpectedKeyword => "Unexpected keyword",
            Self::UnexpectedOperator => "Unexpected operator",
            Self::Unterminated | Self::Lexeme => "",
            Self::ExpectedRightCurly => "Expected RIGHT_CURLY",
            Self::ExpectedRightBracket => "Expected RIGHT_BRACKET",
            Self::ExpectedRightDoubleAngleBracket => "Expected RIGHT_DOUBLE_ANGLE_BRACKET",
        }
    }
}

/// How a statement this dialect cannot parse is refused: a `ValidationException`
/// carrying the fixed sentence DynamoDB states a parse defect with, followed by the
/// parser's own phrase for the position the parse stopped at. The statement itself is
/// not echoed back, and a defect the parser reports no phrase for leaves the sentence's
/// tail empty — the fixed text, its colon and the space that separates the two are the
/// whole of what such a refusal states.
fn statement_parse_error(defect: ParseDefect) -> RequestError {
    RequestError::Validation(format!(
        "Statement wasn't well formed, can't be processed: {}",
        defect.phrase()
    ))
}

/// The operations the statement language names that this surface does not run, each
/// paired with the keywords that name it.
///
/// This surface runs "reads and singleton writes on data stored in DynamoDB, using
/// PartiQL" (the `ExecuteStatement` doc) — the four data-manipulation verbs — while the
/// language also spells SCHEMA operations, each as a verb and the kind of object it acts
/// on. Text that opens with such a pair names an operation rather than failing to read as
/// a statement, so it is refused as the operation this surface does not run
/// ([`unsupported_statement_operation`]) and not as a parse defect.
///
/// Each entry is the verb, the kind of object, and the name of the operation the pair
/// names — the two keywords written as one operation name, the way this service names its
/// own operations.
const NON_DML_STATEMENT_OPERATIONS: [(&str, &str, &str); 4] = [
    ("create", "table", "CreateTable"),
    ("create", "index", "CreateIndex"),
    ("drop", "table", "DropTable"),
    ("drop", "index", "DropIndex"),
];

/// The name of the language's TYPE TEST operation — `operand IS <type>` — as a refusal
/// about a statement that is one names it ([`StatementParser::query_operation`]).
const IS_TYPE_OPERATION: &str = "IsType";

/// How text naming an operation this surface does not run is refused: the fixed sentence,
/// over the name of the operation the text's leading keywords name
/// ([`NON_DML_STATEMENT_OPERATIONS`]).
///
/// A client can tell this from a statement that did not read as one at all
/// ([`statement_parse_error`]): the text states an operation of the language and what it
/// is told is that this surface does not run that operation, so retry and report logic
/// reading the message is not handed a parse defect for a statement that has none.
fn unsupported_statement_operation(operation: &str) -> RequestError {
    RequestError::Validation(format!("Unsupported operation: {operation}"))
}

/// How a call to a function this dialect does not define is refused: the name the
/// statement called, and where it spells it.
///
/// A function name is matched without regard to case — `SIZE(a)` calls `size` — so the
/// name a refusal states is the name the parser RESOLVED, in the one spelling this
/// language holds its function names in: folded to lower case. The position is still the
/// statement's own ([`Position`]), which is where the caller finds the text it wrote.
fn unrecognized_function(name: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "Unrecognized function: {} at {}",
        name.to_ascii_lowercase(),
        at.stated()
    ))
}

/// How an operand that is not a document path is refused, naming the operator or
/// function that takes one — the functions that read an attribute of the item
/// (`attribute_exists`, `size`, …) read a PATH, not a value.
fn requires_document_path(operator_or_function: &str) -> RequestError {
    RequestError::Validation(document_path_required_clause(operator_or_function))
}

/// How a call carrying the wrong number of operands is refused, naming what was
/// called and how many operands the call carried.
fn incorrect_operand_count(operator_or_function: &str, operands: usize) -> RequestError {
    RequestError::Validation(operand_count_clause(operator_or_function, operands))
}

/// How a call to one of the UPDATE dialect's two-argument functions — `set_add`,
/// `set_delete` and `list_append`, each of which takes the attribute it changes and the
/// value to change it by — is refused when the statement gives it any other number of
/// arguments.
///
/// The sentence states the ARITY the function has rather than the count the call carried,
/// so one sentence answers for a call with too few arguments and one with too many, and it
/// names the function the way this family of statement sentences names it: the word the
/// dialect spells, in upper case. What it adds is WHERE the statement spells the call —
/// the token the call opens with, with that token's own width ([`Position`]) — so a client
/// can point at the offending text instead of searching the statement for the name.
///
/// The predicate functions (`attribute_exists`, `begins_with`, `size`, …) are refused by
/// the clause that names the count instead ([`incorrect_operand_count`]): that clause is
/// the one every surface of this service states about an expression's calls, and it is
/// what the recorded refusals for those functions carry.
fn exactly_two_arguments(function: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "{} must have exactly two arguments at {}",
        function.to_ascii_uppercase(),
        at.stated()
    ))
}

/// How an `INSERT` whose `INTO` clause carries an index qualifier is refused: the
/// positioned sentence about the clause that names the target.
///
/// An index projects a table's items and is written through no statement ("attributes
/// that are copied (projected) from the table into the global secondary index",
/// `GlobalSecondaryIndex$Projection`), so the clause naming WHERE an inserted item goes
/// names one table and nothing else. An `INSERT` states no condition on a stored item and
/// reads none: its clause only names the destination, which is why this is a refusal of
/// that CLAUSE, positioned in the text. The verbs that address an existing item through
/// the path they name — an `UPDATE`'s target and a `DELETE`'s `FROM` — ask for the write
/// through the index instead, and state that ([`unsupported_on_an_index`]). The position
/// reported is
/// where the statement OPENS that source path — the token the path begins with, with
/// that token's own width ([`Position`]) — so every part of the message is a fact of the
/// request.
fn single_table_in_data_manipulation(at: Position) -> RequestError {
    RequestError::Validation(format!(
        "FROM clause may only contain a single table name in data manipulation statements at {}",
        at.stated()
    ))
}

/// How an update whose set function is given a FIRST ARGUMENT other than the attribute the
/// clause assigns is refused: the fixed sentence naming the function — in upper case, the way
/// this family of statement sentences names one — and WHERE the statement spells the call (the
/// token the call opens with, with that token's own width, [`Position`]).
///
/// `set_add` and `set_delete` are the statement forms of the ADD and DELETE update actions, so
/// the attribute they change is the one the clause assigns: a call naming another attribute
/// states a change of something the clause does not write.
fn first_argument_must_equal_assignment(function: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "The first argument to {} must equal the assignment value at {}",
        function.to_ascii_uppercase(),
        at.stated()
    ))
}

/// How an update whose set function is given a SECOND ARGUMENT that is no SET is refused: the
/// fixed sentence naming the function — in upper case, as the sentence above names it — and
/// WHERE the call names the attribute those members would change (the token its FIRST argument
/// opens with, with that token's own width, [`Position`]).
///
/// `set_add` and `set_delete` change a SET attribute by the members the second argument lists,
/// so a value of any other type states a change the action cannot make.
fn second_argument_must_be_a_set(function: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "The second argument to {} must be a value with type SET at {}",
        function.to_ascii_uppercase(),
        at.stated()
    ))
}

/// How a write that ADDRESSES an item through a qualified path is refused: the fixed
/// sentence DynamoDB states for an operation asked of an index, which is the same one the
/// classic surface states for one.
///
/// An `UPDATE` and a `DELETE` name the stored item they change through the path their
/// statement states — the one they read the item at and write it back to — so a qualifier
/// there asks for that write through an index, and an index holds a projection of a
/// table's items rather than items of its own. An `INSERT` names only WHERE a new item
/// goes, so its clause is refused as the clause it is
/// ([`single_table_in_data_manipulation`]) instead.
fn unsupported_on_an_index() -> RequestError {
    RequestError::Validation("This operation is not supported on an index".to_string())
}

/// How a component of a source path that is spelled as the EMPTY name is refused.
///
/// A `"quoted"` component names a table or an index, and the empty name names neither,
/// so the path is refused as the malformed path it is rather than resolved and reported
/// as a missing index.
fn empty_path_component() -> RequestError {
    RequestError::Validation("Path component cannot be an empty string".to_string())
}

/// How a call standing where only a document PATH may stand — a `SELECT`'s projection
/// list — is refused: the component the parser stopped at, and where the statement
/// spells it.
///
/// A projection names paths into the item, so the parse of a projection item is the
/// parse of a path: a `(` is no step of one, and the refusal is about that COMPONENT
/// rather than about the function it would have called, which is why it carries the
/// position and not the name.
fn unexpected_path_component(at: Position) -> RequestError {
    RequestError::Validation(format!("Unexpected path component at {}", at.stated()))
}

/// How a `DELETE` whose `RETURNING` clause asks for anything but the item it removed is
/// refused, echoing the clause the statement wrote.
///
/// A `DELETE` leaves no item to report, so the only projection it can return is the WHOLE
/// item it replaced: a clause asking for the item as it stands after the write has nothing
/// to project, and one asking for the attributes the write MODIFIED names a projection of
/// an update rather than of a removal. The sentence names the clause the caller spelled
/// and the one clause that is allowed instead.
fn invalid_returning_clause(clause: &str) -> RequestError {
    RequestError::Validation(format!(
        "Invalid returning clause: RETURNING {clause}. Only RETURNING ALL OLD * is allowed in \
         DELETE statements."
    ))
}

/// The set quantifier a `SELECT` list may open with in the language that this surface
/// does not run, as the language spells it.
///
/// `SELECT DISTINCT …` reports the distinct projections of the entries read, which is
/// computed over the whole result rather than read from the store — this surface serves
/// "reads and singleton writes on data stored in DynamoDB" (the `ExecuteStatement` doc) —
/// so the quantifier is a token of the language standing where this dialect reads the
/// paths a projection names, and the refusal names that token
/// ([`unsupported_token_in_expression`]).
const DISTINCT_QUANTIFIER: &str = "DISTINCT";

/// How a token of the language standing where this dialect reads an EXPRESSION is
/// refused: the token, in the LANGUAGE's own spelling of it rather than the statement's,
/// the way a refusal about a clause this surface does not serve names the clause
/// ([`unsupported_clause_named`]).
fn unsupported_token_in_expression(token: &str) -> RequestError {
    RequestError::Validation(format!("Unsupported token in expression: {token}"))
}

/// How a statement whose source is no table NAME is refused: the fixed sentence
/// DynamoDB states about the source a clause reads from.
///
/// The language's `FROM` clause reads from an EXPRESSION, and this surface reads from
/// "data stored in DynamoDB" (the `ExecuteStatement` doc) — one table, and for a read one
/// index of it — so a source that is an expression rather than a name reads from nothing
/// this store holds. The sentence is fixed and echoes no part of the statement.
fn unexpected_from_source() -> RequestError {
    RequestError::Validation("Unexpected from source".to_string())
}

/// How a statement that binds an ALIAS to the table it names is refused.
///
/// PartiQL's grammar lets a source bind a name — `FROM table AS t`, or the same binding
/// with the keyword left out, `FROM table t` — and DynamoDB's statement surface serves
/// no such binding: every path of a statement names an attribute of the item, so a name
/// standing for the table is something no clause can read. The sentence is fixed and
/// names neither the alias nor the table.
fn aliasing_unsupported() -> RequestError {
    RequestError::Validation("Aliasing is not supported".to_string())
}

/// How an `INSERT` whose `VALUE` is a COLLECTION rather than one tuple is refused: the fixed
/// sentence naming the format an item is expressed in, and WHERE the statement spells the
/// collection it states instead — the token that collection opens with, with that token's own
/// width ([`Position`]).
///
/// An item is a tuple of attribute names and values ("INSERT INTO … VALUE {…}"), so a bag or a
/// list standing there states a collection of values and no item at all. The sentence names
/// neither the form the statement used nor the table it addresses: the only variable part is
/// the position.
fn unsupported_item_expression_format(at: Position) -> RequestError {
    RequestError::Validation(format!(
        "Unsupported format in item expression. Please use struct format {{...}} to express \
         item values for insert statement. at {}",
        at.stated()
    ))
}

/// Whether the clause a write names its target in BINDS a name to it.
///
/// The `FROM`-shaped clauses of the language give a source a binding position — `AS name`, or
/// the same name with the keyword left out — and a statement that states one parses whole and
/// is then refused for the binding this surface does not serve ([`aliasing_unsupported`]). The
/// clause an `INSERT` names its destination in gives one no position at all: it names where
/// the item goes and nothing else, so a name standing after it is a token after the one
/// expression that clause states, and the statement is refused as that
/// ([`ParseDefect::TrailingToken`]).
///
/// Nothing about the language distinguishes the two clauses, so the VERB that reads the target
/// is what states which it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetBinding {
    /// The clause binds a name there.
    Bound,
    /// The clause binds none.
    None,
}

/// How a source path naming more than a table and an index of it is refused: the two
/// components a `FROM` path may hold are the table and the index of it a read is served
/// through.
const FROM_PATH_ARITY_MESSAGE: &str = "A path may contain at most 2 components in the FROM clause";

/// How a request whose `Parameters` list and whose statement's `?` markers do not
/// correspond is refused: "The parameters for the PartiQL statement, if any"
/// (`ExecuteStatement$Parameters`) fill the markers in order, so one list and one
/// statement that do not go together is a defect of the REQUEST rather than of either
/// part.
pub const PARAMETER_COUNT_MESSAGE: &str =
    "Number of parameters in request and statement don't match.";

/// How a statement that addresses ONE item, and whose `WHERE` clause does not pin every
/// key attribute by equality, is refused.
///
/// "ExecuteStatement allows you to perform reads and SINGLETON writes" (the operation's
/// doc): an `UPDATE` or a `DELETE` names one item, so a clause that leaves a key
/// attribute free names no one item.
pub const MANDATORY_KEY_EQUALITY_MESSAGE: &str =
    "Where clause does not contain a mandatory equality on all key attributes";

/// How a token the grammar has no place for is refused: a token that is one of the
/// dialect's OPERATORS is reported as the operator it is, a bare word that spells one of
/// its other keywords as the KEYWORD it is, and anything else as the term it is.
///
/// The three phrases are the parser's own for those positions, and which one a statement
/// earns is a fact of its text: `WHERE pk = LIKE` writes an operator where an operand
/// belongs, `WHERE ORDER BY pk` writes a clause keyword where a predicate belongs, and
/// `{status: 1}` writes a plain name where a tuple takes a quoted one.
fn unexpected_token(token: Option<&Token>) -> RequestError {
    match token {
        Some(Token::Word(word)) if is_statement_keyword(word) => unexpected_word(word),
        Some(token) if is_operator_token(token) => {
            statement_parse_error(ParseDefect::UnexpectedOperator)
        }
        _ => statement_parse_error(ParseDefect::UnexpectedTerm),
    }
}

/// Which of the two phrases a bare WORD the grammar has no place for earns: an operator
/// of the dialect is reported as one, and every other reserved word as the keyword it is.
///
/// Stated once for every position that reads a word where the grammar admits none — an
/// operand, a name a clause needs ([`StatementParser::identifier`]) — so the two phrases
/// cannot drift between them.
fn unexpected_word(word: &str) -> RequestError {
    if STATEMENT_OPERATOR_WORDS
        .iter()
        .any(|operator| word.eq_ignore_ascii_case(operator))
    {
        return statement_parse_error(ParseDefect::UnexpectedOperator);
    }
    statement_parse_error(ParseDefect::UnexpectedKeyword)
}

/// Whether one token is an OPERATOR of the dialect: the symbols it spells arithmetic and
/// comparison with, and the words it spells its logical, membership, type-test, pattern and
/// set operators with ([`STATEMENT_OPERATOR_WORDS`]).
///
/// An operator is a token of its own in this language whichever way it is spelled, so a
/// word that spells one is not the ordinary keyword a clause word is: that is what tells
/// `LIKE` standing where an operand belongs from `ORDER` standing where a predicate does.
fn is_operator_token(token: &Token) -> bool {
    match token {
        Token::Compare(_) | Token::Plus | Token::Minus | Token::Star | Token::Slash => true,
        Token::Word(word) => STATEMENT_OPERATOR_WORDS
            .iter()
            .any(|operator| word.eq_ignore_ascii_case(operator)),
        _ => false,
    }
}

/// The operators this language spells as WORDS: the two logical connectives and the
/// negation, the membership test, the type test, the pattern match, the range test and the
/// three set operators.
///
/// Each of them is an operator of the expression grammar rather than a clause word, which
/// is why a statement that writes one where the grammar admits no token is told it wrote an
/// OPERATOR there. They are reserved words as well ([`STATEMENT_KEYWORDS`]), so a name that
/// collides with one is still spelled `"quoted"`.
const STATEMENT_OPERATOR_WORDS: [&str; 10] = [
    "and", "between", "except", "in", "intersect", "is", "like", "not", "or", "union",
];

/// How a statement that parses but asks for something this dialect does not serve is
/// refused, naming the rule it broke.
///
/// What is left here is this surface's OWN bounds (the token count and the nesting
/// depth the parser is held to) and the shapes of the dialect it does not spell: each
/// AWS refusal class carries AWS's own sentence above instead.
fn statement_refused(detail: &str) -> RequestError {
    RequestError::Validation(format!("Invalid Statement: {detail}"))
}

/// AWS's fixed sentence for a `<<>>` the statement spells with no member in it: a bag denotes a
/// DynamoDB SET, and a set holds at least one member, so an empty one denotes no value at all.
/// Fixed text with no variable part — it names neither the clause the bag stood in nor where
/// the statement spells it.
const EMPTY_BAG_MESSAGE: &str = "Empty bags are not supported";

/// How a step into a list that addresses no member of one is refused: the index the
/// statement spelled, and where it spells it.
///
/// A `[index]` step addresses one member of a stored list, and a list is addressed from 0
/// upwards — so an index below that, or one past what a position can be, addresses no
/// member of any list the store could hold. The refusal echoes the index as the statement
/// WROTE it (its sign included) and positions it at the token the index opens with
/// ([`Position`]), so every part of the sentence is a fact of the request's own text.
fn list_index_out_of_range(index: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "List index is not within the allowable range; index: [{index}] at {}",
        at.stated()
    ))
}

/// How an arithmetic operator a `SET` clause cannot apply is refused, naming the operator
/// the statement spelled.
///
/// A `SET` clause assigns one operand, or two joined by `+` or `-` — the two operators the
/// update grammar applies to a stored number ([`SetExpression`]) — so a statement joining
/// its operands with any other arithmetic operator asks for an operation no update action
/// performs, and is told WHICH operator that was.
fn unsupported_update_operator(operator: &str) -> RequestError {
    RequestError::Validation(format!(
        "Unsupported operator in Update Expression. Operator: {operator}"
    ))
}

/// How a bag whose members are not all of one type DynamoDB stores a set of is refused.
///
/// A `<<…>>` bag denotes a DynamoDB set, and a set's members are all of one scalar type
/// ("String Set ... Number Set ... Binary Set", the `AttributeValue` doc), so a bag mixing
/// them denotes no stored value at all. The sentence is fixed and names neither the
/// attribute nor the members.
pub const UNSUPPORTED_BAG_MEMBERS_MESSAGE: &str =
    "Unsupported data type in Bag. DynamoDB only supports either numbers or strings in bags";

/// How an `INSERT` that states a `RETURNING` clause is refused.
///
/// The clause projects the item a write left or replaced, and an `INSERT` adds an item that
/// was not there: there is no image of it to project, so the clause asks for something the
/// verb cannot report. The sentence is fixed and names the verb.
pub const RETURNING_NOT_SUPPORTED_IN_INSERT_MESSAGE: &str = "RETURNING is not supported in INSERT";

/// How a statement addressed at a source whose key is spelled over SEVERAL attributes is
/// refused.
///
/// "Each global secondary index supports up to 4 partition keys and up to 4 sort keys"
/// (`CreateTable$GlobalSecondaryIndexes`), so a source a statement names can be keyed by
/// more than one `HASH` or more than one `RANGE` attribute — and a statement addresses
/// items by the equalities its `WHERE` clause pins on ONE partition key and ONE sort key,
/// which such a source has none of. The sentence is fixed and names neither the table nor
/// the index.
pub const MULTI_ATTRIBUTE_KEY_MESSAGE: &str = "PartiQL statements cannot be executed on tables \
                                               with multi-attribute HASH keys or \
                                               multi-attribute RANGE keys.";

/// Refuse a statement whose SOURCE — the table, or the index of it the statement names —
/// is keyed by more than one `HASH` or more than one `RANGE` attribute
/// ([`MULTI_ATTRIBUTE_KEY_MESSAGE`]).
///
/// This is decided from the SCHEMA alone, before any clause of the statement is judged, so
/// it is what a statement addressed at such a source is told rather than the rule about
/// the clause it happens to state.
pub fn check_single_attribute_source_key(
    table: &Table,
    index: Option<&str>,
) -> Result<(), RequestError> {
    let schemas = ::std::iter::once(table.key_schema.as_slice()).chain(
        index
            .and_then(|index| index_shape(table, index))
            .map(|(key_schema, _)| key_schema),
    );
    for key_schema in schemas {
        for key_type in ["HASH", "RANGE"] {
            if key_schema
                .iter()
                .filter(|element| element.key_type == key_type)
                .count()
                > 1
            {
                return Err(RequestError::Validation(
                    MULTI_ATTRIBUTE_KEY_MESSAGE.to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// The clauses the query language states that this surface does not serve, as the keyword
/// each is spelled with.
///
/// This surface serves "reads and singleton writes on data stored in DynamoDB, using
/// PartiQL" (the `ExecuteStatement` doc), and the language's query form states clauses
/// besides the ones a read of a table is made of: each of these follows a statement that is
/// otherwise complete and asks for something no read or write here performs. A statement
/// carrying one names a CLAUSE of the language rather than failing to parse, so it is
/// refused as the clause it is ([`unsupported_clause`]) — the way text whose leading
/// keywords name an operation is refused as that operation
/// ([`NON_DML_STATEMENT_OPERATIONS`]) — and the keyword a refusal states is the language's
/// own spelling of it, not the statement's.
const UNSUPPORTED_CLAUSES: [&str; 2] = ["LIMIT", "OFFSET"];

/// The same, for the clauses of the language this surface does not serve that are spelled
/// with TWO keywords, each stated as the pair the language spells it with.
///
/// A clause of this kind groups or orders the WHOLE result rather than carrying one
/// expression of its own, so the refusal about it names the clause and nothing else
/// ([`unsupported_clause_named`]), where a clause made of one keyword and the expression
/// after it is refused at that expression's position ([`unsupported_clause`]).
const UNSUPPORTED_CLAUSE_PAIRS: [(&str, &str); 1] = [("GROUP", "BY")];

/// How a clause this surface does not serve that carries no expression of its own is
/// refused: the clause, as the LANGUAGE spells it, and nothing of the statement's own
/// text.
fn unsupported_clause_named(clause: &str) -> RequestError {
    RequestError::Validation(format!("Unsupported clause: {clause}"))
}

/// How a clause this surface does not serve is refused: the clause keyword, and where the
/// statement spells the expression that clause carries.
///
/// The position is the expression's, which is what the clause is MADE of — a count, an
/// offset — reported as every positioned sentence of this surface reports a token
/// ([`Position`]): its line, its column and its own width.
fn unsupported_clause(clause: &str, at: Position) -> RequestError {
    RequestError::Validation(format!("Unsupported clause: {clause} at {}", at.stated()))
}

/// The key a refusal about the statement's OWN top-level value names: the document a
/// statement carries is the root of what it writes, so a value standing directly in it
/// stands under this key ([`unsupported_value_data_type`]).
const ROOT_VALUE_KEY: &str = "root";

/// Where a value a statement spells stands in what the statement writes.
///
/// The two refusals about such a value name that place differently, so both readings are
/// carried here: the DOCUMENT holding the value for a token standing where a value belongs
/// ([`unsupported_value_data_type`]), and the value's own PATH for a number outside the
/// stored domain ([`statement_number`]).
#[derive(Debug, Clone)]
struct ValuePosition<'p> {
    /// The key of the document holding the value: [`ROOT_VALUE_KEY`] for the statement's
    /// own document, and the name a nested document is held under.
    document: &'p str,
    /// Where the value sits INSIDE the value of the attribute it belongs to, from that
    /// value's own root — `None` for the statement's own document, whose members each begin
    /// an attribute's value of their own, rooted there.
    inside: Option<String>,
}

impl<'p> ValuePosition<'p> {
    /// The statement's own document: what it writes, and the root of nothing itself.
    const ROOT: Self = Self {
        document: ROOT_VALUE_KEY,
        inside: None,
    };

    /// Where the value one member of this document, named `name`, stands: at the root of
    /// that attribute's own value where this is the statement's document and one step deeper
    /// inside it otherwise, standing in this document unless it is one of its own (`nested`).
    fn member<'n>(&self, name: &'n str, nested: bool) -> ValuePosition<'n>
    where
        'p: 'n,
    {
        ValuePosition {
            document: if nested { name } else { self.document },
            inside: Some(match &self.inside {
                Some(inside) => format!("{inside}.{name}"),
                None => ROOT_VALUE_KEY.to_string(),
            }),
        }
    }

    /// Where the member at `index` of a collection standing HERE stands: at that position
    /// inside the same value, which is how the path states a member of a list or a bag.
    fn element(&self, index: usize) -> ValuePosition<'p> {
        ValuePosition {
            document: self.document,
            inside: Some(format!("{}[{index}]", self.path())),
        }
    }

    /// The PATH a refusal about the value states.
    fn path(&self) -> &str {
        self.inside.as_deref().unwrap_or(ROOT_VALUE_KEY)
    }
}

/// How a statement spelling an unquoted word where only a VALUE may stand is refused: the
/// token the statement wrote, the key of the document that holds it, and where the
/// statement spells that token.
///
/// A value position takes a literal, a collection of literals or a `?` marker — a string
/// is spelled `'in single quotes'` — so an unquoted word there denotes no value an item can
/// hold, and the statement is told WHICH token it wrote and which document holds it:
/// [`ROOT_VALUE_KEY`] for the statement's own value, and the attribute a nested document is
/// held under once the parse steps inside one.
fn unsupported_value_data_type(token: &str, key: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "Unsupported data type: {token} under key {key} at {}",
        at.stated()
    ))
}

/// How a statement that spells an ION LITERAL is refused: the Ion TYPE the literal
/// denotes, the key of the document that holds it, and where the statement spells it.
///
/// PartiQL embeds Ion with `` `backticks` ``, and this surface stores DynamoDB attribute
/// values rather than Ion values — "Each attribute value is described as a name-value pair.
/// The name is the data type" over the `AttributeValue` union — so a literal of Ion's own
/// type system denotes no value an item can hold. The sentence is stated like every other
/// refusal about a value this surface cannot store ([`unsupported_value_data_type`]): the
/// type, the document holding it, and the position, so a client is told what it wrote and
/// where.
fn ion_literal_unsupported(ion_type: &str, key: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "Ion Literals are not supported: {ion_type} under key {key} at {}",
        at.stated()
    ))
}

/// The Ion TYPE one `` `literal` `` denotes, as Amazon's own implementation of the format
/// reads it ([`ion_rs`], already this crate's reader and writer for Ion), named the way Ion
/// names its types.
///
/// The literal's text is Ion rather than PartiQL, so nothing here reads it: the element is
/// parsed by that library and the type reported is the one it answers
/// (`IonType`), upper-cased. `None` is text the library cannot read as ONE Ion value at all
/// — text that denotes no Ion value states no type for a refusal to name.
fn ion_literal_type(text: &str) -> Option<String> {
    let element = ::ion_rs::Element::read_one(text.as_bytes()).ok()?;
    Some(element.ion_type().to_string().to_ascii_uppercase())
}

/// How a statement that compares `MISSING` with an operator is refused.
///
/// `MISSING` is an attribute the item does not CARRY rather than a value one can hold, so
/// the only operator that reads it is the type test (`attr IS MISSING`): an equality or an
/// ordering against it compares a value with the absence of one, which no operator decides.
/// The sentence is fixed and names neither the attribute nor the operator, and it is stated
/// where an OPERAND of a comparison is read ([`StatementParser::operand`]) — the keyword
/// standing where a stored value belongs is the keyword it is, like every other.
const MISSING_COMPARISON_MESSAGE: &str = "MISSING must be compared using IS operator";

/// How a statement that reads as a COMPLETE statement and is then followed by more
/// tokens is refused.
///
/// A statement is one expression, so anything after the one the parser read is not part
/// of it and nothing in the dialect can be — which is a different fact from a statement
/// that never parsed, and AWS states it with its own fixed sentence
/// ([`ParseDefect::TrailingToken`]).
fn unexpected_token_after_statement() -> RequestError {
    statement_parse_error(ParseDefect::TrailingToken)
}

/// The type codes `attribute_type` may name, in the order the STATEMENT surface's own
/// refusal lists them.
///
/// The same closed set the expression surface holds the function to
/// ([`crate::state::ATTRIBUTE_TYPE_NAMES`] — the members of the `AttributeValue` union),
/// listed in the order AWS states it in for a statement, which is not the order its
/// expression refusals use.
const STATEMENT_ATTRIBUTE_TYPE_NAMES: [&str; 10] =
    ["N", "BS", "L", "B", "NULL", "M", "S", "SS", "NS", "BOOL"];

/// The data types the language's `IS` operator tests for, in the order DynamoDB lists
/// them in its refusal of one it does not support — each with the keywords that spell it
/// and the `AttributeValue` members it names.
///
/// `path IS <typeName>` asks whether the stored attribute is of the type the statement
/// names. The language spells many more types than these ([`STATEMENT_TYPE_NODE_NAMES`]
/// holds every one), and the operator takes only the ones a DynamoDB value can have: the
/// two spellings of a boolean, a blob, a string, a number, the two spellings of a map, a
/// list, and the two forms a value can be ABSENT in — `MISSING`, which is an attribute the
/// item does not carry, and `NULL`, which is one carrying the null type. Those two are
/// read as the clauses they are before this table is consulted
/// ([`StatementParser::primary`]), which is why they name no attribute type here.
///
/// A keyword is matched without regard to case, the way every keyword of this dialect is.
const IS_OPERATOR_TYPES: [(&str, &[&str], &[&str]); 9] = [
    ("MISSING", &["missing"], &[]),
    ("NULL", &["null"], &[]),
    ("BOOLEAN", &["bool", "boolean"], &["BOOL"]),
    ("BLOB", &["blob"], &["B"]),
    ("STRING", &["string"], &["S"]),
    ("NUMERIC", &["numeric"], &["N"]),
    ("STRUCT", &["struct"], &["M"]),
    ("TUPLE", &["tuple"], &["M"]),
    ("LIST", &["list"], &["L"]),
];

/// Every TYPE the statement language spells, as the name a refusal about it states — the
/// language's own name for that type, which is not the keyword the statement spells it
/// with: the three integer widths share four spellings between them, and two types are
/// spelled in two words.
///
/// What this is for: the `IS` operator takes nine of these ([`IS_OPERATOR_TYPES`]) and a
/// statement naming any of the rest is told WHICH type it named and which the operator
/// takes ([`unsupported_is_type`]) — so the name has to be the language's, not the
/// statement's spelling.
const STATEMENT_TYPE_NODE_NAMES: [(&str, &str); 35] = [
    ("any", "AnyType"),
    ("bag", "BagType"),
    ("bigint", "Integer8Type"),
    ("blob", "BlobType"),
    ("bool", "BooleanType"),
    ("boolean", "BooleanType"),
    ("char", "CharacterType"),
    ("character", "CharacterType"),
    ("clob", "ClobType"),
    ("date", "DateType"),
    ("decimal", "DecimalType"),
    ("double", "DoublePrecisionType"),
    ("float", "FloatType"),
    ("int", "IntegerType"),
    ("int2", "SmallintType"),
    ("int4", "Integer4Type"),
    ("int8", "Integer8Type"),
    ("integer", "IntegerType"),
    ("integer2", "SmallintType"),
    ("integer4", "Integer4Type"),
    ("integer8", "Integer8Type"),
    ("list", "ListType"),
    ("missing", "MissingType"),
    ("null", "NullType"),
    ("numeric", "NumericType"),
    ("real", "RealType"),
    ("sexp", "SexpType"),
    ("smallint", "SmallintType"),
    ("string", "StringType"),
    ("struct", "StructType"),
    ("symbol", "SymbolType"),
    ("time", "TimeType"),
    ("timestamp", "TimestampType"),
    ("tuple", "TupleType"),
    ("varchar", "CharacterVaryingType"),
];

/// The types the language spells in TWO keywords, as the first keyword, the second one
/// that completes it, and the language's name for the type the pair names — which is NOT
/// the name the first keyword alone names (`CHARACTER` is one type and `CHARACTER
/// VARYING` another).
const TWO_WORD_TYPE_NAMES: [(&str, &str, &str); 3] = [
    ("double", "precision", "DoublePrecisionType"),
    ("character", "varying", "CharacterVaryingType"),
    ("char", "varying", "CharacterVaryingType"),
];

/// The attribute types `IS <typeName>` names, for a type the operator SUPPORTS, and
/// `None` for every other word — a type of the language the operator does not take, or a
/// word that names no type at all.
fn is_operator_codes(word: &str) -> Option<&'static [&'static str]> {
    IS_OPERATOR_TYPES
        .iter()
        .find(|(_, keywords, _)| {
            keywords
                .iter()
                .any(|keyword| word.eq_ignore_ascii_case(keyword))
        })
        .map(|(_, _, codes)| *codes)
}

/// The language's name for the type `word` spells, and `None` for a word that spells no
/// type of it.
fn statement_type_node_name(word: &str) -> Option<&'static str> {
    STATEMENT_TYPE_NODE_NAMES
        .iter()
        .find(|(keyword, _)| word.eq_ignore_ascii_case(keyword))
        .map(|(_, name)| *name)
}

/// How an `IS` test naming a type the operator does not take is refused: the type the
/// statement named, every type the operator takes, and where the statement spells the
/// test.
///
/// The position is where the test OPENS — the token its left operand begins with, with
/// that token's own width ([`Position`]) — which is how every positioned sentence of this
/// surface reports a construct spelled over several tokens.
fn unsupported_is_type(named: &str, at: Position) -> RequestError {
    let supported: Vec<&str> = IS_OPERATOR_TYPES.iter().map(|(name, _, _)| *name).collect();
    RequestError::Validation(format!(
        "Unsupported data type for IS operator: {named}. Supported data types are [{}] at {}",
        supported.join(", "),
        at.stated()
    ))
}

/// `attribute_type`'s second operand names a TYPE, so a statement that spells a literal
/// which is not one of the type codes is refused as it is read.
///
/// The statement surface states the clause on its own, the way it states every other
/// refusal about a statement, and over its own ordering of the code set.
fn check_statement_type_name(operand: &PredicateOperand) -> Result<(), RequestError> {
    let PredicateOperand::Value(value) = operand else {
        return Ok(());
    };
    if let AttributeValue::S(name) = value {
        if STATEMENT_ATTRIBUTE_TYPE_NAMES.contains(&name.as_str()) {
            return Ok(());
        }
        return Err(RequestError::Validation(format!(
            "Invalid attribute type name found; type: {name}, valid types: {{{}}}",
            STATEMENT_ATTRIBUTE_TYPE_NAMES.join(",")
        )));
    }
    Err(RequestError::Validation(format!(
        "Incorrect operand type for operator or function; operator or function: attribute_type, \
         operand type: {}",
        attribute_value_type(value)
    )))
}

/// `begins_with` relates one TEXT to another, so a statement whose prefix operand is of a
/// type that has no prefix is refused as the statement is read.
///
/// The same domain the expression language holds that function's operands to — only `S`
/// and `B` have a prefix to compare — over the same two operand forms whose type the
/// STATEMENT settles: a value it carries (a literal it spells or a `?` parameter it
/// binds), and `size (path)`, which reports a number whatever the location it measures
/// holds. The clause is stated the way this surface states every other operand-domain
/// refusal ([`check_scalar_operands`]), naming the function and the type of the offending
/// operand. An operand that reads an attribute is left to the evaluation, which is the
/// only place its type is known.
fn check_statement_begins_with_operand(operand: &PredicateOperand) -> Result<(), RequestError> {
    let datatype = match operand {
        PredicateOperand::Value(value) => attribute_value_type(value),
        // "size (path)" reports a number, so its type is settled by the statement itself.
        PredicateOperand::Size(_) => "N",
        PredicateOperand::Path(_) => return Ok(()),
    };
    if matches!(datatype, "S" | "B") {
        return Ok(());
    }
    Err(RequestError::Validation(format!(
        "Incorrect operand type for operator or function; operator or function: begins_with, \
         operand type: {datatype}"
    )))
}

/// The relational operators compare ONE value with another, so each operand is a scalar.
///
/// "<, <=, >, >=" and `BETWEEN` order their operands, and only the scalar types `S`,
/// `N` and `B` have an order — a list, a map, a set, a boolean or the null type has no
/// place on either side of one. The operand is a literal the statement already spells,
/// so the statement is refused as it is read, naming the operator and the type of the
/// offending operand. Equality is not included: two values of any type can be equal.
fn check_relational_operands(
    operator: CompareOp,
    left: &PredicateOperand,
    right: &PredicateOperand,
) -> Result<(), RequestError> {
    let operator = match operator {
        CompareOp::Equal | CompareOp::NotEqual => return Ok(()),
        CompareOp::Less => "<",
        CompareOp::LessOrEqual => "<=",
        CompareOp::Greater => ">",
        CompareOp::GreaterOrEqual => ">=",
    };
    check_scalar_operands(operator, [left, right])
}

/// Hold every literal operand of an ordering comparison to the scalar types, naming the
/// operator the way the statement spells it.
fn check_scalar_operands<'o>(
    operator: &str,
    operands: impl IntoIterator<Item = &'o PredicateOperand>,
) -> Result<(), RequestError> {
    for operand in operands {
        let PredicateOperand::Value(value) = operand else {
            continue;
        };
        if !matches!(
            value,
            AttributeValue::S(_) | AttributeValue::N(_) | AttributeValue::B(_)
        ) {
            return Err(RequestError::Validation(format!(
                "Incorrect operand type for operator or function; operator or function: \
                 {operator}, operand type: {}",
                attribute_value_type(value)
            )));
        }
    }
    Ok(())
}

/// How a statement that spells NEGATIVE ZERO as a decimal is refused: the key of the
/// document that holds the literal, and where the statement spells it.
///
/// A key attribute holds the number a literal DENOTES, and negative zero denotes the same
/// number zero does — `-0.0` and `0.0` are one value, so an item written under the one is
/// addressed by the other — while the text carries a sign the value does not. The surface
/// refuses the literal rather than storing a key no equivalent lookup can reach, and states it
/// like every other refusal about a value it cannot take ([`unsupported_value_data_type`]):
/// the document holding it and the position, so a client is told what it wrote and where.
///
/// An INTEGER literal spells no such value: `-0` denotes zero with nothing left over, which is
/// why the rule is the DECIMAL's ([`is_negative_zero_decimal`]).
fn negative_zero_decimal_unsupported(key: &str, at: Position) -> RequestError {
    RequestError::Validation(format!(
        "Negative zero decimal is not supported under key {key} at {}",
        at.stated()
    ))
}

/// Whether `lexeme`, spelled behind a minus sign, denotes NEGATIVE ZERO as a decimal: a
/// literal whose text makes it a decimal — a fraction, the `.` being what spells one — and
/// whose digits are all zero.
///
/// The mantissa alone decides the value: an exponent scales zero to zero, so `0.0e9` is the
/// same zero `0.0` is. A literal spelled with NO point is no decimal however many zeroes and
/// whatever exponent it carries — `-0` is an integer and `-0e0` is a float — so neither
/// spells the decimal this rule is about.
fn is_negative_zero_decimal(lexeme: &str) -> bool {
    let mantissa = lexeme
        .split_once(['e', 'E'])
        .map_or(lexeme, |(mantissa, _)| mantissa);
    mantissa.contains('.')
        && mantissa
            .chars()
            .all(|character| character == '0' || character == '.')
}

/// One number a statement carries, canonicalized, or the refusal its text earns.
///
/// The clause is the one every write path states for that numeric rule
/// ([`number_rejection`]), stated on its OWN rather than inside the
/// `<N> validation error(s) detected: ` envelope ([`unenveloped`]): the envelope reports
/// a constraint on an input MEMBER the request sent, and a literal inside the statement
/// text is not one — the statement is the member, and what it says is this parser's to
/// report.
///
/// `path` is the PATH of the number inside the value of the attribute it belongs to, from
/// that value's own root ([`ValuePosition`]): a statement spells its numbers itself, so a
/// client is told WHERE the number it cannot store sits.
///
/// A literal whose EXPONENT this surface's own reader cannot state at all — one outside the
/// integer it reads one into ([`statement_number_fault`]) — is no number the SCANNER could
/// read, so such a statement is refused as the text this parser could not read
/// ([`ParseDefect::Lexeme`]) rather than as a value: a literal is part of the statement's text,
/// where a `Parameters` entry is a value the request handed over and is refused as the
/// parameter it is.
///
/// A magnitude outside the documented range is read and refused as the VALUE it is, with the
/// path of the number inside the item named after it — at both ends of that range: a literal
/// too small to store and one too large break the same documented rule about the magnitude a
/// stored number may have, so both are stated as that rule rather than as text the parse could
/// not read.
fn statement_number(lexeme: &str, path: &str) -> Result<String, RequestError> {
    if let Some(fault) = statement_number_fault(lexeme) {
        return match fault {
            // The reader's own shift left the magnitude below the documented range, which is
            // the value rule the literal breaks.
            NumberFault::Underflow => Err(under_key(
                unenveloped(number_rejection(lexeme, fault)),
                path,
            )),
            // An exponent this surface's reader cannot state at all is no number the SCANNER
            // could read, so the statement is refused as the text the parse stopped on.
            _ => Err(statement_parse_error(ParseDefect::Lexeme)),
        };
    }
    match NumberKey::try_parse(lexeme) {
        Ok(number) => Ok(number.canonical_text()),
        Err(fault) => Err(under_key(
            unenveloped(number_rejection(lexeme, fault)),
            path,
        )),
    }
}

/// One refusal about a value the statement SPELLS, with that value's path named after it.
fn under_key(refusal: RequestError, path: &str) -> RequestError {
    match refusal {
        RequestError::Validation(message) => {
            RequestError::Validation(format!("{message} under {path}"))
        }
        other => other,
    }
}

// ===========================================================================
// The lexer
// ===========================================================================

/// One lexical token of a PartiQL statement.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A bare word: a keyword (`SELECT`, `AND`, `NULL`, …), a function name, or a
    /// table or attribute name written plainly.
    Word(String),
    /// A `"double-quoted"` identifier — how a name outside the bare-word character
    /// set, or one that collides with a keyword, is spelled.
    Quoted(String),
    /// A `'single-quoted'` string literal, with `''` standing for one quote.
    Text(String),
    /// A `` `backtick-quoted` `` run, which is how Ion spells a literal of its own type
    /// system inside PartiQL text: the run's TEXT is kept so the refusal can name the Ion
    /// type it denotes ([`ion_literal_type`]).
    Ion(String),
    /// A numeric literal, exactly as the statement spelled it: the lexeme is kept so
    /// the stored `N` carries the number it denotes to the documented 38 significant
    /// digits rather than whatever a primitive could hold.
    Number(String),
    /// The `?` marker one `Parameters` entry fills, in order.
    Parameter,
    Star,
    Compare(CompareOp),
    Open,
    Close,
    OpenBracket,
    CloseBracket,
    OpenBrace,
    CloseBrace,
    /// `<<`, which opens a PartiQL bag — how a statement spells a DynamoDB set.
    OpenBag,
    CloseBag,
    Comma,
    Dot,
    Colon,
    /// `;`, which ends the one query a statement states.
    Semicolon,
    Minus,
    Plus,
    /// `/`, one of the two arithmetic operators a `SET` clause cannot apply
    /// ([`unsupported_update_operator`]): it is lexed so the refusal can NAME the
    /// operator the statement spelled rather than report a character the scanner could
    /// not read.
    Slash,
}

/// Which characters make up a bare word.
fn is_word_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// One statement's tokens and where the text spells each of them: the two vectors are
/// the same length, so a token's position is the entry at its own index.
#[derive(Debug, Default)]
struct Lexemes {
    tokens: Vec<Token>,
    positions: Vec<Position>,
}

/// Where the text carries on past the `/* … */` comment that opens at `at`.
///
/// A comment the text never closes is a run the scan STOPS inside, the way an unclosed
/// quoted run is: there is no token at the position the scan stopped at, so the refusal
/// names no phrase for it ([`ParseDefect::Unterminated`]).
fn block_comment_end(characters: &[char], at: usize) -> Result<usize, RequestError> {
    let mut index = at + 2;
    while index + 1 < characters.len() {
        if characters[index] == '*' && characters[index + 1] == '/' {
            return Ok(index + 2);
        }
        index += 1;
    }
    Err(statement_parse_error(ParseDefect::Unterminated))
}

/// Read one quoted run starting at `at`, where `delimiter` is the quote character: a
/// doubled delimiter stands for one of itself, which is how both PartiQL string
/// literals and quoted identifiers escape their quote.
fn quoted(
    characters: &[char],
    at: usize,
    delimiter: char,
) -> Result<(String, usize), RequestError> {
    let mut text = String::new();
    let mut index = at + 1;
    while index < characters.len() {
        let character = characters[index];
        if character == delimiter {
            if characters.get(index + 1) == Some(&delimiter) {
                text.push(delimiter);
                index += 2;
                continue;
            }
            return Ok((text, index + 1));
        }
        text.push(character);
        index += 1;
    }
    // The text stops inside the run: there is no token at the position the parse
    // stopped at, so the refusal names no phrase for it.
    Err(statement_parse_error(ParseDefect::Unterminated))
}

/// Read one `` `backtick-quoted` `` Ion literal starting at `at`, answering the text
/// between the delimiters and where the run ends.
///
/// The run carries Ion text rather than PartiQL text, so nothing inside it is read as a
/// token of this dialect; a run the statement never closes stops the scan inside it, which
/// is the defect every unclosed run earns ([`ParseDefect::Unterminated`]).
fn ion_literal(characters: &[char], at: usize) -> Result<(String, usize), RequestError> {
    let mut text = String::new();
    let mut index = at + 1;
    while index < characters.len() {
        if characters[index] == '`' {
            return Ok((text, index + 1));
        }
        text.push(characters[index]);
        index += 1;
    }
    Err(statement_parse_error(ParseDefect::Unterminated))
}

/// Read one numeric lexeme starting at `at`: digits, an optional fraction and an
/// optional exponent, where the digits before the point may be left out altogether
/// (`.5`). The TEXT is returned; what number it denotes — and whether the store can hold
/// it — is [`canonical_number_text`]'s business.
///
/// A literal the scanner cannot finish reading is no lexeme at all: an exponent marker
/// with no exponent after it (`1e`) stops the scan where it stands — a LEXICAL defect,
/// which carries no phrase ([`ParseDefect::Lexeme`]).
///
/// A number and a word RUNNING TOGETHER are two lexemes, not one the scanner cannot
/// read: the lexeme ends where its digits do, and the word after it is the next token,
/// which is how the language's own scanner reads the same run. So a name a statement
/// spells unquoted that may not stand unquoted — one opening with a digit — is read as
/// the number and the name after it, and the statement is refused for the GRAMMAR that
/// then describes it (a term with a name bound to it, which is a binding this surface
/// does not serve) rather than for a character the scanner could not read.
fn number(characters: &[char], at: usize) -> Result<(String, usize), RequestError> {
    let mut index = at;
    while index < characters.len() && characters[index].is_ascii_digit() {
        index += 1;
    }
    let mut fractional = false;
    if characters.get(index) == Some(&'.') {
        fractional = true;
        index += 1;
        while index < characters.len() && characters[index].is_ascii_digit() {
            index += 1;
        }
    }
    // A second decimal point: the run of text is one lexeme the scanner cannot read as a
    // number, rather than a number and a path step after it.
    if fractional && characters.get(index) == Some(&'.') {
        return Err(statement_parse_error(ParseDefect::Lexeme));
    }
    if matches!(characters.get(index), Some('e' | 'E')) {
        let mut lookahead = index + 1;
        if matches!(characters.get(lookahead), Some('+' | '-')) {
            lookahead += 1;
        }
        if !characters.get(lookahead).is_some_and(char::is_ascii_digit) {
            return Err(statement_parse_error(ParseDefect::Lexeme));
        }
        index = lookahead;
        while index < characters.len() && characters[index].is_ascii_digit() {
            index += 1;
        }
    }
    Ok((characters[at..index].iter().collect(), index))
}

// ===========================================================================
// What one statement says
// ===========================================================================

/// One step of a document path a statement addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PathSegment {
    Name(String),
    Index(usize),
}

/// A document path, as a statement spells it: a top-level attribute and the steps
/// into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementPath {
    /// Never empty, and its first segment is always a name: the parser builds a path
    /// from an attribute name and only then reads the steps into it.
    segments: Vec<PathSegment>,
}

impl StatementPath {
    /// The top-level attribute this path starts at.
    fn attribute(&self) -> &str {
        match self.segments.first() {
            Some(PathSegment::Name(name)) => name,
            _ => "",
        }
    }

    /// Whether this path addresses one whole top-level attribute, which is what a key
    /// equality has to.
    fn is_attribute(&self) -> bool {
        self.segments.len() == 1
    }

    /// The attribute a value assigned at this path is HELD UNDER: the attribute at the end
    /// of the path's named steps, which is both the key of the document that value stands
    /// in and the name the refusals about it quote ([`ValuePosition`]).
    fn document(&self) -> &str {
        self.segments
            .iter()
            .rev()
            .find_map(|segment| match segment {
                PathSegment::Name(name) => Some(name.as_str()),
                PathSegment::Index(_) => None,
            })
            .unwrap_or(ROOT_VALUE_KEY)
    }

    /// The value this path addresses inside one item, or `None` when it addresses
    /// nothing: a step into a value of the wrong type, a name no map holds or an index
    /// past the end of a list all address nothing.
    fn read<'i>(&self, item: &'i Item) -> Option<&'i AttributeValue> {
        let mut segments = self.segments.iter();
        let PathSegment::Name(first) = segments.next()? else {
            return None;
        };
        let mut value = item.get(first)?;
        for segment in segments {
            value = match (segment, value) {
                (PathSegment::Name(name), AttributeValue::M(entries)) => entries.get(name)?,
                (PathSegment::Index(index), AttributeValue::L(members)) => members.get(*index)?,
                _ => return None,
            };
        }
        Some(value)
    }

    /// What a projection of this path is reported under when the statement states no
    /// alias: the PATH as the clause spells it from its last named step on — the name,
    /// and the `[index]` steps into it.
    ///
    /// PartiQL reports a projected path under the path itself, so an element of a list
    /// is reported under `l[1]` rather than under the attribute `l` that holds it: two
    /// elements of one list are two entries of the answer, which one shared key could
    /// not carry.
    fn label(&self) -> String {
        let last_name = self
            .segments
            .iter()
            .rposition(|segment| matches!(segment, PathSegment::Name(_)))
            .unwrap_or(0);
        let mut label = String::new();
        for segment in self.segments.iter().skip(last_name) {
            match segment {
                PathSegment::Name(name) => label.push_str(name),
                PathSegment::Index(index) => label.push_str(&format!("[{index}]")),
            }
        }
        label
    }
}

/// One item of a `SELECT`'s projection.
///
/// The language's grammar admits two things where this surface's projection reports one:
/// a document path into the item, and a CALL. A call is READ as the item it is and the
/// statement carrying it is refused once its SOURCE has been resolved
/// ([`projection_defect`]) — the order AWS reports the two in: a statement addressed at a
/// source this surface cannot serve at all is told that about the source, and one whose
/// source is fine is told about the component ([`unexpected_path_component`]). Holding the
/// two apart in the TYPE is what makes that refusal unavoidable: an item that is no path
/// carries none, so nothing of any stored item can be reported for it.
#[derive(Debug, Clone)]
pub enum ProjectionItem {
    /// A path into the item, reported under the name the list gives it: the alias the
    /// statement stated, if any.
    Path {
        path: StatementPath,
        alias: Option<String>,
    },
    /// A call, at the position the statement spells it.
    NotAPath(Position),
}

impl ProjectionItem {
    /// The path this item reports, and `None` for an item that is no path.
    fn path(&self) -> Option<&StatementPath> {
        match self {
            Self::Path { path, .. } => Some(path),
            Self::NotAPath(_) => None,
        }
    }

    /// The identifier this item is reported under: the alias the statement gave it, and
    /// otherwise the path's own label ([`StatementPath::label`]). The ONE place that is
    /// decided, so what a served statement reports an item under and what a refusal calls
    /// it cannot drift ([`check_distinct_identifiers`], [`project_item`]).
    fn identifier(&self) -> Option<String> {
        match self {
            Self::Path { path, alias } => Some(match alias {
                Some(alias) => alias.clone(),
                None => path.label(),
            }),
            Self::NotAPath(_) => None,
        }
    }
}

/// How a `SELECT` whose projection list reports two of its paths under ONE identifier is
/// refused, naming the identifier(s) the list repeats.
///
/// A projection reports one entry per path it names, keyed by the identifier that path is
/// reported under ([`ProjectionItem::identifier`]) — so a list that states one identifier
/// twice asks for a result in which one key carries two values, which no item can hold:
/// serving it would silently report ONE of them and hand back a tuple narrower than the
/// clause asked for. The statement is refused instead, before anything is read.
///
/// The repeated identifiers are each named once, in the order the clause first repeats
/// them, so a client reading the message sees which names to disambiguate (with `AS`) or
/// drop.
fn check_distinct_identifiers(projection: &[ProjectionItem]) -> Result<(), RequestError> {
    let mut stated: Vec<String> = Vec::new();
    let mut repeated: Vec<String> = Vec::new();
    for identifier in projection.iter().filter_map(ProjectionItem::identifier) {
        if stated.contains(&identifier) {
            if !repeated.contains(&identifier) {
                repeated.push(identifier);
            }
        } else {
            stated.push(identifier);
        }
    }
    if repeated.is_empty() {
        return Ok(());
    }
    Err(RequestError::Validation(format!(
        "Duplicate identifiers in select clause: {}",
        repeated.join(", ")
    )))
}

/// One operand of a predicate: a path into the item, a value the statement carries,
/// or the `size` of a path.
#[derive(Debug, Clone)]
pub enum PredicateOperand {
    Path(StatementPath),
    Value(AttributeValue),
    Size(StatementPath),
}

/// One `WHERE` predicate.
///
/// `And` and `Or` hold their operands FLAT, so a long chain widens the tree rather
/// than deepening it — which is also what keeps the rendered expression inside the
/// depth the native parser allows.
#[derive(Debug, Clone)]
pub enum Predicate {
    All(Vec<Predicate>),
    Any(Vec<Predicate>),
    Not(Box<Predicate>),
    Compare(PredicateOperand, CompareOp, PredicateOperand),
    Between(PredicateOperand, PredicateOperand, PredicateOperand),
    In(PredicateOperand, Vec<PredicateOperand>),
    /// `path IS NULL` when true, `path IS NOT NULL` when false. `IS NULL` asks about an
    /// attribute's TYPE, so it holds only for a stored value of the null type: an
    /// attribute the item does not carry is MISSING, which is what [`Self::IsMissing`]
    /// asks about.
    IsNull(StatementPath, bool),
    /// `path IS MISSING` when true, `path IS NOT MISSING` when false.
    IsMissing(StatementPath, bool),
    BeginsWith(StatementPath, PredicateOperand),
    Contains(StatementPath, PredicateOperand),
    AttributeType(StatementPath, PredicateOperand),
    /// `attribute_exists` when true, `attribute_not_exists` when false.
    Exists(StatementPath, bool),
}

/// HOW a write stated the source it addresses, which is what decides where the clauses
/// around it may stand.
///
/// The dialect admits two orders for one write. The verb names the target and the
/// statement reads as SQL does — `UPDATE source SET … WHERE …`, the actions after the
/// target and the predicate last — while a source stated first in its own `FROM` clause
/// reads as the language's own order: the source clause and the predicate name the items
/// (`FROM source WHERE … SET …`), and the action clauses then change them. Both state the
/// same write and run as the same one; what differs is where the predicate stands, and a
/// clause outside the order its form states is a token past a complete statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatedSource {
    /// `UPDATE source SET … WHERE …`.
    Verb,
    /// `FROM source WHERE … SET …`.
    FromClause,
}

/// One clause of an `UPDATE`.
#[derive(Debug, Clone)]
pub enum UpdateClause {
    /// `SET path = value`, where the value may be an operand, a sum or difference of
    /// two, or `list_append`.
    Set(StatementPath, SetExpression),
    /// `REMOVE path`.
    Remove(StatementPath),
    /// `SET path = set_add(path, value)`, the statement form of the `ADD` action.
    Add(StatementPath, AttributeValue),
    /// `SET path = set_delete(path, value)`, the statement form of the `DELETE`
    /// action.
    Delete(StatementPath, AttributeValue),
}

/// The right-hand side of one `SET`.
#[derive(Debug, Clone)]
pub enum SetExpression {
    Single(AssignmentOperand),
    Sum(AssignmentOperand, AssignmentOperand),
    Difference(AssignmentOperand, AssignmentOperand),
}

/// One operand of a `SET`.
#[derive(Debug, Clone)]
pub enum AssignmentOperand {
    Path(StatementPath),
    Value(AttributeValue),
    ListAppend(Box<AssignmentOperand>, Box<AssignmentOperand>),
}

/// What a write reports back, as `RETURNING` names it, in the spelling
/// [`projected_return_values`] reads: the two `MODIFIED` forms are the `UPDATED_*`
/// projections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnedValues {
    AllOld,
    ModifiedOld,
    AllNew,
    ModifiedNew,
}

impl ReturnedValues {
    /// The `ReturnValue` spelling of this form.
    pub fn as_return_value(self) -> &'static str {
        match self {
            Self::AllOld => "ALL_OLD",
            Self::ModifiedOld => "UPDATED_OLD",
            Self::AllNew => "ALL_NEW",
            Self::ModifiedNew => "UPDATED_NEW",
        }
    }

    /// Whether a `DELETE` may ask for this form: "Only RETURNING ALL OLD * is allowed in
    /// DELETE statements" ([`invalid_returning_clause`]), so the one form a removal
    /// projects is the whole item it removed — the forms that report the item as it stands
    /// AFTER the write have nothing to project, and the `MODIFIED` forms name a projection
    /// of an update. Every other form is refused as the clause it is rather than served.
    pub fn allowed_in_a_delete(self) -> bool {
        matches!(self, Self::AllOld)
    }

    /// The `RETURNING` clause that asks for this form, as a refusal about the clause
    /// echoes it.
    fn as_clause(self) -> &'static str {
        match self {
            Self::AllOld => "ALL OLD *",
            Self::ModifiedOld => "MODIFIED OLD *",
            Self::AllNew => "ALL NEW *",
            Self::ModifiedNew => "MODIFIED NEW *",
        }
    }
}

/// The source a statement's `FROM` clause names: the table and the index of it a read
/// is served through.
#[derive(Debug, Clone)]
struct StatementSource {
    table: String,
    index: Option<String>,
}

/// A `SELECT`: which stored items to report, and in which order.
#[derive(Debug, Clone)]
pub struct SelectStatement {
    pub table: String,
    pub index: Option<String>,
    /// The attributes to report, or `None` for `SELECT *`.
    pub projection: Option<Vec<ProjectionItem>>,
    pub filter: Option<Predicate>,
    /// The key attribute `ORDER BY` names and whether it sorts descending.
    pub order_by: Option<(String, bool)>,
}

/// An `INSERT`: the item to add, which must not already be there.
#[derive(Debug, Clone)]
pub struct InsertStatement {
    pub table: String,
    pub item: Item,
}

/// An `UPDATE`: which single item to change, how, and what to report.
#[derive(Debug, Clone)]
pub struct UpdateStatement {
    pub table: String,
    pub clauses: Vec<UpdateClause>,
    pub filter: Predicate,
    pub returning: Option<ReturnedValues>,
}

/// A `DELETE`: which single item to remove, and what to report.
#[derive(Debug, Clone)]
pub struct DeleteStatement {
    pub table: String,
    pub filter: Predicate,
    pub returning: Option<ReturnedValues>,
}

/// One parsed statement.
#[derive(Debug, Clone)]
pub enum PartiqlStatement {
    Select(SelectStatement),
    Insert(InsertStatement),
    Update(UpdateStatement),
    Delete(DeleteStatement),
    /// `EXISTS(<select>)`: the CHECK statement, which reads the one item its inner
    /// `SELECT` addresses and manipulates nothing. It takes part in a transaction's
    /// all-or-nothing write as the condition it is, and every other statement surface
    /// refuses it ([`EXISTS_ONLY_IN_TRANSACTION_MESSAGE`]).
    Exists(SelectStatement),
}

/// How a `EXISTS(<select>)` check sent to a surface that does not serve one is refused:
/// the fixed sentence DynamoDB states for the one place the check belongs.
///
/// A check holds for an item only as part of a write it guards, so the operation that
/// applies several statements as ONE write is the only one it can be sent to — a check on
/// its own has nothing to guard, which is what a single statement and a batch are told.
pub const EXISTS_ONLY_IN_TRANSACTION_MESSAGE: &str =
    "EXISTS can only be used in ExecuteTransaction write requests.";

/// How a check whose inner `SELECT` is not one item read under a further condition is
/// refused: the fixed sentence DynamoDB states for the clause such a check must carry.
///
/// A check guards the writes beside it, so it has to name the ONE item it is about — its
/// clause pinning every key attribute by equality, the way every singleton statement
/// names one — and it has to state something BESIDES that key: a check that only names a
/// key asks nothing of the item, because the writes it guards already address their own.
pub const EXISTS_SINGLE_ITEM_MESSAGE: &str =
    "EXISTS() must contain a single item read with additional condition";

impl PartiqlStatement {
    /// The table this statement addresses.
    pub fn table(&self) -> &str {
        match self {
            Self::Select(select) | Self::Exists(select) => &select.table,
            Self::Insert(insert) => &insert.table,
            Self::Update(update) => &update.table,
            Self::Delete(delete) => &delete.table,
        }
    }

    /// The index of that table this statement reads THROUGH, when its source names one.
    ///
    /// Only a read states a qualifier: a write addresses the item it changes through the
    /// path it names, and an index holds a projection of a table's items rather than items
    /// of its own, so a qualified write is refused where it is parsed
    /// ([`unsupported_on_an_index`]).
    pub fn index(&self) -> Option<&str> {
        match self {
            Self::Select(select) | Self::Exists(select) => select.index.as_deref(),
            Self::Insert(_) | Self::Update(_) | Self::Delete(_) => None,
        }
    }

    /// What this statement's `RETURNING` clause asks to see, when it states one.
    ///
    /// Only the two statements that CHANGE a stored item can state the clause: an
    /// `INSERT` adds an item, a `SELECT` reports them and a check reads one, so none of
    /// those has a before- or after-image to project.
    pub fn returning(&self) -> Option<ReturnedValues> {
        match self {
            Self::Update(update) => update.returning,
            Self::Delete(delete) => delete.returning,
            Self::Select(_) | Self::Insert(_) | Self::Exists(_) => None,
        }
    }

    /// The IAM action this statement performs, which is what a table's
    /// resource-based policy is read for: PartiQL has its own four actions.
    ///
    /// A check READS the item it is about, so it performs the action a read performs: it
    /// reports nothing of that item and changes nothing, whatever the write it guards
    /// does.
    pub fn action(&self) -> &'static str {
        match self {
            Self::Select(_) | Self::Exists(_) => "dynamodb:PartiQLSelect",
            Self::Insert(_) => "dynamodb:PartiQLInsert",
            Self::Update(_) => "dynamodb:PartiQLUpdate",
            Self::Delete(_) => "dynamodb:PartiQLDelete",
        }
    }
}

// ===========================================================================
// The parser
// ===========================================================================

/// The boolean functions of this dialect: each is a predicate in its own right, read
/// where the grammar admits a predicate.
const BOOLEAN_FUNCTIONS: [&str; 5] = [
    "begins_with",
    "contains",
    "attribute_type",
    "attribute_exists",
    "attribute_not_exists",
];

/// Whether `name` is a function this dialect defines at all: the boolean predicates
/// above, `size` (an operand), and `list_append` (a `SET` clause's value).
///
/// What it decides is whether a call the grammar does not admit where it stands is a
/// call to something UNDEFINED — which AWS names — or one of the dialect's own standing
/// where only a name may, which is a name the statement does not spell.
///
/// `set_add` and `set_delete` are NOT among them: they are the statement forms of the ADD and
/// DELETE update ACTIONS, read only where a `SET` clause assigns ([`StatementParser::assignment`])
/// and defined nowhere else, so a call to one standing anywhere else is a call to a function
/// this dialect does not define — which is what AWS names it.
fn is_defined_function(name: &str) -> bool {
    BOOLEAN_FUNCTIONS
        .iter()
        .chain(["size", "list_append"].iter())
        .any(|defined| name.eq_ignore_ascii_case(defined))
}

/// The KEYWORDS of the statement language: the words a bare identifier may not be.
///
/// PartiQL's keywords are the clause words its grammar is made of and the type names
/// its literals can be cast to; DynamoDB's dialect is that grammar, so a statement that
/// writes one of them out plainly where a name belongs has written the keyword, not the
/// name — "you must use `"double quotes"` around a reserved word" is how a name that
/// collides with one is spelled. Compared without regard to case, the way every other
/// keyword of this dialect is ([`StatementParser::peek_word`]).
///
/// The set is the LANGUAGE's, not a subset of it this parser happens to read: a word is
/// reserved because the grammar spells it SOMEWHERE, whether or not this dialect's own
/// clauses use it. So the table holds, beside the clause words and the verbs,
///
/// * every spelling of a type a value can be cast to (`integer8` as well as `int8`,
///   `double precision`, `character varying`, `time with time zone`, the collection
///   types `list`, `bag`, `sexp`, `struct`, `tuple`),
/// * the DATE PARTS `EXTRACT` names (`year` … `timezone_minute`),
/// * the three trim specifications (`both`, `leading`, `trailing`), and
/// * the names the grammar spells a FUNCTION SPECIAL FORM with — `size` beside the
///   `cast` and `extract` the table already held — as against an ordinary function
///   name, which is a name like any other ([`is_defined_function`]: a call to one
///   standing where a path belongs is reported as the path it is not),
///
/// because a statement that writes one of those plainly where a name belongs has written
/// that keyword just as surely as one that writes `SELECT` there. The verbs of the schema
/// operations this surface refuses ([`NON_DML_STATEMENT_OPERATIONS`]) are NOT among them:
/// `DROP "t"` is a name followed by a token nothing can follow an expression with
/// ([`ParseDefect::TrailingToken`]), where `TABLE "t"` — a keyword — states no data
/// manipulation at all.
const STATEMENT_KEYWORDS: [&str; 122] = [
    "all", "and", "any", "as", "asc", "at", "bag", "between", "bigint", "blob", "bool", "boolean",
    "both", "by", "case", "cast", "char", "character", "clob", "cross", "date", "day", "decimal",
    "delete", "desc", "distinct", "double", "else", "end", "escape", "except", "exclude", "exists",
    "extract", "false", "first", "float", "for", "from", "full", "group", "having", "hour", "in",
    "inner", "insert", "int", "int2", "int4", "int8", "integer", "integer2", "integer4",
    "integer8", "intersect", "into", "is", "join", "last", "lateral", "leading", "left", "like",
    "limit", "list", "minute", "missing", "modified", "month", "natural", "new", "not", "null",
    "nulls", "numeric", "offset", "old", "on", "or", "order", "outer", "pivot", "precision",
    "real", "remove", "replace", "returning", "right", "second", "select", "set", "sexp", "size",
    "smallint", "string", "struct", "symbol", "table", "then", "time", "timestamp",
    "timezone_hour", "timezone_minute", "tinyint", "to", "trailing", "true", "tuple", "union",
    "unpivot", "update", "upsert", "using", "value", "values", "varchar", "varying", "when",
    "where", "with", "year", "zone",
];

/// Whether a bare word spells one of the dialect's keywords.
fn is_statement_keyword(word: &str) -> bool {
    STATEMENT_KEYWORDS
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

/// Parse one statement, resolving each `?` against `parameters` in order.
///
/// A `Parameters` entry is a value the statement carries, so each is held to the same
/// documented value rules a written literal is ([`check_statement_value`]): a number
/// outside the stored numeric domain, or a set with an empty or repeated member, is
/// refused here rather than bound into a predicate that would then select nothing.
pub fn parse_statement(
    statement: &str,
    parameters: &[AttributeValue],
) -> Result<PartiqlStatement, RequestError> {
    let mut bound = parameters.to_vec();
    for (position, value) in bound.iter_mut().enumerate() {
        // The rules, stated the way the statement surface states a refusal about a value
        // it carries ([`check_statement_value`]) — one choke point for every surface
        // that runs a statement, so `BatchExecuteStatement` and `ExecuteTransaction`
        // hold a parameter to exactly what `ExecuteStatement` holds it to.
        check_statement_value(&format!("Parameters[{position}]"), value)?;
        // The canonical text is what the markers bind, so one number has one spelling
        // however the request wrote it. Nothing here can fail: the rules above have
        // already refused every value outside the stored domain.
        canonicalize_attribute_value(value).map_err(unenveloped)?;
    }
    let lexemes = tokenize(statement)?;
    let mut parser = StatementParser {
        tokens: &lexemes.tokens,
        positions: &lexemes.positions,
        at: 0,
        parameters: &bound,
        used_parameters: 0,
        depth: 0,
        aliased: false,
        source_defect: None,
    };
    let parsed = parser.statement()?;
    // "Only one query is allowed": a `;` ends the query, so text after it is a second
    // one — or a token belonging to nothing — and is refused as such rather than as a
    // token after the expression.
    if parser.accept(&Token::Semicolon) && !parser.at_end() {
        return Err(statement_parse_error(ParseDefect::AfterSemicolon));
    }
    if !parser.at_end() {
        // A clause of the language this surface does not serve stands exactly here — after
        // a statement that is otherwise complete — and names a CLAUSE rather than failing
        // to parse, so it is refused as that clause ([`unsupported_clause`]).
        if let Some(refusal) = parser.unsupported_clause() {
            return Err(refusal);
        }
        return Err(unexpected_token_after_statement());
    }
    // A statement that READ as a whole statement and bound a name to its table is one
    // this surface does not serve: the binding is refused after the text has parsed, so
    // text that never parsed still reports its own parse defect.
    if parser.aliased {
        return Err(aliasing_unsupported());
    }
    // A source that named no table at all is refused for the name it is not, once the
    // text it stands in has parsed — the way a binding is.
    if let Some(refusal) = parser.source_defect.take() {
        return Err(refusal);
    }
    // "The parameters for the PartiQL statement, if any" (`Parameters`): a request
    // that sends more values than the statement has markers for has sent a statement
    // and a parameter list that do not go together.
    if parser.used_parameters != bound.len() {
        return Err(RequestError::Validation(
            PARAMETER_COUNT_MESSAGE.to_string(),
        ));
    }
    Ok(parsed)
}

/// The recursive-descent parser over one statement's tokens.
#[derive(Debug)]
struct StatementParser<'t> {
    tokens: &'t [Token],
    /// Where the statement spells each token, at the same index as the token itself.
    positions: &'t [Position],
    at: usize,
    parameters: &'t [AttributeValue],
    used_parameters: usize,
    depth: usize,
    /// Whether the statement bound an alias to the table it names. The binding is part
    /// of the grammar, so it is READ here and refused once the whole statement has
    /// parsed ([`aliasing_unsupported`]).
    aliased: bool,
    /// The refusal a source that NAMES no table earns, kept until the whole statement has
    /// parsed for the same reason a binding is ([`Self::read_source`]).
    source_defect: Option<RequestError>,
}

impl StatementParser<'_> {
    fn at_end(&self) -> bool {
        self.at >= self.tokens.len()
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    /// Where the statement spells the token the parser stands at, or — past the last
    /// token — the empty position just after the text, so a refusal about the end of a
    /// statement still reports a position of the request's own text.
    fn position(&self) -> Position {
        if let Some(position) = self.positions.get(self.at) {
            return *position;
        }
        self.positions.last().map_or(
            Position {
                line: 1,
                column: 1,
                width: 0,
            },
            |last| Position {
                line: last.line,
                column: last.column + last.width,
                width: 0,
            },
        )
    }

    fn bump(&mut self) -> Result<&Token, RequestError> {
        let token = self
            .tokens
            .get(self.at)
            .ok_or_else(|| statement_parse_error(ParseDefect::UnexpectedTerm))?;
        self.at += 1;
        Ok(token)
    }

    fn accept(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, token: &Token) -> Result<(), RequestError> {
        if self.accept(token) {
            return Ok(());
        }
        Err(unexpected_token(self.peek()))
    }

    /// Whether the next token is this keyword, compared case-insensitively — "SELECT"
    /// and "select" are one keyword — and never a `"quoted"` identifier, which is how
    /// a name that collides with a keyword is spelled.
    fn peek_word(&self, keyword: &str) -> bool {
        self.peek_word_at(0, keyword)
    }

    /// The same question asked of the token `offset` tokens on, so a decision the grammar
    /// takes on a PAIR of keywords — the verb and the kind of object a schema statement
    /// names ([`NON_DML_STATEMENT_OPERATIONS`]) — reads both without consuming either.
    fn peek_word_at(&self, offset: usize, keyword: &str) -> bool {
        matches!(
            self.tokens.get(self.at + offset),
            Some(Token::Word(word)) if word.eq_ignore_ascii_case(keyword)
        )
    }

    fn accept_word(&mut self, keyword: &str) -> bool {
        if self.peek_word(keyword) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect_word(&mut self, keyword: &str) -> Result<(), RequestError> {
        if self.accept_word(keyword) {
            return Ok(());
        }
        Err(statement_parse_error(ParseDefect::Keyword))
    }

    /// One keyword of the statement's own CLAUSE STRUCTURE — an `INSERT`'s `INTO` and
    /// `VALUE`, a `DELETE`'s `FROM`, the `BY` of an `ORDER BY`.
    ///
    /// Text that opens with a data-manipulation verb and then does not read as that
    /// verb's statement manipulates no data: the clause the grammar required is not
    /// there, so there is no statement, and the defect reported is the one text that
    /// states no manipulation of data earns
    /// ([`ParseDefect::NotDataManipulation`]) rather than a phrase about the keyword
    /// position inside a clause that parsed.
    fn expect_clause_word(&mut self, keyword: &str) -> Result<(), RequestError> {
        if self.accept_word(keyword) {
            return Ok(());
        }
        Err(statement_parse_error(ParseDefect::NotDataManipulation))
    }

    /// One identifier: a bare word or a quoted name.
    ///
    /// A `"double-quoted"` name is a NAME whatever it spells; a bare word is read as the
    /// text it is, so one that spells a keyword of the dialect
    /// ([`is_statement_keyword`]) is the keyword — or the OPERATOR ([`unexpected_word`]) —
    /// rather than the name a clause needs there, and the statement is refused as one,
    /// which is what makes quoting the way a name that collides with a keyword is
    /// spelled.
    ///
    /// Text that STOPS where the name belongs spells no name either, so it earns the same
    /// defect as a token that IS there and is no name ([`ParseDefect::Identifier`]): what the
    /// position required is a name, and the statement gives it none. The term the grammar has
    /// none of ([`ParseDefect::UnexpectedTerm`]) is what a position admitting a TERM reports.
    fn identifier(&mut self) -> Result<String, RequestError> {
        if self.at_end() {
            return Err(statement_parse_error(ParseDefect::Identifier));
        }
        match self.bump()? {
            Token::Word(word) if is_statement_keyword(word) => Err(unexpected_word(word)),
            Token::Word(word) => Ok(word.clone()),
            Token::Quoted(name) => Ok(name.clone()),
            _ => Err(statement_parse_error(ParseDefect::Identifier)),
        }
    }

    /// One STEP of a document path: the name a `.` steps into.
    ///
    /// A step names an attribute of the item, so a token standing there that is no name \u2014 a
    /// reserved word of the dialect, a literal \u2014 is no component of a path at all, which is the
    /// defect this position reports ([`ParseDefect::InvalidPathDotComponent`]) rather than the
    /// name the token is not. Text that STOPS after the `.` spells no token there, so it earns
    /// the name position's own defect, exactly as every other position needing a name does
    /// ([`Self::identifier`]).
    ///
    /// The components of a SOURCE path \u2014 the table a clause reads and the index of it \u2014 are read
    /// through [`Self::identifier`] instead: those name objects of the store rather than steps
    /// into an item, and are observed to be reported as the name the token is not.
    fn dot_component(&mut self) -> Result<String, RequestError> {
        if self.at_end() {
            return Err(statement_parse_error(ParseDefect::Identifier));
        }
        match self.bump()? {
            Token::Word(word) if is_statement_keyword(word) => Err(statement_parse_error(
                ParseDefect::InvalidPathDotComponent,
            )),
            Token::Word(word) => Ok(word.clone()),
            Token::Quoted(name) => Ok(name.clone()),
            _ => Err(statement_parse_error(
                ParseDefect::InvalidPathDotComponent,
            )),
        }
    }

    /// One call operand that has to be a document path: the functions that read an
    /// attribute of the item take a PATH, and AWS names the function when it is given
    /// anything else.
    ///
    /// A call that states NO operand at all is a call with the wrong NUMBER of them, not
    /// one given something that is no path: the count is read off the call before its
    /// operands are, so a client is told what the call carried.
    fn function_path(&mut self, function: &str) -> Result<StatementPath, RequestError> {
        if self.peek() == Some(&Token::Close) {
            return Err(incorrect_operand_count(function, 0));
        }
        if !self.starts_path() {
            return Err(requires_document_path(function));
        }
        self.path()
    }

    /// The `,` between two operands of one call: a call that states no further operand
    /// has the wrong number of them, counted off the call's own text.
    fn expect_operand(&mut self, function: &str, read: usize) -> Result<(), RequestError> {
        if self.accept(&Token::Comma) {
            return Ok(());
        }
        Err(incorrect_operand_count(function, self.operands_in_call(read)))
    }

    /// The `)` that closes one call: text where the close belongs is another operand,
    /// so the call carries more of them than the function takes.
    fn expect_call_close(&mut self, function: &str, read: usize) -> Result<(), RequestError> {
        if self.accept(&Token::Close) {
            return Ok(());
        }
        Err(incorrect_operand_count(function, self.operands_in_call(read)))
    }

    /// How many operands the call being read carries: the `read` already parsed plus one
    /// per `,` left in it at the call's own bracket depth.
    ///
    /// Counted off the TOKENS rather than by parsing them: the count belongs in the
    /// refusal, and a call this parser has already rejected is not read any further.
    fn operands_in_call(&self, read: usize) -> usize {
        let mut count = read;
        let mut depth = 0usize;
        for token in self.tokens.iter().skip(self.at) {
            match token {
                Token::Open | Token::OpenBracket | Token::OpenBrace | Token::OpenBag => {
                    depth += 1;
                }
                Token::Close if depth == 0 => break,
                Token::Close | Token::CloseBracket | Token::CloseBrace | Token::CloseBag => {
                    depth = depth.saturating_sub(1);
                }
                Token::Comma if depth == 0 => count += 1,
                _ => {}
            }
        }
        count
    }

    /// Run `body` one level deeper, refusing a statement whose GRAMMAR nests past
    /// [`MAX_STATEMENT_DEPTH`] — a parenthesised predicate, a `NOT`, a `list_append`.
    fn nested<T>(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<T, RequestError>,
    ) -> Result<T, RequestError> {
        if self.depth >= MAX_STATEMENT_DEPTH {
            return Err(statement_refused(&format!(
                "a statement may nest at most {MAX_STATEMENT_DEPTH} levels deep"
            )));
        }
        self.depth += 1;
        let outcome = body(self);
        self.depth -= 1;
        outcome
    }

    /// Run `body` one level deeper inside a VALUE the statement spells, against the
    /// documented [`MAX_ATTRIBUTE_DEPTH`] every write path holds an attribute value to — so
    /// an item the classic API stores is an item a statement can write, and the two surfaces
    /// never disagree about one.
    ///
    /// The ceiling is the documented QUOTA rather than a bound of this parser's own, so a
    /// value past it is refused with the quota's own sentence
    /// ([`crate::state::statement_nesting_levels_exceeded`]) — the same sentence a value
    /// bound to a `?` marker earns ([`check_statement_value`]), which is what makes a
    /// written literal and a parameter answer alike.
    fn nested_value<T>(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<T, RequestError>,
    ) -> Result<T, RequestError> {
        if self.depth >= MAX_ATTRIBUTE_DEPTH {
            return Err(statement_nesting_levels_exceeded());
        }
        self.depth += 1;
        let outcome = body(self);
        self.depth -= 1;
        outcome
    }

    /// The refusal a clause this surface does not serve earns, when the token the parser
    /// stands on opens one ([`UNSUPPORTED_CLAUSES`], [`UNSUPPORTED_CLAUSE_PAIRS`]), and
    /// `None` for every other token.
    ///
    /// The keyword is CONSUMED, so the position the refusal reports is where the statement
    /// spells the expression the clause carries — and, for a clause stating none at all,
    /// the empty position just past the text ([`Self::position`]). A clause spelled with
    /// TWO keywords carries no expression of its own, so its refusal names the clause
    /// alone ([`unsupported_clause_named`]).
    fn unsupported_clause(&mut self) -> Option<RequestError> {
        let Some(Token::Word(word)) = self.peek() else {
            return None;
        };
        if let Some((first, second)) = UNSUPPORTED_CLAUSE_PAIRS
            .iter()
            .find(|(first, second)| word.eq_ignore_ascii_case(first) && self.peek_word_at(1, second))
        {
            self.at += 2;
            return Some(unsupported_clause_named(&format!("{first} {second}")));
        }
        let clause = UNSUPPORTED_CLAUSES
            .iter()
            .find(|clause| word.eq_ignore_ascii_case(clause))?;
        self.at += 1;
        Some(unsupported_clause(clause, self.position()))
    }

    /// The statement, by the verb it opens with.
    fn statement(&mut self) -> Result<PartiqlStatement, RequestError> {
        if self.accept_word("select") {
            return self.select().map(PartiqlStatement::Select);
        }
        if self.accept_word("insert") {
            return self.insert().map(PartiqlStatement::Insert);
        }
        if self.accept_word("update") {
            // The verb names the target, so the actions it applies stand right after it:
            // the predicate is the clause that closes the statement
            // ([`StatedSource::Verb`]).
            return self.update(StatedSource::Verb).map(PartiqlStatement::Update);
        }
        if self.accept_word("delete") {
            return self.delete().map(PartiqlStatement::Delete);
        }
        // The language's OWN order for the same write: the source stated FIRST, in a
        // `FROM` clause, with the predicate that names the items and then the clauses that
        // change them (`FROM source WHERE predicate SET path = value`). It states exactly
        // what the `UPDATE` order states — one source, the item to change and the actions
        // to apply — so it is READ as that statement and runs as the write it is.
        //
        // What makes it that statement is an ACTION clause after the source, on either
        // side of the predicate: a `FROM` clause followed by no action at all is the
        // language's other statement form, a query, which manipulates no data and is read
        // as one below. Where the predicate may stand is then [`StatedSource`]'s business.
        if self.peek_word("from") {
            let opens_at = self.at;
            self.at += 1;
            if self.opens_a_from_first_write() {
                return self
                    .update(StatedSource::FromClause)
                    .map(PartiqlStatement::Update);
            }
            self.at = opens_at;
        }
        // `EXISTS(<select>)` is the language's CHECK statement: it states no manipulation
        // of data and reads one item to say whether it is there, which is what a
        // transaction's condition check is. It is a statement FORM rather than a function
        // of the predicate grammar — a call to `exists` standing inside a clause is a
        // function this dialect does not define ([`unrecognized_function`]) — so it is
        // read here, beside the four verbs, and the surfaces that do not serve it refuse
        // it as the statement it is ([`EXISTS_ONLY_IN_TRANSACTION_MESSAGE`]).
        if self.peek_word("exists") && self.tokens.get(self.at + 1) == Some(&Token::Open) {
            self.at += 2;
            let select = self.nested(|parser| {
                parser.expect_clause_word("select")?;
                parser.select()
            })?;
            self.expect(&Token::Close)?;
            return Ok(PartiqlStatement::Exists(select));
        }
        // Text whose leading keywords name one of the language's OTHER operations names
        // an operation this surface does not run, which is what it is told — before the
        // parse carries on into the clauses of a statement that would never run.
        if let Some(operation) = self.non_dml_operation() {
            return Err(unsupported_statement_operation(operation));
        }
        // A query that IS one of the language's operations names that operation too, even
        // where no leading keyword pair spells it ([`Self::query_type_test`]).
        if let Some(refusal) = self.query_type_test() {
            return Err(refusal);
        }
        // Text that opens with none of the four verbs this surface serves, and names no
        // operation of the language either, is read as the language's OTHER statement form:
        // one query, which is one expression. What the refusal states is the position the
        // parse stopped at ([`Self::query_defect`]) — the token that cannot follow the
        // complete expression the text opens with, or, where the whole text reads as one
        // expression, that it manipulates no data whatever it spells.
        let defect = self.query_defect();
        Err(statement_parse_error(defect))
    }

    /// The defect text that states none of the data-manipulation verbs carries, read off
    /// WHERE the parse of it stopped.
    ///
    /// The language's other statement form is a QUERY — one expression — so text that opens
    /// with no verb this surface serves is read as one, with the expression grammar this
    /// dialect already has: the predicate form ([`Self::disjunction`] — a comparison, a
    /// membership, a boolean call) and, for text that states no operator at all, the bare
    /// operand form ([`Self::operand`] — a path, a literal, a collection), each of which is
    /// a complete expression. Then:
    ///
    /// * text that READ as one expression with a token left over stopped at that token,
    ///   which nothing in the dialect can follow an expression with
    ///   ([`ParseDefect::TrailingToken`]) — a misspelled verb (`INSRT INTO …`) is this: the
    ///   misspelling is a name, a complete expression, and the clause word after it belongs
    ///   to no expression;
    /// * text that IS one expression, with nothing after it, parsed as a query and
    ///   manipulates no data whatever it spells
    ///   ([`ParseDefect::NotDataManipulation`]) — a bare name, a literal, a predicate;
    /// * text that reads as no expression at all states no manipulation of data either,
    ///   which is the defect it keeps.
    ///
    /// An expression CARRIES ON across the language's binary VALUE operators
    /// ([`Self::at_value_operator`]), so the text has not completed one at such an
    /// operator however much of it read before: what decides is the operand after it. Text
    /// whose continued expression reads through to its end is one expression and
    /// manipulates no data; text whose operand after the operator does not read is one
    /// INCOMPLETE expression, so it read as no expression at all and keeps that same
    /// defect — which is why a misspelled `SELECT` (`SELCT * FROM …`, a name, the
    /// multiplication operator, and a keyword where its right operand belongs) states no
    /// data manipulation while a misspelled `INSERT` stops at a clause word no operator
    /// introduced.
    ///
    /// The walk is a LOOK: the statement is refused whatever it finds, so where the cursor
    /// is left does not matter, and no further parse reads from it.
    fn query_defect(&mut self) -> ParseDefect {
        if !self.read_query_expression() {
            return ParseDefect::NotDataManipulation;
        }
        // The `;` that ends a query is part of no expression and is not text carrying on
        // past one either, so a query terminated by one is still one complete expression.
        if self.at_end() || self.peek() == Some(&Token::Semicolon) {
            ParseDefect::NotDataManipulation
        } else {
            ParseDefect::TrailingToken
        }
    }

    /// Read ONE expression of the query form, across every binary value operator it
    /// carries on with, and report whether the text read as one at all.
    fn read_query_expression(&mut self) -> bool {
        if !self.read_query_term() {
            return false;
        }
        while self.at_value_operator() {
            // The operator belongs to the expression, so what follows it is read as the
            // operand it introduces: an operand that does not read leaves the expression
            // unfinished, which is text that read as no expression.
            self.at += 1;
            if !self.read_query_term() {
                return false;
            }
        }
        true
    }

    /// One term of the query form: the predicate form ([`Self::disjunction`]) where the
    /// text states an operator of one, and the bare operand form ([`Self::operand`])
    /// otherwise — each of which is a complete expression on its own.
    fn read_query_term(&mut self) -> bool {
        let opened_at = self.at;
        if self.disjunction().is_ok() {
            return true;
        }
        self.at = opened_at;
        if self.operand().is_ok() {
            return true;
        }
        self.at = opened_at;
        false
    }

    /// Whether the parser stands on a binary operator that joins one VALUE to another —
    /// the arithmetic operators of the language this dialect is a part of.
    ///
    /// These are the operators an expression carries on with, as against the relational
    /// and logical ones the predicate form ([`Self::disjunction`]) already reads: a token
    /// of this set says the expression continues whatever stands after it.
    fn at_value_operator(&self) -> bool {
        matches!(
            self.peek(),
            Some(Token::Star) | Some(Token::Plus) | Some(Token::Minus)
        )
    }

    /// The operation the text's leading keywords name, when they name one of the
    /// language's operations this surface does not run
    /// ([`NON_DML_STATEMENT_OPERATIONS`]).
    fn non_dml_operation(&self) -> Option<&'static str> {
        NON_DML_STATEMENT_OPERATIONS
            .iter()
            .find(|(verb, object, _)| self.peek_word(verb) && self.peek_word_at(1, object))
            .map(|(_, _, operation)| *operation)
    }

    /// `SELECT (* | attribute, …) FROM source [WHERE predicate] [ORDER BY attribute
    /// [ASC | DESC]]`.
    fn select(&mut self) -> Result<SelectStatement, RequestError> {
        // The quantifier a `SELECT` list may open with ([`DISTINCT_QUANTIFIER`]) stands
        // where this dialect reads the paths the projection names: it is a token of the
        // language this surface does not run, and that is what the statement is told,
        // rather than being refused for the keyword standing where a name belongs.
        if self.peek_word(DISTINCT_QUANTIFIER) {
            return Err(unsupported_token_in_expression(DISTINCT_QUANTIFIER));
        }
        let projection = if self.accept(&Token::Star) {
            None
        } else {
            let mut items = Vec::new();
            loop {
                let item = self.projection_item()?;
                items.push(item);
                if !self.accept(&Token::Comma) {
                    break;
                }
            }
            // Two items reported under one identifier is a fact of the PATHS the list
            // names, and an item that is no path at all names none: such a list is refused
            // for that item once the source is resolved ([`projection_defect`]).
            check_distinct_identifiers(&items)?;
            Some(items)
        };
        // The `FROM` that follows a projection list is the one keyword position the
        // parser names in its phrase, rather than reporting a keyword generically.
        if !self.accept_word("from") {
            return Err(statement_parse_error(ParseDefect::FromAfterSelectList));
        }
        // A `SELECT` carries on with its own `WHERE` or `ORDER BY`; any other name here
        // binds the source ([`Self::read_table_alias`]).
        let source = self.read_source()?;
        let (table, index) = (source.table, source.index);
        let filter = self.where_clause()?;
        let order_by = if self.accept_word("order") {
            self.expect_clause_word("by")?;
            let attribute = self.identifier()?;
            let descending = if self.accept_word("desc") {
                true
            } else {
                self.accept_word("asc");
                false
            };
            if self.peek() == Some(&Token::Comma) {
                return Err(statement_refused(
                    "ORDER BY may name one key attribute of the source",
                ));
            }
            Some((attribute, descending))
        } else {
            None
        };
        Ok(SelectStatement {
            table,
            index,
            projection,
            filter,
            order_by,
        })
    }

    /// `INSERT INTO source VALUE tuple`.
    fn insert(&mut self) -> Result<InsertStatement, RequestError> {
        self.expect_clause_word("into")?;
        let (components, at) = self.write_target(TargetBinding::None)?;
        let table = Self::one_table_in_clause(&components, at)?;
        if !self.accept_word("value") && !self.accept_word("values") {
            // What follows an `INSERT`'s target is the VALUE it inserts, so the position
            // admits a TERM: text that states none — the statement stopping there, or a
            // token the grammar has no place for — is refused as that term rather than as
            // text stating no manipulation of data, which is what an `UPDATE` with
            // neither action earns ([`ParseDefect::NotDataManipulation`]).
            return Err(unexpected_token(self.peek()));
        }
        // The tuple an `INSERT` carries IS the item it stores, so what each of its members
        // is held to is what a value stored UNDER AN ATTRIBUTE is held to: the documented
        // nesting depth counted from that attribute, exactly as the item API counts it for
        // the same item ([`check_statement_value`]). Holding the tuple to them as one
        // value would count the item itself as a level of nesting, so a document at the
        // documented maximum depth could not be written through a statement at all — which
        // is why the item's own braces are read here rather than as a nested value
        // ([`Self::nested_value`]).
        let opens_at = self.position();
        let value = if self.accept(&Token::OpenBrace) {
            AttributeValue::M(self.tuple_entries(&ValuePosition::ROOT)?)
        } else if matches!(self.peek(), Some(Token::OpenBag | Token::OpenBracket)) {
            // A COLLECTION standing where the item belongs states a collection of values
            // rather than one item — a bag of tuples, a list of them — which is a FORM an item
            // is not expressed in, and the refusal names the form an item takes, at the token
            // the collection opens with ([`unsupported_item_expression_format`]). Every other
            // form the position can carry is read as the value it is and refused for what it
            // is: a word that names no value, a literal that is no item.
            return Err(unsupported_item_expression_format(opens_at));
        } else {
            self.raw_value(&ValuePosition::ROOT)?
        };
        let AttributeValue::M(item) = value else {
            return Err(statement_refused(
                "the VALUE an INSERT carries must be a tuple of attribute names and values",
            ));
        };
        for (attribute, held) in &item {
            check_statement_value(attribute, held)?;
        }
        // The clause is READ as the clause of the grammar it is and refused for the verb
        // it stands on ([`RETURNING_NOT_SUPPORTED_IN_INSERT_MESSAGE`]), so an `INSERT`
        // asking to see an image reports that rule rather than a token after the
        // statement.
        if self.peek_word("returning") {
            return Err(RequestError::Validation(
                RETURNING_NOT_SUPPORTED_IN_INSERT_MESSAGE.to_string(),
            ));
        }
        Ok(InsertStatement { table, item })
    }

    /// `UPDATE source (SET assignment | REMOVE path)+ WHERE
    /// predicate [RETURNING values]`,
    /// and the same statement with its source stated first (`FROM source …`, read by
    /// [`Self::statement`]).
    ///
    /// A `SET` clause states a COMMA-SEPARATED LIST of assignments, as the SQL the dialect
    /// takes its update grammar from does (`SET a = 1, b = 2`), and a statement states a
    /// further action by writing a clause keyword again as well ("SET AwardsWon=1 SET
    /// AwardDetail={…}"). The statement applies as many actions as it writes, in the order it
    /// writes them. Text carrying on where the action list is COMPLETE with anything but a
    /// clause keyword, the predicate or the `RETURNING` clause — a comma that joins no
    /// further assignment above all — is a token past an expression the grammar reads no
    /// further ([`ParseDefect::TrailingToken`]). That is a defect of the whole statement: it
    /// is refused before any of its actions is applied, so an item a statement like it names
    /// keeps every attribute it had.
    ///
    /// WHERE the predicate may stand follows how the source was stated
    /// ([`StatedSource`]); a clause past what the statement may carry is a token after a
    /// complete statement ([`ParseDefect::TrailingToken`], raised where the whole text is
    /// read).
    fn update(&mut self, source: StatedSource) -> Result<UpdateStatement, RequestError> {
        let (components, _at) = self.write_target(TargetBinding::Bound)?;
        let [table] = components.as_slice() else {
            // The target an `UPDATE` names carries no clause around it, so a qualifier on
            // it asks for the update through an index.
            return Err(unsupported_on_an_index());
        };
        let table = table.clone();
        let stated_first = match source {
            StatedSource::FromClause => self.where_clause()?,
            StatedSource::Verb => None,
        };
        let mut clauses = Vec::new();
        loop {
            if self.accept_word("set") {
                clauses.push(self.assignment()?);
                while self.comma_joins_an_assignment() {
                    self.at += 1;
                    clauses.push(self.assignment()?);
                }
            } else if self.accept_word("remove") {
                clauses.push(UpdateClause::Remove(self.simple_path()?));
            } else {
                break;
            }
        }
        if clauses.is_empty() {
            // An `UPDATE` that states no action states no manipulation of data: the
            // verb opens the statement but nothing in it changes an item, so the text
            // is refused as the parse defect it is rather than with a rule of its own.
            return Err(statement_parse_error(ParseDefect::NotDataManipulation));
        }
        let filter = match stated_first {
            Some(filter) => filter,
            None => {
                if source == StatedSource::FromClause && self.peek_word("where") {
                    // In this order the predicate stands BEFORE the actions — the source
                    // clause and the predicate name the items, and the action clauses then
                    // change them — so a predicate after them belongs to no clause of this
                    // statement and is a token past a complete one.
                    return Err(unexpected_token_after_statement());
                }
                if !(self.at_end()
                    || self.peek() == Some(&Token::Semicolon)
                    || self.peek_word("where")
                    || self.peek_word("returning"))
                {
                    // The action list is complete and the text carries on with a token
                    // that opens no clause this statement may state next — the predicate
                    // is the only one — so it is a token past the expression it follows
                    // rather than a statement stating no predicate at all (which is what
                    // text that STOPS here states, and earns the rule about the key the
                    // predicate must pin).
                    return Err(unexpected_token_after_statement());
                }
                self.required_where_clause()?
            }
        };
        let returning = self.returning()?;
        Ok(UpdateStatement {
            table,
            clauses,
            filter,
            returning,
        })
    }

    /// Whether the `FROM` clause just read opens a WRITE: an action clause stands after
    /// the source it names, on whichever side of the predicate the statement states it.
    ///
    /// The cursor is left exactly where it was, so the statement is read once, by
    /// [`Self::update`], whichever this answers.
    fn opens_a_from_first_write(&mut self) -> bool {
        let at = self.at;
        let aliased = self.aliased;
        // The markers a probe READS are markers the statement has not bound yet: the count
        // of bound parameters is restored with the cursor, so the one read below is the
        // parse's own ("the parameters for the PartiQL statement" are counted against the
        // statement that runs).
        let used = self.used_parameters;
        let mut opens = self.write_target(TargetBinding::Bound).is_ok();
        if opens && !(self.peek_word("set") || self.peek_word("remove")) {
            // A predicate before the actions is the other order this form may come in;
            // text whose predicate does not read at all states no action after it either,
            // and is left to the defect the whole text earns.
            opens = self.where_clause().is_ok()
                && (self.peek_word("set") || self.peek_word("remove"));
        }
        self.at = at;
        self.aliased = aliased;
        self.used_parameters = used;
        opens
    }

    /// `DELETE FROM source WHERE predicate [RETURNING values]`.
    fn delete(&mut self) -> Result<DeleteStatement, RequestError> {
        self.expect_clause_word("from")?;
        let source = self.read_source()?;
        let table = source.table;
        if source.index.is_some() {
            // A `DELETE` addresses an item THROUGH the source it names, and an index holds
            // a projection of a table's items rather than items of its own, so a qualified
            // source asks for the removal through an index — the same ask an `UPDATE`'s
            // qualified target states, and the same fixed sentence
            // ([`unsupported_on_an_index`]).
            return Err(unsupported_on_an_index());
        }
        let filter = self.required_where_clause()?;
        let returning = self.returning()?;
        if let Some(values) = returning.filter(|values| !values.allowed_in_a_delete()) {
            return Err(invalid_returning_clause(values.as_clause()));
        }
        Ok(DeleteStatement {
            table,
            filter,
            returning,
        })
    }

    /// The source a `FROM` clause names — a `SELECT`'s and a `DELETE`'s: `table` or
    /// `table.index`, either part quoted or bare.
    ///
    /// The clause's source is one TERM of the language, and that it NAME a table is this
    /// dialect's own requirement rather than the grammar's: a term that is no name — a
    /// literal — is READ here, together with the binding that may follow it
    /// ([`Self::read_table_alias`]), and the statement is refused once the whole text has
    /// parsed: for the BINDING where it states one ([`aliasing_unsupported`]), and
    /// otherwise for the name the term is not ([`Self::source_defect`]). So a statement
    /// whose source is a literal with a name after it — which is how the language reads a
    /// name spelled unquoted that may not stand unquoted — states a binding, and that is
    /// what it is told. Text that spells NOTHING at all where that term belongs is the other
    /// side of the same fact about the position ([`Self::states_a_from_source`]).
    fn read_source(&mut self) -> Result<StatementSource, RequestError> {
        self.states_a_from_source()?;
        let opens_at = self.at;
        let table = match self.source_table_component() {
            Ok(component) => component,
            Err(refusal) => {
                // The term is read from where the clause opens it, whatever of it the
                // name that was required there read before failing.
                self.at = opens_at;
                if !matches!(self.peek(), Some(Token::Number(_) | Token::Text(_))) {
                    return Err(refusal);
                }
                self.at += 1;
                // The source names no table, so the name every later clause of the
                // statement would be resolved against is the empty one: the statement is
                // refused for the source it states (or for its binding) before anything
                // is resolved.
                self.source_defect = Some(unexpected_from_source());
                String::new()
            }
        };
        let index = if self.accept(&Token::Dot) {
            Some(self.path_component()?)
        } else {
            None
        };
        // A source path names a table and, for a read, one index of it: a further
        // component names nothing this store holds.
        if self.peek() == Some(&Token::Dot) {
            return Err(RequestError::Validation(
                FROM_PATH_ARITY_MESSAGE.to_string(),
            ));
        }
        // The source of the clause is one EXPRESSION of the language, which carries on
        // across its binary value operators ([`Self::at_value_operator`]): a source
        // continued by one is that expression and names no table, whatever its first
        // operand reads as. It is read whole here so the binding that may follow it is
        // read as well, which is what text spelling a name no name may be spelled with —
        // a name carrying one of those operators — reads as in the language.
        let mut source = StatementSource { table, index };
        while self.at_value_operator() {
            let operator_at = self.at;
            self.at += 1;
            if !self.read_query_term() {
                // The operand the operator introduces does not read, so the text is no
                // expression: the operator belongs to nothing, and the statement is left
                // to the defect its own text earns.
                self.at = operator_at;
                break;
            }
            self.source_defect = Some(unexpected_from_source());
            source = StatementSource {
                table: String::new(),
                index: None,
            };
        }
        self.read_table_alias();
        Ok(source)
    }

    /// One component of a source path: a name, never the empty one
    /// ([`empty_path_component`]).
    fn path_component(&mut self) -> Result<String, RequestError> {
        let component = self.identifier()?;
        if component.is_empty() {
            return Err(empty_path_component());
        }
        Ok(component)
    }

    /// Where the source a `FROM` clause names BELONGS, which is a position the statement
    /// states a TERM at: text that RUNS OUT there spells no term at all — there is nothing
    /// standing at the position to be the wrong kind of thing — so the clause reports the
    /// term the grammar has none of ([`ParseDefect::UnexpectedTerm`]), exactly as the
    /// predicate position a `WHERE` introduces does. A token that IS there and is no NAME is
    /// the other case: the source is read whole and refused for the name it is not
    /// ([`Self::source_defect`], [`Self::path_component`]).
    fn states_a_from_source(&mut self) -> Result<(), RequestError> {
        if self.at_end() {
            return Err(statement_parse_error(ParseDefect::UnexpectedTerm));
        }
        Ok(())
    }

    /// The TABLE component of a `FROM` clause's source path: the first component the clause
    /// names.
    ///
    /// A bare word that spells a reserved word of the dialect is no name there, and this one
    /// position reports the NAME it required ([`ParseDefect::Identifier`]) rather than the
    /// keyword the word spells — which is what a name position inside the statement's own
    /// clauses reports (a projection item, a path in a predicate, the attribute an assignment
    /// names, the INDEX component beside this one: [`Self::identifier`] words those through
    /// [`unexpected_word`]). A word that spells one of the language's OPERATORS is the operator
    /// it is wherever it stands, this position included, so that half is left to the reader
    /// below.
    ///
    /// Nothing about the language distinguishes the two groups of name position — the same
    /// reserved set, a different sentence — so the position that states this one asks for it
    /// here.
    fn source_table_component(&mut self) -> Result<String, RequestError> {
        self.refuse_a_reserved_word_as_a_simple_path()?;
        self.path_component()
    }

    /// Refuse a reserved word standing at the head of a SIMPLE PATH: the paths the grammar
    /// reads as one — the source a clause reads, the target a write names, the attribute an
    /// assignment or a `REMOVE` names — each name an object the statement acts ON rather than
    /// a term of an expression, so a word that spells a keyword of the dialect there is
    /// reported as the NAME the position required ([`ParseDefect::Identifier`]) and not as the
    /// keyword the word spells, which is what an expression position reports
    /// ([`Self::identifier`], through [`unexpected_word`]).
    ///
    /// A word that spells one of the language's OPERATORS is the operator it is wherever it
    /// stands, this position included, so that half is left to the reader the caller goes on
    /// to.
    fn refuse_a_reserved_word_as_a_simple_path(&mut self) -> Result<(), RequestError> {
        let reserved = match self.peek() {
            Some(token @ Token::Word(word)) => {
                is_statement_keyword(word) && !is_operator_token(token)
            }
            _ => false,
        };
        if reserved {
            return Err(statement_parse_error(ParseDefect::Identifier));
        }
        Ok(())
    }

    /// One document path standing where the grammar reads a SIMPLE PATH: the attribute an
    /// assignment or a `REMOVE` names ([`Self::refuse_a_reserved_word_as_a_simple_path`] is the
    /// one rule that position adds to [`Self::path`]).
    fn simple_path(&mut self) -> Result<StatementPath, RequestError> {
        self.refuse_a_reserved_word_as_a_simple_path()?;
        self.path()
    }

    /// The target a write names DIRECTLY — an `INSERT`'s `INTO` and an `UPDATE`'s own
    /// source: the components of the path, and the position of the token the path opens
    /// at.
    ///
    /// The path is READ whole, qualifier included, so a statement whose target carries one
    /// is refused for the target rather than for the token after it, and the position that
    /// comes back is where the path OPENS ([`Position`]). WHICH refusal that is belongs to
    /// the verb ([`StatementParser::insert`], [`StatementParser::update`]).
    fn write_target(&mut self, binding: TargetBinding) -> Result<(Vec<String>, Position), RequestError> {
        let opens_at = self.position();
        // The target is a SIMPLE PATH, so a reserved word standing at its head is reported as
        // the name the position required
        // ([`Self::refuse_a_reserved_word_as_a_simple_path`]).
        self.refuse_a_reserved_word_as_a_simple_path()?;
        let mut components = vec![self.path_component()?];
        while self.accept(&Token::Dot) {
            components.push(self.path_component()?);
        }
        if components.len() == 1 {
            match binding {
                // The clause binds a name where the grammar gives it a position, and the
                // statement is refused for the binding once it has parsed whole
                // ([`aliasing_unsupported`]).
                TargetBinding::Bound => self.read_table_alias(),
                // The clause names its target and nothing else, so a name standing after it
                // is a token after the one expression the clause states — the defect the
                // statement is refused with ([`ParseDefect::TrailingToken`]).
                TargetBinding::None => {
                    if self.at_table_binding() {
                        return Err(statement_parse_error(ParseDefect::TrailingToken));
                    }
                }
            }
        }
        Ok((components, opens_at))
    }

    /// The ONE table the clause a write names its target in may spell — an `INSERT`'s
    /// `INTO`.
    ///
    /// Such a clause names WHERE the item goes and nothing else, so a path of two
    /// components is refused with the positioned single-table sentence
    /// ([`single_table_in_data_manipulation`]), at the token the path opens with, and a
    /// longer one is past what any source path may spell at all, which is the arity
    /// sentence a read's source earns too ([`FROM_PATH_ARITY_MESSAGE`]).
    fn one_table_in_clause(components: &[String], at: Position) -> Result<String, RequestError> {
        match components {
            [table] => Ok(table.clone()),
            [_, _] => Err(single_table_in_data_manipulation(at)),
            _ => Err(RequestError::Validation(
                FROM_PATH_ARITY_MESSAGE.to_string(),
            )),
        }
    }

    /// Read the ALIAS a statement binds to the table it has just named, when it states
    /// one, and remember that it did.
    ///
    /// A binding is `AS name`, or the same name with the keyword left out. An alias is a
    /// NAME, so a bare word that spells one of the dialect's keywords
    /// ([`is_statement_keyword`]) binds nothing — it is the keyword it spells, whether
    /// that is a clause this statement carries on with or a clause of the language this
    /// surface does not serve ([`StatementParser::unsupported_clause`]) — while a
    /// `"quoted"` name, which is never a keyword, binds the table. The binding is part of
    /// the grammar and is therefore READ rather than refused here: a statement that does
    /// not parse past it earns its own parse defect, and one that parses whole is refused
    /// for the binding ([`aliasing_unsupported`], applied once the statement is read).
    fn read_table_alias(&mut self) {
        if self.accept_word("as") {
            self.aliased = true;
            // The name the binding states, when it states one: text that is no name
            // leaves the statement to fail on its own defect.
            if matches!(self.peek(), Some(Token::Word(_) | Token::Quoted(_))) {
                self.at += 1;
            }
            return;
        }
        if self.binds_a_name() {
            self.aliased = true;
            self.at += 1;
        }
    }

    /// Whether a BINDING stands at this position: the keyword that opens one, or the name a
    /// binding spelled without it states.
    ///
    /// Asked by the clause of a WRITE, which has no binding position of its own
    /// ([`Self::write_target`]), so what stands there is read rather than bound.
    fn at_table_binding(&self) -> bool {
        self.peek_word("as") || self.binds_a_name()
    }

    /// Whether the token at this position is the NAME a binding spelled without its keyword
    /// states: a bare word that spells no keyword of the dialect, or a `"quoted"` name, which
    /// is never a keyword.
    fn binds_a_name(&self) -> bool {
        match self.peek() {
            Some(Token::Word(word)) => !is_statement_keyword(word),
            Some(Token::Quoted(_)) => true,
            _ => false,
        }
    }

    /// `RETURNING (ALL | MODIFIED) (OLD | NEW) *`.
    fn returning(&mut self) -> Result<Option<ReturnedValues>, RequestError> {
        if !self.accept_word("returning") {
            return Ok(None);
        }
        let modified = if self.accept_word("all") {
            false
        } else {
            self.expect_word("modified")?;
            true
        };
        let new = if self.accept_word("old") {
            false
        } else {
            self.expect_word("new")?;
            true
        };
        self.expect(&Token::Star)?;
        Ok(Some(match (modified, new) {
            (false, false) => ReturnedValues::AllOld,
            (true, false) => ReturnedValues::ModifiedOld,
            (false, true) => ReturnedValues::AllNew,
            (true, true) => ReturnedValues::ModifiedNew,
        }))
    }

    /// `SET path = expression`, where the expression is one operand, two joined by
    /// `+` or `-`, or one of the documented functions.
    ///
    /// The clause assigns the document the target path names, so a refusal about a token
    /// standing where the assigned value belongs reports that document, and a refusal about
    /// the value itself the path it is held under ([`ValuePosition`]) — the same place an
    /// `INSERT` writing the identical value under the identical attribute reports.
    fn assignment(&mut self) -> Result<UpdateClause, RequestError> {
        let path = self.simple_path()?;
        let document = path.document().to_string();
        self.expect(&Token::Compare(CompareOp::Equal))?;
        // `set_add` and `set_delete` are the statement forms of the ADD and DELETE
        // update actions, so they are whole clauses rather than values.
        for (function, is_add) in [("set_add", true), ("set_delete", false)] {
            if self.peek_word(function) && self.tokens.get(self.at + 1) == Some(&Token::Open) {
                // Where the statement spells the CALL, read before the parse steps into
                // it, which is what a refusal about its arity reports
                // ([`exactly_two_arguments`]).
                let opens_at = self.position();
                self.at += 2;
                if self.peek() == Some(&Token::Close) {
                    return Err(exactly_two_arguments(function, opens_at));
                }
                // The FIRST argument of such a call is the attribute the clause assigns, so
                // anything else standing there — another path, or a value that is no path at
                // all — is the one fact the refusal states
                // ([`first_argument_must_equal_assignment`]), whichever of the two it was: the
                // call names a change of something the clause does not write.
                if !self.starts_path() {
                    return Err(first_argument_must_equal_assignment(function, opens_at));
                }
                // Where the call names the attribute it changes, read before the path is: a
                // refusal about the MEMBERS that attribute would be changed by reports that
                // attribute ([`second_argument_must_be_a_set`]).
                let target_at = self.position();
                let target = self.path()?;
                if target != path {
                    return Err(first_argument_must_equal_assignment(function, opens_at));
                }
                if !self.accept(&Token::Comma) {
                    return Err(exactly_two_arguments(function, opens_at));
                }
                let position = self.assigned_value_position(&document);
                let value = self.value_in(&position)?;
                if !matches!(
                    value,
                    AttributeValue::Ss(_) | AttributeValue::Ns(_) | AttributeValue::Bs(_)
                ) {
                    return Err(second_argument_must_be_a_set(function, target_at));
                }
                if !self.accept(&Token::Close) {
                    return Err(exactly_two_arguments(function, opens_at));
                }
                return Ok(if is_add {
                    UpdateClause::Add(path, value)
                } else {
                    UpdateClause::Delete(path, value)
                });
            }
        }
        let position = self.assigned_value_position(&document);
        let left = self.set_operand(&position)?;
        self.refuse_unsupported_update_operator()?;
        if self.accept(&Token::Plus) {
            self.check_infix_right_hand_side()?;
            let position = self.assigned_value_position(&document);
            let right = self.set_operand(&position)?;
            self.refuse_unsupported_update_operator()?;
            return Ok(UpdateClause::Set(path, SetExpression::Sum(left, right)));
        }
        if self.accept(&Token::Minus) {
            self.check_infix_right_hand_side()?;
            let position = self.assigned_value_position(&document);
            let right = self.set_operand(&position)?;
            self.refuse_unsupported_update_operator()?;
            return Ok(UpdateClause::Set(
                path,
                SetExpression::Difference(left, right),
            ));
        }
        Ok(UpdateClause::Set(path, SetExpression::Single(left)))
    }

    /// Whether the parser stands at a `,` that joins a FURTHER assignment to the one just
    /// read, which is what a `SET` clause's list is separated by.
    ///
    /// A further assignment opens with the document path it assigns, so the comma joins one
    /// when the token past it opens a path ([`Self::starts_path`]) that is no keyword of the
    /// dialect ([`is_statement_keyword`]): a keyword there opens the next clause or the
    /// predicate instead, which is text standing past the complete action list and is read as
    /// the token past an expression it is. The comma is left UNCONSUMED when it joins no
    /// assignment, so that reading is reported at the comma itself.
    fn comma_joins_an_assignment(&self) -> bool {
        if self.peek() != Some(&Token::Comma) {
            return false;
        }
        match self.tokens.get(self.at + 1) {
            Some(Token::Quoted(_)) => true,
            Some(Token::Word(word)) => !is_statement_keyword(word),
            _ => false,
        }
    }

    /// Where the value a `SET` clause assigns stands, where `assigned` is the attribute the
    /// clause assigns ([`StatementPath::document`]).
    ///
    /// The value is HELD UNDER that attribute either way; a COLLECTION is stepped into, so
    /// its members stand inside it. The same reading a tuple's entries are stepped into
    /// under ([`ValuePosition::member`]), so an `INSERT` and an `UPDATE` writing the
    /// identical value report the identical place.
    fn assigned_value_position<'n>(&self, assigned: &'n str) -> ValuePosition<'n> {
        let nested = matches!(
            self.peek(),
            Some(Token::OpenBrace | Token::OpenBracket | Token::OpenBag)
        );
        ValuePosition::ROOT.member(assigned, nested)
    }

    /// Refuse an arithmetic operator standing where a `SET` clause has just read an
    /// operand: the clause joins two operands with `+` or `-` and applies no other
    /// arithmetic, so the statement is told WHICH operator it asked for
    /// ([`unsupported_update_operator`]) rather than refused for the clause that then
    /// does not read.
    fn refuse_unsupported_update_operator(&self) -> Result<(), RequestError> {
        match self.peek() {
            Some(Token::Star) => Err(unsupported_update_operator("*")),
            Some(Token::Slash) => Err(unsupported_update_operator("/")),
            _ => Ok(()),
        }
    }

    /// One operand of a `SET`: `list_append`, a path, or a value standing where `position`
    /// says.
    fn set_operand(
        &mut self,
        position: &ValuePosition<'_>,
    ) -> Result<AssignmentOperand, RequestError> {
        if self.peek_word("list_append") && self.tokens.get(self.at + 1) == Some(&Token::Open) {
            let opens_at = self.position();
            self.at += 2;
            let (left, right) = self.nested(|parser| {
                let left = parser.set_operand(position)?;
                if !parser.accept(&Token::Comma) {
                    return Err(exactly_two_arguments("list_append", opens_at));
                }
                let right = parser.set_operand(position)?;
                Ok((left, right))
            })?;
            if !self.accept(&Token::Close) {
                return Err(exactly_two_arguments("list_append", opens_at));
            }
            return Ok(AssignmentOperand::ListAppend(Box::new(left), Box::new(right)));
        }
        if self.starts_path() {
            return Ok(AssignmentOperand::Path(self.path()?));
        }
        Ok(AssignmentOperand::Value(self.value_in(position)?))
    }

    /// `WHERE predicate`, when the statement states one.
    fn where_clause(&mut self) -> Result<Option<Predicate>, RequestError> {
        if !self.accept_word("where") {
            return Ok(None);
        }
        self.disjunction().map(Some)
    }

    /// The `WHERE` an `UPDATE` or a `DELETE` must state: both are singleton writes,
    /// addressed by the primary key the predicate pins, so a statement that states no
    /// clause at all pins no key either.
    fn required_where_clause(&mut self) -> Result<Predicate, RequestError> {
        self.where_clause()?
            .ok_or_else(|| RequestError::Validation(MANDATORY_KEY_EQUALITY_MESSAGE.to_string()))
    }

    fn disjunction(&mut self) -> Result<Predicate, RequestError> {
        let mut branches = vec![self.conjunction()?];
        while self.accept_word("or") {
            self.check_infix_right_hand_side()?;
            branches.push(self.conjunction()?);
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Predicate::Any(branches)
        })
    }

    fn conjunction(&mut self) -> Result<Predicate, RequestError> {
        let mut branches = vec![self.negation()?];
        while self.accept_word("and") {
            self.check_infix_right_hand_side()?;
            branches.push(self.negation()?);
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Predicate::All(branches)
        })
    }

    /// Hold the INFIX operator the parse has just read to the expression it relates its
    /// left side to: text that STOPS there states no right-hand side at all, which is what
    /// the refusal says ([`ParseDefect::InfixRightHandSide`]) rather than naming a token
    /// there is none of.
    ///
    /// Asked of every infix operator of the predicate grammar — the two boolean connectives
    /// and the comparisons — because what is missing is the same thing in each case: the
    /// operator's right operand. A token that IS there and the grammar cannot admit is the
    /// term (or the keyword) it is, reported where the parse stops at it
    /// ([`unexpected_token`]).
    fn check_infix_right_hand_side(&self) -> Result<(), RequestError> {
        if self.peek().is_some() {
            return Ok(());
        }
        Err(statement_parse_error(ParseDefect::InfixRightHandSide))
    }

    fn negation(&mut self) -> Result<Predicate, RequestError> {
        if self.accept_word("not") {
            let inner = self.nested(Self::negation)?;
            return Ok(Predicate::Not(Box::new(inner)));
        }
        self.primary()
    }

    /// One predicate: a term of the predicate grammar, and the BOOLEAN comparison a
    /// statement may state it in ([`Self::compared_with_truth`]).
    fn primary(&mut self) -> Result<Predicate, RequestError> {
        let held = self.predicate_term()?;
        self.compared_with_truth(held)
    }

    /// The predicate `held`, as the comparison against a boolean literal the statement
    /// carries on with states it — and `held` itself where it states none.
    ///
    /// A predicate IS a boolean value of this language, so a clause may state one by
    /// comparing it with another boolean rather than on its own: `begins_with(a, 'x') =
    /// TRUE` selects the items `begins_with(a, 'x')` selects, `= FALSE` the items it does
    /// not, and `<>` states each the other way round. The predicate's own meaning is
    /// untouched either way — the comparison only says WHICH outcome the clause selects —
    /// so it is kept as the predicate it already is, negated where the comparison asks for
    /// the outcome it does not state. Only the two equality operators compare booleans;
    /// an ORDERING of them is no comparison the predicate grammar reads, and the operand
    /// has to be the literal itself, so a comparison against anything else is left to the
    /// grammar that reads it.
    fn compared_with_truth(&mut self, held: Predicate) -> Result<Predicate, RequestError> {
        let equality = match self.peek() {
            Some(Token::Compare(CompareOp::Equal)) => true,
            Some(Token::Compare(CompareOp::NotEqual)) => false,
            _ => return Ok(held),
        };
        let Some(truth) = self.boolean_literal_at(self.at + 1) else {
            return Ok(held);
        };
        self.at += 2;
        Ok(if truth == equality {
            held
        } else {
            Predicate::Not(Box::new(held))
        })
    }

    /// The boolean the token `at` spells, and `None` for every other token — the two
    /// keyword literals of the language, matched without regard to case the way every
    /// keyword of this dialect is.
    fn boolean_literal_at(&self, at: usize) -> Option<bool> {
        let Some(Token::Word(word)) = self.tokens.get(at) else {
            return None;
        };
        for (keyword, truth) in [("true", true), ("false", false)] {
            if word.eq_ignore_ascii_case(keyword) {
                return Some(truth);
            }
        }
        None
    }

    /// One term of the predicate grammar: a parenthesised predicate, a call to one of the
    /// boolean functions, a type test, a `BETWEEN`, a membership or a comparison.
    fn predicate_term(&mut self) -> Result<Predicate, RequestError> {
        if self.accept(&Token::Open) {
            let inner = self.nested(Self::disjunction)?;
            self.expect(&Token::Close)?;
            return Ok(inner);
        }
        // The documented boolean functions are predicates in their own right.
        if self.tokens.get(self.at + 1) == Some(&Token::Open) {
            for function in BOOLEAN_FUNCTIONS {
                if self.peek_word(function) {
                    self.at += 2;
                    let path = self.function_path(function)?;
                    // How many operands the function takes, which is what the count in a
                    // refusal is read against.
                    let arity = if matches!(
                        function,
                        "attribute_exists" | "attribute_not_exists"
                    ) {
                        1
                    } else {
                        2
                    };
                    let predicate = match function {
                        "attribute_exists" => Predicate::Exists(path, true),
                        "attribute_not_exists" => Predicate::Exists(path, false),
                        _ => {
                            self.expect_operand(function, 1)?;
                            let operand = self.operand()?;
                            match function {
                                "begins_with" => {
                                    check_statement_begins_with_operand(&operand)?;
                                    Predicate::BeginsWith(path, operand)
                                }
                                "contains" => Predicate::Contains(path, operand),
                                _ => {
                                    check_statement_type_name(&operand)?;
                                    Predicate::AttributeType(path, operand)
                                }
                            }
                        }
                    };
                    self.expect_call_close(function, arity)?;
                    return Ok(predicate);
                }
            }
        }
        // Where the statement spells the operand this predicate OPENS with, which is the
        // position a refusal about the whole predicate reports ([`Position`]).
        let opens_at = self.position();
        let left = self.operand()?;
        if self.accept_word("is") {
            let negated = self.accept_word("not");
            let PredicateOperand::Path(path) = left else {
                return Err(statement_refused(
                    "IS NULL, IS MISSING and IS <type> read an attribute of the item",
                ));
            };
            if self.accept_word("null") {
                return Ok(Predicate::IsNull(path, !negated));
            }
            if self.accept_word("missing") {
                return Ok(Predicate::IsMissing(path, !negated));
            }
            let holds = self.type_name_predicate(path, opens_at)?;
            return Ok(if negated {
                Predicate::Not(Box::new(holds))
            } else {
                holds
            });
        }
        let negated = self.accept_word("not");
        if self.accept_word("between") {
            let low = self.operand()?;
            self.expect_word("and")?;
            let high = self.operand()?;
            check_scalar_operands("BETWEEN", [&left, &low, &high])?;
            let between = Predicate::Between(left, low, high);
            return Ok(if negated {
                Predicate::Not(Box::new(between))
            } else {
                between
            });
        }
        if self.accept_word("in") {
            let closing = if self.accept(&Token::Open) {
                Token::Close
            } else {
                self.expect(&Token::OpenBracket)?;
                Token::CloseBracket
            };
            let mut candidates = Vec::new();
            loop {
                candidates.push(self.operand()?);
                if !self.accept(&Token::Comma) {
                    break;
                }
            }
            self.expect(&closing)?;
            let membership = Predicate::In(left, candidates);
            return Ok(if negated {
                Predicate::Not(Box::new(membership))
            } else {
                membership
            });
        }
        if negated {
            return Err(unexpected_token(self.peek()));
        }
        let Some(Token::Compare(operator)) = self.peek().cloned() else {
            return Err(unexpected_token(self.peek()));
        };
        self.at += 1;
        self.check_infix_right_hand_side()?;
        let right = self.operand()?;
        check_relational_operands(operator, &left, &right)?;
        Ok(Predicate::Compare(left, operator, right))
    }

    /// What a query form that is one of the language's OPERATIONS is refused with, when
    /// the text is one rather than an expression of values.
    ///
    /// Text that states none of the data-manipulation verbs is read as the language's
    /// other statement form, one query — and a query whose whole text is one of the
    /// language's OPERATIONS names that operation just as surely as a leading keyword pair
    /// does ([`NON_DML_STATEMENT_OPERATIONS`]), so it is refused as the operation this
    /// surface does not run rather than as a parse defect: the client wrote something the
    /// language spells and is told this surface does not run it.
    ///
    /// The one such form is the TYPE TEST — `operand IS [NOT] <type>`, which the language
    /// states for `NULL` and `MISSING` as well, since both are types of it
    /// ([`IS_OPERATOR_TYPES`]) — read here as the whole of the statement. Inside a `WHERE`
    /// clause the same predicate is part of a statement that DOES manipulate data
    /// ([`Self::type_name_predicate`]), which is where this surface serves it, and the
    /// test is held to the same rule either way at its type POSITION: it must name a type
    /// of the language ([`ParseDefect::TypeName`]). `None` is text that is no type test,
    /// which keeps the defect its own parse stopped at ([`Self::query_defect`]).
    ///
    /// A LOOK, like [`Self::query_defect`]: the cursor is put back, because what the text
    /// is refused with is decided before anything is read from it again.
    fn query_type_test(&mut self) -> Option<RequestError> {
        let (opened_at, used) = (self.at, self.used_parameters);
        let outcome = self.read_type_test();
        self.at = opened_at;
        self.used_parameters = used;
        outcome
    }

    /// Whether the text reads as ONE type test, and what such a test is refused with.
    ///
    /// A statement that IS the test names an operation this surface does not run, so that
    /// is what it is told whichever type it tests for: the operation is not served, so
    /// nothing of it is validated beyond reading a type at the type position. The TYPE is
    /// held to what the operator takes where the test is part of a statement that does
    /// manipulate data ([`Self::type_name_predicate`]), which is the only place the
    /// operator runs.
    fn read_type_test(&mut self) -> Option<RequestError> {
        if self.operand().is_err() || !self.accept_word("is") {
            return None;
        }
        self.accept_word("not");
        if self.read_type_name().is_none() {
            return Some(statement_parse_error(ParseDefect::TypeName));
        }
        // The `;` that ends a query is part of no expression, so a query terminated by one
        // is still the whole of the text ([`Self::query_defect`] reads it the same way);
        // text that CARRIES ON past the test is no bare type test, so it keeps the defect
        // its own parse stops at.
        (self.at_end() || self.peek() == Some(&Token::Semicolon))
            .then(|| unsupported_statement_operation(IS_TYPE_OPERATION))
    }

    /// The TYPE the statement names at this position: the language's name for it, and the
    /// attribute types it names when the `IS` operator takes it
    /// ([`IS_OPERATOR_TYPES`]). `None` for a word that names no type of the language.
    ///
    /// The type is CONSUMED when it is one, the second keyword of a two-word spelling
    /// included — and such a pair names the type the PAIR names
    /// ([`TWO_WORD_TYPE_NAMES`]).
    fn read_type_name(&mut self) -> Option<(&'static str, Option<&'static [&'static str]>)> {
        let Some(Token::Word(word)) = self.peek().cloned() else {
            return None;
        };
        let mut named = statement_type_node_name(&word)?;
        self.at += 1;
        for (first, second, paired) in TWO_WORD_TYPE_NAMES {
            if word.eq_ignore_ascii_case(first) && self.accept_word(second) {
                named = paired;
            }
        }
        Some((named, is_operator_codes(&word)))
    }

    /// `path IS <typeName>`: whether the stored attribute is of the TYPE the statement
    /// names.
    ///
    /// The type predicate of the language, over the types its `IS` operator takes
    /// ([`IS_OPERATOR_TYPES`]): it reads the type of what the item holds at that path,
    /// which is exactly what `attribute_type` reads, so the clause is the same predicate
    /// and has the same one implementation — a name that stands for several stored types
    /// is the disjunction of them. A type the language spells that the operator does not
    /// take is refused naming both ([`unsupported_is_type`]), and a word that is no type
    /// of the language is refused for the position it stands at.
    fn type_name_predicate(
        &mut self,
        path: StatementPath,
        opens_at: Position,
    ) -> Result<Predicate, RequestError> {
        let Some((named, codes)) = self.read_type_name() else {
            return Err(statement_parse_error(ParseDefect::TypeName));
        };
        let Some(codes) = codes else {
            return Err(unsupported_is_type(named, opens_at));
        };
        let mut branches: Vec<Predicate> = codes
            .iter()
            .map(|code| {
                Predicate::AttributeType(
                    path.clone(),
                    PredicateOperand::Value(AttributeValue::S((*code).to_string())),
                )
            })
            .collect();
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Predicate::Any(branches)
        })
    }

    /// One comparison operand: `size(path)`, a path, or a value.
    ///
    /// `MISSING` is read here and refused ([`MISSING_COMPARISON_MESSAGE`]): an operand
    /// position belongs to a comparison — a relational operator, a `BETWEEN`, a
    /// membership, a boolean call — and the absence of an attribute is read by the type
    /// test alone, so the keyword standing here asks for a comparison no operator decides.
    fn operand(&mut self) -> Result<PredicateOperand, RequestError> {
        if self.peek_word("missing") {
            return Err(RequestError::Validation(
                MISSING_COMPARISON_MESSAGE.to_string(),
            ));
        }
        if self.peek_word("size") && self.tokens.get(self.at + 1) == Some(&Token::Open) {
            self.at += 2;
            let path = self.function_path("size")?;
            self.expect_call_close("size", 1)?;
            return Ok(PredicateOperand::Size(path));
        }
        if self.starts_path() {
            return Ok(PredicateOperand::Path(self.path()?));
        }
        Ok(PredicateOperand::Value(self.value()?))
    }

    /// Whether the next token opens a document path rather than a value: a quoted
    /// identifier always does, and a bare word does unless it spells one of the
    /// keyword literals.
    fn starts_path(&self) -> bool {
        match self.peek() {
            Some(Token::Quoted(_)) => true,
            Some(Token::Word(word)) => !["null", "missing", "true", "false"]
                .iter()
                .any(|literal| word.eq_ignore_ascii_case(literal)),
            _ => false,
        }
    }

    /// One item of a `SELECT`'s projection: a path into the item, and the name the list
    /// reports it under.
    ///
    /// A projection names paths into the item, and the language's grammar also reads a
    /// CALL there: the call is read whole and kept as the item it is
    /// ([`ProjectionItem::NotAPath`]), so the statement is refused for it only once its
    /// source has been resolved — whether or not the dialect defines the function called,
    /// because what is wrong is the component rather than the call.
    fn projection_item(&mut self) -> Result<ProjectionItem, RequestError> {
        if self.tokens.get(self.at + 1) == Some(&Token::Open)
            && matches!(self.peek(), Some(Token::Word(_)))
        {
            let at = self.position();
            self.skip_call()?;
            // The binding a call may carry is read as part of the grammar too, so the
            // statement still parses whole and is refused for the component.
            if self.accept_word("as") {
                self.identifier()?;
            }
            return Ok(ProjectionItem::NotAPath(at));
        }
        let path = self.path()?;
        let alias = if self.accept_word("as") {
            Some(self.identifier()?)
        } else {
            None
        };
        Ok(ProjectionItem::Path { path, alias })
    }

    /// Read one CALL whole — its name, its `(` and everything up to the `)` that closes
    /// it — so the statement around it still parses.
    ///
    /// The walk is a COUNT over the tokens already read, not a recursion, so a call nested
    /// inside a call is read without the parser's stack growing with the caller's text;
    /// a call the statement never closes runs out of tokens and is refused as the term the
    /// parse stopped at.
    fn skip_call(&mut self) -> Result<(), RequestError> {
        self.at += 2;
        let mut depth = 1usize;
        while depth > 0 {
            match self.bump()? {
                Token::Open => depth += 1,
                Token::Close => depth -= 1,
                _ => {}
            }
        }
        Ok(())
    }

    /// One document path: an attribute name, then the `.name` and `[index]` steps
    /// into it.
    fn path(&mut self) -> Result<StatementPath, RequestError> {
        // A name the statement CALLS is a function, not a path. Every function this
        // dialect defines is read where the grammar admits it — before a path is read —
        // so a call that reaches here is either a function the dialect does not define,
        // or one of its own standing where only a name may stand, which is no name.
        if self.tokens.get(self.at + 1) == Some(&Token::Open) {
            if let Some(Token::Word(name)) = self.peek() {
                if is_defined_function(name) {
                    return Err(statement_parse_error(ParseDefect::Identifier));
                }
                let name = name.clone();
                return Err(unrecognized_function(&name, self.position()));
            }
        }
        let mut segments = vec![PathSegment::Name(self.identifier()?)];
        loop {
            if segments.len() > MAX_STATEMENT_DEPTH {
                return Err(statement_refused(&format!(
                    "a document path may hold at most {MAX_STATEMENT_DEPTH} steps"
                )));
            }
            if self.accept(&Token::Dot) {
                segments.push(PathSegment::Name(self.dot_component()?));
                continue;
            }
            if self.accept(&Token::OpenBracket) {
                let negative = self.accept(&Token::Minus);
                // Where the INDEX itself is spelled: a refusal about it reports the token
                // that states the position, with that token's own width
                // ([`list_index_out_of_range`]).
                let at = self.position();
                let Token::Number(lexeme) = self.bump()?.clone() else {
                    return Err(statement_parse_error(ParseDefect::UnexpectedTerm));
                };
                // A step into a list addresses a POSITION, which is a whole number: a
                // lexeme spelling anything else is no index the grammar admits there,
                // while one that IS a whole number and still addresses no position —
                // negative, or past what a position can be — is refused as the range it
                // is outside ([`list_index_out_of_range`]).
                if lexeme.contains(['.', 'e', 'E']) {
                    return Err(statement_parse_error(ParseDefect::UnexpectedTerm));
                }
                let Some(index) = lexeme.parse::<usize>().ok().filter(|_| !negative) else {
                    let spelled = if negative {
                        format!("-{lexeme}")
                    } else {
                        lexeme
                    };
                    return Err(list_index_out_of_range(&spelled, at));
                };
                self.expect(&Token::CloseBracket)?;
                segments.push(PathSegment::Index(index));
                continue;
            }
            break;
        }
        Ok(StatementPath { segments })
    }

    /// One value the statement carries: a literal, a collection of literals, or a
    /// `?` marker standing for one `Parameters` entry, standing in the statement's own
    /// document — a clause that assigns a NAMED attribute states its own ([`Self::value_in`]).
    fn value(&mut self) -> Result<AttributeValue, RequestError> {
        self.value_in(&ValuePosition::ROOT)
    }

    /// The same, for a value standing where `position` says.
    fn value_in(&mut self, position: &ValuePosition<'_>) -> Result<AttributeValue, RequestError> {
        let value = self.raw_value(position)?;
        // A value a statement carries is held to the same rules a stored one is: the
        // documented nesting depth and this emulator's ceiling on a collection's
        // members. A set the statement SPELLS names its members BARE where a refusal echoes
        // the collection, which is the rendering this surface's own text is observed to be
        // refused in — a set handed over as a `Parameters` entry keeps the quoted rendering,
        // and is held to these rules before the text is read at all
        // ([`parse_statement`]).
        check_statement_value_as("Statement", &value, DuplicateCollectionForm::Bare)?;
        Ok(value)
    }

    /// One value as the statement spells it, standing where `position` says — which is what
    /// a refusal about it reports: by its PATH for a number outside the stored domain, and by
    /// the KEY of the document holding it for a token standing where a value belongs.
    fn raw_value(&mut self, position: &ValuePosition<'_>) -> Result<AttributeValue, RequestError> {
        match self.peek().cloned() {
            Some(Token::Text(text)) => {
                self.at += 1;
                Ok(AttributeValue::S(text))
            }
            Some(Token::Number(lexeme)) => {
                self.at += 1;
                Ok(AttributeValue::N(statement_number(&lexeme, position.path())?))
            }
            // An ION literal denotes a value of Ion's own type system, which this surface
            // does not store: the refusal names that TYPE, the document holding it and
            // where the statement spells it ([`ion_literal_unsupported`]). Text the Ion
            // reader cannot read as one value of that type system denotes no value at all,
            // which is the lexical defect the run is ([`ParseDefect::Lexeme`]).
            Some(Token::Ion(text)) => {
                let at = self.position();
                self.at += 1;
                let Some(ion_type) = ion_literal_type(&text) else {
                    return Err(statement_parse_error(ParseDefect::Lexeme));
                };
                Err(ion_literal_unsupported(&ion_type, position.document, at))
            }
            Some(Token::Minus | Token::Plus) => {
                let negative = self.peek() == Some(&Token::Minus);
                self.at += 1;
                // The position of the LITERAL the sign applies to, which is what a refusal
                // about that literal names.
                let at = self.position();
                let Some(Token::Number(lexeme)) = self.peek().cloned() else {
                    return Err(statement_parse_error(ParseDefect::UnexpectedTerm));
                };
                self.at += 1;
                // A DECIMAL spelling negative zero carries a sign the value it denotes does
                // not, so the surface takes no such literal wherever a value belongs
                // ([`negative_zero_decimal_unsupported`]).
                if negative && is_negative_zero_decimal(&lexeme) {
                    return Err(negative_zero_decimal_unsupported(position.document, at));
                }
                let signed = if negative {
                    format!("-{lexeme}")
                } else {
                    lexeme
                };
                Ok(AttributeValue::N(statement_number(&signed, position.path())?))
            }
            Some(Token::Parameter) => {
                self.at += 1;
                let value = self
                    .parameters
                    .get(self.used_parameters)
                    .cloned()
                    .ok_or_else(|| {
                        RequestError::Validation(PARAMETER_COUNT_MESSAGE.to_string())
                    })?;
                self.used_parameters += 1;
                Ok(value)
            }
            Some(Token::OpenBracket) => {
                self.at += 1;
                let members = self.nested_value(|parser| {
                    parser.value_list(&Token::CloseBracket, position)
                })?;
                Ok(AttributeValue::L(members))
            }
            Some(Token::OpenBag) => {
                self.at += 1;
                let members =
                    self.nested_value(|parser| parser.value_list(&Token::CloseBag, position))?;
                set_of(members)
            }
            Some(Token::OpenBrace) => {
                self.at += 1;
                let entries = self.nested_value(|parser| parser.tuple_entries(position))?;
                Ok(AttributeValue::M(entries))
            }
            Some(Token::Word(word)) => {
                if word.eq_ignore_ascii_case("null") {
                    self.at += 1;
                    return Ok(AttributeValue::Null(true));
                }
                if word.eq_ignore_ascii_case("true") {
                    self.at += 1;
                    return Ok(AttributeValue::Bool(true));
                }
                if word.eq_ignore_ascii_case("false") {
                    self.at += 1;
                    return Ok(AttributeValue::Bool(false));
                }
                // A bare word that spells one of the dialect's keywords is the KEYWORD it
                // spells, and the grammar has no place for one here — `MISSING` included,
                // since the comparison that reads the absence of an attribute is refused
                // where an OPERAND is read ([`Self::operand`]) and not where a stored value
                // belongs. Any other unquoted word is a token standing where a value
                // belongs, which denotes no value an item can hold
                // ([`unsupported_value_data_type`]).
                if is_statement_keyword(&word) {
                    return Err(unexpected_token(self.peek()));
                }
                Err(unsupported_value_data_type(
                    &word,
                    position.document,
                    self.position(),
                ))
            }
            // Text that STOPS where a value belongs spells no token at the position at all,
            // and the position admits a TERM: there is nothing there to be the wrong kind of
            // thing, which is the defect [`ParseDefect::UnexpectedTerm`] states. A position
            // that needs a NAME is the other case ([`Self::identifier`]).
            _ => Err(unexpected_token(self.peek())),
        }
    }

    /// The members of a list or bag literal, up to its closing delimiter.
    ///
    /// Each member stands at its own POSITION inside the collection, which is what a
    /// refusal about it names ([`ValuePosition::element`]).
    fn value_list(
        &mut self,
        closing: &Token,
        position: &ValuePosition<'_>,
    ) -> Result<Vec<AttributeValue>, RequestError> {
        let mut members = Vec::new();
        if self.accept(closing) {
            return Ok(members);
        }
        loop {
            members.push(self.raw_value(&position.element(members.len()))?);
            if !self.accept(&Token::Comma) {
                break;
            }
        }
        self.expect_close(closing)?;
        Ok(members)
    }

    /// The delimiter that closes one collection literal: a literal the statement never
    /// closes is refused by NAMING the token the grammar required there, which is the
    /// phrase DynamoDB's parser reports for an unclosed tuple, list or bag.
    fn expect_close(&mut self, closing: &Token) -> Result<(), RequestError> {
        if self.accept(closing) {
            return Ok(());
        }
        Err(statement_parse_error(match closing {
            Token::CloseBrace => ParseDefect::ExpectedRightCurly,
            Token::CloseBracket => ParseDefect::ExpectedRightBracket,
            Token::CloseBag => ParseDefect::ExpectedRightDoubleAngleBracket,
            _ => ParseDefect::UnexpectedTerm,
        }))
    }

    /// The `'name': value` entries of a tuple literal, up to its closing brace, where
    /// `position` says where this tuple itself stands.
    ///
    /// Each member's value is HELD UNDER that member's name, which is the name a refusal
    /// about the value states its path by ([`ValuePosition::member`]).
    fn tuple_entries(&mut self, position: &ValuePosition<'_>) -> Result<Item, RequestError> {
        let mut entries = Item::new();
        if self.accept(&Token::CloseBrace) {
            return Ok(entries);
        }
        loop {
            let name = match self.peek().cloned() {
                Some(Token::Text(text)) => {
                    self.at += 1;
                    text
                }
                Some(Token::Quoted(name)) => {
                    self.at += 1;
                    name
                }
                // A tuple names its attributes with quoted names, so a bare word here is
                // the word it spells rather than a name — and a word that spells one of
                // the dialect's keywords is that keyword.
                _ => return Err(unexpected_token(self.peek())),
            };
            self.expect(&Token::Colon)?;
            let nested = matches!(
                self.peek(),
                Some(Token::OpenBrace | Token::OpenBracket | Token::OpenBag)
            );
            let value = self.raw_value(&position.member(&name, nested))?;
            if entries.insert(name, value).is_some() {
                return Err(statement_refused(
                    "a tuple names each of its attributes once",
                ));
            }
            if !self.accept(&Token::Comma) {
                break;
            }
        }
        self.expect_close(&Token::CloseBrace)?;
        Ok(entries)
    }
}
