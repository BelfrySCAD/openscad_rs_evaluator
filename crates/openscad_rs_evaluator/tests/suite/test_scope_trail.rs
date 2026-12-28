use crate::common::*;

#[test]
fn ScopeTrailStorage__SetAtSameLevelOverwritesLatestValue() {
    let mut storage = ScopeTrailStorage::new();
    let level = storage.open_level(0);
    let _ = storage.set("i", 1, level);
    let _ = storage.set("i", 2, level);
    let _ = storage.set("i", 3, level);
    assert!(storage.lookup("i", level).is_some());
    assert_eq!(*storage.lookup("i", level).unwrap(), 3);
}

#[test]
fn ScopeTrailStorage__SetAtSameLevelDoesNotAccumulateEntries() {
    // The actual optimization this session added: repeated set() calls at
    // the SAME level (a for-loop variable rebound every iteration without
    // opening a new level, or sibling same-block statements reassigning
    // the same name) must overwrite in place, not grow the underlying
    // stack -- verified via the test-only accessor, since correctness
    // alone (SetAtSameLevelOverwritesLatestValue above) can't distinguish
    // "overwrote in place" from "pushed and lookup() happens to find the
    // newest one anyway."
    let mut storage = ScopeTrailStorage::new();
    let level = storage.open_level(0);
    for i in 0..1000 {
        let _ = storage.set("i", i, level);
    }
    assert_eq!(storage.debug_entry_count_for_testing("i"), 1);
}

#[test]
fn ScopeTrailStorage__SetAtANewLevelStillPushes() {
    // The optimization must not collapse GENUINE nested bindings -- a
    // child level's own set() for the same name is a real new binding
    // (must be poppable back to the parent's value), not a same-level
    // rebind.
    let mut storage = ScopeTrailStorage::new();
    let parent_level = storage.open_level(0);
    let _ = storage.set("x", 1, parent_level);
    let child_level = storage.open_level(parent_level);
    let _ = storage.set("x", 2, child_level);
    assert_eq!(storage.debug_entry_count_for_testing("x"), 2);
    assert!(storage.lookup("x", child_level).is_some());
    assert_eq!(*storage.lookup("x", child_level).unwrap(), 2);
    storage.pop_level(child_level);
    assert!(storage.lookup("x", parent_level).is_some());
    assert_eq!(*storage.lookup("x", parent_level).unwrap(), 1);
}

#[test]
fn ScopeTrailStorage__PopLevelAfterManySameLevelSetsRestoresParentValue() {
    // The end-to-end correctness case a for-loop actually exercises: many
    // same-level rebinds of the loop variable, then the level closes
    // (loop exits) -- the parent's own binding for that name (if any) must
    // resurface untouched, and the now-closed level's value must not leak.
    let mut storage = ScopeTrailStorage::new();
    let parent_level = storage.open_level(0);
    let _ = storage.set("i", -1, parent_level);
    let loop_level = storage.open_level(parent_level);
    for i in 0..999 {
        let _ = storage.set("i", i, loop_level);
    }
    assert!(storage.lookup("i", loop_level).is_some());
    assert_eq!(*storage.lookup("i", loop_level).unwrap(), 998);
    storage.pop_level(loop_level);
    assert!(storage.lookup("i", parent_level).is_some());
    assert_eq!(*storage.lookup("i", parent_level).unwrap(), -1);
}

#[test]
fn ScopeTrailStorage__PoppedLevelTerminatesADescendantsAncestryWalk() {
    // Pins the two invariants the level->parent table has to keep, whatever
    // it is implemented with (it is a vector indexed by level, not a map, for
    // allocation reasons -- see ScopeTrailStorage::parent_): a popped level
    // stops an ancestry walk dead rather than forwarding it to the
    // grandparent, and level numbers are never reused afterwards.
    let mut storage = ScopeTrailStorage::new();
    let grand_parent = storage.open_level(0);
    let _ = storage.set("x", 7, grand_parent);
    let parent = storage.open_level(grand_parent);
    let child = storage.open_level(parent);
    assert!(storage.lookup("x", child).is_some());
    assert_eq!(*storage.lookup("x", child).unwrap(), 7);

    storage.pop_level(parent); // child is still live (an escaping closure)
    assert!(storage.lookup("x", child).is_none());
    assert_ne!(storage.open_level(0), parent); // levels are never renumbered

    // The grandparent's own binding is untouched -- only the walk THROUGH
    // the popped level is cut.
    assert!(storage.lookup("x", grand_parent).is_some());
    assert_eq!(*storage.lookup("x", grand_parent).unwrap(), 7);
}

