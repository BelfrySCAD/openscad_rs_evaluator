//! The AST. One `Node` type holds the position and identity; `NodeData` holds the fields.
//!
//! Nodes are shared (`NodeRef = Arc<Node>`), so an evaluator can keep any node it likes with no
//! lifetime contract to break. A child whose type the grammar fixes is a `Typed<T>`, which reads
//! as a `T`.

use crate::{Position, SharedString};
use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub type NodeRef = Arc<Node>;
pub type NodeList = Vec<NodeRef>;

macro_rules! node_kinds {
    ($($k:ident),* $(,)?) => {
        /// One value per concrete AST node type.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        pub enum NodeKind { $($k),* }
        impl NodeKind {
            pub const ALL: &'static [NodeKind] = &[$(NodeKind::$k),*];
            pub fn name(self) -> &'static str { match self { $(NodeKind::$k => stringify!($k)),* } }
        }
    };
}
node_kinds! {
    CommentLine, BlankLine, CommentSpan, CommentedExpr,
    Identifier, StringLiteral, NumberLiteral, BooleanLiteral, UndefinedLiteral, RangeLiteral,
    ParameterDeclaration, PositionalArgument, NamedArgument, Assignment,
    LetOp, EchoOp, AssertOp, ProfileTimeOp, FunctionLiteral, FunctionReference, ModuleReference, ModuleLiteral,
    UnaryMinusOp, AdditionOp, SubtractionOp, MultiplicationOp, DivisionOp, ModuloOp, ExponentOp,
    BitwiseAndOp, BitwiseOrOp, BitwiseNotOp, BitwiseShiftLeftOp, BitwiseShiftRightOp,
    LogicalAndOp, LogicalOrOp, LogicalNotOp, TernaryOp,
    EqualityOp, InequalityOp, GreaterThanOp, GreaterThanOrEqualOp, LessThanOp, LessThanOrEqualOp,
    PrimaryCall, PrimaryIndex, PrimaryMember, RenderExpression,
    ListCompLet, ListCompEach, ListCompFor, ListCompCFor, ListCompIf, ListCompIfElse, ListComprehension,
    ModularCall, ModularFor, ModularIntersectionFor, ModularLet, ModularEcho, ModularAssert, ModularIf, ModularIfElse,
    ModularModifierShowOnly, ModularModifierHighlight, ModularModifierBackground, ModularModifierDisable,
    ModuleDeclaration, FunctionDeclaration, UseStatement, IncludeStatement,
}

impl NodeKind {
    /// The C++ class tree's `Expression`: a construct that evaluates to a value.
    pub fn is_expression(self) -> bool {
        use NodeKind::*;
        self == CommentedExpr
            || self == ListComprehension
            || (Identifier..=RangeLiteral).contains(&self)
            || (LetOp..=RenderExpression).contains(&self)
    }
    /// The C++ class tree's `ModuleInstantiation`: a statement that makes geometry.
    pub fn is_module_instantiation(self) -> bool {
        (NodeKind::ModularCall..=NodeKind::ModularModifierDisable).contains(&self)
    }
}

/// A node known to hold a `T`.
pub struct Typed<T>(NodeRef, PhantomData<fn() -> T>);

pub trait NodeType: Sized {
    fn from_data(d: &NodeData) -> Option<&Self>;
    fn from_data_mut(d: &mut NodeData) -> Option<&mut Self>;
}

