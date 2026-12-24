//! Walks and swaps the staged guides through the Rust headless API, which can
//! forget the view commands a run recorded. `nsh test` cannot. See README.md.
//!
//!     memory BUNDLE.js keep|clear walk|swap WINDOWS ACTIONS_PER_WINDOW
//!
//! Prints the lowest memory of each window. The engine's style caches fill and
//! empty in turn, about 5 MB apart, so only the floors can be compared.
use nsh_core::{Size, prelude::*, time::Clock};
use nsh_engine::{Bundle, EngineConfig};
use nsh_testing::Headless;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::time::UNIX_EPOCH;

/// Bytes the Rust side holds. QuickJS allocates through `malloc` directly.
static LIVE: AtomicI64 = AtomicI64::new(0);
struct Counting;
// SAFETY: every call is passed to `System` unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size() as i64, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as i64, Relaxed);
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

const ROWS: usize = 12;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [bundle, mode, work, windows, actions] = args.as_slice() else {
        return Err("usage: memory BUNDLE.js keep|clear walk|swap WINDOWS ACTIONS".into());
    };
    let either = |value: &str, yes: &str, no: &str| match value {
        v if v == yes => Ok(true),
        v if v == no => Ok(false),
        v => Err(format!("{v} is neither {yes} nor {no}")),
    };
    let clear = either(mode, "clear", "keep")?;
    let swap = either(work, "swap", "walk")?;
    let number = |s: &String| s.parse::<usize>().map_err(|e| format!("{s}: {e}"));
    let (windows, actions) = (number(windows)?, number(actions)?);

    let code = std::fs::read_to_string(bundle).map_err(|e| format!("{bundle}: {e}"))?;
    let mut config = EngineConfig::new(Bundle::source(code));
    config.viewport = Size::new(px(1280.), px(1500.));
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.clock = Clock::manual(UNIX_EPOCH);
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:cinema-guide")?;
    let mut guide = "cinema";
    let mut done = 0;
    for window in 1..=windows {
        let (mut rust, mut js) = (i64::MAX, i64::MAX);
        for _ in 0..actions {
            let shown = if swap {
                guide = if guide == "cinema" { "uhf" } else { "cinema" };
                app.press(&format!("id:gallery-{guide}"))?;
                format!("id:{guide}-guide >> text:Studio 001")
            } else {
                // Down 12 rows and back up. Each key must reach the guide.
                let i = done % (2 * ROWS);
                app.press_key(if i < ROWS { "down" } else { "up" })?;
                let row = if i < ROWS { i + 1 } else { 2 * ROWS - i - 1 };
                format!("id:{guide}-guide >> text:Studio {:03}", row + 1)
            };
            if !app.screen().matches(&shown)? {
                return Err(format!("action {done}: {shown} is not on screen"));
            }
            done += 1;
            if clear {
                app.clear_commands();
            }
            // SAFETY: mallinfo2 only reads the C allocator's counters.
            let heap = unsafe { libc::mallinfo2() };
            let live = LIVE.load(Relaxed);
            rust = rust.min(live);
            js = js.min((heap.uordblks + heap.hblkhd) as i64 - live);
        }
        println!(
            "{{\"window\":{window},\"actions\":{done},\"recorded\":{},\"rustBytes\":{rust},\"jsBytes\":{js}}}",
            app.screen().commands().len(),
        );
    }
    Ok(())
}
