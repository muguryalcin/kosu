//! kosu: a dashboard for the data a Garmin watch collects.

mod all;
mod chart;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod fake;
mod insight;
mod metric;
pub mod model;
#[cfg(not(target_arch = "wasm32"))]
pub mod pack;
mod side;
mod theme;
mod ui;

use rune::{App, AppSpec, Key, KeyEvent, Tx};

use metric::Book;
use ui::{Dash, State};

/// The header's height, which is also the window's titlebar.
const HEADER_H: f32 = 56.0;

const HOW: &str = "Fetch your Garmin data with `uv run sync.py`, pack it with `kosu pack`, then reload.";

fn decode(bytes: &[u8]) -> State {
    match postcard::from_bytes::<model::Data>(bytes) {
        Ok(data) => Dash::new(Book::new(data)).map_or_else(|| State::Failed(HOW.into()), |d| State::Ready(Box::new(d))),
        Err(e) => State::Failed(format!("kosu.bin is unreadable ({e}). Pack it again with `kosu pack`.")),
    }
}

#[expect(clippy::wildcard_enum_match_arm, reason = "every other key belongs to someone else")]
fn on_key(s: &mut State, k: &KeyEvent, _: &mut Tx) -> bool {
    let State::Ready(d) = s else { return false };
    let days = if k.mods.shift { 7 } else { 1 };
    match k.key {
        Key::Left => d.step(-days),
        Key::Right => d.step(days),
        Key::Escape if d.open.is_some() => d.open = None,
        Key::Escape if d.all_data => d.all_data = false,
        _ => return false,
    }
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn init() -> State {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/data/kosu.bin")).map_or_else(|_| State::Failed(HOW.into()), |b| decode(&b))
}

#[cfg(target_arch = "wasm32")]
const fn init() -> State {
    State::Loading
}

#[cfg(not(target_arch = "wasm32"))]
type Scene = (&'static str, fn(&mut State));

/// Headless scenes for checking the UI without anyone's real data.
#[cfg(not(target_arch = "wasm32"))]
const SCENES: &[Scene] = &[
    ("demo", |s| *s = demo(|_| {})),
    ("hover", |s| *s = demo(|d| d.hover = ui::Hover::Day(d.day - 20))),
    ("sick", |s| *s = demo(|d| d.day = 333)),
    ("activity", |s| {
        *s = demo(|d| {
            d.day -= 1;
            d.open = d.book.data.activities.iter().rev().nth(1).map(|a| a.id);
        });
    }),
    ("year", |s| *s = demo(|d| d.range = ui::Range::Year)),
    ("empty", |s| *s = State::Failed(HOW.into())),
];

#[cfg(not(target_arch = "wasm32"))]
fn demo(f: impl FnOnce(&mut Dash)) -> State {
    Dash::new(Book::new(fake::data())).map_or(State::Loading, |mut d| {
        f(&mut d);
        State::Ready(Box::new(d))
    })
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let spec = AppSpec {
        on_key: Some(on_key),
        #[cfg(not(target_arch = "wasm32"))]
        scenes: SCENES,
        ..AppSpec::new("kosu", (1440.0, 900.0), init, ui::view)
    };
    // The header is the titlebar: on macOS the traffic lights sit in it, centred.
    let app = App::new(spec).titlebar(rune::Titlebar::new(HEADER_H));
    #[cfg(target_arch = "wasm32")]
    let app = {
        let handle = app.handle();
        app.on_ready(move |_| web::load(handle.clone()))
    };
    app.run();
}

#[cfg(target_arch = "wasm32")]
mod web {
    use rune::AppHandle;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    use crate::ui::State;

    /// Fetches `kosu.bin` next to the page and swaps it in.
    pub(crate) fn load(handle: AppHandle<State>) {
        wasm_bindgen_futures::spawn_local(async move {
            let state = match fetch().await {
                Ok(bytes) => crate::decode(&bytes),
                Err(why) => State::Failed(format!("Could not load kosu.bin: {why}. {}", crate::HOW)),
            };
            handle.update(move |s, tx| {
                *s = state;
                tx.instant();
            });
        });
    }

    async fn fetch() -> Result<Vec<u8>, String> {
        let window = web_sys::window().ok_or("no window")?;
        let resp: web_sys::Response = JsFuture::from(window.fetch_with_str("kosu.bin"))
            .await
            .map_err(|e| format!("{e:?}"))?
            .dyn_into()
            .map_err(|e| format!("{e:?}"))?;
        if !resp.ok() {
            return Err(format!("HTTP {}", resp.status()));
        }
        let buf = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?).await.map_err(|e| format!("{e:?}"))?;
        Ok(js_sys::Uint8Array::new(&buf).to_vec())
    }
}
