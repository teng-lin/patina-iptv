# Documentation map

Start with the [project README](../README.md) for installation, supported
platforms and synthetic development setup. Each document below owns its topic;
link to it instead of repeating it.

| Need | Source of truth |
|---|---|
| Build a first plugin with a coding agent | [Movies tutorial](plugin-development.md) · [Screen SDK and provider reference](../tools/screen-sdk/README.md) · [Sports layouts](../mixed/README.md#try-a-sports-layout-on-linux) |
| Reuse NSH and SDK helpers, services and themes in a plugin | [SDK primitives](sdk-primitives.md) · [Recipes](../tools/screen-sdk/kit/RECIPES.md) |
| Extension boundaries, lifecycle lessons and the eight change-cost questions | [100-wave campaign review](plans/2026-12-23-extension-campaign.md) · [Back experiment](plans/2026-12-23-back-ownership-experiment.md) |
| Decision ownership, refactoring scorecard, dependency rules, shell, runtime contract and playback | [Architecture](architecture.md) |
| Ownership across waits, cancellation and replacement | [Async ownership contracts](async-ownership.md) |
| Desktop window ownership, Settings synchronization and lifecycle contracts | [Window symmetry](window-symmetry.md) |
| Architectural outcomes, tradeoffs and measurements | [Phase 12 assessment](plans/2026-12-15-phase-12-campaign-assessment.md) |
| TSX migration findings, coupling measurements and tradeoffs | [74-wave assessment](plans/2026-12-22-tsx-campaign-assessment.md) |
| Native view retirement, remaining callers and lifecycle checks | [Renderer retirement](plans/2026-12-22-renderer-retirement.md) |
| Deciding which dependencies to change and how to measure their cost | [Structural coupling assessment](plans/2026-12-22-structural-coupling-cost.md) |
| Packaged UI, native fallback and release qualification | [Build paths](../mixed/README.md) · [Rollout](../mixed/rollout.md) · [Qualification](../mixed/qualify.md) |
| Workflow decisions, experiments and historical queue | [Detailed plan](plans/2026-12-14-workflow-coupling-detailed-plan.md) |
| Subsystem owners, checks and the NSH pin | [Development](development.md), [contribution policy](../CONTRIBUTING.md) |
| Worked examples for settings, menus, play-bar buttons, pages and source types | [Feature recipes](recipes.md) |
| Choosing, watching and returning on every input | [Interaction contract](interaction.md) |
| Comparing keyboard, remote, pointer and touch | [Default interaction reference](interaction-reference.md) |
| Evaluating a new layout | [Priority journeys](priority-journeys.md) · [Viewer task bank](viewer-journeys.md) |
| Platform capabilities, limits and casting | [Platform support](platform-support.md) |
| Android, iOS, accessibility and performance verification | [Testing](testing.md) |
| Writing flake-free tests, wait patterns and boundary delays | [Test stability](test-stability.md) · [Helpers](test-helper-catalog.md) · [Audit and evidence](test-stability-audit.md) |
| Sports matching fixtures, grammar labels and collision regeneration | [Sports matching corpus](sports-matching-corpus.md) |
| Sports channel mappings, local model assistance and resolver rules | [Channel resolvers](../tools/resolvers/README.md) |
| CI selection and required checks | [Validation tiers](ci.md) |
| Publishing, signing, updates, store submission and privacy disclosures | [Release runbook](release.md) |
| Encryption, backups and trust boundaries | [Security model](security.md), [vulnerability reporting](../SECURITY.md) |
| App-only VPN controls and proposed profile setup | [VPN plan](plans/2026-12-13-app-vpn.md) |
| Interface languages and translation | [Localization](localization.md) |

Subsystem ownership means responsibility for its contract and regression
evidence. The [development map](development.md) identifies the code boundary.
Before handing off, record the candidate commit, targeted checks, unresolved
device limitations and any data migration or rollback constraints in the change
description.
