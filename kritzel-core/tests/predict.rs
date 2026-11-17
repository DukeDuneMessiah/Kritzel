use kritzel_core::predict::{MotionKind, PenPredictor};

fn straight(p: &mut PenPredictor, n: usize, step: f64) {
    p.begin_stroke();
    for i in 0..n {
        p.push(7.5, i as f64 * step, 0.);
    }
}

#[test]
fn medium_speed_compensates_the_whole_latency_on_a_straight_line() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 80, 1.5);
    let d = p.frame_tip(5., 25.);
    assert!((24. ..=30.).contains(&d.horizon_ms), "{d:?}");
    assert!((d.dx - 0.2 * d.horizon_ms).abs() < 1.5, "{d:?}");
    assert!(d.dy.abs() < 0.5, "{d:?}");
    assert_eq!(p.motion_context().kind, MotionKind::Straight);
}

#[test]
fn the_nib_hides_slow_motion_and_the_eye_loses_very_fast_motion() {
    let lead = |step: f64| {
        let mut p = PenPredictor::new(1.);
        straight(&mut p, 80, step);
        p.frame_tip(5., 25.).horizon_ms
    };
    let (slow, mid, fast) = (lead(0.15), lead(1.5), lead(12.));
    // 20 mm/s: 0.2 mm left under the tip correspond to 10 ms.
    assert!((18. ..=22.).contains(&slow), "{slow}");
    assert!(mid > 24., "{mid}");
    // 1600 mm/s: the eye no longer follows, the tip may lag by 45 ms.
    assert_eq!(fast, 0.);
}

#[test]
fn short_contacts_and_periodic_curvature_have_different_contexts() {
    let mut writing = PenPredictor::new(1.);
    for _ in 0..10 {
        straight(&mut writing, 10, 1.);
        writing.end_stroke();
    }
    straight(&mut writing, 10, 1.);
    assert_eq!(writing.motion_context().kind, MotionKind::Writing);
    let mut wave = PenPredictor::new(1.);
    for i in 0..100 {
        wave.push(7.5, i as f64 * 0.8, 3. * (i as f64 * 0.5).sin());
    }
    assert_eq!(
        wave.motion_context().kind,
        MotionKind::Wave,
        "{:?}",
        wave.motion_context()
    );
}

#[test]
fn raw_stillstand_and_contact_end_never_leave_a_speculative_tail() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 60, 1.5);
    p.push(7.5, 88.5, 0.);
    assert_eq!(p.prediction(80.).dx, 0.);
    p.end_stroke();
    assert_eq!(p.prediction(80.).horizon_ms, 0.);
    p.begin_stroke();
    p.push(0., 500., 100.);
    assert_eq!(p.prediction(80.).horizon_ms, 0.);
    p.cancel();
    assert!(p.displacement(70.).is_none());
}

#[test]
fn unsteady_arrival_times_do_not_disturb_an_evenly_scanned_line() {
    let run = |delays: &[f64]| {
        let mut p = PenPredictor::new(1.);
        p.begin_stroke();
        for i in 0..80 {
            p.push_sample(delays[i % delays.len()], i as f64 * 1.5, 0., 0.5);
        }
        p.frame_tip(5., 25.)
    };
    let steady = run(&[7.5]);
    // This is how the digitizer's reports actually arrive, sampled evenly.
    let bursty = run(&[5., 10., 5., 10., 0.5, 14.5, 5., 10.]);
    assert!((steady.dx - bursty.dx).abs() < 0.4, "{steady:?} {bursty:?}");
    assert!(bursty.dy.abs() < 0.5, "{bursty:?}");
}

#[test]
fn a_real_scan_gap_counts_as_time_on_a_clean_clock() {
    let mut p = PenPredictor::new(1.);
    p.begin_stroke();
    for i in 0..40 {
        p.push_sample(7.5, i as f64 * 1.5, 0., 0.5);
    }
    let before = p.sample_time_ms();
    p.push_sample(15., 41. * 1.5, 0., 0.5);
    assert!((p.sample_time_ms() - before - 15.).abs() < 0.5);
}

