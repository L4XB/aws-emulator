// SPDX-License-Identifier: CC0-1.0

//! A bounded interpreter for the integer-accumulator subset of Trino reduce.
//! Lambda parameters are local bindings, never columns in the enclosing SELECT.
//! Only the collection is evaluated by the outer query. Scalar programs contain
//! no SQL execution, subqueries, external lookups or dynamic function calls.

use super::{
    trino_collections,
    trino_syntax::{call, text},
};
use crate::state::catalog_sql::statement::parse_expression;
use ::rusqlite::functions::Context;
use ::rusqlite::types::Value;
use ::serde_json::Value as Json;
use ::sqlparser::ast::{
    BinaryOperator as Op, DataType, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArguments, Ident, UnaryOperator, Value as Lit,
};

pub(super) const NAME: &str = "__athena_reduce_int";
const MAX_STEPS: usize = 1_000_000;
const MAX_DEPTH: usize = 32;

pub(super) fn register(db: &::rusqlite::Connection) -> ::rusqlite::Result<()> {
    db.create_scalar_function(NAME, 7, super::READING_FLAGS, fold)
}

fn args(f: &Function) -> Option<Vec<&Expr>> {
    let FunctionArguments::List(list) = &f.args else {
        return None;
    };
    if f.over.is_some()
        || f.filter.is_some()
        || f.null_treatment.is_some()
        || !f.within_group.is_empty()
        || !matches!(f.parameters, FunctionArguments::None)
        || !list.clauses.is_empty()
        || list.duplicate_treatment.is_some()
    {
        return None;
    }
    list.args
        .iter()
        .map(|arg| match arg {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => Some(expr),
            _ => None,
        })
        .collect()
}

fn integer(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::TypedString(s) if matches!(s.data_type, DataType::BigInt(_) | DataType::Int(_)) => {
            let Lit::SingleQuotedString(value) = &s.value.value else {
                return None;
            };
            value.parse().ok()
        }
        Expr::Value(v) => match &v.value {
            Lit::Number(n, _) => n.parse().ok(),
            _ => None,
        },
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => integer(expr)?.checked_neg(),
        Expr::Nested(inner) => integer(inner),
        _ => None,
    }
}

