//! The one screen: a day, the trends around it, and that week's activities.

use rune::{Cx, El, ScrollSpec, col, el, row, text};

use crate::chart::{Chart, Layer, f32_of};
use crate::insight::{self, Finding, Tone};
use crate::metric::{Book, Metric, mean};
use crate::model::{Date, Day, GAP, SLOTS, StageKind};
use crate::theme::{self, BODY, LABEL, SMALL, TITLE, VALUE};

pub(crate) enum State {
    Loading,
    Failed(String),
    Ready(Box<Dash>),
}

pub(crate) struct Dash {
    pub book: Book,
    /// Index of the selected day.
    pub day: usize,
    pub range: Range,
    pub hover: Hover,
    /// The activity whose detail is open.
    pub open: Option<u64>,
    /// Whether the main column lists every number Garmin sent for the day, in place of the charts.
    pub all_data: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Range {
    Quarter,
    Year,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hover {
    Nothing,
    /// A day in the trends, by index.
    Day(usize),
    /// A five-minute slot in the day panel's window.
    Slot(usize),
}

impl Dash {
    /// `None` when there is not a single day of data.
    pub(crate) fn new(book: Book) -> Option<Self> {
        let day = book.len().checked_sub(1)?;
        Some(Self { book, day, range: Range::Quarter, hover: Hover::Nothing, open: None, all_data: false })
    }

    pub(crate) fn date(&self, i: usize) -> Date {
        self.book.data.date(i).unwrap_or(Date(0))
    }

    /// The trend window, as day indices: up to the last day, or centred on the selected day once
    /// it falls out of that.
    fn span(&self) -> (usize, usize) {
        let last = self.book.len().saturating_sub(1);
        let n = match self.range {
            Range::Quarter => 91,
            Range::Year => 365,
            Range::All => usize::MAX,
        };
        let to = last.min(self.day.saturating_add(n / 2).max(n - 1));
        (to.saturating_sub(n - 1), to)
    }

    /// Opens the hovered trend day.
    fn pick(&mut self) {
        if let Hover::Day(i) = self.hover {
            self.day = i;
            self.open = None;
        }
    }

    /// Opens an activity on its day, or closes it when it is open.
    pub(crate) fn toggle(&mut self, id: u64, day: Option<usize>) {
        self.day = day.unwrap_or(self.day);
        self.open = if self.open == Some(id) { None } else { Some(id) };
    }

    pub(crate) fn step(&mut self, days: isize) {
        self.day = self.day.saturating_add_signed(days).min(self.book.len().saturating_sub(1));
        self.open = None;
    }
}

fn leave(s: &mut State, inside: bool, _: &mut rune::Tx) {
    on(s, |d| d.hover = if inside { d.hover } else { Hover::Nothing });
}

/// Applies `f` when the dashboard is up; handlers only exist inside it.
pub(crate) fn on(s: &mut State, f: impl FnOnce(&mut Dash)) {
    if let State::Ready(d) = s {
        f(d);
    }
}

const LABEL_W: f32 = 176.0;
const SIDE_W: f32 = 380.0;
/// The day panel runs from 20:00 the evening before to midnight: 28 hours of slots.
const EVENING: usize = 48;
const WINDOW: usize = EVENING + SLOTS;

pub(crate) fn view(s: &State, cx: &mut Cx<State>) -> El {
    let page = col().w_full().h_full().fill(theme::bg());
    match s {
        State::Loading => page.center().child(text("Loading").font(BODY).color(theme::text_3())),
        State::Failed(why) => page
            .center()
            .gap(10.0)
            .child(text("No data yet").font(TITLE).color(theme::text()))
            .child(text(why.as_str()).font(BODY).color(theme::text_2()).max_w(520.0)),
        State::Ready(d) => {
            let main = col().w_full().px(28.0).pb(40.0).gap(36.0);
            let main =
                if d.all_data { main.child(crate::all::screen(d)) } else { main.child(insights(d)).child(day_panel(d)).child(trends(d)) };
            let body = if cx.window_width() >= 1180.0 {
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(col().key("main").grow(1.0).h_full().min_h(0.0).scroll(ScrollSpec::default()).pt(20.0).child(main))
                    .child(
                        col()
                            .key("side")
                            .w(SIDE_W)
                            .h_full()
                            .min_h(0.0)
                            .scroll(ScrollSpec::default())
                            .border_sides([0.0, 0.0, 0.0, 1.0], theme::rule())
                            .child(crate::side::panel(d)),
                    )
            } else {
                col()
                    .key("main")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec::default())
                    .pt(20.0)
                    .child(main)
                    .child(crate::side::panel(d))
            };
            page.child(header(d, cx.chrome_insets().leading)).child(body)
        }
    }
}

/// The date and range controls; `leading` is what the window's own buttons take on the left.
fn header(d: &Dash, leading: f32) -> El {
    let arrow = |key: &'static str, glyph: &'static str, days: isize| {
        el().key(key)
            .label(key)
            .size(28.0, 28.0)
            .center()
            .radius(6.0)
            .hover_fill(theme::raised())
            .child(text(glyph).font(TITLE).color(theme::text_2()))
            .on_press(move |s: &mut State| on(s, |d| d.step(days)))
    };
    let ranges = [(Range::Quarter, "3M"), (Range::Year, "1Y"), (Range::All, "All")].map(|(r, name)| {
        el().key(name)
            .label(name)
            .h(26.0)
            .px(10.0)
            .center()
            .radius(6.0)
            .fill(if d.range == r { theme::raised() } else { rune::Color::TRANSPARENT })
            .child(text(name).font(LABEL).color(if d.range == r { theme::text() } else { theme::text_3() }))
            .on_press(move |s: &mut State| on(s, |d| d.range = r))
    });
    let pad = 28.0_f32.max(leading + 16.0);
    row()
        .key("header")
        .w_full()
        .h(crate::HEADER_H)
        .pl(pad)
        .pr(28.0)
        .items_center()
        .gap(8.0)
        .window_drag()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme::rule())
        .child(text("kosu").font(TITLE).color(theme::text_3()).w((LABEL_W - pad).max(48.0)))
        .child(arrow("previous-day", "‹", -1))
        .child(text(theme::long_date(d.date(d.day))).font(TITLE).color(theme::text()).w(150.0).center())
        .child(arrow("next-day", "›", 1))
        .child(el().grow(1.0))
        .child(
            el().key("all-data")
                .label("All data")
                .h(26.0)
                .px(10.0)
                .mr(12.0)
                .center()
                .radius(6.0)
                .fill(if d.all_data { theme::raised() } else { rune::Color::TRANSPARENT })
                .hover_fill(theme::raised())
                .child(text("All data").font(LABEL).color(if d.all_data { theme::text() } else { theme::text_3() }))
                .on_press(|s: &mut State| on(s, |d| d.all_data = !d.all_data)),
        )
        .child(row().gap(2.0).children(ranges))
}

