//! $_BELFRYSCAD and supported_feature(): how a script asks who runs it and what that can do.

use crate::common::*;

/// Every feature name the documentation promises.
const FEATURES: &[&str] = &[
    "separate-children", "minkowski-diff", "sphere-styles", "export-name", "simplify-op", "expr-import",
    "object-function", "roof-op", "render-expr", "polyhedron-vnf", "linear-solve", "levelset", "svg-class",
    "alpha-wrap", "profile-time",
];

#[test]
fn FeatureDetection__BelfryscadVariableIsTheEvaluatorVersion() {
    let e = echoes("echo(is_list($_BELFRYSCAD), len($_BELFRYSCAD));");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("true"));
    assert!(e[0].contains("3"));
}

#[test]
fn FeatureDetection__BelfryscadVariableHoldsThreeNumbers() {
    let e = echoes("echo(is_num($_BELFRYSCAD[0]), is_num($_BELFRYSCAD[1]), is_num($_BELFRYSCAD[2]));");
    assert_eq!(e.len(), 1);
    assert!(!e[0].contains("false"));
}

#[test]
fn FeatureDetection__EveryDocumentedFeatureReportsALevel() {
    for f in FEATURES {
        let e = echoes(&format!("echo(supported_feature(\"{f}\") >= 1);"));
        assert_eq!(e.len(), 1, "{f}");
        assert!(e[0].contains("true"), "{f}: {}", e[0]);
    }
}

#[test]
fn FeatureDetection__AnUnknownFeatureIsZeroAndSilent() {
    let e = echoes("echo(supported_feature(\"time-travel\"));");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("0"));
}

#[test]
fn FeatureDetection__ANonStringArgumentIsZeroRatherThanAnError() {
    for arg in ["42", "undef", "[1,2]"] {
        let e = echoes(&format!("echo(supported_feature({arg}));"));
        assert_eq!(e.len(), 1, "{arg}");
        assert!(e[0].contains("0"), "{arg}: {}", e[0]);
    }
}

#[test]
fn FeatureDetection__SupportedFeatureMarkerIsSet() {
    let e = echoes("echo($_SUPPORTED_FEATURE);");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("true"));
}

#[test]
fn FeatureDetection__TheMarkerGuardsTheCallItself() {
    let e = echoes(
        "if (!is_undef($_SUPPORTED_FEATURE) && supported_feature(\"separate-children\"))\n    \
         echo(\"extended\");\nelse echo(\"portable\");\n",
    );
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("extended"));
}

#[test]
fn FeatureDetection__IsUndefDoesNotWarnAboutTheNameItProbes() {
    for name in ["$_NO_SUCH_DOLLAR", "no_such_plain"] {
        let e = echoes(&format!("echo(is_undef({name}));"));
        assert_eq!(e.len(), 1, "{name}");
        assert!(e[0].contains("true"), "{name}");
    }
    // Anywhere but in is_undef() the name does warn.
    let e = echoes("echo(no_such_plain);");
    assert_eq!(e.len(), 2);
    assert!(e[0].contains("Ignoring unknown variable"));
}

#[test]
fn FeatureDetection__TheGuardIdiomReadsTrueHere() {
    let e = echoes(
        "if ($_BELFRYSCAD == undef) echo(\"portable\");\n\
         else if (supported_feature(\"separate-children\")) echo(\"extended\");\n",
    );
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("extended"));
}
