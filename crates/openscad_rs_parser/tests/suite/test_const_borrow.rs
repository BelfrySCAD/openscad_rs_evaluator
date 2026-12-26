// Scopes and nodes are read through shared borrows alone, and a shared borrow
// gives no way to change them.
use crate::common::*;

fn read_only_lookup<'a>(borrowed: &Node, table: &'a ScopeTable, name: &str) -> Option<&'a NodeRef> {
    table.lookup_variable(table.get(borrowed)?, name)
}

#[test]
fn ConstBorrow__ScopeAccessorsAreConstCorrect() {
    // The C++ checks these signatures with static_assert. Here the compiler does, by type.
    let _: fn(&ScopeTable, &Node) -> Option<ScopeId> = ScopeTable::get;
    let _: for<'a> fn(&'a ScopeTable, ScopeId, &str) -> Option<&'a NodeRef> = ScopeTable::lookup_variable;
    let _: for<'a> fn(&'a ScopeTable, ScopeId, &str) -> Option<&'a NodeRef> = ScopeTable::lookup_function;
    let _: for<'a> fn(&'a ScopeTable, ScopeId, &str) -> Option<&'a NodeRef> = ScopeTable::lookup_module;
    let _: fn(&ScopeTable, ScopeId) -> Option<ScopeId> = ScopeTable::parent;
    fn shared<T: Send + Sync>() {}
    shared::<Scope>();
    shared::<NodeRef>();
}

#[test]
fn ConstBorrow__ReadOnlyLookupWorksThroughConstReferences() {
    let ast = parse_src("y = 10;\nfunction f(a = y) = a;");
    let root = build_scopes(&ast);
    let func = cast!(FunctionDeclaration, ast[1]);
    let borrowed: &Node = func.parameters[0].default_value.as_ref().unwrap();
    let resolved = read_only_lookup(borrowed, &root.table, "y").unwrap();
    assert_eq!(resolved.kind(), NodeKind::Assignment);
}
