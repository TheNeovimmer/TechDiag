---
version: 1
slug: "src-bin-techdiag-gui-rs"
primary_target: "src/bin/techdiag-gui.rs"
related_targets: []
---

# Surface brief: TechDiag GUI (src/bin/techdiag-gui.rs)

Mode: Operate. Audience: SAV technician on a client's Windows laptop (later Linux), often in bright workshop/home settings, keyboard and mouse, repeated all day. Job: scan a machine, triage what is wrong, apply safe fixes, run hardware checks, record a job, hand over a report. Constraints: egui/eframe native controls only, English default with French switch, dark + light themes, no web stack, shared Rust core with CLI/TUI. Success: a technician trusts the machine state at a glance, selects a finding and immediately sees its evidence, action, fix and guide. Untouched: all detection/fix/report logic and data contracts.

## Direction contract

THESIS: A bench triage console where the findings queue is the product and the inspector proves every claim; it refuses the decorative dashboard of same-size metric cards.

OWN-WORLD: Restrained blue-grey dark neutrals with one blue accent and semantic severity colors used only for state; system sans type in a tight 1.2 scale, dense tables and queues, full borders, 12px card radii, pill severity badges.

STORY: The technician opens the app, sets job details, scans, sees the machine verdict and severity queue, selects a finding to inspect evidence and action, applies a coded fix or opens its repair guide, records hardware test results, saves settings, and leaves with a report-ready history.

FIRST VIEWPORT: Left navigation rail; header with page title, machine context and health score; compact job strip and primary scan action; below, the severity-ordered findings queue beside a persistent inspector showing the selected finding's evidence, recommended action, related fixes and guide entry.

FORM: seed: none (pinned) "Dark console (Recommended)"

FINISH: "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"
