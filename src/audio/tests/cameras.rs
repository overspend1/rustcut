//! Several recordings of one moment, made as badly as cameras do it.
use super::super::sync::*;
use super::tools::{random, recorded};
use super::*;

/// where each of these is in the first one
fn places(all: &[&[[i16; 2]]]) -> Vec<Result<Match, Lost>> {
    sync_all(all, 0)
}

#[test]
fn what_sounds_twice_gets_no_place() {
    let (take, other) = (recorded(0.0, 8.0, 0.0, 0.9, 0.008, 1), recorded(0.0, 8.0, 0.0, 0.6, 0.012, 2));
    assert_eq!(places(&[&take.repeat(2), &other])[1], Err(Lost::Twice));
    for ms in [37, 240] {
        let round = take[..ms * 48].repeat(9000 / ms + 1);
        assert!(places(&[&round, &round[137..]])[1].is_err(), "{ms} ms");
    }
}

#[test]
fn cameras_find_each_other_through_a_recorder() {
    let first = recorded(0.0, 12.0, 0.0, 0.8, 0.01, 11);
    let recorder = recorded(5.123, 19.0, 0.0, 0.8, 0.01, 12);
    let last = recorded(15.2345, 10.0, 0.0, 0.8, 0.01, 13);
    assert_eq!(places(&[&first, &last])[1], Err(Lost::Nowhere));
    let found = places(&[&first, &last, &recorder, &[]]);
    let m = found[1].unwrap();
    assert!((m.offset - 15.2345).abs() < 0.0005 && found[2].is_ok(), "{m:?}");
    assert_eq!(found[3], Err(Lost::Nowhere));
    let mut broken = recorder.clone();
    broken.splice(7 * SR as usize..7 * SR as usize, vec![[0; 2]; SR as usize]);
    let found = places(&[&first, &recorder, &broken, &last]);
    assert!(found[1].is_ok() && found[2].is_ok(), "{found:?}");
    assert_eq!(found[3], Err(Lost::Twice));
}

#[test]
fn clocks_add_up_on_the_way() {
    let first = recorded(0.0, 60.0, 0.0, 0.8, 0.01, 1);
    let recorder = recorded(10.0, 200.0, 80.0, 0.8, 0.01, 2);
    let last = recorded(100.0, 90.0, 0.0, 0.8, 0.01, 3);
    let m = places(&[&first, &recorder, &last])[2].unwrap();
    println!("{m:?}");
    assert!((m.at(0.0) - 100.0).abs() < 0.002 && (m.at(90.0) - 190.0).abs() < 0.002, "{m:?}");
}

/// one pole, `low` keeps what is below
fn pole(s: &mut [f32], hz: f32, low: bool) {
    let k = 1.0 - (-TAU * hz / SR as f32).exp();
    let mut y = 0.0;
    for v in s {
        y += (*v - y) * k;
        *v = if low { y } else { *v - y };
    }
}

#[derive(Clone, Copy)]
struct Place {
    from: f64,
    secs: f64,
    ppm: f64,
    gain: f32,
    band: (f32, f32),
    room: f32,
    noise: f32,
}

impl Place {
    fn record(self, talk: &[f32], seed: usize) -> Vec<[i16; 2]> {
        let n = (self.secs * SR as f64) as usize;
        let rate = 1.0 + self.ppm * 1e-6;
        let mut s: Vec<f32> = (0..n)
            .map(|i| {
                let at = self.from * SR as f64 + i as f64 * rate;
                let (k, x) = (at.floor() as usize, at.fract() as f32);
                let v = |d: isize| k.checked_add_signed(d).and_then(|k| talk.get(k)).copied().unwrap_or(0.0);
                let (a, b, c, d) = (v(-1), v(0), v(1), v(2));
                b + 0.5 * x * (c - a + x * (2.0 * a - 5.0 * b + 4.0 * c - d + x * (3.0 * (b - c) + d - a)))
            })
            .collect();
        if self.room > 0.0 {
            let mut wet = vec![0f32; n];
            for w in 0..60 {
                let r = |k: usize| random((seed * 1000 + w * 10 + k) as f64);
                let late = 0.004 + 0.35 * (w as f32 / 60.0).powi(2) + 0.003 * r(1).abs();
                let g = (-late * 9.0).exp() * r(2).signum() * (0.5 + 0.5 * r(3).abs());
                let d = (late * SR as f32) as usize;
                (d..n).for_each(|i| wet[i] += s[i - d] * g);
            }
            let power = |v: &[f32]| v.iter().map(|x| (x * x) as f64).sum::<f64>().max(1e-9);
            let g = (power(&s) / power(&wet)).sqrt() as f32 * self.room;
            s.iter_mut().zip(&wet).for_each(|(v, w)| *v += w * g);
        }
        for _ in 0..2 {
            pole(&mut s, self.band.0, false);
            pole(&mut s, self.band.1, true);
        }
        let loud = (s.iter().map(|x| (x * x) as f64).sum::<f64>() / n as f64).sqrt() as f32;
        let hiss = loud * 10f32.powf(-self.noise / 20.0) * 3f32.sqrt();
        let g = 0.12 / loud.max(1e-9) * self.gain;
        s.iter().enumerate().map(|(i, v)| [((v + random((i + seed * 100_000_000) as f64) * hiss) * g * 32767.0) as i16; 2]).collect()
    }
}

