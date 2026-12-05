use nsh_core::prelude::*;
pub fn bind(owner: Owner) {
    effect(move || {
        crate::root::shared::library_version(owner);
        crate::root::shared::data_version(owner);
        iptv_runtime::data::refresh_guide_status(&crate::wiring::runtime_owner::runtime());
    });
}
