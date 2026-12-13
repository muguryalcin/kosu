//! The side panel: training status as of the selected day, then that week's activities.

use rune::{Color, El, canvas_with, col, el, row, text};

use crate::chart::{Chart, Layer, f32_of, strip};
use crate::metric::Metric;
use crate::model::{Activity, Date, Sport, Track, Training};
use crate::theme::{self, BODY, LABEL, SMALL, TITLE};
use crate::ui::{Dash, State, on};

pub(crate) fn panel(d: &Dash) -> El {
    let out = col().w_full().px(24.0).pt(20.0).pb(40.0).gap(28.0);
    let out = match training(d) {
        Some(t) => out.child(t),
        None => out,
    };
    out.child(week(d))
}

/// A name and its figure on one line, the figure on the right.
fn pair(name: &str, value: String) -> El {
    row().w_full().child(text(name).font(LABEL).color(theme::text_2()).grow(1.0)).child(text(value).font(SMALL).color(theme::text_3()))
}

// ---- training ----

/// Garmin's training status from the selected day, or the latest in the week before it.
fn training(d: &Dash) -> Option<El> {
    let (i, t) = (d.day.saturating_sub(6)..=d.day).rev().find_map(|i| Some((i, d.book.data.days.get(i)?.training.as_ref()?)))?;
    let status = t.status.map_or("Training", |s| s.name());
    let mut head = status.chars();
    let status: String = head.next().map(|c| c.to_uppercase().chain(head).collect()).unwrap_or_default();
    let when = if i == d.day { "training status".to_owned() } else { format!("training status on {}", theme::short_date(d.date(i))) };
    let mut out = col()
        .w_full()
        .gap(10.0)
        .child(col().gap(1.0).child(text(status).font(TITLE).color(theme::text())).child(text(when).font(SMALL).color(theme::text_3())));
    if let Some(load) = load(t) {
        out = out.child(load);
    }
    if let Some(f) = t.focus {
        let max = f.iter().map(|f| f32::from(f.load.max(f.target.1))).fold(1.0, f32::max) * 1.05;
        let kinds = f.iter().zip(["Low aerobic", "High aerobic", "Anaerobic"]).map(|(f, name)| {
            let short = f.load < f.target.0;
            let c = if short { theme::load().alpha(0.55) } else { theme::load() };
            col().w_full().gap(4.0).child(pair(name, format!("{} · target {}–{}", f.load, f.target.0, f.target.1))).child(strip(
                vec![([f32::from(f.target.0), f32::from(f.target.1)], Color::WHITE.alpha(0.1)), ([0.0, f32::from(f.load)], c)],
                max,
                6.0,
            ))
        });
        out = out
            .child(col().w_full().gap(8.0).pt(4.0).child(text("Load by kind, 4 weeks").font(SMALL).color(theme::text_3())).children(kinds));
    }
    if let Some(v) = t.vo2max {
        out = out.child(pair("VO₂ max", format!("{v:.1}")));
    }
    Some(out)
}

/// Seven-day load against Garmin's optimal range for you.
fn load(t: &Training) -> Option<El> {
    let (load, (lo, hi)) = (f32::from(t.load?), t.optimal?);
    let (lo, hi) = (f32::from(lo), f32::from(hi));
    let max = hi.max(load) * 1.15;
    let where_ = if load < lo {
        "below optimal"
    } else if load > hi {
        "above optimal"
    } else {
        "optimal"
    };
    Some(col().w_full().gap(4.0).child(pair("Load, 7 days", format!("{load:.0} · {where_} {lo:.0}–{hi:.0}"))).child(strip(
        vec![([lo, hi], theme::good().alpha(0.25)), ([0.0, load], theme::load())],
        max,
        6.0,
    )))
}

// ---- the week's activities ----

