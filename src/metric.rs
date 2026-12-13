//! The day-by-day metrics: how each is read from the data, drawn and judged.

use rune::Color;

use crate::chart::{Chart, Layer};
use crate::model::{Data, Day, GAP, SLOTS};
use crate::theme;

/// The data plus the per-day values that need more than one day to compute.
pub(crate) struct Book {
    pub data: Data,
    /// Sum of activity training load per day.
    load: Vec<f32>,
    /// Latest VO2 max on or before each day.
    vo2: Vec<Option<f32>>,
}

impl Book {
    pub(crate) fn new(data: Data) -> Self {
        let mut load = vec![0.0; data.days.len()];
        let mut vo2 = vec![None; data.days.len()];
        for a in &data.activities {
            let Some(i) = data.index(a.date) else { continue };
            if let (Some(slot), Some(l)) = (load.get_mut(i), a.load) {
                *slot += l;
            }
            if let (Some(slot), Some(v)) = (vo2.get_mut(i), a.vo2max) {
                *slot = Some(v);
            }
        }
        // Garmin's daily figure, where there is one, over the last activity's.
        for (slot, day) in vo2.iter_mut().zip(&data.days) {
            *slot = day.training.as_ref().and_then(|t| t.vo2max).or(*slot);
        }
        let mut last = None;
        for v in &mut vo2 {
            last = v.or(last);
            *v = last;
        }
        Self { data, load, vo2 }
    }

    pub(crate) fn len(&self) -> usize {
        self.data.days.len()
    }

    fn day(&self, i: usize) -> Option<&Day> {
        self.data.days.get(i)
    }

    /// Sum of load over the `n` days ending on `i`.
    fn load_sum(&self, i: usize, n: usize) -> f32 {
        self.load.iter().take(i + 1).rev().take(n).sum()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Metric {
    Sleep,
    Hrv,
    RestingHr,
    Battery,
    Stress,
    Load,
    Steps,
    Calories,
    Vo2,
}

impl Metric {
    pub(crate) const ALL: [Self; 9] =
        [Self::Sleep, Self::Hrv, Self::RestingHr, Self::Battery, Self::Stress, Self::Load, Self::Steps, Self::Calories, Self::Vo2];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::Hrv => "HRV",
            Self::RestingHr => "Resting HR",
            Self::Battery => "Body Battery at wake",
            Self::Stress => "Stress",
            Self::Load => "Load, 7 days",
            Self::Steps => "Steps",
            Self::Calories => "Calories",
            Self::Vo2 => "VO₂ max",
        }
    }

    /// 1 when a rise is good news, -1 when a fall is, 0 when neither.
    const fn good_way(self) -> f32 {
        match self {
            Self::Sleep | Self::Hrv | Self::Battery | Self::Steps | Self::Vo2 => 1.0,
            Self::RestingHr | Self::Stress => -1.0,
            Self::Load | Self::Calories => 0.0,
        }
    }

    pub(crate) fn value(self, b: &Book, i: usize) -> Option<f32> {
        let day = b.day(i)?;
        match self {
            Self::Sleep => day.sleep.as_ref().map(|s| f32::from(s.deep + s.light + s.rem)),
            Self::Hrv => day.hrv.as_ref().map(|h| f32::from(h.night)),
            Self::RestingHr => day.resting_hr.map(f32::from),
            Self::Battery => wake_battery(day),
            Self::Stress => mean(day.stress.iter().filter(|&&v| v != GAP).map(|&v| f32::from(v))),
            Self::Load => Some(b.load_sum(i, 7)),
            #[expect(clippy::cast_precision_loss, reason = "step counts are far below 2^24")]
            Self::Steps => day.steps.map(|s| s as f32),
            Self::Calories => day.totals.as_ref()?.total_kcal.map(f32::from),
            Self::Vo2 => b.vo2.get(i).copied().flatten(),
        }
    }

    pub(crate) fn format(self, v: f32) -> String {
        match self {
            Self::Sleep => theme::hm(v),
            Self::Hrv => format!("{v:.0} ms"),
            Self::RestingHr => format!("{v:.0} bpm"),
            Self::Battery | Self::Stress | Self::Load => format!("{v:.0}"),
            Self::Steps => theme::thousands(v),
            Self::Calories => format!("{} kcal", theme::thousands(v)),
            Self::Vo2 => format!("{v:.1}"),
        }
    }

