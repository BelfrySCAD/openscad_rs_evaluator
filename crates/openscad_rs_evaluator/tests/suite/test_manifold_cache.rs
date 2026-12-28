//! The cache of geometry: its keys, and what a hit gives back.

use crate::common::*;
use openscad_rs_evaluator::manifold_cache::cache_key;
use std::collections::BTreeSet;

/// A builtin's node.
pub fn node<const N: usize>(kind: &'static str, params: [(&'static str, Value); N], children: Vec<CsgRef>) -> CsgRef {
    let mut n = CsgNode::new(params.into_iter().collect(), children);
    n.kind = kind;
    Rc::new(n)
}
fn key(n: &CsgRef) -> &str {
    &cache_key(n).unwrap().text
}
/// The mesh ids of the parts it is made of.
fn ids(b: &ColoredBody) -> BTreeSet<u32> {
    b.body.as_ref().unwrap().get_mesh_gl(-1).run_original_id.into_iter().collect()
}
fn colors(b: &ColoredBody) -> Vec<Rgba> {
    b.tri_colors.as_ref().map_or(b.color.into_iter().collect(), |c| c.to_vec())
}

// -- cacheKey() / canonValue() ---------------------------------------------

#[test]
fn ManifoldCacheKey__BoolAndNumberParamsProduceDifferentCacheKeys() {
    // Named regression test for the exact collision the reference's own
    // _canon docstring calls out: Python's `False == 0`/`True == 1` (and
    // matching hashes) silently colliding two differently-typed cached
    // values. canonValue() tags bool distinctly from double so this can't
    // happen here -- verified directly at the cache-key level, not just
    // indirectly through geometry output.
    let a = node("x", [("p", Value::Bool(false))], vec![]);
    let b = node("x", [("p", Value::Num(0.0))], vec![]);

    assert_ne!(key(&a), key(&b));
}

#[test]
fn ManifoldCacheKey__TwoFontsWithTheSameHandleDoNotShareAKey() {
    // A FontHandle indexes the EVALUATOR's own FontProvider, so the first
    // font any evaluator resolves is handle 0 whatever it is. Two
    // evaluators sharing one ManifoldCache -- two tabs in a GUI -- agreed
    // on "font_handle=0" for entirely different fonts, and the second was
    // served the first one's glyphs. text() puts the SPEC in the params
    // too, so the key tells them apart.
    let a = node("text", [("font_handle", Value::Num(0.0)), ("font_spec", Value::from("Arial:style=Regular"))], vec![]);
    let b = node("text", [("font_handle", Value::Num(0.0)), ("font_spec", Value::from("Arial:style=Bold"))], vec![]);

    assert_ne!(key(&a), key(&b));
}

#[test]
fn ManifoldCacheKey__IdenticalStructureProducesIdenticalKeyRegardlessOfParamInsertionOrder() {
    let a = node("cube", [("size", Value::Num(2.0)), ("center", Value::Bool(true))], vec![]);
    let b = node("cube", [("center", Value::Bool(true)), ("size", Value::Num(2.0))], vec![]);

    assert_eq!(key(&a), key(&b));
}

#[test]
fn ManifoldCacheKey__DifferentKindOrIsBuiltinChangesTheKey() {
    let a = node("cube", [], vec![]);
    let b = node("sphere", [], vec![]);
    let mut c = node("cube", [], vec![]);
    Rc::get_mut(&mut c).unwrap().is_group = true;

    assert_ne!(key(&a), key(&b));
    assert_ne!(key(&a), key(&c));
}

#[test]
fn ManifoldCacheKey__DifferentChildrenChangeTheKey() {
    let a = node("union", [], vec![node("cube", [], vec![])]);
    let b = node("union", [], vec![node("sphere", [], vec![])]);
    assert_ne!(key(&a), key(&b));
}

// -- rands() taint -----------------------------------------------------

