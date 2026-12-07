[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 30 — Unified GUI Widget Primitives & Manager Search Polish (Completed — M111–M115)

Standardized desktop UI layout and interaction primitives across `chip-gui` modals, managers, right-hand inspectors, browser tree, and chrome—eliminating duplicated layout boilerplate and adding live search filtering across the Tool Library, Machine Manager, and Post Profile Inspector:

- **Shared Widget Primitives & Modal/Inspector Adoption (M111–M114):** Introduced shared reusable `chip-gui` widget primitives (`ModalShell`, `WorkholdingWizardShell`, `SplitPaneLayout`, unit-aware numeric inputs, and status/verification badges) with headless layout-stability tests and adopted them uniformly across all modals, managers, right-hand inspectors, browser tree, and app chrome.
- **Manager Live Search Filtering (M115):** Added live search filtering to the Tool Library, Machine Manager, and Post Profile Inspector.
