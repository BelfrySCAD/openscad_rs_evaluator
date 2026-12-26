//! The parser: Bison's LALR(1) driver loop over the tables of the C++ grammar, and the action of
//! each production. Using the same tables keeps every syntax error's text the same too.

use super::lexer::{Lexer, Loc, Text};
use super::tables::*;
use crate::ast::*;
use crate::{Position, SharedString};

pub struct SyntaxError {
    pub line: i32,
    pub column: i32,
    pub offset: i32,
    pub reason: String,
}

/// Every walk of the tree recurses once per level: past this a script is a parse error, not a
/// stack overflow.
const MAX_NESTING: u32 = 5000;

/// A grammar symbol's value. Nodes and lists carry their nesting depth.
#[derive(Default)]
enum Val {
    #[default]
    None,
    Str(SharedString),
    Num(f64),
    Node(NodeRef, u32),
    List(NodeList, u32),
}

struct Abort;
type Action = Result<Val, Abort>;

struct Parser {
    origin: SharedString,
    strict_commas: bool,
    error: Option<SyntaxError>, // only the first is kept
    states: Vec<i32>,
    values: Vec<Val>,
    locs: Vec<Loc>,
    /// Index in `values` of the current production's first symbol.
    base: usize,
}

pub fn parse(code: &[u8], origin: &str, strict_commas: bool) -> Result<NodeList, SyntaxError> {
    let mut p = Parser {
        origin: origin.into(),
        strict_commas,
        error: None,
        states: vec![0],
        values: vec![Val::None],
        locs: vec![Loc::default()],
        base: 0,
    };
    let result = p.run(&mut Lexer::new(code));
    match (p.error, result) {
        (Some(e), _) => Err(e),
        (None, Ok(nodes)) => Ok(nodes),
        (None, Err(Abort)) => unreachable!("an aborted parse reports why"),
    }
}

fn table(i: i32, state: i32) -> Option<i32> {
    ((0..=LAST).contains(&i) && CHECK[i as usize] as i32 == state).then(|| TABLE[i as usize] as i32)
}

/// A token's name as Bison shows it: without its quotes, unless it holds a `'` or a `,`.
fn token_name(kind: i32) -> &'static str {
    let name = TNAME[kind as usize];
    match name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) {
        Some(bare) if !bare.contains(['\'', ',']) => bare,
        _ => name,
    }
}

fn syntax_error(state: i32, token: i32) -> String {
    let mut msg = format!("syntax error, unexpected {}", token_name(token));
    let n = PACT[state as usize] as i32;
    if n != PACT_NINF {
        let expected: Vec<i32> = (0.max(-n)..NTOKENS.min(LAST - n + 1))
            .filter(|x| *x != YYerror && table(n + x, *x).is_some_and(|t| t != TABLE_NINF))
            .collect();
        if expected.len() <= 4 {
            for (i, x) in expected.iter().enumerate() {
                msg += if i == 0 { ", expecting " } else { " or " };
                msg += token_name(*x);
            }
        }
    }
    msg
}

fn typed<T: NodeType>(list: NodeList) -> Vec<Typed<T>> {
    list.into_iter().map(Typed::new).collect()
}

impl Parser {
    fn report(&mut self, loc: Loc, reason: String) {
        self.error.get_or_insert(SyntaxError {
            line: loc.first_line,
            column: loc.first_column,
            offset: loc.first_offset,
            reason,
        });
    }

    fn run(&mut self, lexer: &mut Lexer) -> Result<NodeList, Abort> {
        let mut ahead = None;
        loop {
            let state = *self.states.last().unwrap();
            if state == FINAL {
                let Val::List(nodes, _) = std::mem::take(&mut self.values[1]) else { unreachable!() };
                return Ok(nodes);
            }
            let pact = PACT[state as usize] as i32;
            let mut rule = DEFACT[state as usize] as i32;
            if pact != PACT_NINF {
                let token = ahead.get_or_insert_with(|| lexer.next(|loc, msg| self.report(loc, msg)));
                match table(pact + token.kind, token.kind) {
                    Some(next) if next > 0 => {
                        let token = ahead.take().unwrap();
                        self.states.push(next);
                        self.locs.push(token.loc);
                        self.values.push(match token.text {
                            Text::None => Val::None,
                            Text::Str(s) => Val::Str(s),
                            Text::Num(v) => Val::Num(v),
                        });
                        continue;
                    }
                    Some(TABLE_NINF) => rule = 0,
                    Some(reduce) => rule = -reduce,
                    None => {}
                }
            }
            if rule == 0 {
                match &ahead {
                    Some(t) => self.report(t.loc, syntax_error(state, t.kind)),
                    None => self.report(Loc::default(), "syntax error".into()),
                }
                return Err(Abort);
            }
            self.reduce(rule)?;
        }
    }

