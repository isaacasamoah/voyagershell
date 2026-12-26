# Direct workspace arrangement

This guide covers how a person drags, reorders and splits Vessels.

## Moves and reorders

A Vessel move stays inside one arrangement, a Fleet or a Voyage's Portal
column, and changes its split tree. The placement, content and Core terminal
identities stay the same.

## Dragging

Release sends the typed move only while the destination, the selected Voyage
and Fleet and the workspace revision still match those at the start of the
drag. The native capture component in `desktop/src/arrangement.rs` owns no
layout and starts no process.

## Splits, maximize and shortcuts

Hover over a Vessel to show four controls at the top right of its title bar.
They split it side by side, split it above and below, maximize or restore it,
and close its view. The Vessel's menu offers the same choices, and Rename.
When the Vessel is the only one shown, the maximize control is disabled and
the menu leaves it out. A
split opens the creation menu, where the person chooses what fills the new
space.

The keyboard gives the same actions:

- Ctrl+Shift+O splits the focused Vessel side by side, and Ctrl+Shift+E splits
  it above and below.
- Ctrl+Shift+T opens the creation menu for a new Fleet.
- Ctrl+Shift+Z maximizes or restores the focused Vessel.

The platform modifier may replace Ctrl. With the platform modifier, maximize is
Shift+Enter instead of Shift+Z.

## How it is checked

The native `splits-and-arrangements` journey checks part of this behaviour, and
`voyager-verification journeys` lists its cases. [The verification
guide](../tests/native/README.md) describes how to run it.
