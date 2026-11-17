//! How two frames differ: pure check without GPU.
use eframe::egui_wgpu::retained::{Change, compare, replay_possible};
use eframe::epaint::{ClippedPrimitive, Color32, Mesh, Primitive, Rect, pos2, vec2};
use eframe::wgpu::TextureUsages;

fn rect_job(rect: Rect, color: Color32) -> ClippedPrimitive {
    let mut mesh = Mesh::default();
    mesh.add_colored_rect(rect, color);
    ClippedPrimitive {
        clip_rect: Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.)),
        primitive: Primitive::Mesh(mesh),
    }
}

fn at(x: f32, y: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(10., 10.))
}

#[test]
fn identical_frames_need_nothing() {
    let frame = [
        rect_job(at(0., 0.), Color32::RED),
        rect_job(at(50., 0.), Color32::BLUE),
    ];
    assert_eq!(compare(&frame, &frame.clone()), Change::Nothing);
}

#[test]
fn a_moved_part_covers_its_old_and_new_place() {
    let before = [
        rect_job(at(0., 0.), Color32::RED),
        rect_job(at(100., 100.), Color32::BLUE),
        rect_job(at(500., 500.), Color32::GREEN),
    ];
    let mut after = before.clone();
    after[1] = rect_job(at(120., 100.), Color32::BLUE);
    let Change::Part(region) = compare(&before, &after) else {
        panic!("Nur ein Teil hat sich geändert");
    };
    assert_eq!(
        region,
        Rect::from_min_max(pos2(100., 100.), pos2(130., 110.))
    );
}

#[test]
fn an_inserted_part_leaves_its_neighbours_out() {
    let first = rect_job(at(0., 0.), Color32::RED);
    let last = rect_job(at(500., 500.), Color32::GREEN);
    let added = rect_job(at(200., 200.), Color32::BLUE);
    let Change::Part(region) = compare(&[first.clone(), last.clone()], &[first, added, last])
    else {
        panic!("Ein neuer Teil ändert nur seine Stelle");
    };
    assert_eq!(region, at(200., 200.));
}

#[test]
fn appended_triangles_leave_the_older_ones_out() {
    let mut old = Mesh::default();
    old.add_colored_rect(at(0., 0.), Color32::RED);
    let mut new = old.clone();
    new.add_colored_rect(at(300., 300.), Color32::RED);
    let job = |mesh: &Mesh| ClippedPrimitive {
        clip_rect: Rect::EVERYTHING,
        primitive: Primitive::Mesh(mesh.clone()),
    };
    assert_eq!(
        compare(&[job(&old)], &[job(&new)]),
        Change::Part(at(300., 300.))
    );
}

#[test]
fn triangles_after_an_insertion_stay_out() {
    let mut old = Mesh::default();
    old.add_colored_rect(at(0., 0.), Color32::RED);
    let mut new = old.clone();
    new.add_colored_rect(at(300., 300.), Color32::RED);
    new.add_colored_rect(at(600., 600.), Color32::RED);
    old.add_colored_rect(at(600., 600.), Color32::RED);
    let job = |mesh: &Mesh| ClippedPrimitive {
        clip_rect: Rect::EVERYTHING,
        primitive: Primitive::Mesh(mesh.clone()),
    };
    assert_eq!(
        compare(&[job(&old)], &[job(&new)]),
        Change::Part(at(300., 300.))
    );
}

#[test]
fn a_change_outside_its_clip_changes_nothing() {
    let clip = Rect::from_min_size(pos2(0., 0.), vec2(50., 50.));
    let job = |x| {
        let mut job = rect_job(at(x, 400.), Color32::RED);
        job.clip_rect = clip;
        job
    };
    assert_eq!(compare(&[job(0.)], &[job(9.)]), Change::Nothing);
}

/// The finished image only needs COPY_DST. Redrawing must not enable that.
#[test]
fn only_a_waker_and_both_copy_directions_allow_replay() {
    let render = TextureUsages::RENDER_ATTACHMENT;
    let both = render | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    assert!(replay_possible(both, true));
    assert!(!replay_possible(both, false));
    assert!(!replay_possible(render | TextureUsages::COPY_DST, true));
    assert!(!replay_possible(render | TextureUsages::COPY_DST, false));
    assert!(!replay_possible(render, false));
}