    fn reduce(&mut self, rule: i32) -> Result<(), Abort> {
        let len = R2[rule as usize] as usize;
        self.base = self.values.len() - len;
        let last = *self.locs.last().unwrap();
        let (line, column, offset) = match len {
            0 => (last.last_line, last.last_column, last.last_offset),
            _ => {
                let first = self.locs[self.base];
                (first.first_line, first.first_column, first.first_offset)
            }
        };
        let loc = Loc { first_line: line, first_column: column, first_offset: offset, ..last };
        let value = self.action(rule, loc)?;
        self.values.truncate(self.base);
        self.states.truncate(self.base);
        self.locs.truncate(self.base);
        let nonterminal = (R1[rule as usize] as i32 - NTOKENS) as usize;
        let state = *self.states.last().unwrap();
        self.states.push(
            table(PGOTO[nonterminal] as i32 + state, state).unwrap_or(DEFGOTO[nonterminal] as i32),
        );
        self.values.push(value);
        self.locs.push(loc);
        Ok(())
    }

    // -- The production's symbols, numbered from 1 as in the grammar.

    fn val(&mut self, i: usize) -> Val {
        std::mem::take(&mut self.values[self.base + i - 1])
    }
    fn node(&mut self, i: usize) -> (NodeRef, u32) {
        let Val::Node(n, d) = self.val(i) else { unreachable!("${i} is a node") };
        (n, d)
    }
    fn list(&mut self, i: usize) -> (NodeList, u32) {
        let Val::List(l, d) = self.val(i) else { unreachable!("${i} is a list") };
        (l, d)
    }
    fn str(&mut self, i: usize) -> SharedString {
        let Val::Str(s) = self.val(i) else { unreachable!("${i} is a string") };
        s
    }
    fn position(&self, loc: Loc) -> Position {
        Position {
            origin: self.origin.clone(),
            line: loc.first_line,
            column: loc.first_column,
            start_offset: loc.first_offset,
            end_offset: loc.last_offset,
        }
    }
    fn ident(&self, name: SharedString, loc: Loc) -> Typed<Identifier> {
        Typed::new(Node::new(NodeKind::Identifier, self.position(loc), Identifier { name }))
    }
    /// The identifier written as symbol `i`.
    fn name(&mut self, i: usize) -> Typed<Identifier> {
        let loc = self.locs[self.base + i - 1];
        let name = self.str(i);
        self.ident(name, loc)
    }
    fn undef(&self, loc: Loc) -> NodeRef {
        Node::new(NodeKind::UndefinedLiteral, self.position(loc), NodeData::UndefinedLiteral)
    }
    /// A node with `under` levels below it.
    fn make(&mut self, kind: NodeKind, loc: Loc, under: u32, data: impl Into<NodeData>) -> Action {
        if under >= MAX_NESTING {
            self.report(loc, format!("nested more than {MAX_NESTING} levels deep"));
            return Err(Abort);
        }
        Ok(Val::Node(Node::new(kind, self.position(loc), data), under + 1))
    }

    /// $1 with the node or the list $i added.
    fn append(&mut self, i: usize) -> Action {
        let (mut list, d) = self.list(1);
        let d = d.max(match self.val(i) {
            Val::Node(n, d) => {
                list.push(n);
                d
            }
            Val::List(mut l, d) => {
                list.append(&mut l);
                d
            }
            _ => unreachable!(),
        });
        Ok(Val::List(list, d))
    }
    fn trailing_comma(&mut self, what: &str) -> Action {
        if self.strict_commas {
            self.report(self.locs[self.base + 1], format!("trailing comma in {what} list"));
        }
        Ok(self.val(1))
    }

