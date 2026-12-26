//! tessellate() against libtess2 as the C++ evaluator builds it (third_party/libtess2, odd winding,
//! constrained Delaunay, -ffp-contract=off).

use openscad_rs_evaluator::tessellate::tessellate;

fn hash(h: u32, word: u32) -> u32 {
    (h ^ word).wrapping_mul(16777619)
}

#[test]
fn Tessellate__SameTrianglesAsLibtess2() {
    // Outlines of 3 to 16 random points, that mostly cross themselves. On a small grid many points
    // fall together or on an edge; far from 0, the crossings get rounded.
    // Each grid: how many numbers, divided by, plus.
    const GRIDS: [(u32, f32, f32); 6] =
        [(4, 1.0, 0.0), (8, 1.0, 0.0), (32, 1.0, 0.0), (1000, 1.0, 0.0), (7, 300.0, 1000.0), (40, 70.0, 30000.0)];
    // For each grid: how many triangles, and a hash of all of them.
    const LIBTESS2: [(usize, u32); 6] = [
        (1120, 0x132a5090),
        (1390, 0x5348a138),
        (1274, 0x034f5a5d),
        (1285, 0xbcb4e3f7),
        (1221, 0xfbd4fd60),
        (1333, 0x367b3472),
    ];
    let mut got = [(0, 2166136261); 6];
    for seed in 0..6000u32 {
        let (mut state, which) = (seed, seed as usize % 6);
        let mut random = |below: u32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            ((state >> 16) % below) as f32
        };
        let (numbers, divisor, offset) = GRIDS[which];
        let points: Vec<[f32; 3]> = (0..3 + random(14) as usize)
            .map(|_| {
                let x = random(numbers) / divisor + offset;
                let y = random(numbers) / divisor + offset;
                [x, y, if seed % 5 == 2 { random(3) } else { 0.0 }] // some are not flat
            })
            .collect();
        let tris = tessellate(&points).unwrap();
        got[which].0 += tris.len();
        got[which].1 = hash(got[which].1, tris.iter().flatten().fold(2166136261, |h, i| hash(h, *i as u32)));
    }
    assert_eq!(got, LIBTESS2);
}