    /// The change from the mean of the 28 days before, its text and colour.
    pub(crate) fn delta(self, b: &Book, i: usize) -> Option<(String, Color)> {
        let now = self.value(b, i)?;
        let base = mean((i.saturating_sub(28)..i).filter_map(|j| self.value(b, j)))?;
        let d = now - base;
        // Below half the smallest step shown, or 1% of the baseline, there is no change to show.
        let shown: f32 = match self {
            Self::Vo2 => 0.05,
            Self::Hrv | Self::RestingHr | Self::Battery | Self::Stress | Self::Load | Self::Steps | Self::Calories | Self::Sleep => 0.5,
        };
        if d.abs() <= shown.max(base.abs() * 0.01) {
            return Some(("level with 4 wk".into(), theme::text_3()));
        }
        let text = match self {
            Self::Sleep => format!("{}{} vs 4 wk", if d < 0.0 { "−" } else { "+" }, theme::hm(d.abs())),
            Self::Vo2 => format!("{d:+.1} vs 4 wk"),
            Self::Steps | Self::Calories => format!("{}{} vs 4 wk", if d < 0.0 { "−" } else { "+" }, theme::thousands(d.abs())),
            Self::Hrv | Self::RestingHr | Self::Battery | Self::Stress | Self::Load => format!("{d:+.0} vs 4 wk").replace('-', "−"),
        };
        let news = d * self.good_way();
        let tone = if news == 0.0 || d.abs() < base.abs() * 0.03 {
            theme::text_3()
        } else if news > 0.0 {
            theme::good()
        } else {
            theme::bad()
        };
        Some((text, tone))
    }

    /// The trend chart over days `from..=to`.
    pub(crate) fn chart(self, b: &Book, from: usize, to: usize) -> Chart {
        let days = from..=to;
        let n = days.clone().count();
        let each = |f: &dyn Fn(usize) -> Option<f32>| days.clone().map(f).collect::<Vec<_>>();
        let value = each(&|i| self.value(b, i));
        let week = each(&|i| mean((i.saturating_sub(6)..=i).filter_map(|j| self.value(b, j))));
        let bars = |c: Color| Layer::Bars(value.iter().map(|v| v.map(|v| [0.0, v])).collect(), c);
        let c = theme::metric(self);
        let (layers, zero) = match self {
            Self::Sleep => {
                let nights: Vec<_> =
                    days.clone().map(|i| b.day(i)?.sleep.as_ref().map(|s| [s.deep, s.light, s.rem].map(f32::from))).collect();
                let stack = |f: fn([f32; 3]) -> [f32; 2]| nights.iter().map(|n| n.map(f)).collect();
                let layers = vec![
                    Layer::Bars(stack(|[d, _, _]| [0.0, d]), theme::deep()),
                    Layer::Bars(stack(|[d, l, _]| [d, d + l]), theme::light()),
                    Layer::Bars(stack(|[d, l, r]| [d + l, d + l + r]), theme::rem()),
                ];
                (layers, true)
            }
            Self::Hrv => {
                let band = days.clone().map(|i| b.day(i)?.hrv.as_ref()?.baseline.map(|(lo, hi)| [f32::from(lo), f32::from(hi)])).collect();
                (vec![Layer::Band(band, c.alpha(0.14)), Layer::Dots(value, c.alpha(0.45)), Layer::Line(week, c)], false)
            }
            Self::RestingHr => (vec![Layer::Dots(value, c.alpha(0.45)), Layer::Line(week, c)], false),
            Self::Battery => {
                let range = days
                    .clone()
                    .map(|i| {
                        let v = b.day(i)?.battery.iter().filter(|&&v| v != GAP).map(|&v| f32::from(v));
                        let (lo, hi) = v.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
                        hi.is_finite().then_some([lo, hi])
                    })
                    .collect();
                (vec![Layer::Bars(range, c.alpha(0.22)), Layer::Dots(value, c)], true)
            }
            Self::Stress | Self::Steps => (vec![bars(c.alpha(0.3)), Layer::Line(week, c)], true),
            Self::Load => {
                let chronic = each(&|i| Some(b.load_sum(i, 28) / 4.0));
                let band = chronic.iter().map(|v| v.map(|v| [v * 0.8, v * 1.3])).collect();
                (vec![Layer::Band(band, c.alpha(0.14)), Layer::Line(value, c)], true)
            }
            Self::Calories => {
                let parts: Vec<_> = days
                    .clone()
                    .map(|i| b.day(i)?.totals.as_ref().and_then(|t| Some((f32::from(t.resting_kcal?), f32::from(t.active_kcal?)))))
                    .collect();
                let layers = vec![
                    Layer::Bars(parts.iter().map(|p| p.map(|(rest, _)| [0.0, rest])).collect(), c.alpha(0.3)),
                    Layer::Bars(parts.iter().map(|p| p.map(|(rest, active)| [rest, rest + active])).collect(), c),
                ];
                (layers, true)
            }
            Self::Vo2 => (vec![Layer::Line(value, c)], false),
        };
        Chart::fit(n, layers, zero)
    }
}

/// The last Body Battery reading at or before waking, or the first of the day without sleep data.
pub(crate) fn wake_battery(day: &Day) -> Option<f32> {
    let end = day.sleep.as_ref().map_or(0, |s| usize::try_from(s.end / 5).unwrap_or(0)).min(SLOTS - 1);
    let before = day.battery.iter().take(end + 1).rev().find(|&&v| v != GAP);
    before.or_else(|| day.battery.iter().find(|&&v| v != GAP)).map(|&v| f32::from(v))
}

pub(crate) fn mean(v: impl Iterator<Item = f32>) -> Option<f32> {
    let (sum, n) = v.fold((0.0, 0u16), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / f32::from(n))
}
