// SPDX-License-Identifier: CC0-1.0

//! The Amazon States Language's INTRINSIC FUNCTIONS: the parser for one invocation's
//! own syntax (`States.Format('{}', $.name)`), and what each named function computes.
//!
//! One concern of the interpreter, held in one file: the invocation text lives inside a
//! single JSON string of a caller's definition, so what it may ask for is bounded here
//! ([`MAX_EXPRESSION_CHARS`], [`MAX_EXPRESSION_DEPTH`], [`MAX_ARRAY_ITEMS`]) rather
//! than by the document around it.

use super::*;

/// Evaluate an intrinsic function invocation (`States.Format('{}', $.name)`).
pub(super) fn intrinsic(text: &str, input: &Value, context: &Value) -> Result<Value, Failure> {
    invoke_intrinsic(text, input, context, 1)
}

/// [`intrinsic`], carrying how deeply the invocation nests.
///
/// This is this crate's own parser for ASL's intrinsic syntax, over text that is a
/// value of a definition the model bounds only at 1 MiB — and the nesting lives
/// inside ONE JSON string, so `serde_json`'s own recursion limit does not bound it.
/// Both the length of the invocation ([`MAX_EXPRESSION_CHARS`]) and how deeply it
/// nests ([`MAX_EXPRESSION_DEPTH`]) are therefore bounded here, and an invocation
/// past either is reported with [`RUNTIME_ERROR`] rather than parsed.
pub(super) fn invoke_intrinsic(
    text: &str,
    input: &Value,
    context: &Value,
    depth: usize,
) -> Result<Value, Failure> {
    let text = text.trim();
    if depth > MAX_EXPRESSION_DEPTH {
        return Err(runtime(intrinsic_failure(
            text,
            &format!(
                "an invocation nests more than the {MAX_EXPRESSION_DEPTH} levels this service \
                 evaluates"
            ),
        )));
    }
    if text.len() > MAX_EXPRESSION_CHARS {
        return Err(runtime(intrinsic_failure(
            text,
            &format!(
                "an invocation of {} bytes is longer than the {MAX_EXPRESSION_CHARS} this service \
                 evaluates",
                text.len()
            ),
        )));
    }
    let open = text.find('(').ok_or_else(|| {
        runtime(intrinsic_failure(
            text,
            "this is not an intrinsic-function invocation",
        ))
    })?;
    if !text.ends_with(')') {
        return Err(runtime(intrinsic_failure(
            text,
            "the invocation is not closed",
        )));
    }
    let name = text[..open].trim();
    let arguments = split_arguments(&text[open + 1..text.len() - 1])
        .map_err(|why| runtime(intrinsic_failure(text, &why)))?;
    // Each argument may select a whole document, and an invocation may carry as many
    // arguments as its text has room for, so the arguments are measured as they are
    // evaluated and bounded together: the function below cannot be handed more than a
    // state's output may carry, so it cannot build more either.
    let mut spent = 0usize;
    let mut values = Vec::with_capacity(arguments.len());
    for argument in &arguments {
        let value = argument_value(argument, input, context, depth)
            .map_err(|failure| argument_failure(text, argument, input, context, failure))?;
        spent = spent.saturating_add(measure_payload(&value, UNNAMED_PRODUCER)?);
        if spent > MAX_PAYLOAD_BYTES {
            return Err(runtime(intrinsic_failure(
                text,
                &format!(
                    "the arguments together are larger than the {MAX_PAYLOAD_BYTES} bytes a \
                     state's output may carry"
                ),
            )));
        }
        values.push(value);
    }
    let result = apply_intrinsic(name, &values, &arguments).map_err(|why| {
        runtime(intrinsic_failure(
            text,
            &match why {
                // "Invalid arguments in <function>": the one detail every way an
                // argument can be wrong is reported under.
                Invalid::Arguments => invalid_intrinsic_arguments(name),
                // The same sentence, and then the ARGUMENT RULE that was broken, for
                // the two rules the service states a reason for.
                Invalid::ArgumentsBecause(rule) => invalid_intrinsic_arguments_because(name, rule),
                // The function itself failed on the arguments it was given, and says
                // what it could not do with them, naming itself.
                Invalid::Function(why) => why,
            },
        ))
    })?;
    // And what it built is bounded too, because a function may expand what it was
    // given.
    measure_payload(&result, UNNAMED_PRODUCER)?;
    Ok(result)
}

