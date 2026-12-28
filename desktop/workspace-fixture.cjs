const fs = require("node:fs");

module.exports = function workspaceSource(
  environmentKey,
  declaration = "class",
  filename = "main.js",
) {
  const source = fs
    .readFileSync(
      process.env[environmentKey] || `${__dirname}/canvas/${filename}`,
      "utf8",
    )
    .replace(/^import [\s\S]*?;\n/gm, "")
    .replace(/^export \{[^}]+\} from [^;]+;\n/gm, "")
    .replace("export default class", declaration)
    .replace("export class", declaration)
    .replaceAll(
      "export function",
      declaration.includes("function") ? declaration : "function",
    );
  const helpers =
    filename === "main.js"
      ? [
          "arrangement-drag.js",
          "canvas-names.js",
          "creating.js",
          "naming.js",
          "readings.js",
          "shortcut-actions.js",
          "terminal-views.js",
          "voyage-menus.js",
          "worktrees.js",
          "voyage-close.js",
          "stop-session.js",
          "settings.js",
          "shortcuts.js",
          "status.js",
          "voyage-colours.js",
          "process-icons.js",
          "panels.js",
          "terminal-open.js",
          "observation.js",
          "agents.js",
          "panel-view.js",
          "navigation-view.js",
          "menu.js",
        ]
          .map((name) =>
            fs
              .readFileSync(`${__dirname}/canvas/${name}`, "utf8")
              .replace(/^import [\s\S]*?;\n/gm, "")
              .replace(/^export \{[^}]+\} from [^;]+;\n/gm, "")
              .replace(/^export /gm, ""),
          )
          .join("\n")
      : "";
  const ui =
    filename === "main.js"
      ? fs
          .readFileSync(`${__dirname}/../content/ui.js`, "utf8")
          .replace(/^import [\s\S]*?;\n/gm, "")
          .replace(/^export /gm, "")
      : "";
  const marker =
    filename === "main.js"
      ? [
          'const Marker = { new: (role, key = "", label) => ({ marker: label === undefined ? [role, key] : [role, key, label] }) };',
          'const EditorMarker = { new: (key, state) => ({ marker: ["name-editor", key, state] }) };',
          "const take_placement_notice = () => null;",
          "const voyager_unbound = () => null;",
        ].join("\n")
      : "";
  return marker + "\n" + ui + "\n" + helpers + "\n" + source;
};