#[test]
fn geometry_scale_rotation_and_translation_preserve_physical_prediction() {
    let mut a = PenPredictor::new(1.);
    let mut b = PenPredictor::new(2.);
    for i in 0..70 {
        a.push(7.5, i as f64 * 1.5, 0.);
        b.push(7.5, 100., i as f64 * 0.75 + 200.);
    }
    let (a, b) = (a.prediction(70.), b.prediction(70.));
    assert!((a.dx - b.dy * 2.).abs() < 0.002, "{a:?} {b:?}");
    assert!((a.dy + b.dx * 2.).abs() < 0.002, "{a:?} {b:?}");
}

#[test]
fn invalid_values_gaps_and_invalid_model_bytes_are_rejected() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 20, 1.5);
    let before = p.prediction(70.);
    p.push(7.5, f64::NAN, 0.);
    p.push(f64::NAN, 0., 0.);
    p.push(0., 500., 500.);
    assert_eq!(before.dx, p.prediction(70.).dx);
    p.push(1000., 10000., 20000.);
    assert_eq!(p.prediction(70.).horizon_ms, 0.);
    assert_eq!(p.prediction(f64::NAN).horizon_ms, 0.);
    assert!(PenPredictor::from_model_bytes(1., b"INK1").is_err());
    assert!(PenPredictor::from_model_bytes(1., &[]).is_err());
}

#[test]
fn hover_motion_gives_the_first_contact_points_direction_and_speed() {
    let run = |hover: bool| {
        let mut p = PenPredictor::new(1.);
        if hover {
            for i in 0..12 {
                p.push_hover(7.5, i as f64 * 1.5, 0.);
            }
        }
        p.begin_stroke_at(0.);
        p.push_sample(0., 18., 0., 0.4);
        p.push_sample(7.5, 19.5, 0., 0.4);
        p.frame_tip(5., 25.)
    };
    assert_eq!(run(false).horizon_ms, 0.);
    let hovered = run(true);
    assert!(hovered.horizon_ms > 10., "{hovered:?}");
    assert!(hovered.dx > 0.5 && hovered.dy.abs() < 1., "{hovered:?}");
}

#[test]
fn a_far_away_hover_does_not_belong_to_the_new_contact() {
    let mut p = PenPredictor::new(1.);
    for i in 0..12 {
        p.push_hover(7.5, 500. + i as f64, 300.);
    }
    p.begin_stroke_at(0.);
    p.push_sample(0., 18., 0., 0.4);
    p.push_sample(7.5, 19.5, 0., 0.4);
    assert_eq!(p.frame_tip(5., 25.).horizon_ms, 0.);
}

#[test]
fn uncertainty_shortens_only_the_cautious_path() {
    let mut p = PenPredictor::new(1.);
    p.begin_stroke();
    // Restless movement: the cautious trajectory stays behind the likely one.
    for i in 0..80 {
        let t = i as f64 * 7.5;
        p.push_sample(
            7.5,
            t * 0.15 + 3. * (t * 0.05).sin(),
            4. * (t * 0.07).cos(),
            0.5,
        );
    }
    let trajectory = p.trajectory();
    let (safe, likely) = (
        trajectory.displacement(30.),
        trajectory.likely_displacement(30.),
    );
    assert!(safe.0.hypot(safe.1) < likely.0.hypot(likely.1));
    assert!(p.expected_errors_mm().iter().all(|e| *e > 0.));
    // The reach up to the likely position is never shorter than the safe lead.
    assert!(trajectory.reach_ms(5., 25.) >= trajectory.lead_ms(5., 25.));
}

#[test]
fn the_frame_target_stays_fixed_and_missing_samples_retire_the_tail() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 80, 1.5);
    // One frame later the target time stays the same: the lead from the last point grows.
    let early = p.frame_tip(1., 25.).horizon_ms;
    let later = p.frame_tip(9., 25.).horizon_ms;
    assert!((later - early - 8.).abs() < 0.01, "{early} {later}");
    assert!(p.horizon_limit_at(25., 40.) < later);
    assert_eq!(p.horizon_limit_at(25., 45.), 0.);
    assert_eq!(p.horizon_limit_at(25., f64::NAN), 0.);
    assert_eq!(p.horizon_limit_at(0., 7.5), 0.);
}

