use super::multicam::NOTHING;
use super::*;
use std::collections::BTreeSet;

/// Files of a wedding: two cameras, the second was stopped once, a phone, and a recorder.
fn files() -> Project {
    let mut p = Project::default();
    let mut add = |id: Id, name: &str, dur: f64, size: (u32, u32)| {
        let sounds = vec![Sound { name: String::new(), channels: 2 }];
        let video = size.0 > 0;
        let (path, name, vcodec) = (name.into(), name.into(), "h264".into());
        p.media.push(Media {
            id,
            path,
            name,
            dur,
            video,
            audio: true,
            w: size.0,
            h: size.1,
            fps: 30.0,
            sounds,
            vcodec,
            ..Default::default()
        });
    };
    add(100, "C0001.MP4", 60.0, (3840, 2160));
    add(101, "GOPR01.MP4", 20.0, (1920, 1080));
    add(102, "GOPR02.MP4", 25.0, (1920, 1080));
    add(103, "phone.mov", 30.0, (1080, 1920));
    add(104, "ZOOM01.WAV", 70.0, (0, 0));
    p.next_id = 200;
    p
}

const WHEN: [(Id, f64, f64, f32); 5] =
    [(100, 5.0, 0.0, 0.3), (101, 7.0, 0.0, 0.2), (102, 30.51, 0.0, 0.2), (103, 12.345, 100.0, 0.1), (104, 0.0, 0.0, 1.0)];

fn shots(p: &mut Project, of: &[(Id, f64, f64, f32)]) -> Vec<Shot> {
    let shot = |&(m, at, drift, good): &(Id, f64, f64, f32)| Shot { clip: p.clip_from(m, 0).unwrap().1, at, drift, good };
    of.iter().map(shot).collect()
}

/// all of them in one clip at frame 0 of the main track, and its timeline
fn wedding() -> (Project, Id, Media) {
    let mut p = files();
    let all = shots(&mut p, &WHEN);
    let m = p.make_multicam(&all).unwrap();
    let c = p.clip_from(m, 0).unwrap().1;
    let id = c.id;
    p.tracks[0].clips.push(c);
    let m = p.media(m).unwrap().clone();
    (p, id, m)
}
fn cam(p: &Project, m: &Media, n: usize) -> Id {
    p.cameras(m)[n].track
}
/// start, end and camera of all clips on the main track
fn cuts(p: &Project) -> Vec<(i64, i64, usize)> {
    p.tracks[0].clips.iter().map(|c| (c.start, c.end(), p.camera_of(c).unwrap() + 1)).collect()
}

#[test]
fn every_camera_gets_a_track_and_is_in_step() {
    let (p, id, m) = wedding();
    assert_eq!((&m.name[..], m.cams, m.dur, p.media.len()), ("Multicam 1", true, 70.0, 7));
    let names: Vec<String> = p.cameras(&m).into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["C0001", "GOPR01", "phone"], "two files of one camera are one camera");
    let q = p.inside(&m).unwrap();
    assert!(!q.magnetic && !q.linked);
    for (media, at, drift, _) in WHEN {
        let c = q.tracks.iter().flat_map(|t| &t.clips).find(|c| c.kind == Kind::Media(media)).unwrap();
        for k in [0, c.len / 2, c.len - 1] {
            let common = q.fps.secs(c.start + k);
            assert!((c.source_at(k as f64, q.fps) - (common - at) * (1.0 + drift * 1e-6)).abs() < 1e-4, "{media} at {k}");
        }
        let (from, to) = c.part(q.fps);
        let dur = p.media(media).unwrap().dur;
        assert!(from >= 0.0 && from < 0.034 && to <= dur + 1e-6 && to > dur - 0.034, "{media}: {from} to {to}");
    }
    let heard: Vec<_> = p.cam_sounds(&m).into_iter().filter(|a| a.on).map(|a| a.name).collect();
    assert_eq!(heard, ["ZOOM01"]);
    let seen = |n: usize| {
        let q = p.inside_seen(&m, Some(cam(&p, &m, n))).unwrap();
        q.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide).map(|t| t.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!((seen(0), seen(2)), (vec!["C0001".to_string()], vec!["phone".to_string()]));
    assert_eq!(p.camera_of(p.clip(id).unwrap()), Some(0));
    assert!(q.tracks.iter().all(|t| t.clips.windows(2).all(|w| w[0].end() <= w[1].start)));
    assert_eq!(files().make_multicam(&[]), None);
    let mut p = files();
    let all = shots(&mut p, &[(100, 0.0, 0.0, 1.0), (103, 0.0004, 0.0, 0.0)]);
    let m = p.make_multicam(&all).unwrap();
    let c = p.clip_from(m, 0).unwrap().1;
    assert!(p.filmed_at(&c, cam(&p, p.media(m).unwrap(), 1), 0), "less than a millisecond late is in the first picture");
}

