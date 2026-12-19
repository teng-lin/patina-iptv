//! Store operations that enforce parental credentials and grants.

use super::{Services, Store, StoreError};
use crate::error::SETTINGS_LOCKED_REASON;
use crate::parental::gate::{Error, Snapshot, now_ms, policy_settings};
use iptv_core::parental::{ContentKind, Pin, Target};
use iptv_library::SourceId;
use iptv_providers::model::SourceConfig;
use iptv_store_sqlite::parental::ParentalCredential;
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub(crate) struct ParentalRepo {
    pub(super) services: Services,
}

pub(crate) struct CatalogAccess {
    pub has_pin: bool,
    pub blocked: Vec<Target>,
    pub ancestry: BTreeMap<Target, Vec<Target>>,
    pub names: BTreeMap<Target, String>,
}

pub(crate) struct TargetAccess {
    pub target: Target,
    pub parents: Vec<Target>,
    pub blocked: Vec<(Target, bool)>,
}

pub(crate) struct TargetAccessSnapshot {
    pub has_pin: bool,
    pub entries: Vec<TargetAccess>,
    pub guide_blocked: bool,
}

/// The PBKDF2-SHA256 cost of the PIN and recovery-code verifiers. Every hash
/// goes through [`pin_hash::COST`]; the module's private field means no caller
/// can hash at a cost of its own, so the checks below see the cost callers use.
mod pin_hash {
    #[derive(Clone, Copy)]
    pub(super) struct Cost(u32);

    impl Cost {
        pub(super) fn hash(self, secret: &[u8], salt: &[u8]) -> [u8; 32] {
            let mut out = [0; 32];
            pbkdf2::pbkdf2_hmac::<sha2::Sha256>(secret, salt, self.0, &mut out);
            out
        }

        #[cfg(test)]
        pub(super) const fn iterations(self) -> u32 {
            self.0
        }
    }

    /// The cost in every shipped build. A stored verifier records no cost, so
    /// changing this locks out every PIN already set.
    #[cfg_attr(
        all(feature = "test-pin-cost", not(test)),
        expect(dead_code, reason = "a test-support build hashes at the test cost")
    )]
    pub(super) const SHIPPED: Cost = Cost(210_000);

    /// The cost in test builds only: unit tests (`cfg(test)`) and the
    /// `test-pin-cost` feature, which `test-support` turns on and no shipped
    /// build can (`tools/ci/shipped-features.py`). In a debug build under load
    /// the real cost took 6–33 s per hash (docs/test-stability.md category 6);
    /// 1,000 rounds still run the whole PBKDF2 loop, in about 3 ms.
    #[cfg(any(test, feature = "test-pin-cost"))]
    pub(super) const COST: Cost = Cost(1_000);
    #[cfg(not(any(test, feature = "test-pin-cost")))]
    pub(super) const COST: Cost = SHIPPED;

    // Every build without the test cost (all shipped ones) hashes at the real
    // cost: this reads the cost every caller hashes with.
    #[cfg(not(any(test, feature = "test-pin-cost")))]
    const _: () = assert!(COST.0 == 210_000);
}

fn verify(store: &mut Store, secret: &[u8], recovery: bool, now: i64) -> Result<(), Error> {
    let mut record = store
        .parental_credential()
        .map_err(|_| Error::Storage)?
        .ok_or(Error::NoPin)?;
    if record.retry_after > now {
        return Err(Error::RetryAfter((record.retry_after - now) as u64));
    }
    let digest = Zeroizing::new(pin_hash::COST.hash(secret, &record.salt));
    let expected = if recovery {
        &record.recovery_verifier
    } else {
        &record.verifier
    };
    if bool::from(digest.as_slice().ct_eq(expected)) {
        record.failures = 0;
        record.retry_after = 0;
        store
            .set_parental_credential(&record)
            .map_err(|_| Error::Storage)?;
        Ok(())
    } else {
        record.failures = record.failures.saturating_add(1);
        if record.failures >= 5 {
            record.retry_after = now.saturating_add(
                30_i64.saturating_mul(1_i64 << record.failures.saturating_sub(5).min(7)),
            );
        }
        store
            .set_parental_credential(&record)
            .map_err(|_| Error::Storage)?;
        Err(Error::Incorrect)
    }
}