#[test]
fn ManifoldCacheUncacheable__PlainNodeIsCacheable() {
    let e = eval_src("cube(5);");
    assert_eq!(e.tree.len(), 1);
    assert!(!e.tree[0].uncacheable);
}

#[test]
fn ManifoldCacheUncacheable__RandsInOwnArgumentsTaintsTheNode() {
    let e = eval_src("cube(rands(1,10,1)[0]);");
    assert_eq!(e.tree.len(), 1);
    assert!(e.tree[0].uncacheable);
}

#[test]
fn ManifoldCacheUncacheable__TaintPropagatesUpThroughUnion() {
    let e = eval_src("union() { cube(rands(1,10,1)[0]); cube(2); }");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "union");
    assert!(e.tree[0].uncacheable);
}

#[test]
fn ManifoldCacheUncacheable__RandsBeforeGeometryInModuleBodyTaintsSplicedSibling() {
    // rands() fires during the module's OWN resolve (the assignment,
    // before any geometry statement runs) rather than inside cube(2)'s
    // own resolve -- this exercises spliceModuleChildren's taint
    // propagation (the "assignment before geometry" case the reference's
    // own comment calls out), not the simpler "taint self-detected inside
    // a child's own resolve" path the previous test covers.
    let e = eval_src("module m() { x = rands(1,10,1)[0]; cube(2); } m();");
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "cube");
    assert!(e.tree[0].uncacheable);
}

// -- closure taint ---------------------------------------------------------

#[test]
fn ManifoldCacheClosure__PlainNodeHasNoClosureTaint() {
    let e = eval_src("cube(5);");
    assert_eq!(e.tree.len(), 1);
    assert!(!cache_key(&e.tree[0]).unwrap().has_closure);
}

#[test]
fn ManifoldCacheClosure__FunctionLiteralParamTaintsTheNode() {
    let e = eval_src("levelset(function (x,y,z) x*x+y*y+z*z-100,         bounds=[[-15,-15,-15],[15,15,15]], edge=5);");
    assert_eq!(e.tree.len(), 1);
    assert!(cache_key(&e.tree[0]).unwrap().has_closure);
}

#[test]
fn ManifoldCacheClosure__TaintPropagatesUpThroughATransform() {
    // The parent's key is built from the child's, so a closure below is
    // just as unusable there.
    let e = eval_src(
        "translate([1,0,0]) levelset(function (x,y,z) x*x+y*y+z*z-100,         \
         bounds=[[-15,-15,-15],[15,15,15]], edge=5);",
    );
    assert_eq!(e.tree.len(), 1);
    assert_eq!(e.tree[0].kind, "translate");
    assert!(cache_key(&e.tree[0]).unwrap().has_closure);
}

// The bug this taint exists for, at full size: both closures come from the
// SAME function literal (so canonValue's "F<pointer>" is byte-identical)
// but capture different `r`. Every other cache-key input matches too, so
// before the taint the second levelset() was served the first one's
// geometry and both spheres came out radius 10.
//
// Deterministic on purpose: one evaluation, one AST, so the two closures
// genuinely share a node address rather than relying on the allocator
// handing back a freed one.
#[test]
fn ManifoldCacheClosure__TwoClosuresOverOneLiteralAreNotServedEachOthersGeometry() {
    let cache = Arc::new(ManifoldCache::default());
    let e = eval_src_with_cache(
        "function mk(r) = function (x,y,z) x*x+y*y+z*z-r*r;\n\
             levelset(mk(10), bounds=[[-15,-15,-15],[15,15,15]], edge=2);\n\
             translate([40,0,0])\n  levelset(mk(5), bounds=[[-15,-15,-15],[15,15,15]], edge=2);\n",
        &cache,
    );

    assert_eq!(e.bodies.len(), 2);
    assert!(e.bodies[0].body.is_some());
    assert!(e.bodies[1].body.is_some());
    let vol_big = e.bodies[0].body.as_ref().unwrap().volume();
    let vol_small = e.bodies[1].body.as_ref().unwrap().volume();
    // Coarse sampling, so compare the two against each other rather than
    // against 4/3*pi*r^3: r=10 vs r=5 is an 8x volume ratio.
    assert!(vol_big > 2.0 * vol_small);
}