#[test]
fn the_close_microphone_is_the_best() {
    let talk: Vec<f32> = recorded(0.0, 40.0, 0.0, 1.0, 0.001, 1).iter().map(|v| v[0] as f32 / 32768.0).collect();
    let near = Place { from: 0.0, secs: 40.0, ppm: 0.0, gain: 1.0, band: (60.0, 14000.0), room: 0.2, noise: 40.0 };
    let all = [
        ("close", near),
        ("quieter, but as close", Place { gain: 0.3, ..near }),
        ("in the room", Place { room: 1.5, noise: 15.0, ..near }),
        ("far away", Place { room: 4.0, noise: 3.0, band: (200.0, 5000.0), ..near }),
        ("too loud", Place { gain: 12.0, ..near }),
    ];
    let good = all.map(|(name, p)| (name, clearness(&p.record(&talk, 5))));
    println!("{good:?}");
    assert!((good[0].1 - good[1].1).abs() < 0.05 && good[1].1 > good[2].1 + 0.05 && good[2].1 > good[3].1 + 0.05);
    assert!(good[4].1 < good[0].1 * 0.7);
    assert_eq!(clearness(&vec![[0; 2]; 480_000]), 0.0);
}

/// An hour of real words: SPEECH=talk.wav cargo test cameras_in_a_room -- --ignored --nocapture
#[test]
#[ignore]
fn cameras_in_a_room() {
    let mut c = ffmpeg();
    c.args(["-v", "error", "-i", &std::env::var("SPEECH").expect("SPEECH=a file")]).args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"]);
    let raw = c.stdout(Stdio::piped()).output().unwrap().stdout;
    let talk: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let all = talk.len() as f64 / SR as f64;
    let near = Place { from: 0.0, secs: all.min(600.0), ppm: 0.0, gain: 1.0, band: (60.0, 14000.0), room: 0.3, noise: 30.0 };
    let phone = Place { from: 0.0, secs: 300.0, ppm: 0.0, gain: 0.3, band: (300.0, 3400.0), room: 1.5, noise: 10.0 };
    let far = Place { band: (100.0, 9000.0), room: 4.0, noise: 3.0, ..phone };
    let cases: Vec<(&str, Place, Place)> = vec![
        ("clean, late start", near, Place { from: 123.4567, room: 0.3, noise: 30.0, ..phone }),
        ("a phone", near, Place { from: 60.9876, ..phone }),
        ("across the room", near, Place { from: 200.4321, ..far }),
        ("noise louder than the voice", near, Place { from: 100.1, noise: -6.0, ..phone }),
        ("much noise", near, Place { from: 100.1, noise: -12.0, ..phone }),
        ("both far away", Place { from: 0.0, secs: 600.0, ..far }, Place { from: 100.1, ..far }),
        ("60 seconds of a phone", near, Place { from: 33.33, secs: 60.0, ..phone }),
        ("20 seconds across the room", near, Place { from: 333.33, secs: 20.0, ..far }),
        ("6 seconds", near, Place { from: 200.33, secs: 6.0, ..phone }),
        ("3 seconds", near, Place { from: 200.33, secs: 3.0, ..phone }),
        ("only the last 20 s in common", near, Place { from: 580.0, secs: 300.0, ..phone }),
        ("only the last 8 s in common", near, Place { from: 592.0, secs: 300.0, ..phone }),
        ("a clock 200 ppm off", near, Place { from: 50.05, secs: 540.0, ppm: 200.0, ..phone }),
        (
            "an hour, 100 ppm off",
            Place { secs: all.min(3600.0), ..near },
            Place { from: 5.5, secs: all.min(3600.0) - 10.0, ppm: 100.0, ..phone },
        ),
        (
            "an hour across the room, -60 ppm",
            Place { secs: all.min(3600.0), ..near },
            Place { from: 5.5, secs: all.min(3600.0) - 10.0, ppm: -60.0, ..far },
        ),
    ];
    let only = std::env::var("ONLY").unwrap_or_default();
    for (n, (name, a, b)) in cases.into_iter().enumerate().filter(|c| c.1.0.contains(&only)) {
        let (x, y) = (a.record(&talk, 1), b.record(&talk, n + 2));
        let t = std::time::Instant::now();
        let found = places(&[&x, &y])[1];
        let took = t.elapsed().as_secs_f32();
        match found {
            Ok(m) => {
                let off = |t: f64| (m.at(t) - (b.from - a.from + t * (1.0 + b.ppm * 1e-6))) * 1000.0;
                let ends = [off(0.0), off(b.secs / 2.0), off(b.secs)];
                println!("{name:36} {:+7.3} {:+7.3} {:+7.3} ms, sure {:.2}, {took:.1} s", ends[0], ends[1], ends[2], m.sure);
            }
            Err(e) => println!("{name:36} {e:?}, {took:.1} s"),
        }
    }
    if !"strangers".contains(&only) {
        return;
    }
    let mut wrong = 0;
    for k in 0..12 {
        let x = Place { from: k as f64 * 100.0, secs: 100.0, ..near }.record(&talk, 40);
        let y = Place { from: 1500.0 + k as f64 * 100.0, secs: 90.0, ..phone }.record(&talk, 41);
        wrong += places(&[&x, &y])[1].is_ok() as usize;
    }
    println!("strangers: {wrong} of 12 were put somewhere");
}

