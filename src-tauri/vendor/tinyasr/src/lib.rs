//! Speech recognition with no dependencies: 16 kHz audio in, words out. (Deskbud's cut of tinyasr:
//! the full-context pass over one short clip. Changed from the original: this file, see README.md.)
#![deny(unsafe_code)]
#![allow(dead_code)] // the parts for live audio, phones and other languages aren't called

#[macro_use]
extern crate alloc;

mod compat;
mod context;
mod fbank;
mod kernels;
mod model;
mod par;
mod pool;
mod text;
mod zapformer;

/// A loaded model that reads one language.
pub struct Reader {
    model: model::Model,
    lang: usize,
    hot: Option<context::ContextGraph>,
}

impl Reader {
    /// `file`: the recognizer (.tzf, uncompressed). `lang`: one the file has ("en"). `hot`: phrases to
    /// lean towards, by `score` (0: not at all).
    pub fn new(file: &[u8], lang: &str, hot: &[&str], score: f32) -> Result<Reader, &'static str> {
        let model = model::Model::from_bytes(file)?;
        let lang = model.langs.iter().position(|l| l.code == lang).ok_or("the model doesn't have this language")?;
        let hot = (score > 0.0 && !hot.is_empty()).then(|| model.build_context_phrases(lang, hot, score)).flatten();
        Ok(Reader { model, lang, hot })
    }

    /// The words in one clip (16 kHz, mono), on the calling thread.
    pub fn text(&self, audio: &[f32]) -> String {
        let heard = self.model.full(audio, self.lang, 4, true, self.hot.as_ref());
        pool::clear(); // this pass's temporary buffers
        self.written(&heard)
    }

    /// The same, and how likely it is that the speaker has finished (0 to 1, from how it was said and
    /// what; 0 when the model can't tell). For a clip that ends in a quarter of a second of quiet or more.
    pub fn text_and_end(&self, audio: &[f32]) -> (String, f32) {
        let Some((enc, frames)) = self.model.encode_audio(audio, self.lang) else { return (String::new(), 0.0) };
        let done = self.model.head_on(&enc, frames, self.lang).1.unwrap_or(0.0);
        let heard = self.model.search(&enc, frames, self.lang, 4, true, self.hot.as_ref());
        pool::clear();
        (self.written(&heard), done)
    }

    fn written(&self, heard: &[model::Token]) -> String {
        let mut out = String::new();
        for w in text::words(&self.model.pieces, heard, 0.0) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&w.w);
        }
        out
    }
}
