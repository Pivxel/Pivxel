//! Runs the exported PivAi model. The same steps as `generate` in train.py.

use ort::{execution_providers::CUDAExecutionProvider, session::Session, value::Tensor};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const GUIDANCE: f32 = 3.0;
const COLORS: usize = 16;

#[derive(Deserialize)]
struct Words {
    vocab: HashMap<String, i64>,
    same: HashMap<String, String>,
    small: HashSet<String>,
    size: usize,
    max_words: usize,
}

#[derive(Serialize)]
pub struct Drawing {
    pub size: usize,
    pub sprites: Vec<Vec<u8>>,
    pub unknown: Vec<String>,
    /// (what was typed, what it was read as)
    pub fixed: Vec<(String, String)>,
}

pub struct Model {
    session: Session,
    words: Words,
}

impl Words {
    /// The known word a typo most likely meant. Short words are left alone.
    fn spelling(&self, word: &str) -> Option<String> {
        let allowed = match word.len() {
            0..=3 => return None,
            4..=6 => 1,
            _ => 2,
        };
        self.vocab
            .keys()
            .map(|k| (k, k))
            .chain(
                self.same
                    .iter()
                    .filter(|(_, to)| self.vocab.contains_key(*to)),
            )
            .filter(|(spelled, _)| {
                spelled.len() > 2 && spelled.len().abs_diff(word.len()) <= allowed
            })
            .map(|(spelled, meant)| {
                // closest first, then the ones starting with the same letter
                let other_start = spelled.as_bytes().first() != word.as_bytes().first();
                (distance(word, spelled), other_start, spelled, meant)
            })
            .filter(|c| c.0 <= allowed)
            .min()
            .map(|c| c.3.clone())
    }

    /// Turns a prompt into (words PivAi knows, words it does not, typos it fixed).
    fn understand(&self, prompt: &str) -> (Vec<String>, Vec<String>, Vec<(String, String)>) {
        let lower = prompt.to_lowercase();
        let (mut known, mut unknown, mut fixed) = (Vec::new(), Vec::new(), Vec::new());
        // "draw me a frog" means "frog": the 16x16 models know these words and draw worse with them
        let asking = ["draw", "make", "me", "a", "an", "please"];
        let typed = lower
            .split(|c: char| !c.is_ascii_lowercase())
            .filter(|w| !w.is_empty());
        for w in typed.skip_while(|w| asking.contains(w)) {
            let one = w.strip_suffix('s').unwrap_or(w);
            let options = [
                Some(w.to_string()),
                Some(one.to_string()),
                Some(format!("{w}s")),
                self.same.get(w).cloned(),
                self.same.get(one).cloned(),
            ];
            match options
                .into_iter()
                .flatten()
                .find(|o| self.vocab.contains_key(o))
            {
                Some(hit) if !known.contains(&hit) => known.push(hit),
                Some(_) => {}
                None if w.len() > 1 && !self.small.contains(w) => match self.spelling(w) {
                    Some(meant) => {
                        fixed.push((w.to_string(), meant.clone()));
                        if !known.contains(&meant) {
                            known.push(meant);
                        }
                    }
                    None => unknown.push(w.to_string()),
                },
                None => {}
            }
        }
        (known, unknown, fixed)
    }

    /// Start token, the words, then padding.
    fn encode(&self, words: &[String]) -> Vec<i64> {
        let mut ids = vec![2];
        ids.extend(
            words
                .iter()
                .take(self.max_words)
                .map(|w| self.vocab.get(w).copied().unwrap_or(1)),
        );
        ids.resize(self.max_words + 1, 0);
        ids
    }
}

/// Letters to add, remove, change or swap to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let change = usize::from(a[i - 1] != b[j - 1]);
                let mut best = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + change);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    best = best.min(d[i - 2][j - 2] + 1);
                }
                best
            };
        }
    }
    d[a.len()][b.len()]
}

/// Normally distributed random numbers (xorshift + Box-Muller).
fn noise(count: usize) -> Vec<f32> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos());
    let mut seed = (nanos as u64) | 1;
    let mut uniform = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 11) as f64 + 1.0) / ((1u64 << 53) as f64 + 1.0)
    };
    (0..count)
        .map(|_| {
            let (a, b) = (uniform(), uniform());
            ((-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()) as f32
        })
        .collect()
}