/// `failure`, as the invocation `invocation` reading the argument `argument` reports it.
///
/// An argument that is a `*Path` the document does not carry a value for is the one the
/// service words a diagnosis of its own for: the FUNCTION, the path, and the document it
/// was looked for in ([`intrinsic_function_error`], [`intrinsic_path_not_found`]), which
/// is the whole of what such a failure reports. Every other reason an argument could not
/// be evaluated is reported as this invocation failing to evaluate
/// ([`intrinsic_failure`]), and a failure a NESTED invocation already worded is carried
/// exactly as it was raised: it names the invocation it belongs to, which is the one
/// that failed. The quota sentence a nested invocation's own document raised is carried
/// as raised for the same reason — it is the STATE's result that outgrew the ceiling,
/// and the state being executed is what names itself in it ([`result_too_large`]).
fn argument_failure(
    invocation: &str,
    argument: &str,
    input: &Value,
    context: &Value,
    failure: Failure,
) -> Failure {
    let Failure {
        error,
        cause,
        also_answers,
        diagnosed,
    } = failure;
    let Some(why) = cause else {
        return Failure {
            error,
            cause: None,
            also_answers,
            diagnosed,
        };
    };
    if why.starts_with(INTRINSIC_OPENING)
        || why.starts_with(FUNCTION_ERROR_OPENING)
        || is_unnamed_producer(&why)
    {
        return Failure {
            error,
            cause: Some(why),
            also_answers,
            diagnosed,
        };
    }
    let path = argument.trim();
    let cause = match is_unresolved_path(&why, path) {
        true => intrinsic_function_error(
            invocation,
            &intrinsic_path_not_found(path, if is_context_path(path) { context } else { input }),
        ),
        false => intrinsic_failure(invocation, &why),
    };
    Failure {
        error,
        cause: Some(cause),
        also_answers,
        // The sentence this words is about the INTRINSIC's own argument, not about a
        // state naming its entry event, so it carries no frame of its own; one the
        // failure already had belongs to the state that worded it.
        diagnosed,
    }
}

/// Split an intrinsic's argument list on the commas that are not inside a nested
/// invocation or a QUOTED STRING.
///
/// The quoting is read as the text writes it: a string runs from a quote to the next
/// quote OF THE SAME KIND, with a backslash escape standing for the character after it.
/// Both kinds are read, because an argument list writes both — the language's own string
/// literals are single-quoted, and a path argument names a member in either
/// (`$["a, b"]`, the bracket form a name the dot shorthand cannot spell is written in) —
/// so a comma, a parenthesis or a quote of the OTHER kind inside one is a character of
/// that string rather than syntax of the list around it.
pub(super) fn split_arguments(text: &str) -> Result<Vec<String>, String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        let quoted = quote.is_some();
        match character {
            '\\' if quoted => {
                current.push(character);
                if let Some(escaped) = characters.next() {
                    current.push(escaped);
                }
            }
            '\'' | '"' if quote == Some(character) => {
                quote = None;
                current.push(character);
            }
            '\'' | '"' if !quoted => {
                quote = Some(character);
                current.push(character);
            }
            '(' if !quoted => {
                depth += 1;
                current.push(character);
            }
            ')' if !quoted => {
                depth = depth.checked_sub(1).ok_or("unbalanced ')'")?;
                current.push(character);
            }
            ',' if !quoted && depth == 0 => {
                arguments.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    if quote.is_some() {
        return Err("an unterminated quoted string".to_string());
    }
    if depth != 0 {
        return Err("an unclosed '('".to_string());
    }
    if !current.trim().is_empty() || !arguments.is_empty() {
        arguments.push(current);
    }
    Ok(arguments)
}

/// One intrinsic argument: a nested invocation, a path, a quoted string, or a JSON
/// literal. `depth` is the nesting of the invocation this argument belongs to.
pub(super) fn argument_value(
    text: &str,
    input: &Value,
    context: &Value,
    depth: usize,
) -> Result<Value, Failure> {
    let text = text.trim();
    if text.starts_with("States.") && text.contains('(') {
        return invoke_intrinsic(text, input, context, depth + 1);
    }
    if text.starts_with('$') {
        return select(text, input, context);
    }
    if let Some(quoted) = quoted_literal(text) {
        // RECORDED: a literal's VALUE is the text the invocation wrote between the
        // quotes, backslashes included. The escape sequences the language gives a literal
        // ("escape … the following characters: ' { } \ with a backslash") are syntax of
        // the TEMPLATE `States.Format` renders, so they are consumed there — over the
        // template's own text and over each literal that template interpolates
        // ([`format_rendered`], [`without_escapes`]) — and every other function is handed
        // the characters the literal carries AS WRITTEN.
        return Ok(Value::String(quoted.to_string()));
    }
    serde_json::from_str(text).map_err(|error| {
        runtime(format!(
            "'{text}' is not a path, a quoted string or a JSON literal: {error}"
        ))
    })
}

/// The inside of an intrinsic argument written as a single-quoted string LITERAL,
/// with its backslash escapes still in place; `None` for an argument that is a path,
/// a nested invocation or a JSON literal.
pub(super) fn quoted_literal(text: &str) -> Option<&str> {
    text.trim()
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
}

/// The hashing algorithms `States.Hash` names — "MD5, SHA-1, SHA-256, SHA-384 and
/// SHA-512" — each computed by the maintained implementation of it.
///
/// The list is the function's own: an algorithm is in it because the language's
/// `States.Hash` documents it, so a definition asking for one gets the digest the
/// real service would return, and one outside it is an argument the function does not
/// take. The digest is a DATA TRANSFORMATION a payload template
/// asked for and nothing else — nothing in this emulator decides anything on one, so
/// MD5 and SHA-1 are here as members of a published catalog rather than as a choice
/// of cryptography.
pub(super) const HASH_ALGORITHMS: &[&str] = &["MD5", "SHA-1", "SHA-256", "SHA-384", "SHA-512"];

/// `data` hashed with one of [`HASH_ALGORITHMS`], as the lowercase hex digest
/// `States.Hash` returns; `None` for a name that is not one of them.
fn hash_hex(algorithm: &str, data: &[u8]) -> Option<String> {
    // The catalog decides WHICH names the function takes, so a name outside it is
    // answered for before any digest is computed.
    if !HASH_ALGORITHMS.contains(&algorithm) {
        return None;
    }
    // One `Digest` trait, implemented by each of the three crates below.
    use ::sha2::Digest as _;
    Some(match algorithm {
        "MD5" => ::hex::encode(::md5::Md5::digest(data)),
        "SHA-1" => ::hex::encode(::sha1::Sha1::digest(data)),
        "SHA-256" => ::hex::encode(::sha2::Sha256::digest(data)),
        "SHA-384" => ::hex::encode(::sha2::Sha384::digest(data)),
        "SHA-512" => ::hex::encode(::sha2::Sha512::digest(data)),
        _ => return None,
    })
}

/// Why one intrinsic function could not be applied, in the classes the service
/// reports them under ([`invoke_intrinsic`]).
pub(super) enum Invalid {
    /// The arguments are not the ones this function takes: one is missing, one is of
    /// another type, one is a figure outside the function's domain. The service reports
    /// every one of those the same way ([`invalid_intrinsic_arguments`]).
    Arguments,
    /// The arguments are not the ones this function takes, and the broken rule is one
    /// the service states a REASON for, after the sentence naming the function
    /// ([`invalid_intrinsic_arguments_because`]).
    ArgumentsBecause(&'static str),
    /// The function itself could not do what the arguments asked of it, and says what
    /// it could not do ([`intrinsic_function_error`]).
    Function(String),
}

/// The argument COUNTS each intrinsic function takes, or `None` for one whose count is
/// not fixed.
///
/// Every intrinsic the Amazon States Language defines has a fixed arity, written in the
/// signature the language documents it with (`States.ArrayGetItem(array, index)`,
/// `States.MathRandom(start, end[, seed])`), and a call made with any other number of
/// arguments is not a call of that function — so it is refused before the function is
/// applied rather than evaluated on whatever arguments happen to be there.
///
/// Three functions take any number of arguments and so are not listed: `States.Array`
/// builds an array OF its arguments, however many it is given, `States.Format`
/// takes a template plus exactly one argument per `{}` occurrence IN that template,
/// which only rendering it counts ([`format_rendered`]), and `States.UUID` computes
/// nothing FROM an argument, so an argument written in a call of it is evaluated like
/// any other and then discarded rather than making the call one of another function
/// ([`apply_intrinsic`]).
fn argument_counts(name: &str) -> Option<&'static [usize]> {
    Some(match name {
        // `States.ArrayGetItem(array, index)`, `States.ArrayContains(array, value)`,
        // `States.ArrayPartition(array, chunkSize)`, `States.StringSplit(string,
        // splitter)`, `States.MathAdd(value1, value2)`, `States.Hash(data, algorithm)`.
        "States.ArrayGetItem"
        | "States.ArrayContains"
        | "States.ArrayPartition"
        | "States.StringSplit"
        | "States.MathAdd"
        | "States.Hash" => &[2],
        // `States.ArrayLength(array)`, `States.ArrayUnique(array)`,
        // `States.Base64Encode(data)`, `States.Base64Decode(base64)`,
        // `States.StringToJson(string)`, `States.JsonToString(value)`.
        "States.ArrayLength"
        | "States.ArrayUnique"
        | "States.Base64Encode"
        | "States.Base64Decode"
        | "States.StringToJson"
        | "States.JsonToString" => &[1],
        // `States.ArrayRange(start, end, step)`, `States.JsonMerge(json1, json2,
        // isDeepMerge)`.
        "States.ArrayRange" | "States.JsonMerge" => &[3],
        // `States.MathRandom(start, end)`, with the seed as an optional third.
        "States.MathRandom" => &[2, 3],
        _ => return None,
    })
}

/// The reason the service words after the sentence naming the function, for the
/// functions whose argument-COUNT rule it states a reason for.
///
/// The sentence naming the function is the whole of what a wrong count is reported
/// with for almost every intrinsic ([`invalid_intrinsic_arguments`]), WHATEVER the count
/// was, an empty argument list included; the functions listed here are the ones the
/// service follows it with the rule that was broken, so the clause is stated for exactly
/// those and never derived from the count.
fn stated_count_rule(name: &str) -> Option<&'static str> {
    match name {
        "States.JsonToString" => Some(ONE_ARGUMENT_ONLY),
        _ => None,
    }
}