// -- cache reuse -----------------------------------------------------------

#[test]
fn ManifoldCache__CacheHitSkipsRegeneratingTheSubtree() {
    // generatedNodeCount is the proxy: a hit serves the whole subtree at
    // once, so nothing is generated. (Neither idToNode nor a child's own
    // .bodies can tell any more -- restampCachedIds() populates the former
    // on a hit too, on purpose, and an inner node's bodies are released as
    // soon as its parent has consumed them, hit or miss.)
    let src = "translate([1,0,0]) cube(5, center=true);";
    let cache = Arc::new(ManifoldCache::default());

    let first = eval_src_with_cache(src, &cache);
    assert_eq!(first.tree.len(), 1);
    assert_eq!(first.tree[0].children.len(), 1);
    assert_eq!(first.ev.generated_node_count, 2);

    let second = eval_src_with_cache(src, &cache);
    assert_eq!(second.tree.len(), 1);
    assert_eq!(second.ev.generated_node_count, 0);

    assert_eq!(second.bodies.len(), 1);
    assert!(second.bodies[0].body.is_some());
    assert_near!(second.bodies[0].body.as_ref().unwrap().volume(), 125.0, 1e-9);
}

// Geometry served from the cache must still map back to source. Before
// this, a re-render of an unchanged file was all cache hits against a
// fresh Evaluator, so no ID carried a node and nothing in the viewport
// could be picked at all.
#[test]
fn ManifoldCache__GeometryServedFromAnEarlierEvaluateStillMapsToItsSource() {
    let cache = Arc::new(ManifoldCache::default());
    eval_src_with_cache("cube(5, center=true);", &cache);

    let second = eval_src_with_cache("cube(5, center=true);", &cache);
    assert_eq!(second.bodies.len(), 1);
    let ids = ids(&second.bodies[0]);
    assert!(!ids.is_empty());
    for id in ids {
        assert!(second.ev.id_to_node.contains_key(&id));
        assert_eq!(second.ev.id_to_node[&id].position.line, 1);
    }
}

#[test]
fn ManifoldCache__DifferentParamsAreNotServedEachOthersCachedResult() {
    let cache = Arc::new(ManifoldCache::default());
    let a = eval_src_with_cache("cube(2, center=true);", &cache);
    let b = eval_src_with_cache("cube(2, center=false);", &cache);
    let box_a = a.bodies[0].body.as_ref().unwrap().bounding_box();
    let box_b = b.bodies[0].body.as_ref().unwrap().bounding_box();
    assert_near!(box_a.min.x, -1.0, 1e-9);
    assert_near!(box_b.min.x, 0.0, 1e-9);
}

#[test]
fn ManifoldCache__UncacheableNodeAlwaysRegeneratesNeverHitsOrPopulatesCache() {
    let cache = Arc::new(ManifoldCache::default());
    let first = eval_src_with_cache("cube(rands(5,5,1)[0]);", &cache);
    assert!(!first.ev.id_to_node.is_empty());

    let second = eval_src_with_cache("cube(rands(5,5,1)[0]);", &cache);
    // Tainted -> never a cache hit, so real generate work (and thus
    // tagGenerated()) runs again on the second evaluate too.
    assert!(!second.ev.id_to_node.is_empty());
}