#[test]
fn IndexedScopeTrailStorage__SetAtSameLevelDoesNotAccumulateEntries() {
    let mut storage = ScopeTrailStorage::new();
    let level = storage.open_level(0);
    for i in 0..1000 {
        let _ = storage.set("$fn", i, level);
    }
    assert_eq!(storage.debug_entry_count_for_testing("$fn"), 1);
    assert!(storage.lookup("$fn", level).is_some());
    assert_eq!(*storage.lookup("$fn", level).unwrap(), 999);
}

// popLevel must remove the entry belonging to THE LEVEL BEING POPPED, not
// blindly pop_back() whatever happens to be physically last -- the exact
// out-of-order-pop bug class ScopeTrailStorage::popLevel's own doc comment
// already describes (and fixed) for the non-indexed twin; this indexed
// variant kept the blind pop until Op::CallChildren's forwarding frame
// (bytecode_vm.cpp) became the first real caller to violate LIFO view
// destruction on the dyn trail. Level shape mirrors that real scenario
// exactly: E (a children() call's own effCtx, opened first) and L (the
// forwarding evalCtx, opened later, moved into a VmFrame) both set the
// same name; E pops FIRST while L is still live. The blind pop removed
// L's entry -- the still-live forwarded value -- leaving a lookup from L
// falling through to the root default (caught for real: children($fn=9)
// read back as 0 inside the forwarded child).
#[test]
fn IndexedScopeTrailStorage__PopLevelRemovesItsOwnEntryNotThePhysicallyLastOne() {
    let mut storage = ScopeTrailStorage::new();
    let root = storage.open_level(0);
    let _ = storage.set("$fn", 0, root);
    let e = storage.open_level(root); // effCtx's own level
    let _ = storage.set("$fn", 9, e);
    let l = storage.open_level(root); // forwarding evalCtx's level, opened AFTER e
    let _ = storage.set("$fn", 9, l);
    storage.pop_level(e); // e dies while l is still live -- non-LIFO
    assert!(storage.lookup("$fn", l).is_some());
    assert_eq!(*storage.lookup("$fn", l).unwrap(), 9);
    storage.pop_level(l);
    assert!(storage.lookup("$fn", root).is_some());
    assert_eq!(*storage.lookup("$fn", root).unwrap(), 0);
}

