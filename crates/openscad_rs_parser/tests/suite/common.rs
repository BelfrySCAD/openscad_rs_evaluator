pub use openscad_rs_parser::serialization::*;
pub use openscad_rs_parser::source_map::*;
pub use openscad_rs_parser::utf8_path::*;
pub use openscad_rs_parser::*;
pub use std::sync::Arc;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub fn try_parse(code: impl AsRef<[u8]>) -> Result<NodeList> {
    get_ast_from_string(code, false, "<string>")
}
pub fn parse_src(code: impl AsRef<[u8]>) -> NodeList {
    try_parse(code).unwrap_or_else(|e| panic!("{e}"))
}
/// The value of `x = {code};`
pub fn E(code: &str) -> NodeRef {
    parse_src(format!("x = {code};"))[0].as_::<Assignment>().expr.clone()
}
/// The scope of a node. Fails the test when the node has none.
pub fn scope_of(tree: &Scope, node: &impl AsNode) -> Scope {
    tree.scope_of(node.as_node()).expect("the node has a scope")
}

pub trait AsNode {
    fn as_node(&self) -> &NodeRef;
}
impl AsNode for NodeRef {
    fn as_node(&self) -> &NodeRef {
        self
    }
}
impl<T: NodeType> AsNode for Typed<T> {
    fn as_node(&self) -> &NodeRef {
        self.node()
    }
}
impl<T: AsNode> AsNode for Option<T> {
    fn as_node(&self) -> &NodeRef {
        self.as_ref().expect("a node").as_node()
    }
}
impl<T: AsNode> AsNode for &T {
    fn as_node(&self) -> &NodeRef {
        (*self).as_node()
    }
}

