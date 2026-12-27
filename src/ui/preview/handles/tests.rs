use super::*;
use crate::render::{Gpu, Renderer};

/// While a movement is recorded the clip it goes with moves on, and one that is dragged along goes with nobody.
#[test]
fn a_recording_stays_under_the_mouse() {
    let key = |t, v| Key { t, v, ease: Ease::Linear };
    let shape = |id| Clip { id, ..ShapePreset::find("Rectangle").unwrap().clip(Fps { num: 30, den: 1 }) };
    let mut p = Project { w: 1920, h: 1080, magnetic: false, next_id: 100, ..Default::default() };
    let mut lead = shape(1);
    lead.anim(Param::X).keys = vec![key(0, -0.2), key(60, 0.2)];
    lead.anim(Param::Rotation).keys = vec![key(0, 0.0), key(60, 90.0)];
    lead.anim(Param::Scale).keys = vec![key(0, 1.0), key(60, 1.5)];
    let (mut mine, mut free) = (shape(2), shape(3));
    mine.anim(Param::X).v = 0.1;
    free.anim(Param::Y).v = 0.2;
    [lead, mine, free].into_iter().for_each(|c| _ = p.place_above(c));
    let view = View { canvas: Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)), k: 1.0, head: 0, pick: true };
    for how in [Follow::all(1), Follow { size: false, ..Follow::all(1) }, Follow { place: false, ..Follow::all(1) }] {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = p.clone();
        p.clip_mut(2).unwrap().follow = Some(how);
        ed.replace_project(p, None);
        ed.sel = [2, 3].into();
        let at = |ed: &mut Editor, id: Id, f: i64| {
            let p = ed.p.clone();
            let c = p.clip(id).unwrap();
            let (n, leads) = (ed.renderer.natural(&p, c), ed.renderer.leads(&p, c));
            Vec2::from(crate::render::placed(&p, c, f, n, &leads).at(0.5, 0.5))
        };
        let begin = [2, 3].map(|id| at(&mut ed, id, 0));
        let from = begin[0];
        let way = |f: i64| vec2(f as f32 * 3.0, f as f32 * f as f32 / 20.0);
        let mut d =
            Drag { grab: Grab::Move, id: 2, from, last: from, turn: 0.0, head: 0, snapped: [None; 2], swap: None, seen: Some(vec![]) };
        for f in 0..=50 {
            ed.seek(f);
            pull(&mut ed, &mut d, view, from + way(f), false, true);
            for (i, id) in [2, 3].into_iter().enumerate() {
                let off = (at(&mut ed, id, f) - begin[i] - way(f)).length();
                assert!(off < 1.0, "clip {id} at {f}: {off} pixels away from the mouse");
            }
        }
        written(&mut ed, d);
        for (i, id) in [2, 3].into_iter().enumerate() {
            let off = (5..=45).map(|f| (at(&mut ed, id, f) - begin[i] - way(f)).length()).fold(0.0, f32::max);
            println!("clip {id}: {off:.1} pixels away at most, {} keys", ed.p.clip(id).unwrap().anim_at(Param::X).unwrap().keys.len());
            assert!(off < 12.0, "clip {id} {off}");
        }
    }
    // turning it by hand while the other turns
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    p.clip_mut(2).unwrap().follow = Some(Follow::all(1));
    ed.replace_project(p, None);
    ed.sel = [2].into();
    let mid = |ed: &mut Editor, f: i64| {
        let p = ed.p.clone();
        let c = p.clip(2).unwrap();
        let (n, leads) = (ed.renderer.natural(&p, c), ed.renderer.leads(&p, c));
        let u = crate::render::placed(&p, c, f, n, &leads);
        let (a, b) = (Vec2::from(u.at(0.5, 0.5)), Vec2::from(u.at(1.0, 0.5)));
        (a, (b - a).angle().to_degrees())
    };
    let (middle, _) = mid(&mut ed, 0);
    let from = middle + vec2(200.0, 0.0);
    let mut d =
        Drag { grab: Grab::Rotate, id: 2, from, last: from, turn: 0.0, head: 0, snapped: [None; 2], swap: None, seen: Some(vec![]) };
    for f in 0..=40 {
        ed.seek(f);
        // the mouse stays straight to the right of it, so it does not turn on the canvas
        let (middle, _) = mid(&mut ed, f);
        pull(&mut ed, &mut d, view, middle + vec2(200.0, 0.0), false, true);
        let (_, turn) = mid(&mut ed, f);
        assert!(turn.abs() < 0.5, "{turn} degrees at {f}");
    }
}
