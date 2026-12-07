import type { KeyEvent } from "gpui-kit";

export type Shortcut =
  | { kind: "portals"; presentation: boolean }
  | { kind: "settings" }
  | { kind: "open"; key: "o" | "e" | "t" };

export function shortcutOf(event: KeyEvent): Shortcut | null {
  const { control, shift, alt, platform, function: fn } = event.modifiers;
  const chord = (control && !platform) || (platform && !control);
  const key = event.key.toLowerCase();
  if (chord && alt && key === "p")
    return { kind: "portals", presentation: shift };
  if (chord && !shift && !alt && !fn && event.key === ",")
    return { kind: "settings" };
  if (!chord || !shift || alt || fn) return null;
  return key === "o" || key === "e" || key === "t"
    ? { kind: "open", key }
    : null;
}

export function isMaximizeShortcut(event: KeyEvent): boolean {
  const { control, shift, alt, platform, function: fn } = event.modifiers;
  const key = event.key.toLowerCase();
  return (
    shift &&
    !alt &&
    !fn &&
    ((control && !platform && key === "z") ||
      (platform && !control && key === "enter"))
  );
}
