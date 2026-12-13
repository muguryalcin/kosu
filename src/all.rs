//! The full-data screen: every number Garmin sent for the selected day, its night and its
//! activities, including the ones no chart shows.

use rune::{El, col, row, text};

use crate::model::{Extra, Unit};
use crate::theme::{self, BODY, SMALL, TITLE};
use crate::ui::Dash;

pub(crate) fn screen(d: &Dash) -> El {
    let data = &d.book.data;
    let today = d.date(d.day);
    let numbers = data.days.get(d.day).map_or(&[][..], |day| &day.extra[..]);
    let is_night =
        |e: &&Extra| data.fields.get(usize::from(e.0)).is_some_and(|f| f.name.starts_with("Sleep:") || f.name.starts_with("Sleep score:"));
    let (night, rest): (Vec<&Extra>, Vec<&Extra>) = numbers.iter().partition(is_night);
    let mut out = col()
        .w_full()
        .gap(28.0)
        .child(
            col().gap(2.0).child(text(format!("All data for {}", theme::long_date(today))).font(TITLE).color(theme::text())).child(
                text("the top-level numbers in Garmin's daily summary, sleep answer and activity entries · Esc goes back · `kosu json days --from D --to D` prints them too")
                    .font(SMALL)
                    .color(theme::text_3()),
            ),
        )
        .child(group(d, "Day", &rest))
        .child(group(d, "Night", &night));
    for a in data.activities.iter().filter(|a| a.date == today) {
        let title = format!("{} · {}", a.name, theme::time_of_day(a.start.into()));
        out = out.child(group(d, &title, &a.extra.iter().collect::<Vec<_>>()));
    }
    out
}

/// A titled grid of names and values, sorted by name.
fn group(d: &Dash, title: &str, extra: &[&Extra]) -> El {
    let fields = &d.book.data.fields;
    let mut rows: Vec<(&str, String)> =
        extra.iter().filter_map(|&&(i, v)| fields.get(usize::from(i)).map(|f| (f.name.as_str(), amount(v, f.unit)))).collect();
    rows.sort_unstable_by(|a, b| a.0.cmp(b.0));
    let head = text(format!("{title} · {}", rows.len())).font(BODY).color(theme::text_2());
    if rows.is_empty() {
        return col().gap(6.0).child(head).child(text("Garmin sent nothing for this").font(SMALL).color(theme::text_3()));
    }
    let cells = rows.into_iter().map(|(name, value)| {
        col()
            .w(232.0)
            .gap(1.0)
            .child(text(name).font(SMALL).color(theme::text_3()).truncate())
            .child(text(value).font(BODY).color(theme::text()))
    });
    col().w_full().gap(10.0).child(head).child(row().w_full().flex_wrap().gap(14.0).children(cells))
}

/// A number in its unit, as people read it.
fn amount(v: f32, unit: Unit) -> String {
    let secs = |s: f32| theme::clock(theme::rounded(s.max(0.0)));
    match unit {
        Unit::Count if v.fract() == 0.0 => theme::thousands(v),
        Unit::Count => format!("{v:.2}"),
        Unit::Seconds => secs(v),
        Unit::Millis => secs(v / 1000.0),
        Unit::Meters if v.abs() >= 1000.0 => format!("{:.2} km", v / 1000.0),
        Unit::Meters => format!("{v:.0} m"),
        Unit::Centimeters => format!("{v:.0} cm"),
        Unit::MetersPerSecond => format!("{:.1} km/h", v * 3.6),
        Unit::Kcal => format!("{} kcal", theme::thousands(v)),
        Unit::Percent => format!("{v:.0}%"),
        Unit::Bpm => format!("{v:.0} bpm"),
    }
}