/// Three cameras that hear a talk: who speaks, from and to in seconds. The third hears all of them alike.
fn talk_show(turns: &[(usize, f64, f64)], secs: usize) -> Voices {
    let n = secs * TURNS as usize;
    let level = |cam: usize, i: usize| {
        let t = i as f64 / TURNS;
        let who = turns.iter().find(|s| (s.1..s.2).contains(&t)).map(|s| s.0);
        let syllable = 4.0 * random((i * 7) as f64) + random((i * 31 + cam) as f64);
        Some(match who {
            None => -65.0 + syllable,
            Some(w) if cam == 2 || w == cam => -20.0 - 9.0 * (cam == 2) as u8 as f32 + syllable,
            Some(_) => -31.0 + syllable,
        })
    };
    Voices::new((0..3).map(|c| (0..n).map(|i| level(c, i)).collect()).collect(), vec![vec![true; n]; 3])
}

#[test]
fn the_camera_follows_whoever_speaks() {
    let turns = [(0, 1.0, 9.0), (1, 9.5, 20.0), (0, 20.5, 21.3), (1, 21.5, 30.0), (0, 30.5, 40.0)];
    let v = talk_show(&turns, 40);
    let parts = v.parts().unwrap();
    assert_eq!(parts, [Shows::Person, Shows::Person, Shows::Everyone]);
    let shots = v.choose(&parts, 2.5);
    println!("{shots:?}");
    assert_eq!(shots.iter().map(|s| s.1).collect::<Vec<_>>(), [0, 1, 0], "a short yes in between is no shot");
    assert!((9.0..=9.5).contains(&shots[1].0) && (30.0..=30.5).contains(&shots[2].0), "in the pauses");
    for shortest in [1.0, 4.0, 12.0] {
        let shots = v.choose(&parts, shortest);
        let ends = shots.iter().skip(1).map(|s| s.0).chain([40.0]);
        assert!(shots.iter().zip(ends).all(|(s, end)| end - s.0 >= shortest - 1e-6), "{shortest}: {shots:?}");
    }
    assert_eq!(v.choose(&[Shows::Nobody, Shows::Person, Shows::Nobody], 2.0), [(0.0, 1)]);
}

#[test]
fn microphones_that_hear_the_same_tell_nothing() {
    let n = 400;
    let same: Vec<Option<f32>> = (0..n).map(|i| Some(if i / 40 % 2 == 0 { -20.0 } else { -60.0 } + random(i as f64))).collect();
    assert_eq!(Voices::new(vec![same.clone(), same], vec![vec![true; n]; 2]).parts(), None);
    assert_eq!(Voices::new(vec![vec![None; n]; 2], vec![vec![true; n]; 2]).parts(), None);
    assert!(Voices::new(vec![vec![]; 2], vec![vec![]; 2]).choose(&[Shows::Person; 2], 2.0).is_empty());
}