fn replace_pin(
    store: &mut Store,
    new: &Pin,
    entropy: crate::ports::Entropy,
) -> Result<Zeroizing<String>, Error> {
    if !new.valid() {
        return Err(Error::InvalidPin);
    }
    let mut salt = [0; 16];
    let mut recovery = Zeroizing::new([0; 16]);
    entropy(&mut salt).map_err(|_| Error::Storage)?;
    entropy(recovery.as_mut()).map_err(|_| Error::Storage)?;
    let code = Zeroizing::new(
        recovery
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
    );
    let record = ParentalCredential {
        salt,
        verifier: pin_hash::COST.hash(new.bytes(), &salt),
        recovery_verifier: pin_hash::COST.hash(code.as_bytes(), &salt),
        failures: 0,
        retry_after: 0,
    };
    store
        .set_parental_credential(&record)
        .map_err(|_| Error::Storage)?;
    Ok(code)
}

impl ParentalRepo {
    pub(crate) async fn catalog(&self) -> Result<CatalogAccess, StoreError> {
        self.services
            .read(|store| {
                store.read_snapshot(|store| {
                    let blocked = store.parental_blocks()?;
                    let mut names = BTreeMap::new();
                    for target in &blocked {
                        if let Some(name) = store.parental_name(target)? {
                            names.insert(target.clone(), name);
                        }
                    }
                    Ok(CatalogAccess {
                        has_pin: store.parental_credential()?.is_some(),
                        blocked,
                        ancestry: store.parental_memberships()?,
                        names,
                    })
                })
            })
            .await
    }

    pub(crate) async fn targets(
        self,
        targets: Vec<Target>,
        guide_channel: Option<Target>,
    ) -> Result<TargetAccessSnapshot, StoreError> {
        self.services
            .read(move |store| {
                store.read_snapshot(|store| {
                    let mut entries = Vec::new();
                    for target in targets {
                        let mut parents = store.parental_ancestors(&target)?;
                        parents.sort_unstable();
                        parents.dedup();
                        let blocked = std::iter::once(&target)
                            .chain(parents.iter())
                            .map(|candidate| {
                                Ok((candidate.clone(), store.parental_target_blocked(candidate)?))
                            })
                            .collect::<Result<_, StoreError>>()?;
                        entries.push(TargetAccess {
                            target,
                            parents,
                            blocked,
                        });
                    }
                    let guide_blocked = match guide_channel {
                        Some(channel) => {
                            store.guide_channel_blocked(SourceId(channel.source), &channel.id)?
                        }
                        None => false,
                    };
                    Ok(TargetAccessSnapshot {
                        has_pin: store.parental_credential()?.is_some(),
                        entries,
                        guide_blocked,
                    })
                })
            })
            .await
    }

    pub(crate) async fn verify_pin(
        self,
        pin: Pin,
        epoch: Arc<AtomicU64>,
        expected: u64,
        now: i64,
    ) -> Result<(), Error> {
        self.services
            .call(move |store| {
                // Always record durable failed-attempt accounting even if an
                // epoch changed while this verification was queued.
                let verified = verify(store, pin.bytes(), false, now);
                if verified.is_ok() && epoch.load(Ordering::SeqCst) != expected {
                    return Ok(Err(Error::Locked));
                }
                Ok(verified)
            })
            .await
            .map_err(|_| Error::Storage)?
    }