macro_rules! is {
    ($k:ident, $x:expr) => {
        AsNode::as_node(&$x).kind() == NodeKind::$k
    };
}
/// The node as its fields; fails the test when it is another kind.
macro_rules! cast {
    ($k:ident, $x:expr) => {{
        let x = &$x;
        let node = AsNode::as_node(x);
        assert_eq!(node.kind(), NodeKind::$k);
        cast_as!($k, node)
    }};
}
macro_rules! cast_as {
    (UnaryMinusOp, $n:expr) => { Typed::<UnaryOp>::new($n.clone()) };
    (LogicalNotOp, $n:expr) => { Typed::<UnaryOp>::new($n.clone()) };
    (BitwiseNotOp, $n:expr) => { Typed::<UnaryOp>::new($n.clone()) };
    (EchoOp, $n:expr) => { Typed::<ArgsBody>::new($n.clone()) };
    (AssertOp, $n:expr) => { Typed::<ArgsBody>::new($n.clone()) };
    (ProfileTimeOp, $n:expr) => { Typed::<ArgsBody>::new($n.clone()) };
    (FunctionReference, $n:expr) => { Typed::<Reference>::new($n.clone()) };
    (ModuleReference, $n:expr) => { Typed::<Reference>::new($n.clone()) };
    (ListCompFor, $n:expr) => { Typed::<ListCompLet>::new($n.clone()) };
    (ModularIntersectionFor, $n:expr) => { Typed::<ModularFor>::new($n.clone()) };
    (ModularLet, $n:expr) => { Typed::<ModularFor>::new($n.clone()) };
    (ModularEcho, $n:expr) => { Typed::<ModularArgs>::new($n.clone()) };
    (ModularAssert, $n:expr) => { Typed::<ModularArgs>::new($n.clone()) };
    (ModularModifierShowOnly, $n:expr) => { Typed::<Modifier>::new($n.clone()) };
    (ModularModifierHighlight, $n:expr) => { Typed::<Modifier>::new($n.clone()) };
    (ModularModifierBackground, $n:expr) => { Typed::<Modifier>::new($n.clone()) };
    (ModularModifierDisable, $n:expr) => { Typed::<Modifier>::new($n.clone()) };
    (UseStatement, $n:expr) => { Typed::<FileStatement>::new($n.clone()) };
    (IncludeStatement, $n:expr) => { Typed::<FileStatement>::new($n.clone()) };
    (Assignment, $n:expr) => { Typed::<Assignment>::new($n.clone()) };
    (BooleanLiteral, $n:expr) => { Typed::<BooleanLiteral>::new($n.clone()) };
    (CommentedExpr, $n:expr) => { Typed::<CommentedExpr>::new($n.clone()) };
    (FunctionDeclaration, $n:expr) => { Typed::<FunctionDeclaration>::new($n.clone()) };
    (FunctionLiteral, $n:expr) => { Typed::<FunctionLiteral>::new($n.clone()) };
    (Identifier, $n:expr) => { Typed::<Identifier>::new($n.clone()) };
    (LetOp, $n:expr) => { Typed::<LetOp>::new($n.clone()) };
    (ListCompCFor, $n:expr) => { Typed::<ListCompCFor>::new($n.clone()) };
    (ListCompEach, $n:expr) => { Typed::<ListCompEach>::new($n.clone()) };
    (ListCompIf, $n:expr) => { Typed::<ListCompIf>::new($n.clone()) };
    (ListCompIfElse, $n:expr) => { Typed::<ListCompIfElse>::new($n.clone()) };
    (ListCompLet, $n:expr) => { Typed::<ListCompLet>::new($n.clone()) };
    (ListComprehension, $n:expr) => { Typed::<ListComprehension>::new($n.clone()) };
    (ModularCall, $n:expr) => { Typed::<ModularCall>::new($n.clone()) };
    (ModularFor, $n:expr) => { Typed::<ModularFor>::new($n.clone()) };
    (ModularIf, $n:expr) => { Typed::<ModularIf>::new($n.clone()) };
    (ModularIfElse, $n:expr) => { Typed::<ModularIfElse>::new($n.clone()) };
    (ModuleDeclaration, $n:expr) => { Typed::<ModuleDeclaration>::new($n.clone()) };
    (ModuleLiteral, $n:expr) => { Typed::<ModuleLiteral>::new($n.clone()) };
    (NamedArgument, $n:expr) => { Typed::<NamedArgument>::new($n.clone()) };
    (NumberLiteral, $n:expr) => { Typed::<NumberLiteral>::new($n.clone()) };
    (ParameterDeclaration, $n:expr) => { Typed::<ParameterDeclaration>::new($n.clone()) };
    (PositionalArgument, $n:expr) => { Typed::<PositionalArgument>::new($n.clone()) };
    (PrimaryCall, $n:expr) => { Typed::<PrimaryCall>::new($n.clone()) };
    (PrimaryIndex, $n:expr) => { Typed::<PrimaryIndex>::new($n.clone()) };
    (PrimaryMember, $n:expr) => { Typed::<PrimaryMember>::new($n.clone()) };
    (RangeLiteral, $n:expr) => { Typed::<RangeLiteral>::new($n.clone()) };
    (RenderExpression, $n:expr) => { Typed::<RenderExpression>::new($n.clone()) };
    (StringLiteral, $n:expr) => { Typed::<StringLiteral>::new($n.clone()) };
    (TernaryOp, $n:expr) => { Typed::<TernaryOp>::new($n.clone()) };
    ($binary:ident, $n:expr) => { Typed::<BinaryOp>::new($n.clone()) };
}
/// A scope lookup found exactly this node.
macro_rules! assert_node {
    ($found:expr, $node:expr) => {
        assert!(Arc::ptr_eq($found.expect("found"), AsNode::as_node(&$node)))
    };
}

/// The tests that change the environment, or that depend on it, take turns.
pub fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("oscad_rs_test_{}_{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // With `/`, as generic_string in C++: in a script `\` begins an escape.
        TempDir(dir.to_str().unwrap().replace('\\', "/").into())
    }
    pub fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.0.display())
    }
    pub fn write(&self, name: &str, text: &str) -> String {
        let path = self.at(name);
        std::fs::create_dir_all(self.0.join(name).parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