/// Carry both programs as quoted data. The function compiles the expressions
/// again under the same restricted vocabulary even for a directly named call.
pub(crate) fn lower(expr: &Expr) -> Option<Expr> {
    let Expr::Function(f) = expr else { return None };
    if !f.name.to_string().eq_ignore_ascii_case("reduce") {
        return None;
    }
    let arguments = args(f)?;
    let [input, seed, Expr::Lambda(step), Expr::Lambda(finish)] = arguments.as_slice() else {
        return None;
    };
    let [state, item] = &*step.params else {
        return None;
    };
    let [output] = &*finish.params else {
        return None;
    };
    if state.value.eq_ignore_ascii_case(&item.value) {
        return None;
    }
    Some(call(
        NAME,
        vec![
            (*input).clone(),
            text(&integer(seed)?.to_string()),
            text(&state.value),
            text(&item.value),
            text(&step.body.to_string()),
            text(&output.value),
            text(&finish.body.to_string()),
        ],
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum Scalar<'a> {
    Int(i64),
    Text(&'a str),
    Bool(bool),
    Null,
}

impl<'a> Scalar<'a> {
    fn read(value: &'a Json) -> Option<Self> {
        match value {
            Json::Null => Some(Self::Null),
            Json::Number(n) => n.as_i64().map(Self::Int),
            Json::Bool(v) => Some(Self::Bool(*v)),
            Json::String(v) => Some(Self::Text(v)),
            _ => None,
        }
    }

    fn whole(self) -> Option<Option<i64>> {
        match self {
            Self::Null => Some(None),
            Self::Int(n) => Some(Some(n)),
            _ => None,
        }
    }
}

enum Program {
    State,
    Item(Vec<String>),
    Int(i64),
    String(String),
    Bool(bool),
    Null,
    IsNull(Box<Self>, bool),
    Binary(Op, Box<Self>, Box<Self>),
    If(Box<Self>, Box<Self>, Box<Self>),
    Coalesce(Vec<Self>),
}

fn bound(id: &Ident, name: &str) -> bool {
    id.value.eq_ignore_ascii_case(name)
}

impl Program {
    fn compile(expr: &Expr, state: &str, item: Option<&str>, depth: usize) -> Option<Self> {
        if depth > MAX_DEPTH {
            return None;
        }
        let child = |e| Self::compile(e, state, item, depth + 1).map(Box::new);
        if let Some(n) = integer(expr) {
            return Some(Self::Int(n));
        }
        match expr {
            Expr::Identifier(id) if bound(id, state) => Some(Self::State),
            Expr::Identifier(id) if bound(id, item?) => Some(Self::Item(vec![])),
            Expr::CompoundIdentifier(ids) if bound(ids.first()?, item?) => Some(Self::Item(
                ids.iter().skip(1).map(|id| id.value.clone()).collect(),
            )),
            Expr::Nested(e) => child(e).map(|v| *v),
            Expr::IsNull(e) => Some(Self::IsNull(child(e)?, false)),
            Expr::IsNotNull(e) => Some(Self::IsNull(child(e)?, true)),
            Expr::Value(v) => match &v.value {
                Lit::SingleQuotedString(s) => Some(Self::String(s.clone())),
                Lit::Boolean(b) => Some(Self::Bool(*b)),
                Lit::Null => Some(Self::Null),
                _ => None,
            },
            Expr::BinaryOp { left, op, right }
                if matches!(
                    op,
                    Op::Plus
                        | Op::Minus
                        | Op::Multiply
                        | Op::Eq
                        | Op::NotEq
                        | Op::Gt
                        | Op::GtEq
                        | Op::Lt
                        | Op::LtEq
                ) =>
            {
                Some(Self::Binary(op.clone(), child(left)?, child(right)?))
            }
            Expr::Function(f) => {
                let arguments = args(f)?;
                match (
                    f.name.to_string().to_ascii_lowercase().as_str(),
                    arguments.as_slice(),
                ) {
                    ("if", [test, yes, no]) => {
                        Some(Self::If(child(test)?, child(yes)?, child(no)?))
                    }
                    ("coalesce", [_, _, ..]) => Some(Self::Coalesce(
                        arguments
                            .iter()
                            .map(|v| Self::compile(v, state, item, depth + 1))
                            .collect::<Option<_>>()?,
                    )),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn run<'a>(
        &'a self,
        state: Option<i64>,
        item: &'a Json,
        budget: &mut usize,
    ) -> Option<Scalar<'a>> {
        use Scalar::{Bool, Int, Null, Text};
        *budget = budget.checked_sub(1)?;
        match self {
            Self::State => Some(state.map_or(Null, Int)),
            Self::Int(n) => Some(Int(*n)),
            Self::String(s) => Some(Text(s)),
            Self::Bool(b) => Some(Bool(*b)),
            Self::Null => Some(Null),
            Self::Item(path) => {
                let mut value = item;
                for field in path {
                    if value.is_null() {
                        return Some(Null);
                    }
                    let row = value.as_object()?;
                    let Some(next) = row.get(field).or_else(|| {
                        row.iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(field))
                            .map(|(_, v)| v)
                    }) else {
                        return Some(Null);
                    };
                    value = next;
                }
                Scalar::read(value)
            }
            Self::IsNull(v, invert) => Some(Bool((v.run(state, item, budget)? == Null) != *invert)),
            Self::If(cond, yes, no) => match cond.run(state, item, budget)? {
                Bool(true) => yes.run(state, item, budget),
                Bool(false) | Null => no.run(state, item, budget),
                _ => None,
            },
            Self::Coalesce(expressions) => {
                for e in expressions {
                    let v = e.run(state, item, budget)?;
                    if v != Null {
                        return Some(v);
                    }
                }
                Some(Null)
            }
            Self::Binary(op, left, right) => {
                let a = left.run(state, item, budget)?;
                let b = right.run(state, item, budget)?;
                if a == Null || b == Null {
                    return Some(Null);
                }
                match (a, op, b) {
                    (Int(i), Op::Plus, Int(j)) => i.checked_add(j).map(Int),
                    (Int(i), Op::Minus, Int(j)) => i.checked_sub(j).map(Int),
                    (Int(i), Op::Multiply, Int(j)) => i.checked_mul(j).map(Int),
                    (Int(i), Op::Gt, Int(j)) => Some(Bool(i > j)),
                    (Int(i), Op::GtEq, Int(j)) => Some(Bool(i >= j)),
                    (Int(i), Op::Lt, Int(j)) => Some(Bool(i < j)),
                    (Int(i), Op::LtEq, Int(j)) => Some(Bool(i <= j)),
                    (_, Op::Eq | Op::NotEq, _)
                        if std::mem::discriminant(&a) == std::mem::discriminant(&b) =>
                    {
                        Some(Bool((a == b) == (*op == Op::Eq)))
                    }
                    _ => None,
                }
            }
        }
    }
}

fn invalid() -> ::rusqlite::Error {
    ::rusqlite::Error::UserFunctionError("Invalid or unsupported integer REDUCE expression".into())
}

fn fold(ctx: &Context<'_>) -> ::rusqlite::Result<Value> {
    let Some(array) = trino_collections::elements(ctx, 0, "reduce")? else {
        return Ok(Value::Null);
    };
    let initial: String = ctx.get(1)?;
    let state: String = ctx.get(2)?;
    let item: String = ctx.get(3)?;
    let input: String = ctx.get(4)?;
    let result: String = ctx.get(5)?;
    let finish: String = ctx.get(6)?;
    let compile = |s: &str, var: &str, elem: Option<&str>| {
        parse_expression(s)
            .and_then(|expr| Program::compile(&expr, var, elem, 0))
            .ok_or_else(invalid)
    };
    let step = compile(&input, &state, Some(&item))?;
    let output = compile(&finish, &result, None)?;
    let mut value = Some(initial.parse::<i64>().map_err(|_| invalid())?);
    let mut budget = MAX_STEPS;
    for element in &array {
        value = step
            .run(value, element, &mut budget)
            .and_then(Scalar::whole)
            .ok_or_else(invalid)?;
    }
    let answer = output
        .run(value, &Json::Null, &mut budget)
        .and_then(Scalar::whole)
        .ok_or_else(invalid)?;
    Ok(answer.map_or(Value::Null, Value::Integer))
}