impl<T: NodeType> Typed<T> {
    /// Panics if `node` holds something else; the grammar guarantees it does not.
    pub fn new(node: NodeRef) -> Self {
        assert!(node.cast::<T>().is_some(), "unexpected {} node", node.kind().name());
        Typed(node, PhantomData)
    }
    pub fn try_new(node: &NodeRef) -> Option<Self> {
        node.cast::<T>().map(|_| Typed(node.clone(), PhantomData))
    }
    pub fn node(&self) -> &NodeRef {
        &self.0
    }
    pub fn position(&self) -> &Position {
        &self.0.position
    }
    pub fn kind(&self) -> NodeKind {
        self.0.kind
    }
    /// The fields, for a tree nobody shares yet.
    pub(crate) fn get_mut(&mut self) -> &mut T {
        T::from_data_mut(&mut Arc::get_mut(&mut self.0).expect("tree not shared yet").data).unwrap()
    }
}
impl<T: NodeType> Deref for Typed<T> {
    type Target = T;
    fn deref(&self) -> &T {
        T::from_data(&self.0.data).unwrap()
    }
}
impl<T> Clone for Typed<T> {
    fn clone(&self) -> Self {
        Typed(self.0.clone(), PhantomData)
    }
}
impl<T> PartialEq for Typed<T> {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

macro_rules! node_data {
    ($($t:ident),* $(,)?) => {
        pub enum NodeData { UndefinedLiteral, BlankLine, $($t($t)),* }
        $(impl NodeType for $t {
            fn from_data(d: &NodeData) -> Option<&Self> { if let NodeData::$t(v) = d { Some(v) } else { None } }
            fn from_data_mut(d: &mut NodeData) -> Option<&mut Self> { if let NodeData::$t(v) = d { Some(v) } else { None } }
        }
        impl From<$t> for NodeData { fn from(v: $t) -> Self { NodeData::$t(v) } })*
    };
}
node_data! {
    CommentLine, CommentSpan, CommentedExpr, Identifier, StringLiteral, NumberLiteral, BooleanLiteral, RangeLiteral,
    ParameterDeclaration, PositionalArgument, NamedArgument, Assignment, LetOp, ArgsBody, FunctionLiteral, Reference,
    ModuleLiteral, UnaryOp, BinaryOp, TernaryOp, PrimaryCall, PrimaryIndex, PrimaryMember, RenderExpression,
    ListCompLet, ListCompEach, ListCompCFor, ListCompIf, ListCompIfElse, ListComprehension,
    ModularCall, ModularFor, ModularArgs, ModularIf, ModularIfElse, Modifier,
    ModuleDeclaration, FunctionDeclaration, FileStatement,
}

pub type Comments = Vec<Typed<CommentSpan>>;
pub type Parameters = Vec<Typed<ParameterDeclaration>>;
pub type Assignments = Vec<Typed<Assignment>>;

pub struct CommentLine {
    pub text: SharedString,
}
pub struct CommentSpan {
    pub text: SharedString,
}
/// An expression with inline comments around it (only when comments are kept).
pub struct CommentedExpr {
    pub leading_comments: NodeList,
    pub trailing_comments: NodeList,
    pub expr: NodeRef,
}
pub struct Identifier {
    pub name: SharedString,
}
/// `val` has no quotes, and its escapes are as written.
pub struct StringLiteral {
    pub val: SharedString,
}
pub struct NumberLiteral {
    pub val: f64,
}
pub struct BooleanLiteral {
    pub val: bool,
}
/// `[start:step:end]`. `implicit_step`: the source wrote `[start:end]` and `step` is a made-up 1.
pub struct RangeLiteral {
    pub start: NodeRef,
    pub end: NodeRef,
    pub step: NodeRef,
    pub implicit_step: bool,
}
pub struct ParameterDeclaration {
    pub name: Typed<Identifier>,
    pub default_value: Option<NodeRef>,
    pub leading_comments: Comments,
    pub trailing_comments: Comments,
}
pub struct PositionalArgument {
    pub expr: NodeRef,
}
pub struct NamedArgument {
    pub name: Typed<Identifier>,
    pub expr: NodeRef,
}
/// A statement, and also one entry of a `let`/`for` list.
pub struct Assignment {
    pub name: Typed<Identifier>,
    pub expr: NodeRef,
}
/// `let(assignments...) body`
pub struct LetOp {
    pub assignments: Assignments,
    pub body: NodeRef,
}
/// EchoOp, AssertOp, ProfileTimeOp: `echo(arguments...) body`. A missing body is UndefinedLiteral.
pub struct ArgsBody {
    pub arguments: NodeList,
    pub body: NodeRef,
}
pub struct FunctionLiteral {
    pub parameters: Parameters,
    pub body: NodeRef,
}
/// FunctionReference `function NAME`, ModuleReference `module NAME`: a declaration as a value.
pub struct Reference {
    pub name: SharedString,
}
/// `module(parameters...) { body }` as a value. Holds an ordinary, nameless declaration.
pub struct ModuleLiteral {
    pub decl: Typed<ModuleDeclaration>,
}
pub struct UnaryOp {
    pub expr: NodeRef,
}
pub struct BinaryOp {
    pub left: NodeRef,
    pub right: NodeRef,
}
pub struct TernaryOp {
    pub condition: NodeRef,
    pub true_expr: NodeRef,
    pub false_expr: NodeRef,
}
pub struct PrimaryCall {
    pub left: NodeRef,
    pub arguments: NodeList,
}
pub struct PrimaryIndex {
    pub left: NodeRef,
    pub index: NodeRef,
}
pub struct PrimaryMember {
    pub left: NodeRef,
    pub member: Typed<Identifier>,
}
/// `render() { ... }` where a value is expected: measures its children, draws nothing.
pub struct RenderExpression {
    pub arguments: NodeList,
    pub children: NodeList,
}
/// ListCompLet and ListCompFor. `body` is another clause or an expression.
pub struct ListCompLet {
    pub assignments: Assignments,
    pub body: NodeRef,
}
pub struct ListCompEach {
    pub body: NodeRef,
}
/// `for (inits; condition; incrs) body`
pub struct ListCompCFor {
    pub inits: Assignments,
    pub condition: NodeRef,
    pub incrs: Assignments,
    pub body: NodeRef,
}
pub struct ListCompIf {
    pub condition: NodeRef,
    pub true_expr: NodeRef,
}
pub struct ListCompIfElse {
    pub condition: NodeRef,
    pub true_expr: NodeRef,
    pub false_expr: NodeRef,
}
/// Also a plain vector literal.
pub struct ListComprehension {
    pub elements: NodeList,
}
/// `receiver`: the object of a member call, `lib.mod` in `lib.mod.shape(10);`. Whoever looks a
/// module up by `name` must check it first.
pub struct ModularCall {
    pub name: Typed<Identifier>,
    pub arguments: NodeList,
    pub children: NodeList,
    pub receiver: Option<NodeRef>,
}
/// ModularFor, ModularIntersectionFor, ModularLet: `for (assignments...) body`.
pub struct ModularFor {
    pub assignments: Assignments,
    pub body: NodeList,
}
/// ModularEcho, ModularAssert: `echo(arguments...) children`.
pub struct ModularArgs {
    pub arguments: NodeList,
    pub children: NodeList,
}
pub struct ModularIf {
    pub condition: NodeRef,
    pub true_branch: NodeList,
}
pub struct ModularIfElse {
    pub condition: NodeRef,
    pub true_branch: NodeList,
    pub false_branch: NodeList,
}
/// `!` `#` `%` `*`
pub struct Modifier {
    pub child: NodeRef,
}
pub struct ModuleDeclaration {
    pub name: Typed<Identifier>,
    pub parameters: Parameters,
    pub children: NodeList,
    pub pre_name_comments: Comments,
    pub post_name_comments: Comments,
    pub post_params_comments: Comments,
}
pub struct FunctionDeclaration {
    pub name: Typed<Identifier>,
    pub parameters: Parameters,
    pub expr: NodeRef,
    pub pre_name_comments: Comments,
    pub post_name_comments: Comments,
    pub post_params_comments: Comments,
}
/// UseStatement, IncludeStatement. `filepath.val` is the path without `<` `>`.
pub struct FileStatement {
    pub filepath: Typed<StringLiteral>,
}

// -- Node identity ---------------------------------------------------------

thread_local! {
    static NUMBERING: Cell<Option<(u32, u32)>> = const { Cell::new(None) }; // (tree id, next slot)
}
static NEXT_TREE_ID: AtomicU32 = AtomicU32::new(1); // 0 is reserved for loose nodes
static NEXT_LOOSE_SLOT: AtomicU32 = AtomicU32::new(0);

/// Gives every node built while it lives one tree id, and slots dense within it. A nested one
/// joins the outer, so a parse and its comment pass stay one tree.
pub struct ParseNumberingScope {
    installed: bool,
}
impl ParseNumberingScope {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let installed = NUMBERING.get().is_none();
        if installed {
            NUMBERING.set(Some((NEXT_TREE_ID.fetch_add(1, Ordering::Relaxed), 0)));
        }
        ParseNumberingScope { installed }
    }
}
impl Drop for ParseNumberingScope {
    fn drop(&mut self) {
        if self.installed {
            NUMBERING.set(None);
        }
    }
}

