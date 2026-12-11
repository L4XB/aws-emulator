// SPDX-License-Identifier: CC0-1.0

//! How a parsed statement's predicate and operands are RENDERED back into the condition
//! and update expressions this service evaluates them through.

use super::*;

/// The substitution tables one rendered expression's `#name` aliases and `:value`
/// placeholders resolve through, and how deep the render has walked.
#[derive(Debug, Default)]
pub(super) struct Rendered {
    pub(super) names: HashMap<String, String>,
    pub(super) values: HashMap<String, AttributeValue>,
    /// How many levels of the predicate or operand tree are being rendered right now,
    /// held to [`MAX_STATEMENT_DEPTH`] by [`Rendered::deeper`].
    pub(super) depth: usize,
}

impl Rendered {
    /// Render `body` one level deeper, refusing a tree that nests past
    /// [`MAX_STATEMENT_DEPTH`].
    ///
    /// The render walks a tree whose shape is the CALLER's — `NOT (NOT (…))`,
    /// `list_append(list_append(…))` — so the budget travels with the walk rather than
    /// being inherited from the parse that built the tree: the recursion is bounded here,
    /// at the site that recurses, by the same ceiling [`Parser::nested`] holds the grammar
    /// to, and a tree past it is refused with this surface's own sentence instead of
    /// growing the stack.
    pub(super) fn deeper<T>(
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

    /// The alias for one attribute name, minted once per distinct name so the same
    /// name renders the same way wherever it appears.
    pub(super) fn alias(&mut self, name: &str) -> String {
        if let Some((alias, _)) = self
            .names
            .iter()
            .find(|(_, stored)| stored.as_str() == name)
        {
            return alias.clone();
        }
        let alias = format!("#n{}", self.names.len());
        self.names.insert(alias.clone(), name.to_string());
        alias
    }

    /// The placeholder for one value.
    pub(super) fn placeholder(&mut self, value: AttributeValue) -> String {
        let placeholder = format!(":v{}", self.values.len());
        self.values.insert(placeholder.clone(), value);
        placeholder
    }

    /// One document path, as the expression grammar spells it.
    pub(super) fn path(&mut self, path: &StatementPath) -> String {
        let mut text = String::new();
        for segment in &path.segments {
            match segment {
                PathSegment::Name(name) => {
                    let alias = self.alias(name);
                    if !text.is_empty() {
                        text.push('.');
                    }
                    text.push_str(&alias);
                }
                PathSegment::Index(index) => {
                    text.push('[');
                    text.push_str(&index.to_string());
                    text.push(']');
                }
            }
        }
        text
    }

    pub(super) fn operand(&mut self, operand: &PredicateOperand) -> String {
        match operand {
            PredicateOperand::Path(path) => self.path(path),
            PredicateOperand::Value(value) => self.placeholder(value.clone()),
            PredicateOperand::Size(path) => {
                let path = self.path(path);
                format!("size({path})")
            }
        }
    }

    /// One predicate, as a `ConditionExpression`.
    ///
    /// `AND` and `OR` chains are joined FLAT, and only a branch of lower precedence
    /// is parenthesised, so the rendered text nests no deeper than the statement did.
    /// Every descent into a branch goes through [`Self::deeper`], which bounds the walk.
    pub(super) fn predicate(&mut self, predicate: &Predicate) -> Result<String, RequestError> {
        Ok(match predicate {
            Predicate::All(branches) => {
                let mut rendered = Vec::with_capacity(branches.len());
                for branch in branches {
                    let text = self.deeper(|this| this.predicate(branch))?;
                    rendered.push(if matches!(branch, Predicate::Any(_)) {
                        format!("({text})")
                    } else {
                        text
                    });
                }
                rendered.join(" AND ")
            }
            Predicate::Any(branches) => {
                let mut rendered = Vec::with_capacity(branches.len());
                for branch in branches {
                    rendered.push(self.deeper(|this| this.predicate(branch))?);
                }
                rendered.join(" OR ")
            }
            Predicate::Not(inner) => {
                let text = self.deeper(|this| this.predicate(inner))?;
                format!("NOT ({text})")
            }
            Predicate::Compare(left, operator, right) => {
                let left = self.operand(left);
                let right = self.operand(right);
                let operator = match operator {
                    CompareOp::Equal => "=",
                    CompareOp::NotEqual => "<>",
                    CompareOp::Less => "<",
                    CompareOp::LessOrEqual => "<=",
                    CompareOp::Greater => ">",
                    CompareOp::GreaterOrEqual => ">=",
                };
                format!("{left} {operator} {right}")
            }
            Predicate::Between(value, low, high) => {
                let value = self.operand(value);
                let low = self.operand(low);
                let high = self.operand(high);
                format!("{value} BETWEEN {low} AND {high}")
            }
            Predicate::In(value, candidates) => {
                let value = self.operand(value);
                let candidates: Vec<String> = candidates
                    .iter()
                    .map(|candidate| self.operand(candidate))
                    .collect();
                format!("{value} IN ({})", candidates.join(", "))
            }
            // `IS NULL` asks about the TYPE of a stored attribute: only a value of the
            // null type is null, and an attribute the item does not carry is MISSING
            // rather than null (`IS MISSING` is the clause that asks about that). So
            // `IS NULL` holds for a stored null and for nothing else, and its negation
            // holds for every item whose attribute is not a stored null — those that
            // carry another value and those that carry none.
            Predicate::IsNull(path, expected) => {
                let rendered = self.path(path);
                let null = self.placeholder(AttributeValue::Null(true));
                if *expected {
                    format!("{rendered} = {null}")
                } else {
                    format!("NOT {rendered} = {null}")
                }
            }
            Predicate::IsMissing(path, expected) => {
                let rendered = self.path(path);
                if *expected {
                    format!("attribute_not_exists({rendered})")
                } else {
                    format!("attribute_exists({rendered})")
                }
            }
            Predicate::BeginsWith(path, prefix) => {
                let path = self.path(path);
                let prefix = self.operand(prefix);
                format!("begins_with({path}, {prefix})")
            }
            Predicate::Contains(path, needle) => {
                let path = self.path(path);
                let needle = self.operand(needle);
                format!("contains({path}, {needle})")
            }
            Predicate::AttributeType(path, wanted) => {
                let path = self.path(path);
                let wanted = self.operand(wanted);
                format!("attribute_type({path}, {wanted})")
            }
            Predicate::Exists(path, expected) => {
                let path = self.path(path);
                if *expected {
                    format!("attribute_exists({path})")
                } else {
                    format!("attribute_not_exists({path})")
                }
            }
        })
    }

    /// One assignment operand, whose `list_append` nests as deeply as the statement
    /// spelled it — so each descent goes through [`Self::deeper`].
    pub(super) fn set_operand(&mut self, operand: &AssignmentOperand) -> Result<String, RequestError> {
        Ok(match operand {
            AssignmentOperand::Path(path) => self.path(path),
            AssignmentOperand::Value(value) => self.placeholder(value.clone()),
            AssignmentOperand::ListAppend(left, right) => {
                let left = self.deeper(|this| this.set_operand(left))?;
                let right = self.deeper(|this| this.set_operand(right))?;
                format!("list_append({left}, {right})")
            }
        })
    }

    /// The `UPDATE`'s clauses, as an `UpdateExpression`: one section per action kind,
    /// in the order the grammar names them.
    pub(super) fn clauses(&mut self, clauses: &[UpdateClause]) -> Result<String, RequestError> {
        let mut sets = Vec::new();
        let mut removes = Vec::new();
        let mut adds = Vec::new();
        let mut deletes = Vec::new();
        for clause in clauses {
            match clause {
                UpdateClause::Set(path, expression) => {
                    let path = self.path(path);
                    let value = match expression {
                        SetExpression::Single(operand) => self.set_operand(operand)?,
                        SetExpression::Sum(left, right) => {
                            let left = self.set_operand(left)?;
                            let right = self.set_operand(right)?;
                            format!("{left} + {right}")
                        }
                        SetExpression::Difference(left, right) => {
                            let left = self.set_operand(left)?;
                            let right = self.set_operand(right)?;
                            format!("{left} - {right}")
                        }
                    };
                    sets.push(format!("{path} = {value}"));
                }
                UpdateClause::Remove(path) => {
                    let path = self.path(path);
                    removes.push(path);
                }
                UpdateClause::Add(path, value) => {
                    let path = self.path(path);
                    let value = self.placeholder(value.clone());
                    adds.push(format!("{path} {value}"));
                }
                UpdateClause::Delete(path, value) => {
                    let path = self.path(path);
                    let value = self.placeholder(value.clone());
                    deletes.push(format!("{path} {value}"));
                }
            }
        }
        let mut sections = Vec::new();
        for (keyword, actions) in [
            ("SET", sets),
            ("REMOVE", removes),
            ("ADD", adds),
            ("DELETE", deletes),
        ] {
            if !actions.is_empty() {
                sections.push(format!("{keyword} {}", actions.join(", ")));
            }
        }
        Ok(sections.join(" "))
    }
}
