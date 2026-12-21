# The architecture gate

The architecture gate keeps each file with one owner and stops modules from
depending on each other in ways the rules forbid.

`npm run architecture:check` fails when a rule in `tests/architecture/rules.yaml` is broken in the working tree and not recorded.

## Read the result

`NEW` is a violation that `tests/architecture/known-violations.yaml` does not record. Fix the code, or record it with an owner and a reason.

## Rule kinds

`violations` in `tests/architecture/gate.cjs` defines each check kind, and `tests/architecture/rules.yaml` lists the rules.

## Module cycles

By default a Rust module counts as its top module, which is its crate and the first module name. A parent and its own child collapse into one unit, so a loop between them is invisible.

Set `children: true` on a `uses` rule to fail when a module `P` uses its direct child `C` or a module inside it, and `C` or a module inside it uses `P`.

## One home for a literal

`forbid_literal` keeps a vocabulary string in one file. A rule with `literals` reads Rust string literals after comments are removed, and a string written with escapes is not found. A rule with `terms` matches each term in any case anywhere in the text of files with its `extensions`, comments included.

## Retained Python scripts

`no-new-python-proving` is a `forbid_files` rule. Its `roots` and `exclude` patterns match across folders.

## Families

A family is one module under `app/src/families/`. It keeps its internals private and offers a few `pub(crate)` entry points in its own file. A submodule is private, and the family file re-exports what callers need, so a caller writes `families::terminal::exited` and not `families::terminal::lifecycle::exited`. Rust stops a sibling from naming a private function, field or submodule. It cannot stop a sibling from calling an entry point, because visibility can only name an ancestor module and every sibling is inside `families`. Of the plants in `families-test.cjs`, the compiler stops one, the call through the private `lifecycle` module. The gate stops the others.

| Rule                             | Fails when                                                                                                                                                |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `families-stay-apart`            | A family uses another family, or uses or is used by the `families` root.                                                                                  |
| `families-not-aliased`           | The crate root uses a `families` module, such as `pub(crate) use families::terminal as process;` in `lib.rs`.                                             |
| `families-reach-shared-only`     | A family uses a module outside `families` and the rule's `except` list, such as an alias in `client.rs`.                                                  |
| `families-no-widened-visibility` | A file directly inside `app/src/families/` writes `pub(super)` or `pub(in`. Files in a family's folder, such as `terminal/lifecycle.rs`, are not scanned. |

`pub(super)` in a family file is visible to every sibling and the compiler does not warn.

`except` on `forbid_code` lists nodes that do not count as a `to`. Each shared module needs two entries, `X` and `X::*`, because a wildcard such as `core*` would also match `core_reader` and `core_endpoint`. Add a module to the list only when two families must own a type, and then put the type in that shared module, never in `families.rs`.

The rules read edges that the observer sees. These forms stay invisible to them, and the compiler accepts all of them.

- a3 is `use crate as c;` followed by `c::families::terminal::..`.
- a4 is `self::super::terminal::..`.
- m2 is a macro in a family, which expands at the caller. A macro marked `#[macro_export]` in a family reaches the entry points through the crate root, and no rule sees that edge.
- c2 is code under `#[cfg(any(test, debug_assertions))]` that calls another family.

A crate per family would make a sibling call a Cargo error. It was declined, so these residuals stay.

## Record a violation

Record a violation under `known:` in `tests/architecture/known-violations.yaml`. A recorded entry is a debt. Adding one is a change the owner reviews.

## Report a range

`npm run architecture:delta -- <base> <head>` compares what the extractor observes at two revisions and prints what changed. It only reports. It exits 0 on any valid range and reads none of the rules.

```
npm run architecture:delta -- da16b3f 3c1e70e --format table
```

Both revisions are read with the extractor and configuration of the working tree, so a difference is never caused by a changed extractor.

Operations in the typed application contract are not observed, so "offered operations" in the report means only `offers` and `exposes` edges.

## Test the gate

Without `--rev`, the gate reads every file git does not ignore as it is on disk. It applies no git filters or line-ending conversion, which this repository does not configure.