/// `tree_id` and `slot` address the node's scope in a `ScopeTable`. The scope cannot live in the
/// node: one parsed file is shared by every script that includes it, each with its own scopes.
pub struct Node {
    kind: NodeKind,
    pub position: Position,
    tree_id: u32,
    slot: u32,
    pub data: NodeData,
}

impl Node {
    pub fn new(kind: NodeKind, position: Position, data: impl Into<NodeData>) -> NodeRef {
        let (tree_id, slot) = match NUMBERING.get() {
            Some((tree, next)) => {
                NUMBERING.set(Some((tree, next + 1)));
                (tree, next)
            }
            None => (0, NEXT_LOOSE_SLOT.fetch_add(1, Ordering::Relaxed)),
        };
        Arc::new(Node { kind, position, tree_id, slot, data: data.into() })
    }
    pub fn kind(&self) -> NodeKind {
        self.kind
    }
    pub fn position(&self) -> &Position {
        &self.position
    }
    pub fn tree_id(&self) -> u32 {
        self.tree_id
    }
    pub fn slot(&self) -> u32 {
        self.slot
    }
    pub fn cast<T: NodeType>(&self) -> Option<&T> {
        T::from_data(&self.data)
    }
    /// The fields as a `T`. Panics when the node holds something else.
    pub fn as_<T: NodeType>(&self) -> &T {
        self.cast().unwrap_or_else(|| panic!("{} is not a {}", self.kind.name(), std::any::type_name::<T>()))
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}@{} {}", self.kind.name(), self.position, self)
    }
}