fn week(d: &Dash) -> El {
    let date = d.date(d.day);
    let monday = Date(date.0 - i32::from(date.weekday()));
    let acts: Vec<&Activity> = d.book.data.activities.iter().filter(|a| (monday.0..monday.0 + 7).contains(&a.date.0)).collect();
    let secs: u32 = acts.iter().map(|a| a.secs).sum();
    let meters: u32 = acts.iter().filter_map(|a| a.meters).sum();
    let load: f32 = acts.iter().filter_map(|a| a.load).sum();
    let summary = format!("{} · {:.1} km · load {load:.0}", theme::clock(secs), f64::from(meters) / 1000.0);
    col()
        .w_full()
        .gap(4.0)
        .child(text(format!("Week of {}", theme::short_date(monday))).font(TITLE).color(theme::text()))
        .child(text(if acts.is_empty() { "No activities".into() } else { summary }).font(SMALL).color(theme::text_3()).pb(8.0))
        .children(acts.iter().map(|a| activity(d, a, date)))
}

fn activity(d: &Dash, a: &Activity, selected: Date) -> El {
    let open = d.open == Some(a.id);
    let (id, day) = (a.id, d.book.data.index(a.date));
    let when = format!("{} {}", theme::weekday(a.date), theme::time_of_day(a.start.into()));
    let dist = a.meters.map_or(String::new(), |m| format!("{:.1} km", f64::from(m) / 1000.0));
    let tone = if a.date == selected { theme::text() } else { theme::text_2() };
    let head = row()
        .key(format!("activity-{id}"))
        .w_full()
        .py(9.0)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .hover_fill(theme::raised())
        .fill(if open { theme::raised() } else { Color::TRANSPARENT })
        .child(el().size(8.0, 8.0).radius(4.0).fill(sport_color(a.sport)))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(1.0)
                .child(text(a.name.as_str()).font(BODY).color(tone).truncate())
                .child(text(when).font(SMALL).color(theme::text_3())),
        )
        .child(
            col()
                .items_end()
                .gap(1.0)
                .child(text(theme::clock(a.secs)).font(BODY).color(tone))
                .child(text(dist).font(SMALL).color(theme::text_3())),
        )
        .on_press(move |s: &mut State| on(s, |d| d.toggle(id, day)));
    if open { col().w_full().child(head).child(detail(a)) } else { head }
}

fn sport_color(s: Sport) -> Color {
    match s {
        Sport::Run => theme::load(),
        Sport::Ride => theme::battery(),
        Sport::Swim => theme::light(),
        Sport::Walk => theme::metric(Metric::Vo2),
        Sport::Strength => theme::stress(),
        Sport::Other => theme::text_3(),
    }
}

/// Seconds per `metres`, as `m:ss`.
fn per(secs: u32, meters: u32, metres: f64) -> String {
    theme::clock(theme::rounded(f32_from(f64::from(secs) / f64::from(meters) * metres)))
}

/// Pace for foot sports, speed for the rest; `None` without distance.
fn pace(a: &Activity) -> Option<(&'static str, String)> {
    let m = a.meters.filter(|&m| m > 0)?;
    Some(match a.sport {
        Sport::Run | Sport::Walk => ("Pace", format!("{} /km", per(a.secs, m, 1000.0))),
        Sport::Swim => ("Pace", format!("{} /100m", per(a.secs, m, 100.0))),
        Sport::Ride | Sport::Strength | Sport::Other => ("Speed", format!("{:.1} km/h", f64::from(m) / f64::from(a.secs) * 3.6)),
    })
}

#[expect(clippy::cast_possible_truncation, reason = "display values")]
fn f32_from(v: f64) -> f32 {
    v as f32
}