/// The function that renders a TEMPLATE, which is the one function of no fixed arity that
/// still takes an argument: the template itself.
///
/// Its count is therefore the only one `argument_counts` cannot state — one argument per
/// `{}` occurrence in a template only rendering counts ([`format_rendered`]) — so a call
/// of it written with no argument at all is the one empty argument list reported with a
/// reason of its own ([`ARGUMENTS_CANNOT_BE_EMPTY`]). `States.Array` builds an array OF
/// its arguments, so a call of it with none builds the empty array, and `States.UUID`
/// draws a value from nothing: neither has a count to break.
const FORMAT_FUNCTION: &str = "States.Format";

/// How `States.Format` renders its template, and what it reports when the template cannot
/// be read or the arguments it was handed are not one per `{}` occurrence in it.
///
/// `raw` carries each argument's own TEXT ([`apply_intrinsic`]), because the backslash
/// escaping of `'`, `{`, `}` and `\` is syntax of that text: a brace pair is a
/// placeholder only where the invocation wrote it BARE, so inside a quoted literal
/// `\{`, `\}`, `\'` and `\\` stand for themselves and consume no argument. The escapes
/// are therefore applied HERE — over the template's own text, and over each ARGUMENT the
/// invocation wrote as a literal, which this function interpolates by the characters
/// those escapes denote rather than as the literal was written
/// ([`argument_value`], [`without_escapes`]). A template or an argument that came from a
/// path or a nested invocation is not invocation text, so a backslash in it is data of
/// its own.
///
/// Every BARE `{` of the template opens a placeholder that the very next character has to
/// close: a template that leaves one open is one the function cannot render at all, so
/// the call fails with the sentence the service states for it
/// ([`FORMAT_TEMPLATE_UNCLOSED`]) rather than rendering the broken template.
///
/// RECORDED: a template that is not a string is rendered as the JSON text of the value it
/// carries, and the placeholders are counted in THAT text — so the argument count is
/// judged against a template of any type rather than the call being refused for the
/// template's type.
fn format_rendered(arguments: &[Value], raw: &[String]) -> Result<Value, Invalid> {
    let selected = arguments.first().ok_or(Invalid::Arguments)?;
    let literal = raw.first().and_then(|text| quoted_literal(text));
    let template = match (literal, selected) {
        (Some(literal), _) => literal.to_string(),
        (None, Value::String(text)) => text.clone(),
        (None, other) => other.to_string(),
    };
    let mut rendered = String::with_capacity(template.len());
    let mut next = 1usize;
    let mut characters = template.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\\' if literal.is_some() => {
                if let Some(escaped) = characters.next() {
                    rendered.push(escaped);
                }
            }
            '{' => {
                // A brace the next character does not close opens a placeholder the
                // template never closes, which is no template this function renders.
                if characters.peek() != Some(&'}') {
                    return Err(Invalid::Function(FORMAT_TEMPLATE_UNCLOSED.to_string()));
                }
                characters.next();
                let value = arguments.get(next).ok_or(Invalid::Arguments)?;
                let written = raw.get(next).and_then(|text| quoted_literal(text));
                next += 1;
                match value {
                    // The argument the invocation wrote as a literal is interpolated by
                    // the characters its escapes denote.
                    Value::String(text) if written.is_some() => {
                        rendered.push_str(&without_escapes(text));
                    }
                    other => rendered.push_str(&format_text(other)),
                }
            }
            other => rendered.push(other),
        }
    }
    // The template plus ONE argument per occurrence: an argument the template has no
    // placeholder for is as wrong as a placeholder with no argument, so a call carrying
    // a surplus one is refused rather than rendered without it.
    if next != arguments.len() {
        return Err(Invalid::Arguments);
    }
    Ok(Value::String(rendered))
}

