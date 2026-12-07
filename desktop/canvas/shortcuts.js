export function shortcutOf(event) {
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
export function isMaximizeShortcut(event) {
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