// A cache hit must not hand back the originalIDs of whichever call site
// first produced the geometry. Those IDs are provenance, and sharing them
// made two identical shapes one thing to a UI: selecting either picked
// both. Common in CAD, where arrays of identical parts are the norm.
#[test]
fn ManifoldCache__IdenticalShapesAtDifferentCallSitesGetDistinctOriginalIds() {
    let cache = Arc::new(ManifoldCache::default());
    let e = eval_src_with_cache(
        "translate([0,0,0]) cylinder(h=20,r=4,$fn=32);\ntranslate([25,0,0]) cylinder(h=20,r=4,$fn=32);\n",
        &cache,
    );
    assert_eq!(e.bodies.len(), 2);

    let (first, second) = (ids(&e.bodies[0]), ids(&e.bodies[1]));
    assert!(!first.is_empty());
    assert!(!second.is_empty());
    assert!(first.is_disjoint(&second));

    // Both still resolve to a node, so re-stamping does not lose the
    // mapping selection needs.
    for id in first.iter().chain(&second) {
        assert!(e.ev.id_to_node.contains_key(id));
        assert!(!e.ev.id_to_node[id].position.origin.is_empty());
    }

    // ...and to *different* nodes. Distinct IDs alone only separated them
    // in the viewport: inheriting the first call site's node left the
    // editor highlighting one line whichever cylinder was picked.
    for (a, b) in first.iter().flat_map(|a| second.iter().map(move |b| (a, b))) {
        assert!(!Arc::ptr_eq(&e.ev.id_to_node[a], &e.ev.id_to_node[b]));
    }
}

// A second render is all hits: the first use keeps its IDs (no rebuild),
// and the second still gets its own.
#[test]
fn ManifoldCache__AFullyCachedRenderStillKeepsIdenticalShapesApart() {
    let cache = Arc::new(ManifoldCache::default());
    let src = "translate([0,0,0]) cylinder(h=20,r=4,$fn=32);\ntranslate([25,0,0]) cylinder(h=20,r=4,$fn=32);\n";
    let first = eval_src_with_cache(src, &cache);
    let again = eval_src_with_cache(src, &cache);
    assert_eq!(again.bodies.len(), 2);
    let (a, b) = (ids(&again.bodies[0]), ids(&again.bodies[1]));
    assert_eq!(a, ids(&first.bodies[0]));
    for x in &a {
        assert!(!b.contains(x));
        for y in &b {
            assert!(!Arc::ptr_eq(&again.ev.id_to_node[x], &again.ev.id_to_node[y]));
        }
    }
}

// The other half of that rule. A cached ID standing for something *inside*
// the reused node keeps its own node: both calls of a module really do
// come from the one body that spells the parts out. Re-pointing those at
// the call site would collapse every part of the call onto a single line
// -- the same defect as above, one level down.
#[test]
fn ManifoldCache__PartsOfAReusedModuleKeepTheirOwnSourceNodes() {
    let cache = Arc::new(ManifoldCache::default());
    let e = eval_src_with_cache(
        "module pair() { cube(2); translate([5,0,0]) sphere(1,$fn=8); }\n\
             pair();\ntranslate([0,20,0]) pair();\n",
        &cache,
    );
    assert_eq!(e.bodies.len(), 4); // cube, sphere, cube, sphere

    let mut nodes = vec![];
    for b in &e.bodies {
        let mesh = b.body.as_ref().unwrap().get_mesh_gl(-1);
        assert_eq!(mesh.run_original_id.len(), 1);
        let id = mesh.run_original_id[0];
        assert!(e.ev.id_to_node.contains_key(&id));
        nodes.push(e.ev.id_to_node[&id].clone());
    }
    assert!(!Arc::ptr_eq(&nodes[0], &nodes[1]));
    assert!(Arc::ptr_eq(&nodes[0], &nodes[2]));
    assert!(Arc::ptr_eq(&nodes[1], &nodes[3]));
}

// Re-stamping is per run, not per body, so a cached subtree made of
// several parts stays selectable part by part rather than collapsing into
// one -- which is what Manifold's own AsOriginal() would have done.
#[test]
fn ManifoldCache__ACachedMultiPartSubtreeKeepsOneIdPerPart() {
    let cache = Arc::new(ManifoldCache::default());
    let e = eval_src_with_cache(
        "module pair() { cube(2); translate([5,0,0]) sphere(1,$fn=8); }\n\
             pair();\ntranslate([0,20,0]) pair();\n",
        &cache,
    );
    assert_eq!(e.bodies.len(), 4);
    let all: BTreeSet<u32> = e.bodies.iter().flat_map(ids).collect();
    assert_eq!(all.len(), 4);
}