    pub(crate) async fn change_pin(
        self,
        old: Option<Pin>,
        new: Pin,
        epoch: Arc<AtomicU64>,
        now: i64,
    ) -> Result<Zeroizing<String>, Error> {
        let entropy = self.services.ports().entropy;
        self.services
            .call(move |store| {
                let result = (|| {
                    if store
                        .parental_credential()
                        .map_err(|_| Error::Storage)?
                        .is_some()
                    {
                        verify(
                            store,
                            old.as_ref().ok_or(Error::Locked)?.bytes(),
                            false,
                            now,
                        )?;
                    }
                    replace_pin(store, &new, entropy)
                })();
                if result.is_ok() {
                    epoch.fetch_add(1, Ordering::SeqCst);
                }
                Ok(result)
            })
            .await
            .map_err(|_| Error::Storage)?
    }

    pub(crate) async fn recover_pin(
        self,
        recovery: Zeroizing<String>,
        new: Pin,
        epoch: Arc<AtomicU64>,
        now: i64,
    ) -> Result<Zeroizing<String>, Error> {
        let entropy = self.services.ports().entropy;
        self.services
            .call(move |store| {
                let result = verify(store, recovery.trim().as_bytes(), true, now)
                    .and_then(|()| replace_pin(store, &new, entropy));
                if result.is_ok() {
                    epoch.fetch_add(1, Ordering::SeqCst);
                }
                Ok(result)
            })
            .await
            .map_err(|_| Error::Storage)?
    }

    pub(crate) async fn set_blocked(
        self,
        target: Target,
        blocked: bool,
        access: Snapshot,
    ) -> Result<(), StoreError> {
        self.services
            .call(move |store| {
                Self::require_admin(store, &access)?;
                store.set_parental_blocked(&target, blocked)
            })
            .await
    }

    pub(crate) fn settings_write_allowed(
        has_pin: bool,
        snapshot: &Snapshot,
        settings: &iptv_settings::Settings,
    ) -> bool {
        let policy = policy_settings(settings);
        if !policy.settings {
            return true;
        }
        if policy != snapshot.access.policy || !snapshot.policy_current() {
            return false;
        }
        !has_pin || snapshot.settings_grant_current()
    }

    pub(crate) fn require_settings_write(
        store: &Store,
        snapshot: &Snapshot,
        settings: &iptv_settings::Settings,
    ) -> Result<(), StoreError> {
        let policy = policy_settings(settings);
        if !policy.settings {
            return Ok(());
        }
        if policy != snapshot.access.policy || !snapshot.policy_current() {
            return Err(settings_locked());
        }
        Self::require_admin(store, snapshot)
    }

    #[cfg(all(test, feature = "native"))]
    pub(crate) fn verify(
        store: &mut Store,
        secret: &[u8],
        recovery: bool,
        now: i64,
    ) -> Result<(), Error> {
        verify(store, secret, recovery, now)
    }

    #[cfg(all(test, feature = "native"))]
    pub(crate) fn replace_pin(
        store: &mut Store,
        new: &Pin,
        entropy: crate::ports::Entropy,
    ) -> Result<Zeroizing<String>, Error> {
        replace_pin(store, new, entropy)
    }

    pub(crate) fn inspection_dependencies(
        store: &Store,
        snapshot: &Snapshot,
        key: &iptv_library::inspection::ChannelRef,
    ) -> Result<Vec<Target>, StoreError> {
        if !snapshot.access.policy.protects(ContentKind::Live) {
            return Ok(Vec::new());
        }
        let target = Target::live(key.source.0, key.content.as_str());
        let mut blocked = Vec::new();
        for candidate in std::iter::once(target.clone()).chain(store.parental_ancestors(&target)?) {
            if store.parental_target_blocked(&candidate)? {
                blocked.push(candidate);
            }
        }
        if blocked.is_empty() {
            return Ok(Vec::new());
        }
        if snapshot.access.granted(&target, now_ms()) {
            Ok(vec![target])
        } else {
            Ok(blocked)
        }
    }

    pub(crate) fn require_admin(store: &Store, snapshot: &Snapshot) -> Result<(), StoreError> {
        if store.parental_credential()?.is_none() || snapshot.settings_grant_current() {
            Ok(())
        } else {
            Err(settings_locked())
        }
    }

