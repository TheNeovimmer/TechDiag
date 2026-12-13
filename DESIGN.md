# TechDiag GUI — Design System

Operate-mode desktop UI (egui) for SAV technicians. Dark-first technician
console; light theme retained. System sans type, restrained blue-grey
neutrals, one blue accent, semantic severity colors used only for state.

## Color tokens

| Token | Dark | Light |
|---|---|---|
| bg | `#0B1118` | `#E8ECF2` |
| rail | `#0D1522` | `#DFE6EF` |
| card | `#131D2B` | `#FFFFFF` |
| border | `#2A3952` | `#C4CFDD` |
| text | `#E8EEF6` | `#16233A` |
| muted | `#9AADC4` | `#54667E` |
| accent | `#3B82F6` | `#2563EB` |
| accent_soft | `#162B4A` | `#DBE7F5` |

Severity (state only, both themes): critical `#E53E2E`, high `#E87A1D`,
medium `#D9A40F`, low `#3B82F6`, info `#7D8FA8`.
Health: green `#3FB950` (≥80), amber `#D9A40F` (≥50), red `#E53E2E` (<50).

## Typography

One family (egui default sans). Fixed scale: page heading 22px,
section 15–16px strong, body 14.5px, badges/captions 11–13px.
No display faces in UI labels. Buttons 14.5px medium.

## Layout & spacing

- Left rail 204px (brand, nav, theme toggle, reports shortcut, version).
- Header: page title + machine context, health score right-aligned.
- Content: job strip → primary actions → verdict strip → master–detail
  workbench (findings queue | inspector).
- Spacing: generous separation between sections, tighter inside groups;
  more space above headings than below. Card radius 12px, controls 8px.
- Elevation: full 1px borders only (no shadows under borders).

## Components

- **Severity badge** — filled pill, white bold text, state color only.
- **Findings queue** — severity-ordered rows: badge + title, muted mono
  finding code below, divider between rows; selected row accent-filled.
- **Inspector** — framed panel: badge+code, title, evidence, recommended
  action in accent, then stacked actions (repair guide, coded fixes).
- **Verdict strip** — health word + segmented bar + severity counts +
  machine facts on one line (no metric-card grid).
- **Primary button** — accent fill, white strong text (scan).
- **Tables/grids** — fixes catalog, hardware tests, history: header row
  in muted text, aligned columns, row separators.
- **Safety frame** — repair-guide safety steps in accent_soft tint.

## States

Hover: border brightens to accent. Selected: accent fill. Loading:
spinner in header/actions + disabled scan. Empty: teaching empty state
with the primary action. Error/failure: red status text in status bar.
All interactive elements are standard egui controls.

## Accessibility notes

Body text ≥4.5:1 on its surface in both themes; large text ≥3:1.
Severity is never color-alone (badge text labels every state).
Keyboard: standard egui navigation; minimum window 900×560.
