//! The small matching model (ml/match): which control your words mean. "The thing to pay" is
//! Checkout, "the gear" is Settings. Your words and each control in view become a point, and the
//! nearest wins; "none of these" is a point too. It only picks: board.rs presses, and what can't be
//! taken back is asked first.
//! Its files are in %LOCALAPPDATA%\Deskbud\agent\match: match.onnx, vocab.txt and match.json
//! (Deskbud doesn't download them yet). Without them only the names themselves are looked at.
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::Deserialize;

use super::orders::{pieces, words, Ort};

#[derive(Deserialize)]
struct Told {
    /// how near "none of these" is, and how sharply to choose
    none: f32,
    scale: f32,
    size: usize,
}
pub struct Match {
    ort: Ort,
    vocab: HashMap<String, i64>,
    t: Told,
    /// controls it has read before
    seen: Mutex<HashMap<String, Vec<f32>>>,
}
const MOST_PIECES: usize = 46;
const AT_ONCE: usize = 32;

impl Match {
    pub fn open(dir: &Path, lib: &Path) -> Result<Match, String> {
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let vocab = read("vocab.txt")?.lines().enumerate().map(|(i, w)| (w.to_string(), i as i64)).collect();
        let t = serde_json::from_str(&read("match.json")?).map_err(|e| format!("match.json: {e}"))?;
        Ok(Match { ort: Ort::open(lib, &dir.join("match.onnx"), 4)?, vocab, t, seen: Mutex::new(HashMap::new()) })
    }
    /// "button ; Send ; in Compose": the parts, with the model's own mark between them.
    fn ids(&self, t: &str) -> Vec<i64> {
        let id = |n: &str| self.vocab.get(n).copied().unwrap_or(100);
        let mut v = vec![id("[CLS]")];
        for (i, part) in t.split(" | ").enumerate() {
            if i > 0 {
                v.push(id(";"));
            }
            for w in words(part) {
                pieces(&self.vocab, &w, &mut v);
            }
        }
        v.truncate(MOST_PIECES + 1);
        v.push(id("[SEP]"));
        v
    }
    fn points(&self, l: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let mut out = Vec::new();
        // like lengths together: less to read
        let mut all: Vec<(usize, Vec<i64>)> = l.iter().map(|t| self.ids(t)).enumerate().collect();
        all.sort_by_key(|x| x.1.len());
        for some in all.chunks(AT_ONCE) {
            let long = some.iter().map(|x| x.1.len()).max().unwrap_or(0);
            let (mut ids, mut mask) = (Vec::new(), Vec::new());
            for (_, v) in some {
                ids.extend(v.iter().copied().chain(std::iter::repeat_n(0, long - v.len())));
                mask.extend((0..long).map(|i| i64::from(i < v.len())));
            }
            let shape = [some.len() as i64, long as i64];
            let r = self.ort.run(&mut [(c"ids", &mut ids, shape), (c"mask", &mut mask, shape)], &[(c"vec", some.len() * self.t.size)])?;
            out.extend(some.iter().zip(r[0].chunks(self.t.size)).map(|(x, v)| (x.0, v.to_vec())));
        }
        out.sort_by_key(|x| x.0);
        Ok(out.into_iter().map(|x| x.1).collect())
    }
    /// How likely each one is meant, and after the last: that none is.
    pub fn odds(&self, said: &str, lines: &[String]) -> Result<Vec<f32>, String> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() > 5000 {
            seen.clear();
        }
        let mut new: Vec<String> = lines.iter().filter(|l| !seen.contains_key(*l)).cloned().collect();
        new.sort();
        new.dedup();
        let p = self.points(&new)?;
        seen.extend(new.into_iter().zip(p));
        let q = self.points(&[said.to_string()])?.remove(0);
        let near: Vec<f32> = lines.iter().map(|l| seen[l].iter().zip(&q).map(|(a, b)| a * b).sum::<f32>()).chain([self.t.none]).map(|x| x * self.t.scale).collect();
        Ok(super::orders::softmax(&near))
    }
}

/// None: its files aren't there (or don't work).
fn model() -> Option<&'static Match> {
    static M: std::sync::OnceLock<Option<Match>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let d = super::engine::base_dir().join("agent").join("match");
        if cfg!(test) || !["match.onnx", "vocab.txt", "match.json"].iter().all(|f| d.join(f).exists()) {
            return None;
        }
        Match::open(&d, &super::ears::dir().join("bin").join("onnxruntime.dll")).map_err(|e| super::agent::log(&format!("match: {e}"))).ok()
    })
    .as_ref()
}
/// The one these words mean, and how sure. None: none of them, or there's no model here.
/// Two with the same line (a tab and its twin) share what they get.
pub fn pick(said: &str, lines: &[String]) -> Option<(usize, f32)> {
    let mut one: Vec<String> = lines.to_vec();
    one.sort();
    one.dedup();
    let o = model()?.odds(said, &one).ok()?;
    let (k, p) = o.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    (k < one.len()).then(|| (lines.iter().position(|l| *l == one[k]).unwrap(), p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same as ml/match gives? MATCH_DIR=… ORT_DLL=… MATCH_IN=words⇥control⇥control… MATCH_OUT=…
    /// cargo test --release --lib match_as_python -- --ignored --nocapture
    #[test]
    #[ignore]
    fn match_as_python() {
        let v = |n: &str| std::path::PathBuf::from(std::env::var(n).unwrap());
        let m = Match::open(&v("MATCH_DIR"), &v("ORT_DLL")).unwrap();
        let t = std::time::Instant::now();
        let (mut out, mut n) = (String::new(), 0);
        for l in std::fs::read_to_string(v("MATCH_IN")).unwrap().lines() {
            let c: Vec<String> = l.split('\t').map(String::from).collect();
            let o = m.odds(&c[0], &c[1..]).unwrap();
            out += &o.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(" ");
            out.push('\n');
            n += 1;
        }
        println!("{n} asked, {:.1} ms each", t.elapsed().as_secs_f32() * 1000.0 / n as f32);
        std::fs::write(v("MATCH_OUT"), out).unwrap();
    }
}