#[test]
fn a_camera_that_does_not_run_leaves_no_hole() {
    let (mut p, id, m) = wedding();
    let whole = p.clone();
    p.fill_with_cameras(id);
    assert_eq!((cuts(&p), p.clip(id).unwrap().src_in), (vec![(0, 1800, 1)], 5.0), "it begins and ends with a picture");
    p = whole;
    let id = p.choose_camera(id, cam(&p, &m, 2), Some(600), true).unwrap();
    let end = p.clip(id).unwrap().end();
    assert!((end as f64 / 30.0 - 42.342).abs() < 0.05, "{end}");
    assert_eq!(cuts(&p), [(0, 600, 1), (600, end, 3), (end, 2100, 1)]);
    let before = p.clone();
    let on = p.clip(id).unwrap().start + 225;
    assert_eq!(p.choose_camera(id, cam(&p, &m, 1), Some(on), true), Err(NOTHING));
    assert_eq!(p, before);
    let mut p = files();
    let all = shots(&mut p, &[WHEN[1], WHEN[2], WHEN[3]]);
    let new = p.make_multicam(&all).unwrap();
    let c = p.clip_from(new, 0).unwrap().1;
    p.tracks[0].clips.push(c.clone());
    let ids = p.fill_with_cameras(c.id);
    assert_eq!(cuts(&p), [(0, 600, 1), (600, 706, 2), (706, 1455, 1)]);
    assert_eq!(ids.len(), 3);
}

#[test]
fn cutting_between_cameras_and_correcting_it() {
    let (mut p, id, m) = wedding();
    let whole = p.tracks[0].clips[0].clone();
    let [one, two, three] = [0, 1, 2].map(|n| cam(&p, &m, n));
    let b = p.choose_camera(id, three, Some(400), true).unwrap();
    let c = p.choose_camera(b, two, Some(500), true).unwrap();
    assert_eq!(cuts(&p)[..3], [(0, 400, 1), (400, 500, 3), (500, 810, 2)]);
    assert_eq!(p.choose_camera(b, three, Some(450), true), Ok(b));
    assert_eq!(p.tracks[0].clips.len(), 5, "the second camera stopped at 27 s, there the phone goes on, and then the first");
    let k = |p: &Project| {
        (0..2100)
            .map(|f| p.tracks[0].clips[p.tracks[0].at(f).unwrap()].clone())
            .enumerate()
            .all(|(f, c)| p.frame_inside(&c, p.media(m.id).unwrap(), f as i64 - c.start) == Some(f as i64))
    };
    assert!(k(&p));
    let clips = &p.tracks[0].clips;
    assert!(clips.windows(2).all(|w| p.is_camera_cut(&w[0], &w[1])));
    p.roll(id, 420);
    assert_eq!(cuts(&p)[..2], [(0, 420, 1), (420, 500, 3)]);
    assert!(k(&p));
    p.choose_camera(b, one, Some(450), false).unwrap();
    assert_eq!(cuts(&p)[..2], [(0, 500, 1), (500, 810, 2)]);
    p.choose_camera(c, one, None, false).unwrap();
    while let Some(c) = p.tracks[0].clips.iter().find(|c| p.camera_of(c) != Some(0)).map(|c| c.id) {
        p.choose_camera(c, one, None, false).unwrap();
    }
    let now = Clip { camera: None, ..p.tracks[0].clips[0].clone() };
    assert_eq!((p.tracks[0].clips.len(), now), (1, whole), "as if nothing had happened");
    let b = p.choose_camera(id, three, Some(400), true).unwrap();
    p.clip_mut(b).unwrap().anim(Param::Scale).v = 1.5;
    p.choose_camera(b, one, None, false).unwrap();
    assert_eq!(cuts(&p).len(), 3);
}