// -- Text form -------------------------------------------------------------

/// Lower binds looser. 0: forms that need parentheses inside any operator. 100: never need them.
fn precedence(kind: NodeKind) -> i32 {
    use NodeKind::*;
    match kind {
        TernaryOp | LetOp | EchoOp | AssertOp | ProfileTimeOp | FunctionLiteral | FunctionReference
        | ModuleReference | ModuleLiteral => 0,
        LogicalOrOp => 1,
        LogicalAndOp => 2,
        EqualityOp | InequalityOp => 3,
        LessThanOp | GreaterThanOp | LessThanOrEqualOp | GreaterThanOrEqualOp => 4,
        BitwiseOrOp => 5,
        BitwiseAndOp => 6,
        BitwiseShiftLeftOp | BitwiseShiftRightOp => 7,
        AdditionOp | SubtractionOp => 8,
        MultiplicationOp | DivisionOp | ModuloOp => 9,
        UnaryMinusOp | LogicalNotOp | BitwiseNotOp => 10,
        ExponentOp => 11,
        _ => 100,
    }
}

/// The source text of an operator or modifier; "" for every other kind.
pub fn operator_symbol(kind: NodeKind) -> &'static str {
    use NodeKind::*;
    match kind {
        UnaryMinusOp | SubtractionOp => "-",
        LogicalNotOp | ModularModifierShowOnly => "!",
        BitwiseNotOp => "~",
        AdditionOp => "+",
        MultiplicationOp | ModularModifierDisable => "*",
        DivisionOp => "/",
        ModuloOp | ModularModifierBackground => "%",
        ExponentOp => "^",
        BitwiseAndOp => "&",
        BitwiseOrOp => "|",
        BitwiseShiftLeftOp => "<<",
        BitwiseShiftRightOp => ">>",
        LogicalAndOp => "&&",
        LogicalOrOp => "||",
        EqualityOp => "==",
        InequalityOp => "!=",
        GreaterThanOp => ">",
        GreaterThanOrEqualOp => ">=",
        LessThanOp => "<",
        LessThanOrEqualOp => "<=",
        ModularModifierHighlight => "#",
        _ => "",
    }
}

