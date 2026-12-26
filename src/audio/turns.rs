//! Who is speaking, heard by several microphones of which each stands closest to somebody else, and which camera to show for it.
use crate::audio::*;
use crate::model::*;

pub const TURNS: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shows {
    Person,
    Everyone,
    Nobody,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voices {
    level: Vec<Vec<Option<f32>>>,
    films: Vec<Vec<bool>>,
    speech: Vec<bool>,
}

/// How loud the voices in a recording are for every tenth of a second, in dB.
fn loud(s: &[[i16; 2]]) -> Vec<f32> {
    let k = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / SR as f32).exp();
    let (low, high) = (k(200.0), k(3500.0));
    let (mut a, mut b) = (0f32, 0f32);
    s.chunks((SR as f64 / TURNS) as usize)
        .map(|c| {
            let mut sum = 0f32;
            for v in c {
                let x = (v[0] as f32 + v[1] as f32) / 65536.0;
                a += (x - a) * low;
                b += (x - a - b) * high;
                sum += b * b;
            }
            10.0 * (sum / c.len() as f32 + 1e-9).log10()
        })
        .collect()
}

/// the value that this share of them does not reach
fn at_share(v: &[f32], share: f32) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(f32::total_cmp);
    v.get((v.len().saturating_sub(1) as f32 * share) as usize).copied().unwrap_or(0.0)
}

impl Voices {
    /// Listen to all cameras of a multicam clip, waits until their sounds are decoded.
    pub fn hear(bank: &Bank, p: &Project, m: &Media) -> Option<Voices> {
        let q = p.inside(m)?;
        let n = (m.dur * TURNS).ceil() as usize;
        let cams = p.cameras(m);
        let one = |a: &Angle| {
            let (mut level, mut films) = (vec![None; n], vec![false; n]);
            let t = q.tracks.iter().find(|t| t.id == a.track);
            for c in t.into_iter().flat_map(|t| &t.clips).filter(|c| !c.off) {
                let pcm = q.media_of(c).filter(|m| m.audio).and_then(|m| bank.sound(&q, m, c, true));
                let heard = pcm.map_or(vec![], |s| loud(s.samples()));
                let frame = |i: usize| i as f64 / TURNS * q.fps.f64() - c.start as f64;
                for i in (0..n).filter(|i| (0.0..c.len as f64).contains(&frame(*i))) {
                    films[i] = true;
                    level[i] = heard.get((c.moment(frame(i), q.fps) * TURNS) as usize).copied();
                }
            }
            (level, films)
        };
        let (level, films) = cams.iter().map(one).unzip();
        Some(Voices::new(level, films))
    }

    /// `level` in dB as it was measured
    pub fn new(mut level: Vec<Vec<Option<f32>>>, films: Vec<Vec<bool>>) -> Voices {
        let n = level.first().map_or(0, |l| l.len());
        let mut speech = vec![false; n];
        for l in &mut level {
            let all: Vec<f32> = l.iter().flatten().copied().collect();
            let (quiet, voice) = (at_share(&all, 0.1), at_share(&all, 0.9));
            if voice - quiet < 6.0 {
                l.fill(None);
            }
            for (s, v) in speech.iter_mut().zip(l.iter_mut()).filter_map(|(s, v)| Some((s, v.as_mut()?))) {
                *s |= *v > (quiet + voice) / 2.0;
                *v -= voice;
            }
            let was = l.clone();
            for (i, v) in l.iter_mut().enumerate().filter(|(_, v)| v.is_some()) {
                let near: Vec<f32> = was[i.saturating_sub(4)..(i + 5).min(n)].iter().flatten().copied().collect();
                *v = Some(10.0 * (near.iter().map(|v| 10f32.powf(v / 10.0)).sum::<f32>() / near.len() as f32).log10());
            }
        }
        Voices { level, films, speech }
    }

    /// How much louder camera `c` hears it than the loudest of the others in `among`.
    fn lead(&self, c: usize, i: usize, among: &[usize]) -> Option<f32> {
        let own = self.level[c][i]?;
        let rest = among.iter().filter(|o| **o != c).filter_map(|o| self.level[*o][i]).reduce(f32::max)?;
        Some(own - rest)
    }