/// The text `text` denotes once the escape sequences an argument LITERAL is written with
/// are consumed: "escape … the following characters: ' { } \ with a backslash", so a
/// backslash stands for the character after it.
///
/// Read where the language consumes those escapes — the template `States.Format` renders
/// and each literal that template interpolates ([`format_rendered`]) — so that a function
/// handed the literal as DATA is handed the characters it was written with instead
/// ([`argument_value`]).
fn without_escapes(text: &str) -> String {
    let mut consumed = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                if let Some(escaped) = characters.next() {
                    consumed.push(escaped);
                }
            }
            other => consumed.push(other),
        }
    }
    consumed
}

/// `value` as the service's own TEXT form of a JSON value: what `States.Format`
/// interpolates for an argument and what `States.Hash` digests for its data.
///
/// RECORDED: a STRING is the characters it holds rather than the quoted literal it would
/// be written as, and an OBJECT is its members written `name=value`, separated by `, `,
/// between braces, in the order the document carries them — so `States.Format`'s output
/// and a digest of a structured value are about that text rather than about a JSON
/// encoding. Every other value — an array, a number, a flag, a null — is its JSON text,
/// which is also what an array nested inside such an object renders as.
///
/// The walk is the document's own, and a document reaching it was parsed by the
/// maintained JSON reader, so its nesting is bounded by that reader's own recursion
/// limit.
fn format_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(members) => {
            let mut rendered = String::from("{");
            for (at, (name, held)) in members.iter().enumerate() {
                if at > 0 {
                    rendered.push_str(", ");
                }
                rendered.push_str(name);
                rendered.push('=');
                rendered.push_str(&format_text(held));
            }
            rendered.push('}');
            rendered
        }
        // A number and an array are written as the service WRITES them ([`json_text`]),
        // which is the encoder every document it reports is written by; a flag and a null
        // have one text either way.
        Value::Number(_) | Value::Array(_) => json_text(value),
        other => other.to_string(),
    }
}

/// Whether two documents are the SAME document: equal scalars, arrays of the same
/// elements in the same order, and objects carrying the same members in the same ORDER.
///
/// RECORDED: `States.ArrayContains`' membership test is this comparison, so an object
/// whose members are written in another order is NOT the value looked for, exactly as a
/// reordered array is not. `serde_json`'s own equality answers a map comparison that
/// disregards that order, which is why the comparison is stated here.
///
/// The walk is the document's own, bounded by the maintained JSON reader's recursion
/// limit as every other walk over a parsed document here is.
fn same_document(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().zip(right.iter()).all(
                    |((left_name, left), (right_name, right))| {
                        left_name == right_name && same_document(left, right)
                    },
                )
        }
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|(left, right)| same_document(left, right))
        }
        (left, right) => left == right,
    }
}

