# Recipes for adding a feature

Use the [development map](development.md) to find the owner of the behavior
and [test stability](test-stability.md) for scenario setup. Paths below are
relative to the named crate. Use synthetic data in fixtures and test runs.

After a shell change, run the [architecture bless command](../crates/iptv-app/tests/app/architecture-data/README.md)
if a generated inventory changed. Review its diff and run the architecture
and catalog checks again without bless mode. If a ratchet increases, look
for an existing route through the owner or bring the exception to review.

For a personal layout, try the [plugin tutorial](plugin-development.md)
first. The recipes below change the application for everyone.

## Change a packaged view

1. Check which [entry point](../mixed/README.md#build-paths) renders the
   control. Plain Cargo can exercise the native fallback instead of the
   packaged TSX view. For example, inspect [the play bar](../mixed/PlayBar.tsx)
   alongside the [generated types](../mixed/native.d.ts).
2. If the frame already contains the required state, change the presentation
   and reuse its command. For a new action, define the target and decision
   in Rust. Carry the surface, mount and projection version when dispatching
   a session command. Follow the [composition rules](architecture.md#composing-rust-and-tsx-views).
3. If the exported interface changes, regenerate the declarations with
   `PATINA_WRITE_TYPES=1 ./mixed/run.sh 1` from the repository root and
   review the diff. Keep the generated declarations in sync with Rust.
4. Run `./mixed/check-bundles.sh` for desktop bindings. Exercise the actual
   host with a synthetic fixture and observe a renderer-specific control.
   Cover stale input after a window is replaced and verify the native path
   separately. See [qualification](../mixed/qualify.md) for the limits of
   portable tests.

## Add a setting

Follow [#726](https://github.com/teng-lin/patina-iptv/pull/726), which added
the off-by-default `playlists.allow_https_downgrade` switch.

1. In `iptv-settings/src/catalog/general.rs`, put the setting in the appropriate
   section with its type, default and help. The example uses
   `playlists("network", …, boolean(false), …)`. Put its typed key
   (`PLAYLISTS_ALLOW_HTTPS_DOWNGRADE`) in `iptv-settings/src/keys.rs`.
2. In `iptv-app/src/kit/settings_words.rs`, map the key to its display name.
   Add the name and help to the [message catalog](localization.md). Check
   `iptv-app/src/stores/settings_screen.rs` for destination ordering and
   `iptv-app/src/wiring/settings_offer.rs` if the setting belongs to a
   shortcut from another screen. The ordinary picker and persistence are
   driven by the catalog.
3. Read the setting where it takes effect. In the example
   `Runtime::allows_https_downgrade` in `iptv-runtime/src/playback.rs` supplies
   the policy to media playback. The host takes the resolved policy.
4. Start with `cargo test --locked -p iptv-settings --test it -- catalog`
   for the declared type, default and scope. Run the app library test
   `everything_has_a_name` for missing label mappings and `catalog_lint::`
   for missing label or help catalog rows. When a setting crosses from UI to runtime, exercise
   the action in the existing app harness. The redirect recovery case is in
   `iptv-app/tests/app/cov_data_player.rs`.

## Add a context-menu item

The All playlists checkbox in [#510](https://github.com/teng-lin/patina-iptv/pull/510)
shows how the menu lets a hidden playlist be enabled again. Follow the
current store-based route.

1. In `iptv-presentation/src/menu.rs`, add the `MenuItem` variant with
   the target identity. `TogglePlaylist(SourceId)` carries the stored ID.
2. In `iptv-app/src/stores/menu.rs`, offer it in the intended menu context
   and set enabled and checked state independently. The checkbox is
   actionable both ways. For a fixed label, use the [message catalog](localization.md).
3. Handle activation in the store. Define a port operation for work owned
   by the runtime, with its implementation in `iptv-app/src/shell/ports/menu.rs`.
   Fill cross-feature hooks at composition in `iptv-app/src/root/menu.rs`.
   `root::menu::perform` is the owner-based entry point for callers outside
   the view. The view in `iptv-app/src/shell/menu_view.rs` renders the rows.
4. For row or action coverage through the shell, use the headless app tier.
   Run the existing regression with
   `cargo test --locked -p iptv-app --features test-support --test app -- the_all_playlists_menu_checks_an_unchecked_playlist_again`.
   Use `catalog_lint::` for a missing label and `architecture::` for
   boundary violations and changed generated edges.

## Add a play-bar button

Trace **New window** from [#466](https://github.com/teng-lin/patina-iptv/pull/466).

1. Add a `Control` in `iptv-presentation/src/play_bar.rs`. In
   `iptv-presentation/src/play_bar/layout.rs`, put it in the right cluster
   and width tiers. The layout tests there cover the resulting button order
   and omissions.
2. In `iptv-app/src/root/play_bar.rs`, derive the control's availability
   from the owner's facts and dispatch its activation. `Control::NewWindow`
   calls `playback::player_windows::open_window(owner)`. Preserve the
   window's liveness checks and the existing player surface.
3. In `iptv-app/src/playback/play_bar.rs`, supply its label, stable ID and
   icon. New window uses `play-bar-new-window`. Add a [catalog row](localization.md)
   for a new label. Exhaustive matches identify missing control mappings
   at compile time, and `catalog_lint::` checks the label.
4. Start with `cargo test --locked -p iptv-presentation -- play_bar`.
   For an action that opens a window, cover the result in the desktop app
   harness, as in `iptv-app/tests/app/desktop_workflows.rs`.
   Follow [See a view change](development.md#see-a-view-change) for before
   and after images of the play bar.

## Add a page

Guide Assign shows the store and checked live port in
[#619](https://github.com/teng-lin/patina-iptv/pull/619) and its mounted
states in [#638](https://github.com/teng-lin/patina-iptv/pull/638).
The paths in these steps are in `iptv-app`.

1. Put page state and actions in `src/stores/guide_assign.rs`. Define the
   narrow runtime seam beside them (`GuideAssignPort`). Implement the
   live port in `src/shell/ports/guide_assign.rs` and a controllable fake
   in `src/stores/fakes/guide_assign.rs`.
2. In `src/library_ui/guide_assign_view.rs`, render the store's facts and
   send actions to it. Register a new view in its parent module.
3. In `src/shell/app.rs`, construct the store with its live port and mount
   the view. Register a new main-window store in `src/stores/window.rs`.
   For a cross-feature entry point, resolve the store from the caller's
   window in `root/` and decide how to handle absence there. Guide Assign
   is opened by the `open_guide_assign` hook in `src/root/menu.rs`.
   The architecture gate discovers new store, view and port files named
   for the same feature. For other layouts, see the
   [ownership records](../crates/iptv-app/tests/app/architecture-data/README.md).
4. In `src/test_support/pages.rs`, add a `State`, its name in `STATES` and
   a `PageFixture` arm. Follow `mount_guide` to create the fake, give it
   data and return the view. Mount the fixture in `tests/app/page_states.rs`;
   the Guide Assign case opens `guide-assign-matched` and changes the choice.
5. Run `cargo test --locked -p iptv-app --features test-support --test app -- page_states::`.
   The compiler checks the fixture's match arm and port implementations,
   the page test checks the name in `STATES` and mounted behavior, and
   `architecture::` checks store isolation. For a change in appearance, render the named state following
   [See a view change](development.md#see-a-view-change).

## Add a source type

Follow the Emby addition in [#763](https://github.com/teng-lin/patina-iptv/pull/763).

1. Add the draft input in `iptv-core/src/add_playlist.rs` and the persistent
   source kind and config in `iptv-providers/src/model.rs`. Keep credentials
   out of diagnostic output. Put protocol and session behavior in the
   provider adapter, as in `iptv-providers/src/emby/`.
2. Add the wizard's kind and fields in `iptv-presentation/src/wizard.rs`
   and convert `DraftSource` to `SourceConfig` in
   `iptv-runtime/src/wizard_map.rs`. Wire the picker and form through
   `iptv-app/src/library_ui/wizard_view.rs` and
   `iptv-app/src/kit/wizard_words.rs`. Use `catalog_lint::` to catch
   unregistered app-owned messages.
3. Route the new kind through `iptv-runtime/src/imports.rs` and implement
   import in `iptv-import` (see `src/emby.rs`). Add runtime playback support
   where needed, as in `iptv-runtime/src/vod/emby.rs`.
4. Check storage, archive and sync together. Emby changed
   `iptv-store-sqlite/src/codec.rs`, `src/sources.rs`, and
   `migrations/0030_emby_source.sql` in that crate. Check
   `iptv-sync/src/model.rs` for archive representation. Add a migration
   fixture when changing persisted data. The compiler's exhaustive
   matches and the SQLite migration and backup tests cover different seams.
5. Start at the runtime integration tier with a local fake provider:
   `cargo test --locked -p iptv-runtime --features test-support --test it -- emby::`.
   The scenario in `iptv-runtime/tests/it/emby.rs` covers import, playback,
   resume and reauthentication. Run the portable build when adding a kind
   and check how each host offers it.
