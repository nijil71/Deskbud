//! The quick recogniser that listens for his name: tinyasr (vendor/tinyasr), a 32 MB model that reads
//! two seconds of talk in a tenth of one. Moonshine did this before it, with 130 MB more memory, and
//! missed more calls in a noisy room or beside another talker (measured 2026-12-30).
use std::io::Read;
use std::path::Path;

/// What it leans towards, and how much. More, and "Hey Betty" is him too; none, and he misses calls
/// while somebody else is talking.
const NAME: &[&str] = &["hey buddy", "buddy"];
const LEAN: f32 = 0.7;

pub struct Tiny(tinyasr::Reader);

impl Tiny {
    /// `file`: the model as it's published, gzipped.
    pub fn open(file: &Path) -> Result<Tiny, String> {
        let gz = std::fs::File::open(file).map_err(|e| format!("the quick speech model: {e}"))?;
        let mut model = Vec::new();
        flate2::read::GzDecoder::new(std::io::BufReader::new(gz)).read_to_end(&mut model).map_err(|e| format!("the quick speech model: {e}"))?;
        tinyasr::Reader::new(&model, "en", NAME, LEAN).map(Tiny).map_err(|e| format!("the quick speech model: {e}"))
    }

    /// 16 kHz mono in, the words out.
    pub fn text(&self, samples: &[f32]) -> String {
        self.0.text(&super::ears::padded(samples.to_vec()))
    }

    /// …and whether that was all, 0 to 1, from how it was said. The clip ends in the quiet after it.
    pub fn text_and_end(&self, samples: &[f32]) -> (String, f32) {
        let mut v = super::ears::padded(samples.to_vec());
        v.truncate(v.len() - (v.len() - samples.len()) / 2); // (more quiet than there was would say yes)
        self.0.text_and_end(&v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that isn't the model is an error, never a crash: he says so and doesn't listen.
    #[test]
    fn a_bad_file_is_an_error() {
        use std::io::Write;
        let p = std::env::temp_dir().join(format!("deskbud-tiny-{}.gz", std::process::id()));
        assert!(Tiny::open(&p).is_err());
        std::fs::write(&p, b"not a gzip").unwrap();
        assert!(Tiny::open(&p).is_err());
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&[7; 5000]).unwrap();
        std::fs::write(&p, z.finish().unwrap()).unwrap();
        assert!(Tiny::open(&p).is_err());
        let _ = std::fs::remove_file(&p);
    }
}