/// A row: the label block on the left, the chart filling the rest.
fn line(label: El, chart: El, h: f32) -> El {
    row()
        .w_full()
        .h(h)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme::rule())
        .child(label.w(LABEL_W).shrink_by(0.0))
        .child(chart.grow(1.0).h_full())
}

fn label(name: &str, value: String, sub: Option<(String, rune::Color)>) -> El {
    let block = col()
        .justify_center()
        .gap(1.0)
        .py(6.0)
        .child(text(name).font(LABEL).color(theme::text_3()))
        .child(text(value).font(VALUE).color(theme::text()));
    match sub {
        Some((s, c)) => block.child(text(s).font(SMALL).color(c)),
        None => block,
    }
}

fn section(title: &str, aside: String) -> El {
    row()
        .w_full()
        .pb(10.0)
        .items_end()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme::rule())
        .child(text(title).font(TITLE).color(theme::text()).w(LABEL_W))
        .child(text(aside).font(SMALL).color(theme::text_3()))
}

// ---- insights ----

fn insights(d: &Dash) -> El {
    let all = insight::all(&d.book, d.day);
    let shown: Vec<&Finding> = all.iter().filter(|f| f.hidden.is_none()).collect();
    let aside = format!("{} of {} checks clear the bar · `kosu json insights` shows the evidence for all", shown.len(), all.len());
    let card = |f: &&Finding| {
        let tone = match f.tone {
            Tone::Good => theme::good(),
            Tone::Bad => theme::bad(),
            Tone::Neutral => theme::text_2(),
        };
        row().w(440.0).gap(10.0).child(el().size(6.0, 6.0).mt(6.0).radius(3.0).fill(tone)).child(
            col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(text(f.title.as_str()).font(BODY).color(theme::text()))
                .child(text(f.detail.as_str()).font(SMALL).color(theme::text_3())),
        )
    };
    col()
        .w_full()
        .child(section("Insights", aside))
        .child(row().w_full().pt(14.0).pl(LABEL_W).flex_wrap().gap(18.0).children(shown.iter().map(card)))
}

