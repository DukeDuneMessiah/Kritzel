use kritzel_core::marker::{tessellate, Point};
fn p(x: f32, y: f32) -> Point {
    Point { x, y, opacity: 1. }
}
fn coverage(mesh: &kritzel_core::marker::Mesh, x: f32, y: f32) -> f32 {
    let cross = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
    let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
    let mut sum = 0.;
    for t in mesh.indices.as_chunks::<3>().0 {
        let (a, b, c) = (
            mesh.positions[t[0] as usize],
            mesh.positions[t[1] as usize],
            mesh.positions[t[2] as usize],
        );
        let area = cross(sub(b, a), sub(c, a));
        if area.abs() < 1e-7 {
            continue;
        }
        let u = cross(sub(b, [x, y]), sub(c, [x, y])) / area;
        let v = cross(sub(c, [x, y]), sub(a, [x, y])) / area;
        let w = 1. - u - v;
        if u > 1e-6 && v > 1e-6 && w > 1e-6 {
            sum += u * mesh.opacities[t[0] as usize]
                + v * mesh.opacities[t[1] as usize]
                + w * mesh.opacities[t[2] as usize];
        }
    }
    sum
}
#[test]
fn adjacent_sections_and_short_caps_cover_once_but_retracing_covers_twice() {
    let short = tessellate(&[p(0., 0.), p(2., 0.)], 9., 0.8);
    for x in [-3.7, 0.3, 1.3, 4.7] {
        assert!((coverage(&short, x, 1.3) - 1.).abs() < 0.01);
    }
    let repeat = tessellate(&[p(0., 0.), p(100., 0.), p(0., 0.)], 9., 0.8);
    assert!((coverage(&repeat, 20.3, 1.3) - 2.).abs() < 0.01);
    let duplicates = tessellate(&[p(0., 0.), p(0., 0.), p(0., 0.)], 9., 0.8);
    assert!((coverage(&duplicates, 1.3, 2.7) - 1.).abs() < 0.01);
}
#[test]
fn invalid_or_extreme_geometry_never_produces_nonfinite_gpu_vertices() {
    for points in [
        vec![p(f32::NAN, 0.)],
        vec![p(0., 0.), p(f32::INFINITY, 1.)],
        vec![p(f32::MAX, 1.), p(-f32::MAX, 1.)],
        vec![p(0., 0.), p(1., 1.), p(0., 0.)],
    ] {
        let mesh = tessellate(&points, 9., 0.8);
        assert!(mesh
            .positions
            .iter()
            .all(|p| p.iter().all(|v| v.is_finite())));
        assert!(mesh
            .indices
            .iter()
            .all(|i| (*i as usize) < mesh.positions.len()));
    }
    assert!(tessellate(&[p(0., 0.)], f32::NAN, 0.8).positions.is_empty());
}
