//! What test code in several crates shares, behind `test-support` (and in this
//! crate's own unit tests): the wait scale and a bounded `eventually`, and a
//! refused loopback endpoint.
//!
//! The clock rule for non-app tests (`docs/test-stability.md`, "Non-app
//! tests"): a time bound is either exact on a paused clock or scaled here.
//! The functions are in `iptv-net` because every crate whose tests need them
//! can reach it with a dev-dependency (`iptv-cast`, `iptv-sync`,
//! `iptv-store-sqlite`, `iptv-player-mpv` and `iptv-runtime` sit above it or
//! beside it), and the crate's own tests, the largest users, can call them
//! without a cycle. `iptv-test-headless` (a crate that must not enable this
//! feature in a normal build) reads `IPTV_TEST_WAIT_SCALE` with its own copy of
//! the same rules; a test in the app's architecture checks keeps the two
//! readers in step.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

const WAIT_SCALE: &str = "IPTV_TEST_WAIT_SCALE";

/// How often [`eventually`] looks at its condition.
const POLL: Duration = Duration::from_millis(5);

/// Parses a wait scale factor from an environment variable value or raw string.
/// Returns 1 for missing, empty, invalid, non-positive, or overflow values.
pub fn parse_wait_scale(raw: Option<&str>) -> u32 {
    raw.and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&v| v >= 1)
        .unwrap_or(1)
}

/// Factor scaling test waits and timeouts (default 1; CI sets
/// `IPTV_TEST_WAIT_SCALE=2` on macOS and Windows).
pub fn wait_scale() -> u32 {
    let var = std::env::var(WAIT_SCALE).ok();
    parse_wait_scale(var.as_deref())
}

/// Scales duration `d` by `factor` with saturation.
pub fn scale_duration_by(d: Duration, factor: u32) -> Duration {
    d.saturating_mul(factor)
}

/// Scales duration `d` by [`wait_scale`].
pub fn scaled_duration(d: Duration) -> Duration {
    scale_duration_by(d, wait_scale())
}

/// Waits, in real time, until `cond` holds, and panics naming `what` when the
/// scaled `budget` runs out. The condition is read again and again: make it
/// safe to evaluate repeatedly (read recorded state; never consume a one-shot
/// reply). Use it where a test waits on a thread or a socket outside any
/// clock it controls; on a paused Tokio clock, advance the clock instead.
#[track_caller]
pub fn eventually(what: &str, budget: Duration, cond: impl FnMut() -> bool) {
    eventually_scaled(what, budget, wait_scale(), cond);
}

/// [`eventually`] with an explicit scale factor.
#[track_caller]
pub fn eventually_scaled(
    what: &str,
    budget: Duration,
    factor: u32,
    mut cond: impl FnMut() -> bool,
) {
    let budget = scale_duration_by(budget, factor);
    let start = Instant::now();
    loop {
        if cond() {
            return;
        }
        let spent = start.elapsed();
        assert!(
            spent < budget,
            "{what} never happened in {} ms (budget {} ms after scaling by {factor})",
            spent.as_millis(),
            budget.as_millis()
        );
        std::thread::sleep(POLL.min(budget - spent));
    }
}

/// A loopback TCP endpoint that refuses connections without racing parallel
/// `127.0.0.1:0` listeners.
///
/// On Linux and Windows, keeping a bound non-listening `TcpSocket` alive
/// reserves the ephemeral port while returning `ECONNREFUSED`. On macOS (XNU),
/// a bound non-listening TCP socket drops incoming SYNs and times out instead
/// of sending RST, and binding/dropping an ephemeral listener races parallel
/// fixtures; connecting to `127.0.0.1:0` fails immediately without ever being
/// claimable by a listener.
pub struct RefusedEndpoint {
    addr: SocketAddr,
    #[cfg(not(target_os = "macos"))]
    _socket: Option<tokio::net::TcpSocket>,
}

impl RefusedEndpoint {
    pub fn unassigned_loopback() -> Self {
        Self {
            addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            #[cfg(not(target_os = "macos"))]
            _socket: None,
        }
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        Ok(self.addr)
    }
}

/// An endpoint that refuses connections for as long as it is held. Keep the
/// value alive until the connection attempt has failed; dropping it frees the
/// port.
pub fn refused_endpoint() -> RefusedEndpoint {
    #[cfg(target_os = "macos")]
    {
        RefusedEndpoint::unassigned_loopback()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
        let addr = socket.local_addr().unwrap();
        RefusedEndpoint {
            addr,
            _socket: Some(socket),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn the_scale_is_one_unless_the_value_is_a_positive_integer() {
        assert_eq!(parse_wait_scale(None), 1);
        assert_eq!(parse_wait_scale(Some("")), 1);
        assert_eq!(parse_wait_scale(Some("0")), 1);
        assert_eq!(parse_wait_scale(Some("-2")), 1);
        assert_eq!(parse_wait_scale(Some("x")), 1);
        assert_eq!(parse_wait_scale(Some(" 3 ")), 3);
        assert_eq!(
            scale_duration_by(Duration::from_secs(5), 2),
            Duration::from_secs(10)
        );
        assert_eq!(scale_duration_by(Duration::MAX, 2), Duration::MAX);
    }

    #[test]
    fn eventually_returns_once_a_condition_set_by_another_thread_holds() {
        let flag = Arc::new(AtomicBool::new(false));
        let set = flag.clone();
        let worker = std::thread::spawn(move || set.store(true, Ordering::SeqCst));
        eventually("the flag is set", Duration::from_secs(20), || {
            flag.load(Ordering::SeqCst)
        });
        worker.join().unwrap();
    }

    #[test]
    #[should_panic(expected = "the impossible never happened")]
    fn eventually_asserts_naming_what_when_the_budget_runs_out() {
        eventually_scaled("the impossible", Duration::from_millis(20), 1, || false);
    }

    #[test]
    fn eventually_scales_its_budget_before_it_gives_up() {
        let mut start = None;
        let mut looks = 0u32;
        // Anchor the clock at the first look so a preemption before the loop
        // starts cannot satisfy the 20 ms check on look 1.
        eventually_scaled("late", Duration::from_millis(10), 100, || {
            looks += 1;
            let first = *start.get_or_insert_with(Instant::now);
            looks > 1 && first.elapsed() >= Duration::from_millis(20)
        });
        assert!(looks > 1);
    }

    #[tokio::test]
    async fn a_held_refused_endpoint_keeps_its_port_from_a_rebind() {
        let held = refused_endpoint();
        let addr = held.local_addr().unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!(addr.port(), 0, "macOS refuses the unassigned port");
            return;
        }
        assert_ne!(addr.port(), 0);
        let rebind = tokio::net::TcpListener::bind(addr).await;
        assert_eq!(
            rebind.err().map(|e| e.kind()),
            Some(std::io::ErrorKind::AddrInUse)
        );
        let refused = tokio::net::TcpStream::connect(addr).await;
        assert_eq!(
            refused.err().map(|e| e.kind()),
            Some(std::io::ErrorKind::ConnectionRefused)
        );
    }
}
