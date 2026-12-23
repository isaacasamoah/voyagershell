# Native shell host

The native shell draws the canvas, an editable JavaScript view. This guide
covers how the shell recovers from a broken edit.

## What the host provides

[First-party profile files](content.md#first-party-profile-files) says which
files the host seeds into the profile, and how a later build updates them and
keeps the ones you edited.

## Build and run

The README's [Build from source](../README.md#build-from-source) section gives
the build and run commands.

## Recovering from a failed first load

The first package load can fail, for example after a bad edit. While it is
failed, a bounded background scan watches the visible JavaScript sources,
including relative imports, for changes. It stops after the first successful
load, and the shell's own watcher handles later edits. A corrected theme can
also recover a first load that depended on it.

## Status

[AGENTS.md](../AGENTS.md) gives the native shell's acceptance status, and the
README's [Build from source](../README.md#build-from-source) section names the
platform the native checks cover.