fn detail(a: &Activity) -> El {
    let stats = [
        ("Avg HR", a.avg_hr.map(|v| format!("{v} bpm"))),
        ("Max HR", a.max_hr.map(|v| format!("{v} bpm"))),
        pace(a).map_or(("Pace", None), |(k, v)| (k, Some(v))),
        ("Aerobic effect", a.effect.map(|(v, _)| format!("{v:.1} of 5"))),
        ("Anaerobic effect", a.effect.map(|(_, v)| format!("{v:.1} of 5"))),
        ("Load", a.load.map(|v| format!("{v:.0}"))),
        ("Cadence", a.cadence.map(|v| format!("{v} spm"))),
        ("Stride", a.stride_cm.map(|v| format!("{:.2} m", f32::from(v) / 100.0))),
        ("Ascent", a.ascent.map(|v| format!("{v} m"))),
        ("Calories", a.kcal.map(|v| format!("{v} kcal"))),
        ("Temperature", a.temperature.map(|(lo, hi)| format!("{lo}–{hi} °C"))),
        ("VO₂ max", a.vo2max.map(|v| format!("{v:.1}"))),
    ];
    let grid = stats.into_iter().filter_map(|(k, v)| Some((k, v?))).map(|(k, v)| {
        col().w(104.0).gap(1.0).child(text(k).font(SMALL).color(theme::text_3())).child(text(v).font(BODY).color(theme::text()))
    });
    let mut out = col().w_full().px(10.0).pt(8.0).pb(16.0).gap(14.0).child(row().w_full().flex_wrap().gap(10.0).children(grid));
    if let Some(t) = a.track.as_ref().filter(|t| t.route.len() > 1) {
        out = out.child(route(t));
    }
    if let Some(z) = zones(a) {
        out = out.child(z);
    }
    if let Some(l) = laps(a) {
        out = out.child(l);
    }
    if let Some(t) = &a.track {
        let series = |v: Vec<Option<f32>>, c: Color, name: &str| {
            let n = v.len();
            col()
                .w_full()
                .gap(2.0)
                .child(text(name).font(SMALL).color(theme::text_3()))
                .child(Chart::fit(n, vec![Layer::Line(v, c)], false).el().w_full().h(56.0))
        };
        let tracks = [
            (t.hr.iter().map(|&v| Some(f32::from(v))).collect::<Vec<_>>(), theme::heart(), "Heart rate"),
            (t.speed.iter().map(|&v| Some(f32::from(v) * 0.036)).collect(), sport_color(a.sport), "Speed, km/h"),
            (t.cadence.iter().map(|&v| Some(f32::from(v)).filter(|&v| v > 0.0)).collect(), theme::text_2(), "Cadence, spm"),
            (t.elevation.iter().map(|&v| Some(f32::from(v))).collect(), theme::text_2(), "Elevation, m"),
        ];
        out = out.children(tracks.into_iter().filter(|(v, ..)| !v.is_empty()).map(|(v, c, name)| series(v, c, name)));
    }
    out
}

/// The route as a line, each stretch coloured from blue (slowest) to red (fastest).
fn route(t: &Track) -> El {
    let points = t.route.clone();
    let lat0 = points.iter().map(|p| p[0]).sum::<f32>() / f32_of(points.len()).max(1.0);
    let squeeze = lat0.to_radians().cos();
    // Each point as metres-like x east and y north, so the shape keeps its proportions.
    let xy: Vec<[f32; 2]> = points.iter().map(|p| [p[1] * squeeze, p[0]]).collect();
    // Speed smoothed over 9 samples, so the colour follows the effort and not GPS jitter.
    let raw: Vec<f32> = t.speed.iter().map(|&v| f32::from(v)).collect();
    let speeds: Vec<f32> = (0..raw.len())
        .map(|i| {
            crate::metric::mean(raw.get(i.saturating_sub(4)..(i + 5).min(raw.len())).unwrap_or_default().iter().copied()).unwrap_or(0.0)
        })
        .collect();
    let mut sorted = speeds.clone();
    sorted.sort_by(f32::total_cmp);
    let at = |q: usize| sorted.get(sorted.len() * q / 20).copied().unwrap_or(0.0);
    let (slow, fast) = (at(1), at(19));
    let line = canvas_with(move |[w, h], _| {
        let fold = |f: fn(f32, f32) -> f32, axis: fn(&[f32; 2]) -> f32, start: f32| xy.iter().map(axis).fold(start, f);
        let ([x0, x1], [y0, y1]) = (
            [fold(f32::min, |p| p[0], f32::MAX), fold(f32::max, |p| p[0], f32::MIN)],
            [fold(f32::min, |p| p[1], f32::MAX), fold(f32::max, |p| p[1], f32::MIN)],
        );
        let scale = ((w - 16.0) / (x1 - x0).max(1e-9)).min((h - 16.0) / (y1 - y0).max(1e-9));
        let (ox, oy) = ((w - (x1 - x0) * scale) / 2.0, (h - (y1 - y0) * scale) / 2.0);
        let px = |p: [f32; 2]| [ox + (p[0] - x0) * scale, h - oy - (p[1] - y0) * scale];
        let tone = |i: usize| {
            let v = speeds.get(i).map_or(0.5, |&v| ((v - slow) / (fast - slow).max(1e-6)).clamp(0.0, 1.0));
            rune::oklch(0.74, 0.15, 250.0 - 225.0 * v)
        };
        let s = xy.windows(2).enumerate().fold(rune::Shape::new(), |s, (i, pair)| match pair {
            [a, b] => s.stroke(vec![px(*a), px(*b)], 2.5, tone(i)),
            _ => s,
        });
        // The start is a filled dot, the end a ring.
        let dot = |s: rune::Shape, p: Option<&[f32; 2]>, r: f32, c: Color| match p {
            Some(&p) => {
                let [x, y] = px(p);
                s.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], r, c)
            }
            None => s,
        };
        let s = dot(dot(s, xy.last(), 5.0, Color::WHITE), xy.last(), 3.0, theme::bg());
        dot(s, xy.first(), 4.5, Color::WHITE)
    })
    .w_full()
    .h(200.0)
    .radius(8.0)
    .fill(Color::WHITE.alpha(0.03));
    let legend = if t.speed.is_empty() { "● start · ○ end" } else { "slower blue → faster red · ● start · ○ end" };
    col()
        .w_full()
        .gap(4.0)
        .child(text("Route").font(SMALL).color(theme::text_3()))
        .child(line)
        .child(text(legend).font(SMALL).color(theme::text_3()))
}