// A captured (closure) level's own ancestor must stay alive even after
// EVERY other TrailView referencing that ancestor has gone out of scope --
// see TrailView::openChild's own doc comment (parentView_) for why. This
// reproduces the exact level shape a real escaping-closure scenario builds
// (traced from `function make(x,table)=let(table=...) x!=undef?
// make(table=table)(v=x) : function(v) v!=undef?
// let(nt=concat(table,[v])) make(table=nt) : table;`), with each C++ scope
// block standing in for one tail-call step's EvalContext going out of
// scope once its owning call returns:
//   1) M1_CALL (isolated call level for the outer make(10))
//   2) M1_LET  (its own let(table=...) child level)
//   3) M2_CALL (a NESTED, non-tail recursive make(table=table) call --
//      isolated, since callCtxFor's sameSpan check correctly refuses to
//      treat same-function recursion as "still nested")
//   4) M2_LET  (that call's own let(table=...))
//   5) C1_CALL (capturedLet-rooted: invoking the closure captured at
//      M2_LET, continuing ITS ancestry rather than the caller's)
//   6) C1_LET  (that invocation's own let(newtable=...))
//   7) M3_CALL (a SECOND tail-hop into the NAMED function make(table=
//      newtable) -- also isolated, not capturedLet-based)
//   8) M3_LET  (that hop's own let(table=...) -- this is the level the
//      SECOND closure, C2, actually captures)
// After every one of 1-8 goes out of scope except the shared_ptr a
// "Closure" would hold (mirroring M3_LET, i.e. what capturedLet points
// to), invoking that closure must still resolve `table` -- bound all the
// way back at M3_LET itself, so this specific case doesn't even need to
// walk past one level, but the SURROUNDING chain (steps 1-7) must not have
// corrupted or blocked that walk on its own way out.
// An older level that sets a name after a newer, still-live one did (the main
// script's `wall`, set after an imported library's) must not hide the newer's.
#[test]
fn ScopeTrailStorage__AnOlderLevelSettingLaterHidesNothing() {
    let mut s = ScopeTrailStorage::new();
    let root = s.open_level(0);
    let lib = s.open_level(0);
    let _ = s.set("wall", 2, lib);
    let _ = s.set("wall", 9, root);
    let _ = s.set("wall", 10, root);  // and overwrites its own, wherever it sits
    assert!(s.lookup("wall", lib).is_some());
    assert_eq!(*s.lookup("wall", lib).unwrap(), 2);
    assert_eq!(*s.lookup("wall", root).unwrap(), 10);
    assert_eq!(s.debug_entry_count_for_testing("wall"), 2);
    s.pop_level(lib);
    assert_eq!(*s.lookup("wall", root).unwrap(), 10);
}

#[test]
fn IndexedScopeTrailStorage__AnOlderLevelSettingLaterHidesNothing() {
    let mut s = ScopeTrailStorage::new();
    let root = s.open_level(0);
    let lib = s.open_level(0);
    let _ = s.set("$fn", 2, lib);
    let _ = s.set("$fn", 9, root);
    let _ = s.set("$fn", 10, root);
    assert!(s.lookup("$fn", lib).is_some());
    assert_eq!(*s.lookup("$fn", lib).unwrap(), 2);
    assert_eq!(*s.lookup("$fn", root).unwrap(), 10);
    s.pop_level(lib);
    assert_eq!(*s.lookup("$fn", root).unwrap(), 10);
}

#[test]
fn TrailView__EscapingClosureThroughDoubleTailHopStillSeesAncestorAfterChainUnwinds() {
    let captured_let;
    {
        let root = TrailView::make_root();
        let m1Call = root.open_child(true);
        m1Call.set("x", 10);
        let m1Let = m1Call.open_child(false);
        m1Let.set("table", 123);
        let m2Call = m1Let.open_child(true);
        m2Call.set("table", 123);
        let m2Let = m2Call.open_child(false);
        m2Let.set("table", 123);
        let c1Call = m2Let.open_child(false);
        c1Call.set("v", 10);
        let c1Let = c1Call.open_child(false);
        c1Let.set("newtable", 1230);
        let m3Call = c1Let.open_child(true);
        m3Call.set("table", 1230);
        let m3Let = m3Call.open_child(false);
        m3Let.set("table", 1230);
        captured_let = m3Let;
    } // every level above except capturedLet's own (m3Let) goes out of scope here

    let c2Call = captured_let.open_child(false);
    assert!(c2Call.find("table").is_some());
    assert_eq!(c2Call.find("table").unwrap(), 1230);
}

#[test]
fn TrailView__MinimalTwoLevelKeepAlive() {
    let captured;
    {
        let root = TrailView::make_root();
        let parent = root.open_child(true);
        parent.set("x", 42);
        let child = parent.open_child(false);
        captured = child;
    }
    let grandchild = captured.open_child(false);
    assert!(grandchild.find("x").is_some());
    assert_eq!(grandchild.find("x").unwrap(), 42);
}