// ---- the day ----

/// A chart row of the day panel.
struct Row {
    name: &'static str,
    /// The reading at each window slot, shown on hover; a row with none is left out.
    at: Vec<Option<f32>>,
    unit: &'static str,
    /// The figure and the line under it when nothing is hovered.
    value: Option<String>,
    sub: Option<String>,
    layers: Vec<Layer>,
    y: Option<[f32; 2]>,
    zero: bool,
    h: f32,
}

fn day_panel(d: &Dash) -> El {
    let today = d.book.data.days.get(d.day);
    let slot = match d.hover {
        Hover::Slot(k) => Some(k),
        Hover::Nothing | Hover::Day(_) => None,
    };
    let spans = activity_spans(d);
    let chart = |layers: Vec<Layer>, y: Option<[f32; 2]>, zero: bool| {
        let mut c = Chart::fit(WINDOW, layers, zero);
        if let Some(y) = y {
            c.y = y;
        }
        c.spans.clone_from(&spans);
        c.marks.extend(slot.map(|k| (k, rune::Color::WHITE.alpha(0.35))));
        c.el().on_pointer_move_local(|s: &mut State, p, _| on(s, |d| d.hover = Hover::Slot(index(p.x, p.w, WINDOW)))).on_hover_change(leave)
    };
    let when = slot.map(|k| format!("at {}", theme::time_of_day(slot_minutes(k))));
    let lines = rows(d).into_iter().filter(|r| r.at.iter().any(Option::is_some)).map(|r| {
        let value = match slot {
            Some(k) => r.at.get(k).copied().flatten().map_or("—".into(), |v| format!("{v:.0}{}", r.unit)),
            None => r.value.unwrap_or_else(|| "—".into()),
        };
        let sub = when.clone().or(r.sub).map(|s| (s, theme::text_2()));
        line(label(r.name, value, sub), chart(r.layers, r.y, r.zero), r.h)
    });
    col()
        .w_full()
        .child(section("Day", "from 20:00 the evening before".into()))
        .child(line(sleep_label(today), chart(hypnogram(today), Some([0.0, 4.0]), false), 76.0))
        .children(lines)
        .child(hour_axis())
        .child(breakdown(today))
}