#[test]
fn a_snapshot_answers_for_another_thread_without_the_predictor() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 80, 1.5);
    let snapshot = p.trajectory();
    let here = p.frame_tip(4., 20.);
    let there = std::thread::spawn(move || snapshot.prediction(4., 20.))
        .join()
        .unwrap();
    assert_eq!(
        (here.dx, here.dy, here.horizon_ms),
        (there.dx, there.dy, there.horizon_ms)
    );
    p.end_stroke();
    assert_eq!(p.trajectory().lead_ms(4., 20.), 0.);
}

#[test]
fn fast_zigzag_stays_held_back_through_its_reversals() {
    let mut p = PenPredictor::new(1.);
    p.begin_stroke();
    // 4 Hz at a peak speed of 1500 mm/s. Unbraked, the tip would be 35 mm ahead.
    let mut farthest: f64 = 0.;
    for i in 0..120 {
        let t = i as f64 * 7.5;
        let x = 60. * (t * std::f64::consts::TAU * 4. / 1000.).sin();
        p.push_sample(7.5, x, 0., 0.5);
        if i > 60 {
            let d = p.frame_tip(5., 20.);
            farthest = farthest.max(d.dx.hypot(d.dy));
        }
    }
    assert!(farthest < 4., "{farthest}");
}

#[test]
fn a_sharp_turn_is_reported_by_the_expected_error_and_shortens_the_tail() {
    let mut p = PenPredictor::new(1.);
    straight(&mut p, 80, 1.5);
    let reach = |p: &PenPredictor| {
        let d = p.frame_tip(5., 25.);
        d.dx.hypot(d.dy)
    };
    let steady = reach(&p);
    let quiet = p.expected_errors_mm()[2];
    assert!(steady > 4., "{steady}");
    p.push(7.5, 118.5, 1.5);
    p.push(7.5, 118.5, 3.);
    p.push(7.5, 118.5, 4.5);
    assert!(
        p.expected_errors_mm()[2] > quiet * 1.5,
        "{quiet} {:?}",
        p.expected_errors_mm()
    );
    // The tip follows the new direction, not the old one.
    let turned = p.frame_tip(5., 25.);
    assert!(turned.dy > turned.dx.abs(), "{turned:?}");
    // A confirmed braking leaves almost no distance.
    p.push(7.5, 118.5, 4.6);
    p.push(7.5, 118.5, 4.65);
    p.push(7.5, 118.5, 4.67);
    assert!(reach(&p) < 1.5, "{}", reach(&p));
}

#[test]
fn rust_inference_matches_the_training_implementation_on_real_samples() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("golden/ink_model.json")).unwrap();
    let mut p = PenPredictor::new(1.);
    for (sid, stroke) in fixture["strokes"].as_array().unwrap().iter().enumerate() {
        p.begin_stroke();
        for (i, point) in stroke.as_array().unwrap().iter().enumerate() {
            let a = point.as_array().unwrap();
            p.push_sample(
                7.5,
                a[0].as_f64().unwrap(),
                a[1].as_f64().unwrap(),
                a[2].as_f64().unwrap(),
            );
            for expected in fixture["expected"].as_array().unwrap().iter().filter(|e| {
                e["stroke"].as_u64() == Some(sid as u64) && e["point"].as_u64() == Some(i as u64)
            }) {
                let d = p
                    .displacement(expected["horizon_ms"].as_f64().unwrap())
                    .unwrap();
                assert!(
                    (d.0 - expected["dx"].as_f64().unwrap()).abs() < 0.003,
                    "Strich {sid} Punkt {i}: {d:?}, {expected}"
                );
                assert!(
                    (d.1 - expected["dy"].as_f64().unwrap()).abs() < 0.003,
                    "Strich {sid} Punkt {i}: {d:?}, {expected}"
                );
            }
        }
        p.end_stroke();
    }
}