#[test]
fn cameras_at_other_speeds_and_backwards() {
    for (speed, reverse) in [(2.0, false), (0.5, false), (1.0, true), (1.5, true)] {
        let (mut p, id, m) = wedding();
        p.set_speed(id, speed);
        if reverse {
            p.clip_mut(id).unwrap().turn_around();
        }
        let before = p.clone();
        let len = p.clip(id).unwrap().len;
        let at = len / 2;
        p.choose_camera(id, cam(&p, &m, 2), Some(at), true).unwrap();
        assert!(cuts(&p).len() > 1 && p.tracks[0].clips.last().unwrap().end() == len);
        for f in 0..len {
            let see = |p: &Project| {
                let c = &p.tracks[0].clips[p.tracks[0].at(f).unwrap()];
                (p.frame_inside(c, p.media(m.id).unwrap(), f - c.start).unwrap(), p.camera_of(c).unwrap())
            };
            let ((was, _), (now, on)) = (see(&before), see(&p));
            assert!((was - now).abs() <= 1, "{speed} {reverse}: frame {f} shows {now} and not {was}");
            let runs = (371..1269).contains(&now);
            assert!(on == 0 || runs || (370..1271).contains(&now), "{speed} {reverse}: black at {f}");
        }
    }
}

#[test]
fn a_plan_of_cameras_becomes_cuts() {
    let (mut p, id, _) = wedding();
    p.fill_with_cameras(id);
    let whole = p.clone();
    let plan = [(0.0, 0), (15.0, 2), (30.0, 0), (42.0, 2), (50.0, 0)];
    let n = p.show_cameras(&[id].into(), &plan);
    let end = p.tracks[0].clips[3].end();
    assert_eq!(cuts(&p), [(0, 300, 1), (300, 750, 3), (750, 1110, 1), (1110, end, 3), (end, 1800, 1)], "it begins at second 5");
    assert!((end - 1120).abs() <= 1 && n == 5, "the phone stopped at 42.34: {end}");
    let ids = p.tracks[0].clips.iter().map(|c| c.id).collect();
    assert_eq!(p.show_cameras(&ids, &[(0.0, 0)]), 1);
    assert_eq!((cuts(&p), p.tracks[0].clips[0].len), (cuts(&whole), 1800), "and back again");
}

#[test]
fn the_sound_is_chosen_for_all_pieces_at_once() {
    let (mut p, id, m) = wedding();
    p.choose_camera(id, cam(&p, &m, 2), Some(400), true).unwrap();
    let old = p.media(m.id).unwrap().path.clone();
    let phone = p.cam_sounds(&m).into_iter().find(|a| a.name == "phone").unwrap().track;
    p.hear_camera(m.id, phone);
    let now = p.media(m.id).unwrap();
    assert_eq!(p.cam_sounds(now).into_iter().filter(|a| a.on).map(|a| a.name).collect::<Vec<_>>(), ["phone"]);
    assert!(now.path != old && now.audio, "it is mixed anew");
    let path = now.path.clone();
    p.choose_camera(id, cam(&p, &m, 1), Some(300), true).unwrap();
    p.settle_lines();
    assert_eq!(p.media(m.id).unwrap().path, path);
}

#[test]
fn saved_pasted_and_taken_apart() {
    let (mut p, id, m) = wedding();
    let b = p.choose_camera(id, cam(&p, &m, 2), Some(400), true).unwrap();
    let dir = crate::media::tests::dir("multicam");
    let f = dir.join("a.rustcut");
    p.save(&f).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["version"], TEMPLATE);
    let q = Project::load(&f).unwrap();
    assert_eq!((cuts(&q), &q.tracks), (cuts(&p), &p.tracks));

    let mut other = Project { next_id: 5000, ..Default::default() };
    for _ in 0..2 {
        let c = other.bring(&p, p.clip(b).unwrap(), &mut Default::default()).unwrap();
        assert_eq!(other.camera_of(&c), Some(2));
        let m = other.media_of(&c).unwrap();
        assert_eq!((m.cams, other.cameras(m)[2].name.as_str()), (true, "phone"));
    }
    p.clip_mut(b).unwrap().camera = Some(77);
    assert_eq!(p.camera_of(p.clip(b).unwrap()), Some(0));
    p.choose_camera(b, cam(&p, &m, 2), None, false).unwrap();

    let all: BTreeSet<Id> = p.tracks[0].clips.iter().map(|c| c.id).collect();
    let mut packed = p.clone();
    packed.fill_with_cameras(id);
    let before = packed.clone();
    let ids = packed.tracks[0].clips.iter().map(|c| c.id).collect();
    packed.take_apart(&ids);
    packed.pack_main();
    packed.follow_main(&before);
    let films = packed.of_kind(TrackKind::Video);
    assert!(films.iter().skip(1).all(|t| packed.tracks[*t].clips.is_empty()), "all of them stay on the main track");
    p.magnetic = false;
    p.take_apart(&all);
    let show = |t: &Track| t.clips.iter().map(|c| (c.start, c.end(), p.media_of(c).unwrap().name.clone())).collect::<Vec<_>>();
    let mut seen: Vec<_> = p.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(show).collect();
    seen.sort();
    let end = seen[1].1;
    let file = |s: &str| s.to_string();
    assert_eq!(seen, [(150, 400, file("C0001.MP4")), (400, end, file("phone.mov")), (end, 1950, file("C0001.MP4"))]);
    let heard: Vec<_> = p.tracks.iter().flat_map(|t| t.clips.iter().filter(|c| p.hears(t) && p.sounds(c))).collect();
    assert!(heard.iter().all(|c| p.media_of(c).unwrap().name == "ZOOM01.WAV") && heard.iter().map(|c| c.len).sum::<i64>() == 2100);
    crate::media::tests::clear(&dir);
}