#[expect(clippy::too_many_lines, reason = "a flat list, one entry per row")]
fn rows(d: &Dash) -> Vec<Row> {
    let book = &d.book;
    let today = book.data.days.get(d.day);
    let before = d.day.checked_sub(1).and_then(|i| book.data.days.get(i));
    let at = |series: fn(&Day) -> &Vec<u8>| window(before.map(series), today.map(series));
    let day = |v: &[Option<f32>]| v.iter().skip(EVENING).flatten().copied().collect::<Vec<_>>();
    let night = today.and_then(|t| t.sleep.as_ref());
    let totals = today.and_then(|t| t.totals.as_ref());
    let (hr, stress, battery, breathing, steps) =
        (at(|d| &d.hr), at(|d| &d.stress), at(|d| &d.battery), at(|d| &d.breathing), at(|d| &d.step_rate));
    let spo2 = night.map_or_else(Vec::new, |s| on_window(s.first_slot(), &s.spo2_slots));
    let rest = today.and_then(|t| t.resting_hr);
    let max_hr = day(&hr).into_iter().reduce(f32::max);
    let stress_avg = mean(day(&stress).into_iter());
    let bat = day(&battery);
    let bat_range = bat.iter().copied().reduce(f32::max).zip(bat.iter().copied().reduce(f32::min));
    let stress_bars = |calm: bool| {
        Layer::Bars(
            stress.iter().map(|v| v.filter(|&v| (v <= 25.0) == calm).map(|v| [0.0, v])).collect(),
            if calm { theme::battery().alpha(0.35) } else { theme::stress() },
        )
    };
    let row = |name, at: &Vec<Option<f32>>, unit, value, sub, layers, h| Row {
        name,
        at: at.clone(),
        unit,
        value,
        sub,
        layers,
        y: None,
        zero: false,
        h,
    };
    vec![
        row(
            "Heart rate",
            &hr,
            " bpm",
            rest.map(|v| format!("{v} bpm")),
            max_hr.map(|m| format!("{}max {m:.0}", if rest.is_some() { "resting · " } else { "" })),
            vec![Layer::Line(hr.clone(), theme::heart())],
            92.0,
        ),
        row(
            "Breathing",
            &breathing,
            " /min",
            night.and_then(|s| s.breathing).map(|v| format!("{v:.1} /min")),
            Some(format!("asleep{}", totals.and_then(|t| t.breathing_awake).map_or(String::new(), |v| format!(" · awake {v:.1}")))),
            vec![Layer::Line(breathing.clone(), theme::light())],
            76.0,
        ),
        row(
            "Blood oxygen",
            &spo2,
            "%",
            night.and_then(|s| s.spo2).map(|(m, _)| format!("{m}%")),
            night.and_then(|s| s.spo2).map(|(_, lo)| format!("asleep · low {lo}%")),
            vec![Layer::Dots(spo2.clone(), theme::rem())],
            76.0,
        ),
        Row {
            y: Some([0.0, 100.0]),
            zero: true,
            ..row(
                "Stress",
                &stress,
                "",
                stress_avg.map(|v| format!("{v:.0}")),
                stress_avg.map(|_| "day average".into()),
                vec![stress_bars(true), stress_bars(false)],
                76.0,
            )
        },
        Row {
            y: Some([-3.0, 103.0]),
            zero: true,
            ..row(
                "Body Battery",
                &battery,
                "",
                Metric::Battery.value(book, d.day).map(|v| format!("{v:.0} at wake")),
                bat_range.map(|(hi, lo)| format!("high {hi:.0} · low {lo:.0}")),
                vec![Layer::Line(battery.clone(), theme::battery())],
                76.0,
            )
        },
        Row {
            zero: true,
            ..row(
                "Steps",
                &steps,
                " /min",
                today.and_then(|t| t.steps).map(|v| theme::thousands(f32_of(usize::try_from(v).unwrap_or(0)))),
                totals.and_then(|t| t.step_goal).map(|g| format!("goal {}", theme::thousands(f32_of(usize::try_from(g).unwrap_or(0))))),
                vec![Layer::Bars(steps.iter().map(|v| v.map(|v| [0.0, v])).collect(), theme::metric(Metric::Steps).alpha(0.6))],
                76.0,
            )
        },
    ]
}

/// A night series that starts at day slot `first` (negative: the evening before), placed on the window.
fn on_window(first: i16, v: &[u8]) -> Vec<Option<f32>> {
    let mut out = vec![None; WINDOW];
    for (k, &x) in v.iter().enumerate() {
        let at = usize::try_from(i32::from(first) + i32::try_from(k + EVENING).unwrap_or(0)).ok();
        if let (Some(slot), true) = (at.and_then(|i| out.get_mut(i)), x != GAP) {
            *slot = Some(f32::from(x));
        }
    }
    out
}