/// The shortest text that reads back as `v`, as C++ `std::to_chars` writes it: fixed or
/// scientific, whichever is shorter, fixed on a tie.
pub fn shortest_number(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "nan" } else if v > 0.0 { "inf" } else { "-inf" }.into();
    }
    let sci = format!("{v:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let sci = format!("{mantissa}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    let fixed = format!("{v}");
    if fixed.len() <= sci.len() {
        fixed
    } else {
        sci
    }
}

pub(crate) struct Joined<'a, T>(pub &'a [T], pub &'a str);
impl<T: fmt::Display> fmt::Display for Joined<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, x) in self.0.iter().enumerate() {
            if i != 0 {
                f.write_str(self.1)?;
            }
            x.fmt(f)?;
        }
        Ok(())
    }
}
fn commas<T>(items: &[T]) -> Joined<'_, T> {
    Joined(items, ", ")
}

impl<T: NodeType> fmt::Display for Typed<T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

fn operand(f: &mut fmt::Formatter, child: &Node, parens: bool) -> fmt::Result {
    if parens {
        write!(f, "({child})")
    } else {
        write!(f, "{child}")
    }
}

/// A statement's children: nothing, one bare child, or `{ a b }`.
fn child_block(f: &mut fmt::Formatter, children: &[NodeRef]) -> fmt::Result {
    match children {
        [] => Ok(()),
        [one] => write!(f, " {one}"),
        many => write!(f, " {{ {} }}", Joined(many, " ")),
    }
}