/// Whether `character` is one MIME Base64 writes its output with: "A–Z, a–z, 0–9, +
/// and /", and the `=` that pads the last quantum.
///
/// RECORDED: `States.Base64Decode` SKIPS every character outside that alphabet, so text
/// that arrived wrapped across lines, or carrying a stray character, decodes to what the
/// alphabet's own characters spell rather than failing the execution.
fn in_base64_alphabet(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '=')
}

/// `value` with every object under it holding its members in NAME order.
///
/// A JSON object is the same value whatever order its members are written in, so two
/// documents that differ only in that order have the same reading here — which is what
/// makes a comparison of these STRUCTURAL ([`apply_intrinsic`]'s `States.ArrayUnique`)
/// rather than a comparison of how each document happened to be written. The walk is
/// the document's own, and a document reaching it was parsed by the maintained JSON
/// reader, so its nesting is bounded by that reader's own recursion limit.
pub(super) fn with_members_in_name_order(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut names: Vec<&String> = members.keys().collect();
            names.sort();
            Value::Object(
                names
                    .into_iter()
                    .filter_map(|name| {
                        let held = members.get(name)?;
                        Some((name.clone(), with_members_in_name_order(held)))
                    })
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(with_members_in_name_order).collect()),
        scalar => scalar.clone(),
    }
}