    pub(crate) fn import_allowed(
        store: &Store,
        stored: Option<SourceId>,
        config: &SourceConfig,
        edit: bool,
        snapshot: &Snapshot,
    ) -> Result<bool, StoreError> {
        let same = stored
            .map(|id| store.source(id))
            .transpose()?
            .flatten()
            .is_some_and(|stored| stored.source.config == *config);
        if same && !edit {
            Ok(true)
        } else {
            Ok(store.parental_credential()?.is_none() || snapshot.settings_grant_current())
        }
    }

    pub(crate) async fn import_allowed_for(
        self,
        stored: Option<SourceId>,
        config: SourceConfig,
        edit: bool,
        snapshot: Snapshot,
    ) -> Result<bool, StoreError> {
        self.services
            .read(move |store| Self::import_allowed(store, stored, &config, edit, &snapshot))
            .await
    }

    pub(crate) fn require_group_edit(
        store: &Store,
        group: crate::model::CustomGroupId,
        snapshot: &Snapshot,
    ) -> Result<(), StoreError> {
        if store.parental_custom_group_blocked(group)? && !snapshot.settings_grant_current() {
            Err(settings_locked())
        } else {
            Ok(())
        }
    }

    pub(crate) fn native_allowed(
        store: &Store,
        target: &Target,
        snapshot: &Snapshot,
    ) -> Result<bool, StoreError> {
        Ok(Self::native_grants(store, target, snapshot)?.is_some())
    }

    pub(crate) fn native_grants(
        store: &Store,
        target: &Target,
        snapshot: &Snapshot,
    ) -> Result<Option<Vec<Target>>, StoreError> {
        if !snapshot.inspection_current(&[]) {
            return Ok(None);
        }
        if !snapshot.access.policy.protects(target.kind) {
            return Ok(Some(Vec::new()));
        }
        let blocked = store.parental_target_blocked(target)?;
        let mut blocked_parents = Vec::new();
        for parent in store.parental_ancestors(target)? {
            if store.parental_target_blocked(&parent)? {
                blocked_parents.push(parent);
            }
        }
        if !blocked && snapshot.playback_current(target, &blocked_parents) {
            return Ok(Some(blocked_parents));
        }
        Ok(snapshot
            .playback_current(target, std::slice::from_ref(target))
            .then(|| vec![target.clone()]))
    }
}

fn settings_locked() -> StoreError {
    StoreError::Unavailable(SETTINGS_LOCKED_REASON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The synthetic PIN 2468 with salt 0x63 at the shipped cost: the bytes a
    /// production build stores (vector from Python's `hashlib.pbkdf2_hmac`).
    #[test]
    fn the_shipped_pin_hash_is_pbkdf2_sha256_at_210000_iterations() {
        assert_eq!(pin_hash::SHIPPED.iterations(), 210_000);
        assert_eq!(
            pin_hash::SHIPPED.hash(b"2468", &[0x63; 16]),
            [
                108, 253, 222, 238, 40, 38, 77, 8, 100, 135, 138, 42, 133, 48, 171, 236, 123, 169,
                134, 85, 199, 28, 212, 46, 152, 192, 13, 230, 58, 195, 156, 119,
            ]
        );
    }

    /// The same PIN at the test cost: the verifier the app scenarios seed
    /// (`tests/app/parental.rs`, `pin_2468`).
    #[test]
    fn test_builds_hash_at_1000_iterations() {
        assert_eq!(pin_hash::COST.iterations(), 1_000);
        assert_eq!(
            pin_hash::COST.hash(b"2468", &[0x63; 16]),
            [
                120, 241, 46, 40, 84, 55, 24, 86, 77, 157, 82, 97, 193, 26, 63, 9, 41, 97, 145, 11,
                62, 176, 229, 114, 236, 187, 116, 138, 103, 185, 16, 195,
            ]
        );
    }
}