    fn binary(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let ((left, a), (right, b)) = (self.node(1), self.node(3));
        self.make(kind, loc, a.max(b), BinaryOp { left, right })
    }
    fn unary(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let (expr, d) = self.node(2);
        self.make(kind, loc, d, UnaryOp { expr })
    }
    fn modifier(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let (child, d) = self.node(2);
        self.make(kind, loc, d, Modifier { child })
    }
    /// `for`, `intersection_for`, `let` as a statement
    fn modular_for(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let ((assignments, a), (body, b)) = (self.list(3), self.list(5));
        self.make(kind, loc, a.max(b), ModularFor { assignments: typed(assignments), body })
    }
    /// `echo`, `assert` as a statement
    fn modular_args(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let ((arguments, a), (children, b)) = (self.list(3), self.list(5));
        self.make(kind, loc, a.max(b), ModularArgs { arguments, children })
    }
    /// `echo`, `assert`, `profile_time` as an expression
    fn args_body(&mut self, kind: NodeKind, loc: Loc, has_body: bool) -> Action {
        let (arguments, a) = self.list(3);
        let (body, b) = if has_body { self.node(5) } else { (self.undef(loc), 1) };
        // A made-up body is not a level the script wrote, but the C++ counts it.
        self.make(kind, loc, a.max(b), ArgsBody { arguments, body })
    }
    fn list_comp(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let ((assignments, a), (body, b)) = (self.list(3), self.node(5));
        self.make(kind, loc, a.max(b), ListCompLet { assignments: typed(assignments), body })
    }
    fn call(&mut self, name: Typed<Identifier>, args: usize, receiver: Option<(NodeRef, u32)>, loc: Loc) -> Action {
        let ((arguments, a), (children, b)) = (self.list(args), self.list(args + 2));
        let (receiver, r) = receiver.map_or((None, 0), |(n, d)| (Some(n), d));
        self.make(NodeKind::ModularCall, loc, a.max(b).max(r), ModularCall { name, arguments, children, receiver })
    }
    fn member(&mut self, loc: Loc) -> Action {
        let ((left, d), member) = (self.node(1), self.name(3));
        self.make(NodeKind::PrimaryMember, loc, d, PrimaryMember { left, member })
    }
    fn file(&mut self, kind: NodeKind, loc: Loc) -> Action {
        let val = self.str(2);
        let filepath = Typed::new(Node::new(NodeKind::StringLiteral, self.position(loc), StringLiteral { val }));
        self.make(kind, loc, 0, FileStatement { filepath })
    }

