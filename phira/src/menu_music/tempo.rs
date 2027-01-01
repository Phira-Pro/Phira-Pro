//! Read just the timing information in the music loading task. Do not build a
//! gameplay chart, decode any textures or run the plug-in on every audio frame.
use prpr::core::{BpmList, Triple};
use serde::Deserialize;

#[derive(Deserialize)]
struct Section {
    #[serde(rename = "startTime")]
    start: Triple,
    bpm: f64,
}

#[derive(Deserialize, Default)]
struct Meta {
    #[serde(default)]
    offset: f64,
}

#[derive(Deserialize)]
struct Line {
    bpm: Option<f64>,
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "META", default)]
    meta: Meta,
    #[serde(rename = "BPMList")]
    sections: Option<Vec<Section>>,
    #[serde(rename = "judgeLineList", default)]
    lines: Vec<Line>,
    #[serde(default)]
    offset: f64,
}

pub(super) struct Tempo {
    map: BpmList,
    offset: f64,
}

impl Tempo {
    pub fn read(bytes: &[u8], extra: f32) -> Option<Self> {
        let source = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
        let (offset, sections) = if source.starts_with('{') {
            let h: Header = serde_json::from_str(source).ok()?;
            if let Some(sections) = h.sections {
                (h.meta.offset / 1000., sections.into_iter().map(|s| (s.start.beats(), s.bpm)).collect())
            } else {
                // Phigros has a separate tick resolution for each line.
                (h.offset, vec![(0., h.lines.into_iter().find_map(|l| l.bpm.filter(|b| *b > 0.))?)])
            }
        } else {
            let mut lines = source.lines().map(str::trim).filter(|s| !s.is_empty());
            let offset = lines.next()?.parse::<f64>().ok()? / 1000. - 0.15;
            let mut sections = Vec::new();
            for line in lines {
                let mut words = line.split_whitespace();
                if words.next()? != "bp" {
                    break;
                }
                sections.push((words.next()?.parse().ok()?, words.next()?.parse().ok()?));
            }
            (offset, sections)
        };
        let offset = offset + extra as f64;
        if !offset.is_finite()
            || sections.is_empty()
            || sections.windows(2).any(|p| p[0].0 > p[1].0)
            || sections.iter().any(|(beat, bpm)| !beat.is_finite() || !bpm.is_finite() || *bpm <= 0.)
        {
            return None;
        }
        Some(Self {
            map: BpmList::new(sections),
            offset,
        })
    }

    // Custom music and missing chart files: approximate a steady pulse using
    // positive energy changes in a bounded window, rejecting weak periodicity.
    pub fn estimate(clip: &sasa::AudioClip, start: f64) -> Option<Self> {
        let rate = clip.sample_rate() as usize;
        let block = (rate / 200).max(1);
        let frames = clip.frames();
        let first = ((start * rate as f64) as usize).min(frames.len().saturating_sub(12 * rate));
        let mut previous = 0.;
        let onsets: Vec<f32> = frames[first..]
            .chunks_exact(block)
            .take(4800)
            .map(|chunk| {
                let level = (chunk.iter().map(|f| f.0 * f.0 + f.1 * f.1).sum::<f32>() / block as f32).sqrt();
                let rise = (level - previous).max(0.);
                previous = level;
                rise
            })
            .collect();
        Self::detect(&onsets, block as f64 / rate as f64, first as f64 / rate as f64)
    }

    fn detect(onsets: &[f32], step: f64, start: f64) -> Option<Self> {
        if onsets.len() < 1000 {
            return None;
        }
        let mean = onsets.iter().sum::<f32>() / onsets.len() as f32;
        let hits = onsets.iter().map(|v| (v - 2. * mean).max(0.)).collect::<Vec<_>>();
        let power = hits.iter().map(|v| v * v).sum::<f32>();
        if !power.is_finite() || power < 0.0001 {
            return None;
        }
        let score = |lag: usize| hits[lag..].iter().zip(&hits).map(|(a, b)| a * b).sum::<f32>();
        let period = (60..=170).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
        if score(period) < power * 0.22 {
            return None;
        }
        let mut phases = vec![0.; period];
        for (i, hit) in hits.iter().enumerate() {
            phases[i % period] += hit;
        }
        let phase = (0..period).max_by(|a, b| phases[*a].total_cmp(&phases[*b]))?;
        Some(Self {
            map: BpmList::new(vec![(0., 60. / (period as f64 * step))]),
            offset: start + phase as f64 * step,
        })
    }

    pub fn phase(&mut self, position: f64) -> Option<f32> {
        let phase = self.map.beat(position - self.offset).rem_euclid(1.);
        phase.is_finite().then_some(phase as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_follows_offsets_tempo_changes_and_seeks() {
        let mut t =
            Tempo::read(br#"{"META":{"offset":250},"BPMList":[{"startTime":[0,0,1],"bpm":120},{"startTime":[4,0,1],"bpm":180}]}"#, 0.25).unwrap();
        assert_eq!(t.phase(1.25), Some(0.5));
        assert_eq!(t.phase(2.5), Some(0.));
        assert_eq!(t.phase(2.75), Some(0.75));
        assert_eq!(t.phase(0.25), Some(0.5));
        assert_eq!(Tempo::read(b"150\nbp 0 120\nbp 4 60\nn1 0", 0.).unwrap().phase(2.25), Some(0.25));
        assert_eq!(Tempo::read(br#"{"offset":0.5,"judgeLineList":[{"bpm":120}]}"#, 0.).unwrap().phase(0.75), Some(0.5));
        for bytes in [b"150\nbp 0 0".as_slice(), b"{}", br#"{"BPMList":[{"startTime":[0,1,0],"bpm":120}]}"#] {
            assert!(Tempo::read(bytes, 0.).is_none());
        }
    }

    #[test]
    fn custom_track_estimate_honors_first_hit_and_rejects_silence() {
        let mut hits = vec![0.; 2400];
        assert!(Tempo::detect(&hits, 0.005, 2.).is_none());
        for i in (25..2400).step_by(100) {
            hits[i] = 1.;
        }
        let mut t = Tempo::detect(&hits, 0.005, 2.).unwrap();
        assert_eq!(t.phase(3.125), Some(0.));
        assert_eq!(t.phase(3.375), Some(0.5));
    }
}