/// A figure with its name above and an optional line below.
fn cell(name: &str, value: String, sub: Option<(String, rune::Color)>) -> El {
    let c = col().w(124.0).gap(1.0).child(text(name).font(SMALL).color(theme::text_3())).child(text(value).font(BODY).color(theme::text()));
    match sub {
        Some((s, color)) => c.child(text(s).font(SMALL).color(color)),
        None => c,
    }
}

fn times(n: usize) -> String {
    if n == 1 { "once".to_owned() } else { format!("{n} times") }
}

/// Calories burned: resting (BMR) and active, as one bar.
fn calories(t: &crate::model::Totals) -> Option<El> {
    let n = |v: u16| theme::thousands(f32::from(v));
    let active = t.active_kcal?;
    let Some(rest) = t.resting_kcal else { return Some(cell("Active calories", format!("{} kcal", n(active)), None)) };
    let total = t.total_kcal.unwrap_or(rest + active);
    let c = theme::metric(Metric::Calories);
    let (segments, at) = crate::chart::stacked([(f32::from(rest), c.alpha(0.3)), (f32::from(active), c)]);
    Some(
        col()
            .w(240.0)
            .gap(1.0)
            .child(text("Calories").font(SMALL).color(theme::text_3()))
            .child(text(format!("{} kcal", n(total))).font(BODY).color(theme::text()))
            .child(crate::chart::strip(segments, at, 6.0).mt(3.0).mb(3.0))
            .child(text(format!("{} resting + {} active", n(rest), n(active))).font(SMALL).color(theme::text_3())),
    )
}

/// A stage's share of the night, red outside Garmin's healthy range.
fn share_of_night(share: f32, healthy: Option<(u8, u8)>) -> (String, rune::Color) {
    match healthy {
        Some((lo, hi)) if share < f32::from(lo) || share > f32::from(hi) => (format!("{share:.0}% · healthy {lo}–{hi}%"), theme::bad()),
        Some((lo, hi)) => (format!("{share:.0}% · healthy {lo}–{hi}%"), theme::text_3()),
        None => (format!("{share:.0}%"), theme::text_3()),
    }
}

/// The night's and the day's totals, as figures.
fn breakdown(today: Option<&Day>) -> El {
    let quiet = |s: String| Some((s, theme::text_3()));
    let mut out = col().w_full().pt(18.0).gap(14.0);
    if let Some(s) = today.and_then(|t| t.sleep.as_ref()) {
        let asleep = f32::from(s.deep + s.light + s.rem).max(1.0);
        let stages = [("Deep", s.deep, 0), ("Light", s.light, 1), ("REM", s.rem, 2)].map(|(name, min, k)| {
            let share = f32::from(min) / asleep * 100.0;
            cell(name, theme::hm(f32::from(min)), Some(share_of_night(share, s.targets.and_then(|t| t.get(k).copied()))))
        });
        let more = [
            s.battery_gain.map(|v| cell("Body Battery", format!("{v:+}"), quiet("gained asleep".into()))),
            s.awake_count.map(|v| cell("Woke up", times(usize::from(v)), None)),
            (!s.restless.is_empty()).then(|| cell("Restless", times(s.restless.len()), None)),
            s.stress.map(|v| cell("Stress asleep", v.to_string(), quiet("average".into()))),
        ];
        out = out.child(figures("Night", stages.into_iter().chain(more.into_iter().flatten())));
    }
    if let Some(t) = today.and_then(|t| t.totals.as_ref()) {
        let intensity = t
            .moderate_min
            .zip(t.vigorous_min)
            .map(|(m, v)| cell("Intensity", format!("{} min", m + 2 * v), quiet(format!("{m} moderate + {v} vigorous ×2"))));
        let stress = t.stress_min.map(|[rest, low, medium, high]| {
            let parts = [
                (rest, theme::battery().alpha(0.35)),
                (low, theme::stress().alpha(0.4)),
                (medium, theme::stress().alpha(0.7)),
                (high, theme::stress()),
            ];
            let (segments, at) = crate::chart::stacked(parts.map(|(m, c)| (f32::from(m), c)));
            let legend = format!(
                "rest {} · low {} · medium {} · high {}",
                theme::hm(rest.into()),
                theme::hm(low.into()),
                theme::hm(medium.into()),
                theme::hm(high.into())
            );
            col()
                .w(330.0)
                .gap(4.0)
                .child(text("Stress through the day").font(SMALL).color(theme::text_3()))
                .child(crate::chart::strip(segments, at, 6.0))
                .child(text(legend).font(SMALL).color(theme::text_3()))
        });
        let cells = [
            intensity,
            t.floors.map(|v| cell("Floors", v.to_string(), None)),
            calories(t),
            t.battery_charged
                .zip(t.battery_drained)
                .map(|(c, d)| cell("Body Battery", format!("+{c} −{d}"), quiet("charged · drained".into()))),
            stress,
        ];
        out = out.child(figures("Day", cells.into_iter().flatten()));
    }
    out
}