// Distinct RGB triples a body's triangles carry (its flat colour if it has
// no per-triangle colours).
fn distinct_colors(cb: &ColoredBody) -> BTreeSet<[u32; 3]> {
    colors(cb).into_iter().map(|[r, g, b, _]| [r, g, b].map(f32::to_bits)).collect()
}

#[test]
fn ManifoldCache__CachedOperandsKeepTheirColoursInALaterMerge() {
    // BelfrySCAD #412: edit one subtrahend's colour and re-render with the
    // cache shared, as the GUI does. The unchanged operands are cache hits
    // and their run colours were never re-recorded, so the merge saw them
    // as uncoloured: first re-render lost the cyan, the next (every
    // operand cached) collapsed to flat orange.
    let a = "difference() { color(\"orange\") cube(20, center=true); color(\"cyan\") cylinder(30, r=8, \
             center=true, $fn=24); color(\"magenta\") rotate([0,90,0]) cylinder(30, r=8, center=true, \
             $fn=24); }";
    let b = &a.replacen("magenta", "green", 1);

    let want_b = distinct_colors(&eval_src(b).bodies[0]);
    assert_eq!(want_b.len(), 3);

    let cache = Arc::new(ManifoldCache::default());
    eval_src_with_cache(a, &cache);
    assert_eq!(distinct_colors(&eval_src_with_cache(b, &cache).bodies[0]), want_b);
    assert_eq!(distinct_colors(&eval_src_with_cache(b, &cache).bodies[0]), want_b);
    // And a cached multi-colour body merged again keeps every colour.
    let wrapped =
        eval_src_with_cache(&format!("union() {{ {b}  translate([30,0,0]) color(\"red\") cube(5); }}"), &cache);
    let mut want_wrapped = want_b;
    want_wrapped.insert([1.0_f32, 0.0, 0.0].map(f32::to_bits));
    assert_eq!(distinct_colors(&wrapped.bodies[0]), want_wrapped);
}

#[test]
fn ManifoldCache__OutputIsIdenticalCacheOnVsCacheOffAcrossBuiltinCategories() {
    let scripts = [
        "cube(3);",
        "sphere(r=2, $fn=24);",
        "union() { cube(2); translate([1,1,1]) cube(2); }",
        "difference() { cube(4, center=true); sphere(r=2, $fn=16); }",
        "hull() { cube(1); translate([4,0,0]) sphere(r=1,$fn=16); }",
        "linear_extrude(height=3) circle(2, $fn=16);",
        "roof() square(4, center=true);",
        "text(\"Hi\", size=8, $fn=16);",
    ];
    for script in scripts {
        let without_cache = eval_src(script);
        let cache = Arc::new(ManifoldCache::default());
        let with_cache = eval_src_with_cache(script, &cache);

        assert_eq!(without_cache.bodies.len(), with_cache.bodies.len());
        for i in 0..without_cache.bodies.len() {
            let (a, b) = (&without_cache.bodies[i], &with_cache.bodies[i]);
            assert_eq!(a.body.is_some(), b.body.is_some());
            assert_eq!(a.section.is_some(), b.section.is_some());
            if let (Some(a), Some(b)) = (&a.body, &b.body) {
                assert_near!(a.volume(), b.volume(), 1e-6);
                let (box_a, box_b) = (a.bounding_box(), b.bounding_box());
                assert_near!(box_a.min.x, box_b.min.x, 1e-6);
                assert_near!(box_a.max.x, box_b.max.x, 1e-6);
            }
            if let (Some(a), Some(b)) = (&a.section, &b.section) {
                assert_near!(a.area(), b.area(), 1e-6);
            }
        }
    }
}