/// Apply one intrinsic function to its evaluated arguments.
///
/// `raw` carries each argument's own TEXT, as the invocation wrote it, because the
/// backslash escaping of `'`, `{`, `}` and `\` is syntax of that text rather than of
/// the value it denotes: `States.Format` therefore scans its template from the
/// literal the invocation carries, where a brace an escape made literal is data and
/// consumes no argument.
///
/// The set below is every documented intrinsic. Like any other name this closed
/// allow-list does not carry, one outside it is reported with [`RUNTIME_ERROR`]
/// rather than approximated.
pub(super) fn apply_intrinsic(
    name: &str,
    arguments: &[Value],
    raw: &[String],
) -> Result<Value, Invalid> {
    let argument = |index: usize| -> Result<&Value, Invalid> {
        arguments.get(index).ok_or(Invalid::Arguments)
    };
    // A JSON number is finite by construction, but the arithmetic below is only
    // total for a finite value, so the guard is stated rather than assumed.
    let number = |index: usize| -> Result<f64, Invalid> {
        argument(index)?
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or(Invalid::Arguments)
    };
    let string = |index: usize| -> Result<String, Invalid> {
        argument(index)?
            .as_str()
            .map(str::to_string)
            .ok_or(Invalid::Arguments)
    };
    let array = |index: usize| -> Result<Vec<Value>, Invalid> {
        let items = argument(index)?
            .as_array()
            .cloned()
            .ok_or(Invalid::Arguments)?;
        if items.len() > MAX_ARRAY_ITEMS {
            return Err(Invalid::Function(format!(
                "an array of {} items is longer than the {MAX_ARRAY_ITEMS} this function walks",
                items.len()
            )));
        }
        Ok(items)
    };

    // The one function whose argument count its SIGNATURE does not fix is the one that
    // renders a template ([`FORMAT_FUNCTION`]): its count is one argument per `{}`
    // occurrence in a template only rendering can count, so a call of it written with no
    // argument at all carries no template to count against and is told that rule instead
    // ([`ARGUMENTS_CANNOT_BE_EMPTY`]). Every other intrinsic's empty argument list is a
    // count its signature does not admit, reported by the count rule below like any other
    // wrong count, so no reason clause is invented for it.
    if arguments.is_empty() && name == FORMAT_FUNCTION {
        return Err(Invalid::ArgumentsBecause(ARGUMENTS_CANNOT_BE_EMPTY));
    }
    // An intrinsic whose arguments are what it computes FROM has a fixed arity
    // ([`argument_counts`]), so a call of one made with another number of arguments is
    // refused here — before the function is applied — rather than evaluated on the
    // arguments that are there. A function that takes any number is not listed there
    // and is applied to whatever the call passed it. A call written with an EMPTY
    // argument list is one such count and is reported the same way: the sentence naming
    // the function, and a reason only where the service states one for that function's
    // own rule ([`stated_count_rule`]).
    if let Some(counts) = argument_counts(name) {
        if !counts.contains(&arguments.len()) {
            return Err(match stated_count_rule(name) {
                // The reason the service words for this function's count rule.
                Some(rule) => Invalid::ArgumentsBecause(rule),
                // Every other count is reported without one.
                None => Invalid::Arguments,
            });
        }
    }

    match name {
        // Every way this function's arguments can be wrong is the same rule: a template
        // and one argument per `{}` occurrence in it.
        "States.Format" => format_rendered(arguments, raw).map_err(|why| match why {
            Invalid::Arguments => Invalid::ArgumentsBecause(FORMAT_PLACEHOLDER_COUNT),
            stated => stated,
        }),
        "States.StringToJson" => {
            let text = string(0)?;
            // A document of nothing but whitespace carries NO value, which is the
            // absence of one rather than a document that failed to parse: the maintained
            // reader is handed only text that has a value to read. Every other document
            // — a bare scalar, an object, an array, text in any script — is that reader's
            // to parse, and what it could not read is reported as it reported it.
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            let parsed: Value = serde_json::from_str(&text).map_err(|error| {
                Invalid::Function(format!(
                    "Cannot convert String to Json in {name}, caused by: {}",
                    crate::state::json_parse_redacted_diagnostic(&text, &error)
                ))
            })?;
            // A number is parsed into a binary double, which holds no integer past 2^53
            // exactly, so the DIGITS each number literal of the document was written with
            // are remembered and put back wherever this walk reports a document carrying
            // that value ([`remember_number_literals`]) — an id or an amount carried as a
            // wide integer comes back out of this function with the digits it went in
            // with, exactly as one the caller wrote in the execution input does.
            remember_number_literals(&text);
            Ok(parsed)
        }
        // "States.JsonToString(value) ... takes a JSON object or array and returns its
        // string representation": the text the service WRITES that value as
        // ([`json_text`]), which is the same encoder every document this service reports
        // is written by — so a figure outside the plain decimal band is written in the
        // form the service writes a number in, and a wide integer this walk parsed out of
        // text keeps the digits it was written with.
        "States.JsonToString" => Ok(Value::String(json_text(argument(0)?))),
        "States.Array" => Ok(Value::Array(arguments.to_vec())),
        "States.ArrayPartition" => {
            let items = array(0)?;
            let size = number(1)?;
            if size < 1.0 {
                return Err(Invalid::Arguments);
            }
            Ok(Value::Array(
                items
                    .chunks(size as usize)
                    .map(|chunk| Value::Array(chunk.to_vec()))
                    .collect(),
            ))
        }
        "States.ArrayContains" => {
            let items = array(0)?;
            let looked_for = argument(1)?;
            Ok(Value::Bool(
                items.iter().any(|item| same_document(item, looked_for)),
            ))
        }
        "States.ArrayRange" => {
            // "the start, end and step arguments must be integers": a fractional one is
            // TRUNCATED to the integer it holds, so the range is built from whole
            // numbers whatever figures the arguments carried.
            let (start, end, step) = (
                number(0)?.trunc(),
                number(1)?.trunc(),
                number(2)?.trunc(),
            );
            if step == 0.0 {
                return Err(Invalid::Arguments);
            }
            let mut values = Vec::new();
            let mut current = start;
            while (step > 0.0 && current <= end) || (step < 0.0 && current >= end) {
                values.push(json_number(current));
                current += step;
                // The array is built from three numbers, so nothing the caller sent
                // bounds its length: this does.
                if values.len() > MAX_ARRAY_RANGE_VALUES {
                    return Err(Invalid::Function(format!(
                        "the range is longer than the {MAX_ARRAY_RANGE_VALUES} values this \
                         function builds"
                    )));
                }
            }
            Ok(Value::Array(values))
        }
        "States.ArrayGetItem" => {
            let items = array(0)?;
            let index = number(1)?;
            if index < 0.0 {
                return Err(Invalid::Arguments);
            }
            items
                .get(index as usize)
                .cloned()
                .ok_or(Invalid::Arguments)
        }
        "States.ArrayLength" => Ok(json!(array(0)?.len())),
        "States.ArrayUnique" => {
            // The elements come out of a SET, which carries no order of its own: the
            // answer is in the order the table behind that set is walked
            // ([`distinct_in_set_order`]), and two elements that are the same document
            // whatever order the members of each were written in are ONE element.
            Ok(Value::Array(distinct_in_set_order(array(0)?)))
        }
        "States.JsonMerge" => {
            let mut merged = argument(0)?
                .as_object()
                .cloned()
                .ok_or(Invalid::Arguments)?;
            let second = argument(1)?.as_object().ok_or(Invalid::Arguments)?;
            let deep = argument(2)?.as_bool().unwrap_or(false);
            if deep {
                // "Currently, Step Functions only supports the shallow merging mode;
                // therefore, you must specify the Boolean value as false."
                return Err(Invalid::Arguments);
            }
            for (key, value) in second {
                merged.insert(key.clone(), value.clone());
            }
            Ok(Value::Object(merged))
        }
        // "States.MathAdd(value1, value2) ... returns the sum of two numbers". Each
        // argument is read as the integer nearest it and is held to the 32-bit signed
        // range, and so is the sum: a figure outside that range is a figure this
        // function does not add rather than one carried forward into the data.
        "States.MathAdd" => {
            let sum = whole_int32(number(0)?)? + whole_int32(number(1)?)?;
            if !int32_range().contains(&sum) {
                return Err(Invalid::Arguments);
            }
            Ok(json!(sum))
        }
        "States.MathRandom" => {
            // "the start and end arguments must be integers": a fractional bound is
            // TRUNCATED toward zero, so the draw is made over whole numbers whatever
            // figures the arguments carried — the same reading `States.ArrayRange` gives
            // its own bounds.
            let (start, end) = (number(0)?.trunc(), number(1)?.trunc());
            // The draw is in `[start, end)`, so a range whose bounds meet — or whose
            // end precedes its start — holds no value to draw, and is an argument pair
            // this function does not take rather than a draw of its own start.
            if end <= start {
                return Err(Invalid::Arguments);
            }
            // "States.MathRandom(start, end[, seed])": the optional third argument is a
            // NUMBER, so a value of any other type is no seed this function takes and the
            // call carrying one is refused rather than drawn for from the clock.
            let mut seed = match arguments.len() {
                3 => number(2)?.trunc() as u64,
                _ => super::super::now_nanos(),
            };
            // The end of the range is EXCLUSIVE, so the span is the DISTANCE between
            // the bounds rather than one more than it.
            //
            // Both bounds are caller-chosen finite numbers, so every step of this is
            // saturating: a float-to-integer cast saturates, and the addition would
            // otherwise overflow for a range near the integer maxima.
            let span = (end - start) as u64;
            let drawn = super::super::splitmix64(&mut seed) % span.max(1);
            let drawn = i64::try_from(drawn).unwrap_or(i64::MAX);
            Ok(json!((start as i64).saturating_add(drawn)))
        }
        // "States.Base64Encode ... encode data based on MIME Base64 encoding scheme.
        // You can use this function to pass data to other AWS services without using
        // an AWS Lambda function", with a documented 10,000-character input limit.
        "States.Base64Encode" => {
            let text = string(0)?;
            if text.len() > MAX_BASE64_CHARS {
                return Err(Invalid::Function(format!(
                    "the input is {} characters, more than the {MAX_BASE64_CHARS} this function \
                     encodes",
                    text.len()
                )));
            }
            Ok(Value::String(::aws_smithy_types::base64::encode(text)))
        }
        "States.Base64Decode" => {
            let text = string(0)?;
            if text.len() > MAX_BASE64_CHARS {
                return Err(Invalid::Function(format!(
                    "the input is {} characters, more than the {MAX_BASE64_CHARS} this function \
                     decodes",
                    text.len()
                )));
            }
            // Every character outside the alphabet is SKIPPED rather than refused
            // ([`in_base64_alphabet`]), so what is decoded is what the alphabet's own
            // characters of the input spell.
            let encoded: String = text.chars().filter(|held| in_base64_alphabet(*held)).collect();
            let decoded =
                ::aws_smithy_types::base64::decode(&encoded).map_err(|_| Invalid::Arguments)?;
            String::from_utf8(decoded)
                .map(Value::String)
                .map_err(|_| Invalid::Arguments)
        }
        "States.StringSplit" => {
            let text = string(0)?;
            // Both arguments are a CALLER's, each as large as a state's document, and
            // the split asks whether every character of the text is one of the
            // delimiters: the delimiters are therefore held in a SET, so the pass costs
            // the length of the text times the log of the delimiter count rather than
            // the PRODUCT of the two lengths a linear scan per character would cost.
            let delimiters: BTreeSet<char> = string(1)?.chars().collect();
            let parts = text
                .split(|character| delimiters.contains(&character))
                .filter(|part| !part.is_empty())
                .map(|part| Value::String(part.to_string()))
                .collect();
            Ok(Value::Array(parts))
        }
        // "States.Hash(data, algorithm) ... calculate the hash value of a given
        // input", returned as the hex digest of one of the algorithms the language
        // names, with a documented 10,000-character input limit.
        "States.Hash" => {
            // The data argument is a JSON VALUE rather than a string member: whatever
            // the document carries is hashed as the service's own TEXT form of that value
            // ([`format_text`]), so a number, a flag, an array or an object has a digest
            // exactly as a string does, and an object's is the digest of its `name=value`
            // text rather than of a JSON encoding. A string is hashed as the characters it
            // holds and not as the quoted literal it would be written as.
            let data = match argument(0)? {
                // A JSON null carries no value, so there is nothing to hash: that is an
                // argument this function does not take.
                Value::Null => return Err(Invalid::Arguments),
                held => format_text(held),
            };
            let characters = data.chars().count();
            if characters > MAX_HASH_CHARS {
                return Err(Invalid::Function(format!(
                    "the input is {characters} characters, more than the {MAX_HASH_CHARS} this \
                     function hashes"
                )));
            }
            let algorithm = string(1)?;
            hash_hex(&algorithm, data.as_bytes())
                .map(Value::String)
                .ok_or(Invalid::Arguments)
        }
        // "States.UUID() ... returns a version 4 universally unique identifier (v4
        // UUID)": a value this function DRAWS, computed from nothing the call carries.
        // Its arguments therefore decide nothing about the result — they are evaluated
        // with every other intrinsic's ([`invoke_intrinsic`]) and then discarded — and
        // a call of it carrying one is as much a call of this function as the bare form
        // ([`argument_counts`]).
        //
        // Drawn per invocation from the maintained UUID implementation, so two
        // evaluations of the same state's template never answer the same identifier,
        // whatever resolution the host's clock has. The draw is recorded as a SAMPLE,
        // because a walk that sampled is one whose second turn may answer differently
        // ([`super::super::samples_drawn`]).
        "States.UUID" => {
            super::super::drew_a_sample();
            Ok(Value::String(::uuid::Uuid::new_v4().to_string()))
        }
        other => Err(Invalid::Function(format!(
            "'{other}' is an intrinsic function this emulator does not evaluate, so nothing was \
             run for it"
        ))),
    }
}

