//! Observer of the address answers the DNS server hands its clients — the
//! `dns.nftset` hook. The hook's work may block (the nftables netlink add
//! waits for its ack), so it is packaged as a [`PendingHook`] the caller
//! runs off the receive loop and finishes before the answer is sent — a
//! firewall set it fills is current before the client can connect.

use std::net::IpAddr;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use crate::Resolver;

pub trait AnswerHook: Send + Sync {
    fn on_answer(&self, domain: &str, ip: IpAddr, ttl: Duration);
}

static HOOK: RwLock<Option<Arc<dyn AnswerHook>>> = RwLock::new(None);

/// Install (or with `None` remove) the process-wide answer hook.
pub fn install(hook: Option<Arc<dyn AnswerHook>>) {
    *HOOK.write().unwrap_or_else(PoisonError::into_inner) = hook;
}

/// One deferred `on_answer` call: the hook and the `(domain, ip, ttl)`
/// triple it observes. `Send + 'static` so receive loops can hand it to
/// `tokio::task::spawn_blocking` along with the send it must precede.
pub struct PendingHook {
    hook: Arc<dyn AnswerHook>,
    domain: String,
    ip: IpAddr,
    ttl: Duration,
}

impl PendingHook {
    /// Run the hook. May block on a netlink ack — never on a runtime
    /// thread; async contexts use `run_blocking` instead.
    pub fn run(self) {
        // A panicking hook must not kill the worker or cost the answer
        // it rode in with: the caller still sends after this returns —
        // ordering bends in the pathological case, losing answers must
        // not.
        let this = self;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            this.hook.on_answer(&this.domain, this.ip, this.ttl);
        }))
        .is_err()
        {
            tracing::error!("dns answer hook panicked");
        }
    }
}

impl std::fmt::Debug for PendingHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingHook")
            .field("domain", &self.domain)
            .field("ip", &self.ip)
            .field("ttl", &self.ttl)
            .finish_non_exhaustive()
    }
}

/// `work.run()` on the blocking pool — the async-context form for spawned
/// query tasks, where running inline would park the runtime worker. The
/// caller keeps ordering by awaiting this before sending the answer.
pub(crate) async fn run_blocking(
    work: PendingHook,
    charge: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
) {
    // A JoinError means the blocking task died; `run` already catches a
    // hook panic, so this is pathological — the answer must go out
    // anyway.
    // Cancellation drops only the async waiter. The blocking work retains
    // the query's charge until it actually finishes, including on timeout.
    let _ = tokio::task::spawn_blocking(move || {
        let _charge = charge;
        work.run();
    })
    .await;
}

/// The hook call for this answer, packaged to run later — `None` when no
/// hook is installed (the cheap common case). Fake-IP answers are
/// skipped: the firewall intercepts the fake range as a whole.
pub(crate) fn pending(
    resolver: &Resolver,
    domain: &str,
    ip: IpAddr,
    ttl: Duration,
) -> Option<PendingHook> {
    let hook = HOOK
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()?;
    if resolver.is_fake_ip(ip) {
        return None;
    }
    Some(PendingHook {
        hook,
        domain: domain.into(),
        ip,
        ttl,
    })
}
