//! Resume an explicitly offered movie without borrowing the browser's focus,
//! loading its screen or canceling another window's catalog read.
use super::*;

impl VodStore {
    pub(crate) fn catalog_allowed(self, key: &Key) -> bool {
        self.is_live()
            && !self.is_open()
            && key.kind == Kind::Movie
            && self.deps().is_some_and(|deps| {
                deps.port.parental_allowed(key) && !deps.port.parental_explicitly_blocked(key)
            })
    }

    pub(crate) fn play_catalog(self, key: Key, current: Rc<dyn Fn() -> bool>) -> bool {
        let Some(deps) = self.deps() else {
            return false;
        };
        if !current() || !self.catalog_allowed(&key) {
            return false;
        }
        let generation = self.begin_authorization();
        let intent = self.authorization_intent();
        let valid = move || {
            self.is_live()
                && self.authorization_intent() == intent
                && self.screen.with_untracked(|s| s.generation == generation)
                && current()
        };
        let prompt = Rc::clone(&deps.hooks.request_parental);
        prompt(
            Target::vod(&key),
            Box::new(valid.clone()),
            Box::new(move || {
                if !valid() {
                    return;
                }
                let tasks = Rc::clone(&deps.tasks);
                tasks.spawn(Box::pin(async move {
                    if !valid() {
                        return;
                    }
                    let Ok(details) = deps.port.vod_details(key.clone()).await else {
                        return;
                    };
                    if !valid() || details.item.key != key {
                        return;
                    }
                    let incarnation = details.incarnation.clone();
                    let Ok((playing, source)) =
                        deps.port.vod_play(details, key.clone(), false).await
                    else {
                        return;
                    };
                    if valid()
                        && playing.key == key
                        && playing.details.incarnation == incarnation
                        && deps
                            .port
                            .reserve_viewing(self.surface, SourceId(key.source))
                    {
                        (deps.hooks.play_vod)(playing, source, true);
                    }
                }));
            }),
        );
        true
    }
}