/// A number this walk computed or read, as the JSON value the wire carries: a whole
/// result is a whole number, which is what the service's own intrinsics return and how
/// a diagnosis stating the figure a member carried states it.
pub(super) fn json_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return json!(value as i64);
    }
    json!(value)
}

/// The 32-bit signed integers `States.MathAdd` adds, as the range its arguments and its
/// result are held to.
fn int32_range() -> ::std::ops::RangeInclusive<i64> {
    i64::from(i32::MIN)..=i64::from(i32::MAX)
}

/// `value` as the 32-bit signed integer `States.MathAdd` reads one of its arguments as:
/// the integer NEAREST it, which is how a non-integer argument becomes one; a figure
/// outside that range is an argument the function does not take.
///
/// RECORDED: an argument exactly HALF WAY between two integers is read as the HIGHER of
/// them, whichever side of zero it falls on — `-1.5` is read as `-1` and `1.5` as `2` —
/// rather than away from zero, so the sum of such an argument differs by one from a
/// rounding that takes the magnitude.
fn whole_int32(value: f64) -> Result<i64, Invalid> {
    let rounded = (value + 0.5).floor();
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&rounded) {
        return Err(Invalid::Arguments);
    }
    Ok(rounded as i64)
}

/// Whether `text`, written where the language takes an expression, is an
/// intrinsic-function invocation a DEFINITION may carry — the rules of the invocation's
/// own grammar that hold whatever the state's data turns out to be.
///
/// Those rules are the ones a definition can be judged by without running it. The text
/// has to READ as an invocation in the first place: the language writes one as
/// `States.<Name>(<arguments>)`, so a named function, an argument list that opens and
/// closes, and quoting that terminates are what make the text a call at all — text whose
/// parenthesis is never closed, or whose quoted string never ends, is no call of any
/// function and could never be evaluated, whatever the state's data turns out to be. On
/// top of that, a chain may nest at most [`MAX_INTRINSIC_NESTING`] functions, and every
/// argument is a path, a quoted string, a scalar literal or another invocation, so a JSON
/// object or array written as an argument is not an argument of one.
///
/// Everything else about an invocation — whether its name is a function this service
/// carries, whether it was handed the arguments that function takes, whether the paths in
/// it select anything, how long the text is — is what EVALUATING it answers, and a
/// definition carrying such an invocation is created and fails at the state that
/// evaluates it.
pub(super) fn admissible_intrinsic_call(text: &str) -> bool {
    admissible_call(text.trim(), 1)
}