// parent_ (level -> parent level) used to grow by one int per level ever
// opened and never shrink: 3 x 64MB vectors on a 13M-call script, plus the
// copy at every doubling. A popped level is now marked dead, and whenever the
// NEWEST level dies the vector shrinks back past every dead level above the
// newest live one, whose numbers are then handed out again.
#[test]
fn ScopeTrailStorage__PoppingInCallOrderShrinksTheLevelTable() {
    let mut storage = ScopeTrailStorage::new();
    let root = storage.open_level(0);
    let base = storage.debug_level_slots_for_testing();
    for call in 0..1000 {
        let a = storage.open_level(root);
        let b = storage.open_level(a);
        let _ = storage.set("x", call, b);
        assert_eq!(*storage.lookup("x", b).unwrap(), call);
        storage.pop_level(b);
        storage.pop_level(a);
        assert_eq!(storage.debug_level_slots_for_testing(), base);
        assert_eq!(a, root + 1);
    }
    assert_eq!(storage.debug_entry_count_for_testing("x"), 0);
}

#[test]
fn ScopeTrailStorage__AStillLiveLevelStopsTheShrinkAndKeepsItsBindings() {
    // An escaping closure keeps one level alive past its creator's return.
    let mut storage = ScopeTrailStorage::new();
    let root = storage.open_level(0);
    let _ = storage.set("g", 1, root);
    let call = storage.open_level(root);
    let captured = storage.open_level(call); // the closure holds this one
    let _ = storage.set("c", 42, captured);
    let later = storage.open_level(captured);
    storage.pop_level(later);
    storage.pop_level(call); // out of order: `captured` outlives `call`
    let slots = storage.debug_level_slots_for_testing();
    assert_eq!(slots, captured as usize + 1);
    // New levels take numbers ABOVE the live one, so its entries stay sorted
    // and reachable exactly as before.
    let fresh = storage.open_level(root);
    assert!(fresh > captured);
    let _ = storage.set("c", 7, fresh);
    assert_eq!(*storage.lookup("c", captured).unwrap(), 42);
    assert_eq!(*storage.lookup("c", fresh).unwrap(), 7);
    // (Reads THROUGH the popped `call` level stop there, as they always did
    // -- a real escaping closure keeps its whole ancestor chain alive via
    // TrailView::parentView_, so this storage-level walk never sees that.)
    assert!(storage.lookup("g", captured).is_none());
    storage.pop_level(fresh);
    storage.pop_level(captured);
    assert_eq!(storage.debug_level_slots_for_testing(), root as usize + 1);
}

#[test]
fn IndexedScopeTrailStorage__PoppingInCallOrderShrinksTheLevelTable() {
    let mut storage = ScopeTrailStorage::new();
    let root = storage.open_level(0);
    let base = storage.debug_level_slots_for_testing();
    for call in 0..1000 {
        let a = storage.open_level(root);
        let _ = storage.set("$fn", call, a);
        assert_eq!(*storage.lookup("$fn", a).unwrap(), call);
        storage.pop_level(a);
        assert_eq!(storage.debug_level_slots_for_testing(), base);
    }
}
// The map-like surface every view exposes: a name is visible from the level
// that bound it and every non-isolated descendant, never from an isolated
// one, and leaves with the level that bound it.
#[test]
fn TrailView__MapSurfaceFollowsAncestry() {
    let root = TrailView::make_root();
    assert!(root.items().is_empty());
    assert!(root.find("x").is_none());
    root.set("x", 1);
    {
        let child = root.open_child(false);
        child.set("y", 2);
        assert!(child.has("x"));
        assert_eq!(child.find("y").unwrap(), 2);
        let mut items = child.items();
        items.sort();
        assert_eq!(items, [("x".into(), 1), ("y".into(), 2)]);
        let isolated = root.open_child(true);
        assert!(!(isolated.has("x")));
        assert!(isolated.items().is_empty());
    }
    assert!(!(root.has("y")));
    assert_eq!(root.items(), [("x".into(), 1)]);
}