/// Always braced, with a `;` after every child: inside an expression no statement printer adds
/// them, and an unbraced lone child would not parse back.
fn terminated_block(f: &mut fmt::Formatter, children: &[NodeRef]) -> fmt::Result {
    f.write_str("{ ")?;
    for c in children {
        write!(f, "{c}; ")?;
    }
    f.write_str("}")
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        use NodeData as D;
        let kind = self.kind;
        match &self.data {
            D::CommentLine(n) => write!(f, "//{}", n.text),
            D::BlankLine => Ok(()),
            D::CommentSpan(n) => write!(f, "/*{}*/", n.text),
            D::CommentedExpr(n) => {
                for c in &n.leading_comments {
                    write!(f, "{c} ")?;
                }
                write!(f, "{}", n.expr)?;
                for c in &n.trailing_comments {
                    write!(f, " {c}")?;
                }
                Ok(())
            }
            D::Identifier(n) => f.write_str(&n.name),
            D::StringLiteral(n) => write!(f, "\"{}\"", n.val),
            D::NumberLiteral(n) => f.write_str(&shortest_number(n.val)),
            D::BooleanLiteral(n) => write!(f, "{}", n.val),
            D::UndefinedLiteral => f.write_str("undef"),
            D::RangeLiteral(n) if n.implicit_step => write!(f, "[{} : {}]", n.start, n.end),
            D::RangeLiteral(n) => write!(f, "[{} : {} : {}]", n.start, n.step, n.end),
            D::ParameterDeclaration(n) => match &n.default_value {
                Some(d) if d.kind != NodeKind::UndefinedLiteral => write!(f, "{}={d}", n.name),
                _ => write!(f, "{}", n.name),
            },
            D::PositionalArgument(n) => write!(f, "{}", n.expr),
            D::NamedArgument(n) => write!(f, "{} = {}", n.name, n.expr),
            D::Assignment(n) => write!(f, "{} = {}", n.name, n.expr),
            D::LetOp(n) => write!(f, "let({}) {}", commas(&n.assignments), n.body),
            D::ArgsBody(n) => {
                let word = match kind {
                    NodeKind::EchoOp => "echo",
                    NodeKind::AssertOp => "assert",
                    _ => "profile_time",
                };
                write!(f, "{word}({}) {}", commas(&n.arguments), n.body)
            }
            D::FunctionLiteral(n) => write!(f, "function({}) {}", commas(&n.parameters), n.body),
            D::Reference(n) if kind == NodeKind::FunctionReference => write!(f, "function {}", n.name),
            D::Reference(n) => write!(f, "module {}", n.name),
            D::ModuleLiteral(n) => {
                write!(f, "module({}) ", commas(&n.decl.parameters))?;
                terminated_block(f, &n.decl.children)
            }
            D::UnaryOp(n) => {
                f.write_str(operator_symbol(kind))?;
                operand(f, &n.expr, precedence(n.expr.kind) < 10)
            }
            D::BinaryOp(n) => {
                // The side that does not associate needs parentheses at equal precedence too.
                let prec = precedence(kind);
                let right_assoc = (kind == NodeKind::ExponentOp) as i32;
                operand(f, &n.left, precedence(n.left.kind) < prec + right_assoc)?;
                write!(f, " {} ", operator_symbol(kind))?;
                operand(f, &n.right, precedence(n.right.kind) < prec + 1 - right_assoc)
            }
            D::TernaryOp(n) => write!(f, "{} ? {} : {}", n.condition, n.true_expr, n.false_expr),
            D::PrimaryCall(n) => write!(f, "{}({})", n.left, commas(&n.arguments)),
            D::PrimaryIndex(n) => write!(f, "{}[{}]", n.left, n.index),
            D::PrimaryMember(n) => write!(f, "{}.{}", n.left, n.member),
            D::RenderExpression(n) => {
                write!(f, "render({}) ", commas(&n.arguments))?;
                terminated_block(f, &n.children)
            }
            D::ListCompLet(n) => {
                let word = if kind == NodeKind::ListCompFor { "for (" } else { "let(" };
                write!(f, "{word}{}) {}", commas(&n.assignments), n.body)
            }
            D::ListCompEach(n) => write!(f, "each {}", n.body),
            D::ListCompCFor(n) => {
                write!(f, "for ({}; {}; {}) {}", commas(&n.inits), n.condition, commas(&n.incrs), n.body)
            }
            D::ListCompIf(n) => write!(f, "if ({}) {}", n.condition, n.true_expr),
            D::ListCompIfElse(n) => write!(f, "if ({}) {} else {}", n.condition, n.true_expr, n.false_expr),
            D::ListComprehension(n) => write!(f, "[{}]", commas(&n.elements)),
            D::ModularCall(n) => {
                if let Some(r) = &n.receiver {
                    write!(f, "{r}.")?;
                }
                write!(f, "{}({})", n.name, commas(&n.arguments))?;
                child_block(f, &n.children)
            }
            D::ModularFor(n) => {
                let word = match kind {
                    NodeKind::ModularFor => "for",
                    NodeKind::ModularIntersectionFor => "intersection_for",
                    _ => "let", // "let (" is the statement, "let(" the expression
                };
                write!(f, "{word} ({})", commas(&n.assignments))?;
                child_block(f, &n.body)
            }
            D::ModularArgs(n) => {
                let word = if kind == NodeKind::ModularEcho { "echo" } else { "assert" };
                write!(f, "{word}({})", commas(&n.arguments))?;
                child_block(f, &n.children)
            }
            D::ModularIf(n) => {
                write!(f, "if ({})", n.condition)?;
                child_block(f, &n.true_branch)
            }
            D::ModularIfElse(n) => {
                write!(f, "if ({})", n.condition)?;
                child_block(f, &n.true_branch)?;
                f.write_str(" else")?;
                child_block(f, &n.false_branch)
            }
            D::Modifier(n) => write!(f, "{}{}", operator_symbol(kind), n.child),
            D::ModuleDeclaration(n) => {
                write!(f, "module {}({})", n.name, commas(&n.parameters))?;
                if n.children.is_empty() {
                    f.write_str(" {}")
                } else {
                    write!(f, " {{ {} }}", Joined(&n.children, " "))
                }
            }
            D::FunctionDeclaration(n) => {
                write!(f, "function {}({}) = {};", n.name, commas(&n.parameters), n.expr)
            }
            D::FileStatement(n) => {
                let word = if kind == NodeKind::UseStatement { "use" } else { "include" };
                write!(f, "{word} <{}>", n.filepath.val)
            }
        }
    }
}