#[test]
fn it_takes_the_place_of_the_clips_it_is_made_of() {
    for magnetic in [true, false] {
        let mut p = files();
        p.magnetic = magnetic;
        let mut ids = vec![];
        for (n, m) in [100, 101, 103].into_iter().enumerate() {
            let c = p.clip_from(m, [100, 1900, 2500][n]).unwrap().1;
            ids.push(c.id);
            p.tracks[0].clips.push(c);
        }
        let other = Clip::new(9000, Kind::Text(TextStyle::default()), 3400, 60);
        p.tracks[0].clips.push(other);
        let c = p.clip_from(104, 0).unwrap().1;
        ids.push(c.id);
        p.tracks[1].clips.push(c);
        let files = [100, 101, 103, 104].into();
        assert_eq!(p.untouched(&files), ids.iter().copied().collect());
        let mut cut = p.clone();
        cut.split(ids[0], 200);
        assert!(cut.untouched(&files).is_empty() && p.untouched(&[100, 102].into()).is_empty());
        let all = shots(&mut p, &[WHEN[0], WHEN[1], WHEN[3], WHEN[4]]);
        let m = p.make_multicam(&all).unwrap();
        let before = p.clone();
        let id = p.multicam_instead(m, &ids.iter().copied().collect()).unwrap();
        p.pack_main();
        p.follow_main(&before);
        assert!(ids.iter().all(|id| p.clip(*id).is_none()));
        let new = p.clip(id).unwrap();
        assert_eq!((new.start, new.len, p.find(id).unwrap().0), (if magnetic { 0 } else { 100 }, 2100, 0));
        assert_eq!(p.clip(9000).unwrap().start, if magnetic { 2100 } else { 3400 }, "what comes behind stays behind");
    }
}

#[test]
fn clips_that_lie_on_each_other_become_cameras() {
    let mut p = files();
    p.magnetic = false;
    p.add_track(TrackKind::Video);
    let mut put = |t: usize, m: Id, start: i64| {
        let c = p.clip_from(m, start).unwrap().1;
        let id = c.id;
        p.tracks[t].clips.push(c);
        id
    };
    let ids = [put(0, 100, 10), put(2, 103, 200), put(1, 104, 0)];
    let id = p.stack_to_multicam(&ids.into()).unwrap();
    let m = p.media_of(p.clip(id).unwrap()).unwrap().clone();
    assert_eq!(m.name, "Multicam 1");
    assert_eq!(p.cameras(&m).into_iter().map(|a| a.name).collect::<Vec<_>>(), ["C0001", "phone"]);
    assert_eq!(p.cam_sounds(&m).into_iter().filter(|a| a.on).map(|a| a.name).collect::<Vec<_>>(), ["ZOOM01"]);
    assert_eq!(p.filmed(p.clip(id).unwrap(), cam(&p, &m, 1)), [(200, 1100)]);
    let mut p = files();
    for (m, at) in [(100, 0), (101, 1800)] {
        let c = p.clip_from(m, at).unwrap().1;
        p.tracks[0].clips.push(c);
    }
    let ids = p.tracks[0].clips.iter().map(|c| c.id).collect();
    assert!(p.stack_to_multicam(&ids).is_err());
}