fn figures(name: &str, cells: impl Iterator<Item = El>) -> El {
    row()
        .w_full()
        .child(text(name).font(LABEL).color(theme::text_3()).w(LABEL_W).shrink_by(0.0))
        .child(row().grow(1.0).flex_wrap().gap(14.0).children(cells))
}

fn sleep_label(today: Option<&Day>) -> El {
    let Some(s) = today.and_then(|t| t.sleep.as_ref()) else { return label("Sleep", "—".into(), None) };
    let score = s.score.map_or(String::new(), |v| format!(" · score {v}"));
    let score = if s.stages.is_empty() { format!("{score} · no stages") } else { score };
    let times = format!("{}–{}{score}", theme::time_of_day(s.start.into()), theme::time_of_day(s.end.into()));
    label("Sleep", theme::hm(f32::from(s.deep + s.light + s.rem)), Some((times, theme::text_2())))
}

/// Where the selected day's window overlaps an activity.
fn activity_spans(d: &Dash) -> Vec<([usize; 2], rune::Color)> {
    let book = &d.book;
    book.data
        .activities
        .iter()
        .filter_map(|a| {
            // Minutes from the selected day's midnight; the day before reaches into the evening.
            let days_back = i32::try_from(d.day.checked_sub(book.data.index(a.date)?)?).ok()?;
            let start = i32::from(a.start) - 1440 * days_back;
            let end = start + i32::try_from(a.secs.div_ceil(60)).ok()?;
            let span = [slot_at(start), slot_at(end + 4)];
            (span[1] > span[0]).then_some((span, theme::load().alpha(0.12)))
        })
        .collect()
}

/// The evening before then the day, one value per slot.
fn window(before: Option<&Vec<u8>>, today: Option<&Vec<u8>>) -> Vec<Option<f32>> {
    let at = |s: Option<&Vec<u8>>, k: usize| s.and_then(|s| s.get(k)).filter(|&&v| v != GAP).map(|&v| f32::from(v));
    (SLOTS - EVENING..SLOTS).map(|k| at(before, k)).chain((0..SLOTS).map(|k| at(today, k))).collect()
}

/// Minutes after the day's midnight for a window slot.
/// The slot of a minute counted from the selected day's midnight, clipped to the window.
fn slot_at(min: i32) -> usize {
    usize::try_from((min + i32::try_from(EVENING * 5).unwrap_or(0)) / 5).unwrap_or(0).min(WINDOW)
}

fn slot_minutes(k: usize) -> i32 {
    i32::try_from(k * 5).unwrap_or(0) - i32::try_from(EVENING * 5).unwrap_or(0)
}

fn index(x: f32, w: f32, n: usize) -> usize {
    let i = theme::rounded((x / w.max(1.0) * f32_of(n) - 0.5).max(0.0));
    usize::try_from(i).unwrap_or(0).min(n.saturating_sub(1))
}