/// Median cut: keeps at most `COLORS` colors among the given pixels.
fn limit_colors(pixels: &mut [[u8; 3]]) {
    let mut boxes: Vec<Vec<usize>> = vec![(0..pixels.len()).collect()];
    while boxes.len() < COLORS {
        // the box and channel with the widest spread gets split
        let widest = boxes
            .iter()
            .enumerate()
            .flat_map(|(b, members)| (0..3).map(move |c| (b, c, members)))
            .map(|(b, c, members)| {
                let values = members.iter().map(|&i| pixels[i][c]);
                let spread = values.clone().max().unwrap_or(0) - values.min().unwrap_or(0);
                (spread, b, c)
            })
            .max();
        let Some((spread, b, c)) = widest else { break };
        if spread == 0 {
            break;
        }
        let mut low = boxes.swap_remove(b);
        low.sort_by_key(|&i| pixels[i][c]);
        let high = low.split_off(low.len() / 2);
        boxes.push(low);
        boxes.push(high);
    }
    for members in boxes.iter().filter(|m| !m.is_empty()) {
        let mut sum = [0usize; 3];
        for &i in members {
            for c in 0..3 {
                sum[c] += pixels[i][c] as usize;
            }
        }
        let mean = sum.map(|s| (s / members.len()) as u8);
        for &i in members {
            pixels[i] = mean;
        }
    }
}

/// Planar -1..1 floats to RGBA bytes with hard edges and few colors.
fn clean(planes: &[f32], size: usize) -> Vec<u8> {
    let area = size * size;
    let byte = |v: f32| ((v.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8;
    let solid: Vec<usize> = (0..area)
        .filter(|&p| byte(planes[3 * area + p]) > 127)
        .collect();
    let mut colors: Vec<[u8; 3]> = solid
        .iter()
        .map(|&p| {
            [
                byte(planes[p]),
                byte(planes[area + p]),
                byte(planes[2 * area + p]),
            ]
        })
        .collect();
    limit_colors(&mut colors);
    let mut out = vec![0u8; area * 4];
    for (&p, color) in solid.iter().zip(colors) {
        out[p * 4..p * 4 + 3].copy_from_slice(&color);
        out[p * 4 + 3] = 255;
    }
    out
}

/// Open the model with CUDA. Generation fails clearly if the GPU is unavailable.
fn open(file: &Path) -> ort::Result<Session> {
    Session::builder()?
        .with_execution_providers([CUDAExecutionProvider::default().build().error_on_failure()])
        .map_err(ort::Error::from)?
        .commit_from_file(file)
}

impl Model {
    pub fn load(folder: &Path) -> Result<Self, String> {
        let file = std::fs::read_to_string(folder.join("words.json"))
            .map_err(|e| format!("Run export.py first ({e})"))?;
        let words: Words = serde_json::from_str(&file).map_err(|e| e.to_string())?;
        let session = open(&folder.join("pivai.onnx")).map_err(|e| {
            format!(
                "Could not initialize Turbo 2's CUDA provider. Install the NVIDIA CUDA 12 and cuDNN 9 runtime libraries. Details: {e}"
            )
        })?;
        Ok(Self { session, words })
    }

    pub fn draw(&mut self, prompt: &str, count: usize) -> Result<Drawing, String> {
        let size = self.words.size;
        let one = 4 * size * size;
        // the little model is quick enough to take more steps
        let steps = if size == 16 { 30 } else { 20 };
        let (known, unknown, fixed) = self.words.understand(prompt);

        // first half follows the prompt, second half has no words
        let mut ids = self.words.encode(&known).repeat(count);
        ids.extend(self.words.encode(&[]).repeat(count));
        let width = self.words.max_words + 1;

        let mut x = noise(count * one);
        for step in 0..steps {
            let now = 1.0 - step as f32 / steps as f32;
            let next = 1.0 - (step + 1) as f32 / steps as f32;
            let err = |e: ort::Error| e.to_string();
            let pixels =
                Tensor::from_array(([count * 2, 4, size, size], x.repeat(2))).map_err(err)?;
            let time = Tensor::from_array(([count * 2], vec![now; count * 2])).map_err(err)?;
            let text = Tensor::from_array(([count * 2, width], ids.clone())).map_err(err)?;
            let outputs = self
                .session
                .run(ort::inputs!["x" => pixels, "t" => time, "ids" => text])
                .map_err(err)?;
            let (_, v) = outputs["v"].try_extract_tensor::<f32>().map_err(err)?;
            let (yes, no) = v.split_at(count * one);
            for i in 0..x.len() {
                x[i] += (next - now) * (no[i] + GUIDANCE * (yes[i] - no[i]));
            }
        }

        let sprites = x.chunks(one).map(|planes| clean(planes, size)).collect();
        Ok(Drawing {
            size,
            sprites,
            unknown,
            fixed,
        })
    }
}