    /// A first guess at what each camera is for. One that hears all of them alike shows all of them, one that hears nothing is of
    /// no use here. None when no two of them hear different people.
    pub fn parts(&self) -> Option<Vec<Shows>> {
        let all: Vec<usize> = (0..self.level.len()).filter(|c| self.level[*c].iter().any(|v| v.is_some())).collect();
        let swing = |c: usize| {
            let v: Vec<f32> = (0..self.speech.len()).filter(|i| self.speech[*i]).filter_map(|i| self.lead(c, i, &all)).collect();
            if v.len() < 20 { 0.0 } else { at_share(&v, 0.9) - at_share(&v, 0.1) }
        };
        let swings: Vec<f32> = (0..self.level.len()).map(|c| if all.contains(&c) { swing(c) } else { 0.0 }).collect();
        let most = swings.iter().copied().fold(0.0, f32::max);
        if most < 3.0 {
            return None;
        }
        let mut wide = false;
        let mut part = |c: usize| match all.contains(&c) {
            true if swings[c] > most * 0.4 => Shows::Person,
            _ if !std::mem::replace(&mut wide, true) => Shows::Everyone,
            _ => Shows::Nobody,
        };
        let parts: Vec<Shows> = (0..self.level.len()).map(&mut part).collect();
        (parts.iter().filter(|p| **p == Shows::Person).count() > 1).then_some(parts)
    }

    /// Move each cut to the closest pause, so that nobody loses the end of a word. Shots stay as long as `shortest`.
    fn into_pauses(&self, shots: &mut [(f64, usize)], shortest: f64) {
        let end = self.speech.len() as f64 / TURNS;
        for n in 1..shots.len() {
            let at = (shots[n].0 * TURNS).round() as usize;
            let (low, high) = (shots[n - 1].0 + shortest, shots.get(n + 1).map_or(end, |s| s.0) - shortest);
            let films = |i: usize| self.films[shots[n].1][i] && self.films[shots[n - 1].1][i];
            let good = |i: &usize| !self.speech[*i] && films(*i) && (low..=high).contains(&(*i as f64 / TURNS));
            let near = (at.saturating_sub(8)..(at + 9).min(self.speech.len())).filter(good).min_by_key(|i| i.abs_diff(at));
            shots[n].0 = near.map_or(shots[n].0, |i| i as f64 / TURNS);
        }
    }

    /// Which camera to show from which second on. No shot is shorter than `shortest`, except where a camera stops.
    pub fn choose(&self, parts: &[Shows], shortest: f64) -> Vec<(f64, usize)> {
        let (n, cams) = (self.speech.len(), parts.len());
        let least = ((shortest * TURNS).round() as usize).max(1);
        let speakers: Vec<usize> = (0..cams).filter(|c| parts[*c] == Shows::Person).collect();
        let good = |c: usize, i: usize| {
            if !self.films[c][i] {
                return -1000.0;
            }
            let leads = || speakers.iter().filter_map(|s| self.lead(*s, i, &speakers));
            let clear = leads().fold(0.0, f32::max);
            match parts[c] {
                Shows::Nobody => -100.0,
                _ if !self.speech[i] => 0.0,
                Shows::Person => self.lead(c, i, &speakers).unwrap_or(-3.0).clamp(-6.0, 6.0),
                Shows::Everyone => {
                    if clear < 2.0 {
                        1.5
                    } else {
                        -3.0
                    }
                }
            }
        };
        const CUT: f32 = 8.0;
        // The best way to end in each camera at each moment. A new shot begins with its whole shortest length at once.
        let mut sums = vec![vec![0f32; n + 1]; cams];
        for (c, s) in sums.iter_mut().enumerate() {
            (0..n).for_each(|i| s[i + 1] = s[i] + good(c, i));
        }
        let mut best = vec![vec![f32::MIN; cams]; n + 1];
        let mut from = vec![vec![(0, 0); cams]; n + 1];
        for i in 1..=n {
            for c in 0..cams {
                if best[i - 1][c] > f32::MIN {
                    (best[i][c], from[i][c]) = (best[i - 1][c] + sums[c][i] - sums[c][i - 1], (i - 1, c));
                }
                let Some(start) = i.checked_sub(least).or(Some(0).filter(|_| i == n)) else { continue };
                let own = sums[c][i] - sums[c][start];
                let before = (0..cams).filter(|o| *o != c && best[start][*o] > f32::MIN).map(|o| (best[start][o] - CUT, o));
                let before = if start == 0 { Some((0.0, c)) } else { before.max_by(|a, b| a.0.total_cmp(&b.0)) };
                if let Some((v, o)) = before.filter(|b| b.0 + own > best[i][c]) {
                    (best[i][c], from[i][c]) = (v + own, (start, o));
                }
            }
        }
        let Some(mut c) = (0..cams).max_by(|a, b| best[n][*a].total_cmp(&best[n][*b])).filter(|_| n > 0) else { return vec![] };
        let mut out = vec![];
        let mut i = n;
        while i > 0 {
            let (start, before) = from[i][c];
            if start == 0 || before != c {
                out.push((start as f64 / TURNS, c));
            }
            (i, c) = (start, before);
        }
        out.reverse();
        out.dedup_by_key(|o| o.1);
        self.into_pauses(&mut out, shortest);
        out
    }
}