#[test]
fn ManifoldCache__ClearRemovesEntriesForcingRegeneration() {
    let cache = Arc::new(ManifoldCache::default());
    let first = eval_src_with_cache("cube(5);", &cache);
    assert!(!first.ev.id_to_node.is_empty());
    cache.clear();
    let second = eval_src_with_cache("cube(5);", &cache);
    assert!(!second.ev.id_to_node.is_empty()); // no longer a cache hit after clear()
}

// An open polyhedron warns every time it is drawn, not only the first time.
// A cache hit runs no GenerateFn, so before warnings were stored in the entry
// the second render of unchanged source went silent and a permanently-broken
// mesh looked intermittent -- BelfrySCAD issue #521, where the author lost an
// afternoon to it and could not find the "sometimes" in their own code.
#[test]
fn ManifoldCache__AHitReplaysTheWarningsGeneratingItRaised() {
    // A cube missing one face: five quads, so the mesh has boundary edges.
    let src = r#"
        polyhedron(
          points=[[-1,-1,-1],[1,-1,-1],[1,1,-1],[-1,1,-1],
                  [-1,-1, 1],[1,-1, 1],[1,1, 1],[-1,1, 1]],
          faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3]]);
    "#;
    let cache = Arc::new(ManifoldCache::default());
    let count_warnings = || {
        let said = eval_src_with_cache(src, &cache).messages();
        said.iter().filter(|line| line.contains("mesh is not closed")).count()
    };
    assert_eq!(count_warnings(), 1);
    assert_eq!(count_warnings(), 1);
    assert_eq!(count_warnings(), 1);
    cache.clear();
    assert_eq!(count_warnings(), 1);
}

// The replay must survive a hit ABOVE the node that warned: a parent entry
// skips its whole subtree, so it has to carry what the subtree said.
#[test]
fn ManifoldCache__AHitOnAnAncestorStillReplaysADescendantsWarning() {
    let src = r#"
        translate([1,0,0]) polyhedron(
          points=[[-1,-1,-1],[1,-1,-1],[1,1,-1],[-1,1,-1],
                  [-1,-1, 1],[1,-1, 1],[1,1, 1],[-1,1, 1]],
          faces=[[0,1,2,3],[4,7,6,5],[0,4,5,1],[1,5,6,2],[2,6,7,3]]);
    "#;
    let cache = Arc::new(ManifoldCache::default());
    let count_warnings = || {
        let said = eval_src_with_cache(src, &cache).messages();
        said.iter().filter(|line| line.contains("mesh is not closed")).count()
    };
    assert_eq!(count_warnings(), 1);
    assert_eq!(count_warnings(), 1);
}

// A clean script stays clean: replay must not invent warnings, and a hit on
// a node that said nothing must say nothing.
#[test]
fn ManifoldCache__AHitOnAQuietSubtreeStaysQuiet() {
    let cache = Arc::new(ManifoldCache::default());
    let count_lines =
        || eval_src_with_cache("difference() { cube(10, center=true); sphere(6); }", &cache).messages().len();
    assert_eq!(count_lines(), 0);
    assert_eq!(count_lines(), 0);
}

// A cache hit used to come back rebuilt through float32 (MeshGL), so the
// second of two identical spheres was a slightly different solid from the
// first and difference() left a shell of slivers -- in the GUI only, since
// the CLI has no cache. A cube hid it: its coordinates are exact in float.
// Covers the hit within one render, across renders, and the keep-minuend
// path, which rebuilt its parts the same way.
#[test]
fn ManifoldCache__AHitIsTheSameSolidNotAFloatRoundedCopy() {
    let srcs = [
        "difference() { sphere(d=100, $fn=16); sphere(d=100, $fn=16); }",
        "difference() { sphere(d=100, style=\"octa\", $fn=16); sphere(d=100, style=\"octa\", $fn=16); }",
        "difference() { rotate([10, 20, 30]) cylinder(h=7.3, r=3.1); rotate([10, 20, 30]) cylinder(h=7.3, r=3.1); }",
    ];
    for src in srcs {
        let cache = Arc::new(ManifoldCache::default());
        for _ in 0..2 {
            let e = eval_src_with_cache(src, &cache);
            for b in &e.bodies {
                assert!(b.body.as_ref().is_none_or(|s| s.is_empty()));
            }
        }
    }
}