/// Time in each heart-rate zone, as one bar and a legend.
fn zones(a: &Activity) -> Option<El> {
    let total: u32 = a.zones.iter().map(|z| z.secs).sum();
    (total > 0).then_some(())?;
    let color = |k: usize| theme::heart().alpha(0.2 + 0.16 * f32_of(k));
    let (segments, at) =
        crate::chart::stacked(a.zones.iter().enumerate().map(|(k, z)| (f32_of(usize::try_from(z.secs).unwrap_or(0)), color(k))));
    let legend = a.zones.iter().enumerate().map(|(k, z)| {
        col()
            .grow(1.0)
            .flex_basis(0.0)
            .child(text(format!("Z{} {}+", k + 1, z.from)).font(SMALL).color(theme::text_3()))
            .child(text(theme::clock(z.secs)).font(SMALL).color(if z.secs > 0 { theme::text_2() } else { theme::text_3() }))
    });
    Some(
        col()
            .w_full()
            .gap(4.0)
            .child(text("Heart-rate zones").font(SMALL).color(theme::text_3()))
            .child(strip(segments, at, 8.0))
            .child(row().w_full().children(legend)),
    )
}

/// Laps as a table; nothing for a single lap.
fn laps(a: &Activity) -> Option<El> {
    (a.laps.len() > 1).then_some(())?;
    let cell = |s: String, w: f32, c: Color| text(s).font(SMALL).color(c).w(w);
    let head = ["Lap", "Time", "Dist", "Pace", "HR", "spm"];
    let widths = [30.0, 50.0, 56.0, 56.0, 40.0, 40.0];
    let header = row().children(head.iter().zip(widths).map(|(h, w)| cell((*h).into(), w, theme::text_3())));
    let rows = a.laps.iter().enumerate().map(|(i, l)| {
        let pace =
            l.meters.filter(|&m| m > 0).map_or("—".into(), |m| per(l.secs, m, if a.sport == Sport::Swim { 100.0 } else { 1000.0 }));
        let cells = [
            (i + 1).to_string(),
            theme::clock(l.secs),
            l.meters.map_or("—".into(), |m| format!("{:.2} km", f64::from(m) / 1000.0)),
            pace,
            l.avg_hr.map_or("—".into(), |v| v.to_string()),
            l.cadence.map_or("—".into(), |v| v.to_string()),
        ];
        row().children(cells.into_iter().zip(widths).map(|(s, w)| cell(s, w, theme::text_2())))
    });
    Some(col().w_full().gap(3.0).child(header).children(rows))
}