/// [`admissible_intrinsic_call`], carrying how many functions the chain this
/// invocation sits in has already nested.
fn admissible_call(text: &str, nested: usize) -> bool {
    if nested > MAX_INTRINSIC_NESTING {
        return false;
    }
    // The argument list is what the name is followed by, so a text that opens none, or
    // that never closes the one it opened, names no call to make.
    let Some(open) = text.find('(') else {
        return false;
    };
    if !text.ends_with(')') {
        return false;
    }
    // And the name in front of it is a function's: the language names every one of them
    // `States.<Name>`, so the prefix alone names nothing.
    let name = text[..open].trim();
    if !name.starts_with(INTRINSIC_NAME_PREFIX) || name.len() == INTRINSIC_NAME_PREFIX.len() {
        return false;
    }
    // The arguments are read by the ONE splitter an evaluation reads them with, so a list
    // it cannot split — an unbalanced parenthesis, a quoted string that never ends — is
    // text no invocation of any function could be read out of.
    let Ok(arguments) = split_arguments(&text[open + 1..text.len() - 1]) else {
        return false;
    };
    arguments
        .iter()
        .all(|argument| admissible_argument(argument.trim(), nested))
}

/// Whether one ARGUMENT of an invocation is one of the forms the language writes an
/// intrinsic argument in.
///
/// The forms are the ones an EVALUATION reads ([`argument_value`]), judged by the part of
/// each that holds whatever the state's data turns out to be: a nested invocation, read by
/// the same grammar the enclosing call is; a path, read by the language's own reading of
/// one ([`super::parses_as_a_path`]), so text that merely opens with the mark and names no
/// node of any document is no argument of a call; a single-quoted string; and a JSON
/// literal, of which an argument is the SCALAR ones — a composite literal is written with
/// the mark it opens with, and the language writes no object or array as an argument.
fn admissible_argument(text: &str, nested: usize) -> bool {
    if text.starts_with(INTRINSIC_NAME_PREFIX) && text.contains('(') {
        return admissible_call(text, nested + 1);
    }
    if text.starts_with('$') {
        return super::parses_as_a_path(text);
    }
    if let Some(quoted) = quoted_literal(text) {
        return admissible_literal(quoted);
    }
    !text.starts_with('{') && !text.starts_with('[') && serde_json::from_str::<Value>(text).is_ok()
}

/// Whether the inside of a single-quoted argument literal carries only the escapes the
/// Amazon States Language DEFINES.
///
/// "escape … the following characters: ' { } \ with a backslash" — those four are the
/// escape sequences the language gives a literal, so a backslash followed by anything
/// else, or by nothing at all, opens an escape the language does not close: the text is
/// no literal of any invocation, whatever the state's data turns out to be, and the
/// definition carrying it is refused where it is submitted. It is the rule an evaluation
/// reads the same literal by ([`argument_value`], which consumes those four), stated here
/// as the part of it that holds for a document nobody has run.
fn admissible_literal(quoted: &str) -> bool {
    let mut characters = quoted.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            continue;
        }
        if !characters.next().is_some_and(|escaped| ESCAPED.contains(&escaped)) {
            return false;
        }
    }
    true
}

/// The characters a backslash escapes inside an argument literal: "escape … the following
/// characters: ' { } \ with a backslash".
const ESCAPED: &[char] = &['\'', '{', '}', '\\'];

/// What every intrinsic function the Amazon States Language defines is named with.
pub(super) const INTRINSIC_NAME_PREFIX: &str = "States.";
