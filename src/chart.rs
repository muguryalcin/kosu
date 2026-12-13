//! One chart: layers over `n` evenly spaced x slots, drawn into a `Shape` at paint time.

use rune::{Color, El, Shape, canvas_with};

pub(crate) enum Layer {
    /// A bar from `[lo, hi]` at each slot; equal neighbours merge into one rectangle.
    Bars(Vec<Option<[f32; 2]>>, Color),
    /// A filled area between `[lo, hi]`.
    Band(Vec<Option<[f32; 2]>>, Color),
    Line(Vec<Option<f32>>, Color),
    Dots(Vec<Option<f32>>, Color),
}

pub(crate) struct Chart {
    pub n: usize,
    pub y: [f32; 2],
    pub layers: Vec<Layer>,
    /// Full-height shaded slot ranges, drawn first.
    pub spans: Vec<([usize; 2], Color)>,
    /// Full-height rules at a slot, drawn last.
    pub marks: Vec<(usize, Color)>,
}

impl Chart {
    /// Fits the y domain to the layers, from zero when `zero` is set, padded so lines clear the edges.
    pub(crate) fn fit(n: usize, layers: Vec<Layer>, zero: bool) -> Self {
        let mut lo = if zero { 0.0 } else { f32::INFINITY };
        let mut hi = f32::NEG_INFINITY;
        let mut see = |v: f32| {
            lo = lo.min(v);
            hi = hi.max(v);
        };
        for layer in &layers {
            match layer {
                Layer::Bars(v, _) | Layer::Band(v, _) => v.iter().flatten().flatten().copied().for_each(&mut see),
                Layer::Line(v, _) | Layer::Dots(v, _) => v.iter().flatten().copied().for_each(&mut see),
            }
        }
        let pad = if hi > lo { (hi - lo) * 0.12 } else { 1.0 };
        let y = if hi.is_finite() { [if zero { lo } else { lo - pad }, hi + pad] } else { [0.0, 1.0] };
        Self { n, y, layers, spans: Vec::new(), marks: Vec::new() }
    }

    pub(crate) fn el(self) -> El {
        canvas_with(move |[w, h], _| self.draw(w, h))
    }

    fn draw(&self, w: f32, h: f32) -> Shape {
        let slot = w / f32_of(self.n.max(1));
        let x = |i: usize| (f32_of(i) + 0.5) * slot;
        let y = |v: f32| h - (v - self.y[0]) / (self.y[1] - self.y[0]) * h;
        let mut s = Shape::new();
        for &([a, b], c) in &self.spans {
            s = s.rect([f32_of(a) * slot, 0.0, f32_of(b - a) * slot, h], c);
        }
        for layer in &self.layers {
            s = match layer {
                Layer::Bars(v, c) => bars(s, v, slot, &y, *c),
                Layer::Band(v, c) => runs(v).fold(s, |s, run| {
                    let top = run.clone().map(|(i, [_, hi])| [x(i), y(hi)]);
                    let bottom = run.rev().map(|(i, [lo, _])| [x(i), y(lo)]);
                    s.fill(top.chain(bottom).collect::<Vec<_>>(), *c)
                }),
                Layer::Line(v, c) => runs(v).fold(s, |s, run| match run.len() {
                    1 => run.fold(s, |s, (i, v)| s.rounded_rect([x(i) - 1.5, y(v) - 1.5, 3.0, 3.0], 1.5, *c)),
                    _ => s.stroke(run.map(|(i, v)| [x(i), y(v)]).collect::<Vec<_>>(), 1.5, *c),
                }),
                Layer::Dots(v, c) => {
                    let r = (slot * 0.3).clamp(1.0, 2.5);
                    let dot = |s: Shape, (i, v): (usize, f32)| s.rounded_rect([x(i) - r, y(v) - r, 2.0 * r, 2.0 * r], r, *c);
                    v.iter().enumerate().filter_map(|(i, v)| Some((i, (*v)?))).fold(s, dot)
                }
            };
        }
        for &(i, c) in &self.marks {
            s = s.rect([x(i) - 0.5, 0.0, 1.0, h], c);
        }
        s
    }
}

fn bars(mut s: Shape, v: &[Option<[f32; 2]>], slot: f32, y: &impl Fn(f32) -> f32, c: Color) -> Shape {
    let gap = if slot >= 4.0 { slot * 0.25 } else { 0.0 };
    let mut i = 0;
    while let Some(&cur) = v.get(i) {
        let len = v.iter().skip(i).take_while(|&&o| o == cur).count();
        if let Some([lo, hi]) = cur {
            let top = y(hi);
            let height = (y(lo) - top).max(1.0);
            s = s.rect([f32_of(i) * slot + gap / 2.0, top, f32_of(len) * slot - gap, height], c);
        }
        i += len;
    }
    s
}

/// Runs of consecutive present values, with their slot index.
fn runs<T: Copy>(v: &[Option<T>]) -> impl Iterator<Item = impl DoubleEndedIterator<Item = (usize, T)> + ExactSizeIterator + Clone> {
    let mut i = 0;
    std::iter::from_fn(move || {
        i += v.iter().skip(i).take_while(|o| o.is_none()).count();
        let start = i;
        let len = v.iter().skip(i).take_while(|o| o.is_some()).count();
        i += len;
        (len > 0).then(|| v.iter().enumerate().skip(start).take(len).filter_map(|(j, o)| Some((j, (*o)?))).collect::<Vec<_>>().into_iter())
    })
}

/// Slot counts are far below 2^24, so the conversion is exact.
#[expect(clippy::cast_precision_loss, reason = "slot counts are small")]
pub(crate) fn f32_of(i: usize) -> f32 {
    i as f32
}

/// A horizontal bar on a track: each segment covers `[from, to]` on a scale of `0..max`.
pub(crate) fn strip(segments: Vec<([f32; 2], Color)>, max: f32, h: f32) -> El {
    canvas_with(move |[w, _], _| {
        let x = |v: f32| (v / max.max(1e-6)).clamp(0.0, 1.0) * w;
        let track = Shape::new().rounded_rect([0.0, 0.0, w, h], h / 2.0, Color::WHITE.alpha(0.06));
        segments.iter().fold(track, |s, &([a, b], c)| s.rect([x(a), 0.0, (x(b) - x(a)).max(1.5), h], c))
    })
    .h(h)
}

/// Parts laid end to end, as segments for [`strip`], and their total.
pub(crate) fn stacked(parts: impl IntoIterator<Item = (f32, Color)>) -> (Vec<([f32; 2], Color)>, f32) {
    let mut at = 0.0;
    let segments = parts
        .into_iter()
        .map(|(len, c)| {
            let from = at;
            at += len;
            ([from, at], c)
        })
        .collect();
    (segments, at)
}