#[test]
fn IndexedTrailView__MapSurfaceFollowsAncestry() {
    let root = TrailView::make_root();
    assert!(root.items().is_empty());
    assert!(root.find("$a").is_none());
    assert!(root.find("$never_interned").is_none());
    root.set("$a", 1);
    {
        let child = root.open_child(false);
        child.set("$b", 2);
        assert!(child.has("$a"));
        assert_eq!(child.find("$b").unwrap(), 2);
        let mut items = child.items();
        items.sort();
        assert_eq!(items, [("$a".into(), 1), ("$b".into(), 2)]);
        let isolated = root.open_child(true);
        assert!(!(isolated.has("$a")));
        assert!(isolated.items().is_empty());
    }
    assert!(!(root.has("$b")));
    assert!(!(root.items().is_empty()));
}

// The value and the "script assigned it" mark share one trail; a write of
// either keeps the other's visible field for that name.
#[test]
fn DynViews__ValueAndExplicitFlagShareOneTrail() {
    let dyn_ = DynView::make_root();
    assert!(dyn_.items().is_empty());
    assert!(dyn_.explicit_names().is_empty());
    assert!(dyn_.find("$fn").is_none());
    dyn_.set("$fn", Value::Num(8.0));
    assert!(dyn_.find("$fn").is_some());
    assert!(!dyn_.is_explicit("$fn"));
    assert!(dyn_.explicit_names().is_empty());
    dyn_.set_explicit("$fn", true);
    assert_double_eq!(dyn_.find("$fn").unwrap().as_num().unwrap(), 8.0);
    dyn_.set("$fn", Value::Num(16.0));
    assert!(dyn_.is_explicit("$fn"));
    dyn_.set_explicit("$fs", true);
    assert!(!dyn_.items().is_empty());
    assert!(!dyn_.explicit_names().is_empty());
    let mut values = dyn_.items();
    values.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(values.len(), 2);
    assert_eq!(values[0].0, "$fn");
    assert_double_eq!(values[0].1.as_num().unwrap(), 16.0);
    assert!(values[1].1.is_undef());
    let mut names = dyn_.explicit_names();
    names.sort();
    assert_eq!(names, ["$fn", "$fs"]);
    dyn_.set_explicit("$fs", false);
    assert_eq!(dyn_.explicit_names(), ["$fn"]);
}

// lookup() skips up the chain of levels; it must find what a walk through every
// parent finds, on chains of any shape, with levels closing in any order.
#[test]
fn IndexedScopeTrailStorage__LookupFindsTheNearestBindingOnTheChain() {
    let mut storage = ScopeTrailStorage::new();
    let mut open: Vec<Vec<i32>> = vec![]; // each a level, then its parents
    let mut bound = std::collections::BTreeSet::new(); // levels that bind $x, to their own number
    let mut seed: u32 = 1;
    let mut rnd = |n: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as usize % n
    };
    for step in 0..3000 {
        // Mostly deeper from the newest; sometimes off an older level, or isolated.
        if open.len() < 400 && rnd(3) > 0 {
            let from = if rnd(6) > 0 { open.len() } else { rnd(open.len() + 1) };
            let mut chain = if from > 0 { open[from - 1].clone() } else { vec![] };
            let level = storage.open_level(chain.first().copied().unwrap_or(0));
            chain.insert(0, level);
            open.push(chain);
            if rnd(12) == 0 {
                let _ = storage.set("$x", level, level);
                bound.insert(level);
            }
        } else if !open.is_empty() {
            let at = if rnd(4) > 0 { open.len() - 1 } else { rnd(open.len()) };
            let level = open[at][0];
            // A level goes only once nothing reads through it.
            if open.iter().any(|chain| chain[1..].contains(&level)) {
                continue;
            }
            storage.pop_level(level);
            bound.remove(&level);
            open.remove(at);
        }
        if open.is_empty() {
            continue;
        }
        let from = &open[rnd(open.len())];
        let want = from.iter().find(|l| bound.contains(l));
        assert_eq!(storage.lookup("$x", from[0]), want, "{step}");
    }
}