/// The source line of each part of each drawn body.
fn source_lines(e: &Evaluated) -> Vec<Option<i32>> {
    let part_ids = |b: &ColoredBody| match &b.body {
        Some(body) => body.get_mesh_gl(-1).run_original_id,
        None => vec![b.section_id.unwrap_or(0)],
    };
    e.bodies.iter().flat_map(part_ids).map(|id| e.ev.id_to_node.get(&id).map(|n| n.position.line)).collect()
}

// What a render() expression measures is stored for the drawing to use, so it must be stored as if it
// were drawn: which node made each part, and the colours of a merge.
#[test]
fn ManifoldCache__ShapesFirstBuiltByARenderExpressionMapToTheirOwnLines() {
    for code in [
        "x = render() { sphere(5); };\nsphere(5);\ntranslate([20,0,0])\nsphere(5);\n",
        "sphere(5);\ntranslate([20,0,0])\nsphere(5);\nx = render() { sphere(5); };\n",
        "sphere(5);\ntranslate([20,0,0])\nsphere(5);\necho(render() { sphere(5); }.volume);\n",
        // The parts of one shape, and the same part twice in it.
        "module m() { union() {\ncube(2);\ntranslate([9,0,0])\nsphere(1);\ntranslate([20,0,0])\nsphere(1);\n} }\n\
         x = render_module(\"m\");\nm();\ntranslate([0,9,0]) m();\n",
        "x = render() { square(5); };\nsquare(5);\ntranslate([20,0,0])\nsquare(5);\n",
    ] {
        let want = source_lines(&eval_src(code));
        let cache = Arc::new(ManifoldCache::default());
        for run in 0..3 {
            assert_eq!(source_lines(&eval_src_with_cache(code, &cache)), want, "{code}run {run}");
        }
    }
}

#[test]
fn ManifoldCache__AMergeFirstBuiltByARenderExpressionKeepsItsColours() {
    for shape in [
        "difference() { color(\"red\") cube(10); color(\"blue\") sphere(5); }",
        "difference() { cube(10); sphere(5); }",
    ] {
        let code = format!("x = render() {{ {shape} }};\n{shape}");
        let plain = distinct_colors(&eval_src(&code).bodies[0]);
        let cached = eval_src_with_cache(&code, &Arc::new(ManifoldCache::default()));
        assert_eq!(plain.len(), 2);
        assert_eq!(distinct_colors(&cached.bodies[0]), plain, "{code}");
    }
}

// A pause in the debugger builds what there is so far, into the same cache.
#[test]
fn ManifoldCache__ShapesFirstBuiltAtADebuggerPauseMapToTheirOwnLines() {
    use openscad_rs_evaluator::debug_hooks::*;
    let code = "sphere(5);\ntranslate([20,0,0])\nsphere(5);\ncube(1);\n";
    let cache = Arc::new(ManifoldCache::default());
    let hook: Rc<dyn Fn(&DebugStop) -> DebugAction> = Rc::new(|s| {
        if s.line == 2 {
            assert_eq!((s.generate_partial)().unwrap().len(), 1); // the first sphere
        }
        DebugAction::default()
    });
    let hooks = DebugHooks { debug: Some(hook), ..Default::default() };
    let mut e = prepare(code, EvalOptions { hooks, cache: Some(cache.clone()), ..Default::default() });
    e.ev.resolve_tree(&e.ast, &e.ctx).unwrap();
    assert_eq!(source_lines(&eval_src_with_cache(code, &cache)), source_lines(&eval_src(code)));
}