    /// One arm per production of parser.y, by its number there.
    fn action(&mut self, rule: i32, loc: Loc) -> Action {
        use NodeKind as K;
        match rule {
            // Empty lists, and statements that are only `;`.
            3 | 10 | 17 | 19 | 22 | 28 | 35 | 42 => Ok(Val::List(vec![], 0)),
            // A list of one.
            5 | 6 | 12..=15 | 21 | 31 | 38 | 45 | 134 => {
                let (n, d) = self.node(1);
                Ok(Val::List(vec![n], d))
            }
            4 | 18 | 23 | 24 => self.append(2),
            32 | 39 | 46 | 135 => self.append(3),
            // The bracketed symbol of `( x )`, `{ x }`; unary plus makes no node.
            16 | 20 | 113 | 119 | 146 => Ok(self.val(2)),
            8 => self.file(K::UseStatement, loc),
            9 => self.file(K::IncludeStatement, loc),
            25 => {
                let (name, (parameters, a), (children, b)) = (self.name(2), self.list(4), self.list(6));
                self.make(K::ModuleDeclaration, loc, a.max(b), module(name, parameters, children))
            }
            26 => {
                let (name, (parameters, a), (expr, b)) = (self.name(2), self.list(4), self.node(7));
                let decl = FunctionDeclaration {
                    name,
                    parameters: typed(parameters),
                    expr,
                    pre_name_comments: vec![],
                    post_name_comments: vec![],
                    post_params_comments: vec![],
                };
                self.make(K::FunctionDeclaration, loc, a.max(b), decl)
            }
            27 | 47 => {
                let (name, (expr, d)) = (self.name(1), self.node(3));
                self.make(K::Assignment, loc, d, Assignment { name, expr })
            }
            33 | 34 => {
                let name = self.name(1);
                let (default_value, d) = if rule == 33 {
                    let (n, d) = self.node(3);
                    (Some(n), d)
                } else {
                    (None, 0)
                };
                let p = ParameterDeclaration { name, default_value, leading_comments: vec![], trailing_comments: vec![] };
                self.make(K::ParameterDeclaration, loc, d, p)
            }
            37 => self.trailing_comma("argument"),
            44 => self.trailing_comma("assignment"),
            40 => {
                let (name, (expr, d)) = (self.name(1), self.node(3));
                self.make(K::NamedArgument, loc, d, NamedArgument { name, expr })
            }
            41 => {
                let (expr, d) = self.node(1);
                self.make(K::PositionalArgument, loc, d, PositionalArgument { expr })
            }
            55 => self.modifier(K::ModularModifierShowOnly, loc),
            56 => self.modifier(K::ModularModifierHighlight, loc),
            57 => self.modifier(K::ModularModifierBackground, loc),
            58 => self.modifier(K::ModularModifierDisable, loc),
            59 => {
                let ((condition, a), (true_branch, b)) = (self.node(3), self.list(5));
                self.make(K::ModularIf, loc, a.max(b), ModularIf { condition, true_branch })
            }
            60 => {
                let ((condition, a), (true_branch, b), (false_branch, c)) = (self.node(3), self.list(5), self.list(7));
                self.make(K::ModularIfElse, loc, a.max(b).max(c), ModularIfElse { condition, true_branch, false_branch })
            }
            69 => self.modular_for(K::ModularFor, loc),
            70 => self.modular_for(K::ModularIntersectionFor, loc),
            71 => self.modular_for(K::ModularLet, loc),
            72 => self.modular_args(K::ModularAssert, loc),
            73 => self.modular_args(K::ModularEcho, loc),
            74 => {
                let name = self.name(1);
                self.call(name, 3, None, loc)
            }
            75 => {
                let (receiver, name) = (self.node(1), self.name(3));
                self.call(name, 5, Some(receiver), loc)
            }
            76 | 127 => {
                let name = self.str(1);
                self.make(K::Identifier, loc, 0, Identifier { name })
            }
            77 | 118 => self.member(loc),
            // As statements these two keywords are ordinary module calls.
            78 | 79 => {
                let word = if rule == 78 { "render" } else { "profile_time" };
                let name = self.ident(word.into(), self.locs[self.base]);
                self.call(name, 3, None, loc)
            }
            80 => {
                let ((assignments, a), (body, b)) = (self.list(3), self.node(5));
                self.make(K::LetOp, loc, a.max(b), LetOp { assignments: typed(assignments), body })
            }
            81 => self.args_body(K::AssertOp, loc, true),
            82 => self.args_body(K::AssertOp, loc, false),
            83 => self.args_body(K::EchoOp, loc, true),
            84 => self.args_body(K::EchoOp, loc, false),
            85 => self.args_body(K::ProfileTimeOp, loc, true),
            86 => {
                let ((parameters, a), (body, b)) = (self.list(3), self.node(5));
                self.make(K::FunctionLiteral, loc, a.max(b), FunctionLiteral { parameters: typed(parameters), body })
            }
            87 | 89 => {
                let name = self.str(2);
                let kind = if rule == 87 { K::FunctionReference } else { K::ModuleReference };
                self.make(kind, loc, 0, Reference { name })
            }
            88 => {
                let ((parameters, a), (children, b)) = (self.list(3), self.list(5));
                let data = module(self.ident("".into(), loc), parameters, children);
                let decl = Typed::new(Node::new(K::ModuleDeclaration, self.position(loc), data));
                self.make(K::ModuleLiteral, loc, a.max(b), ModuleLiteral { decl })
            }
            90 => {
                let ((condition, a), (true_expr, b), (false_expr, c)) = (self.node(1), self.node(3), self.node(5));
                self.make(K::TernaryOp, loc, a.max(b).max(c), TernaryOp { condition, true_expr, false_expr })
            }
            92 => self.binary(K::LogicalOrOp, loc),
            93 => self.binary(K::LogicalAndOp, loc),
            94 => self.binary(K::EqualityOp, loc),
            95 => self.binary(K::InequalityOp, loc),
            96 => self.binary(K::LessThanOp, loc),
            97 => self.binary(K::GreaterThanOp, loc),
            98 => self.binary(K::LessThanOrEqualOp, loc),
            99 => self.binary(K::GreaterThanOrEqualOp, loc),
            100 => self.binary(K::BitwiseOrOp, loc),
            101 => self.binary(K::BitwiseAndOp, loc),
            102 => self.binary(K::BitwiseShiftLeftOp, loc),
            103 => self.binary(K::BitwiseShiftRightOp, loc),
            104 => self.binary(K::AdditionOp, loc),
            105 => self.binary(K::SubtractionOp, loc),
            106 => self.binary(K::MultiplicationOp, loc),
            107 => self.binary(K::DivisionOp, loc),
            108 => self.binary(K::ModuloOp, loc),
            109 => self.binary(K::ExponentOp, loc),
            110 => self.unary(K::UnaryMinusOp, loc),
            111 => self.unary(K::LogicalNotOp, loc),
            112 => self.unary(K::BitwiseNotOp, loc),
            116 => {
                let ((left, a), (arguments, b)) = (self.node(1), self.list(3));
                self.make(K::PrimaryCall, loc, a.max(b), PrimaryCall { left, arguments })
            }
            117 => {
                let ((left, a), (index, b)) = (self.node(1), self.node(3));
                self.make(K::PrimaryIndex, loc, a.max(b), PrimaryIndex { left, index })
            }
            122 => self.make(K::UndefinedLiteral, loc, 0, NodeData::UndefinedLiteral),
            123 | 124 => self.make(K::BooleanLiteral, loc, 0, BooleanLiteral { val: rule == 123 }),
            125 => {
                let val = self.str(1);
                self.make(K::StringLiteral, loc, 0, StringLiteral { val })
            }
            126 => {
                let Val::Num(val) = self.val(1) else { unreachable!() };
                self.make(K::NumberLiteral, loc, 0, NumberLiteral { val })
            }
            129 => {
                let ((arguments, a), (children, b)) = (self.list(3), self.list(5));
                self.make(K::RenderExpression, loc, a.max(b), RenderExpression { arguments, children })
            }
            130 => {
                let ((start, a), (end, b)) = (self.node(2), self.node(4));
                let step = Node::new(K::NumberLiteral, self.position(loc), NumberLiteral { val: 1.0 });
                self.make(K::RangeLiteral, loc, a.max(b), RangeLiteral { start, end, step, implicit_step: true })
            }
            131 => {
                let ((start, a), (step, b), (end, c)) = (self.node(2), self.node(4), self.node(6));
                self.make(K::RangeLiteral, loc, a.max(b).max(c), RangeLiteral { start, end, step, implicit_step: false })
            }
            132 => self.make(K::ListComprehension, loc, 0, ListComprehension { elements: vec![] }),
            133 => {
                let (elements, d) = self.list(2);
                self.make(K::ListComprehension, loc, d, ListComprehension { elements })
            }
            147 => self.list_comp(K::ListCompLet, loc),
            148 => {
                let (body, d) = self.node(2);
                self.make(K::ListCompEach, loc, d, ListCompEach { body })
            }
            149 => self.list_comp(K::ListCompFor, loc),
            150 => {
                let ((inits, a), (condition, b)) = (self.list(3), self.node(5));
                let ((incrs, c), (body, d)) = (self.list(7), self.node(9));
                let data = ListCompCFor { inits: typed(inits), condition, incrs: typed(incrs), body };
                self.make(K::ListCompCFor, loc, a.max(b).max(c).max(d), data)
            }
            151 => {
                let ((condition, a), (true_expr, b)) = (self.node(3), self.node(5));
                self.make(K::ListCompIf, loc, a.max(b), ListCompIf { condition, true_expr })
            }
            152 => {
                let ((condition, a), (true_expr, b), (false_expr, c)) = (self.node(3), self.node(5), self.node(7));
                self.make(K::ListCompIfElse, loc, a.max(b).max(c), ListCompIfElse { condition, true_expr, false_expr })
            }
            // Everything else passes its first symbol on.
            _ => Ok(self.val(1)),
        }
    }
}

fn module(name: Typed<Identifier>, parameters: NodeList, children: NodeList) -> ModuleDeclaration {
    ModuleDeclaration {
        name,
        parameters: typed(parameters),
        children,
        pre_name_comments: vec![],
        post_name_comments: vec![],
        post_params_comments: vec![],
    }
}