/// Sleep stages as bars at four heights: deep lowest, awake highest.
/// A night Garmin sent no stage timeline for is one grey block.
fn hypnogram(today: Option<&Day>) -> Vec<Layer> {
    let Some(s) = today.and_then(|t| t.sleep.as_ref()) else { return Vec::new() };
    if s.stages.is_empty() {
        let night = slot_at(s.start.into())..slot_at(s.end.into());
        return vec![Layer::Bars((0..WINDOW).map(|k| night.contains(&k).then_some([1.1, 2.9])).collect(), theme::text_3().alpha(0.35))];
    }
    let mut at = vec![None; WINDOW];
    let mut t = i32::from(s.start);
    for st in &s.stages {
        let end = t + i32::from(st.min);
        for slot in at.iter_mut().take(slot_at(end)).skip(slot_at(t)) {
            *slot = Some(st.kind);
        }
        t = end;
    }
    [StageKind::Deep, StageKind::Light, StageKind::Rem, StageKind::Awake]
        .iter()
        .zip(0u8..)
        .map(|(&k, level)| {
            let lo = f32::from(level);
            Layer::Bars(at.iter().map(|&s| (s == Some(k)).then_some([lo + 0.1, lo + 0.9])).collect(), theme::stage(k))
        })
        .collect()
}

fn hour_axis() -> El {
    let marks = ["20:00", "00:00", "04:00", "08:00", "12:00", "16:00", "20:00"];
    row()
        .w_full()
        .pt(6.0)
        .child(el().w(LABEL_W))
        .child(row().grow(1.0).children(marks.map(|m| text(m).font(SMALL).color(theme::text_3()).grow(1.0).flex_basis(0.0))))
}

// ---- trends ----

fn trends(d: &Dash) -> El {
    let (from, to) = d.span();
    let n = to + 1 - from;
    let shown = match d.hover {
        Hover::Day(i) => i,
        Hover::Nothing | Hover::Slot(_) => d.day,
    };
    let known = Metric::ALL.into_iter().filter(|m| (0..d.book.len()).any(|i| m.value(&d.book, i).is_some()));
    let rows = known.map(|m| {
        let mut c = m.chart(&d.book, from, to);
        c.marks.extend((from..=to).contains(&d.day).then(|| (d.day - from, rune::Color::WHITE.alpha(0.5))));
        if let Hover::Day(i) = d.hover {
            c.marks.push((i.saturating_sub(from), rune::Color::WHITE.alpha(0.25)));
        }
        let chart = c
            .el()
            .py(8.0)
            .on_pointer_move_local(move |s: &mut State, p, _| on(s, |d| d.hover = Hover::Day(from + index(p.x, p.w, n))))
            .on_hover_change(leave)
            .on_press(|s: &mut State| on(s, Dash::pick));
        let value = m.value(&d.book, shown).map_or("—".into(), |v| m.format(v));
        line(label(m.name(), value, m.delta(&d.book, shown)), chart, 72.0)
    });
    let date = d.book.data.date(shown).map_or(String::new(), theme::long_date);
    col()
        .w_full()
        .child(section("Trends", "click a day to open it · ← → steps a day, ⇧ a week".into()))
        .children(rows)
        .child(month_axis(d, from, to, date))
}

fn month_axis(d: &Dash, from: usize, to: usize, date: String) -> El {
    let mut parts: Vec<(Date, usize)> = Vec::new();
    for i in from..=to {
        let day = d.date(i);
        match parts.last_mut() {
            Some((m, len)) if m.ymd().1 == day.ymd().1 => *len += 1,
            _ => parts.push((day, 1)),
        }
    }
    let wide = parts.len() <= 14;
    let months = parts.into_iter().map(|(m, len)| {
        let name = match (m.ymd().1, wide) {
            (1, _) => m.ymd().0.to_string(),
            (_, true) => theme::month(m).to_owned(),
            (_, false) => String::new(),
        };
        text(name)
            .font(SMALL)
            .color(theme::text_3())
            .grow(f32_of(len))
            .flex_basis(0.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme::rule())
            .pl(4.0)
    });
    row().w_full().pt(6.0).child(text(date).font(SMALL).color(theme::text_2()).w(LABEL_W)).child(row().grow(1.0).children(months))
}
