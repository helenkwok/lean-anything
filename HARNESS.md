# Harness

This is the contract a host agent follows when it formalizes a document with `lean-anything`. The agent writes Lean. The binary checks the work. A run is done only when `lean-anything gate` exits 0.

## Pipeline

1. **Ingest.** `lean-anything ingest <source> --out ingest/manifest.json`. Markdown, OMG DMN 1.6 (`.dmn`), DocLang (`.dclg`), and DoclingDocument JSON are parsed in process. A PDF or other raw office/HTML/LaTeX/XBRL/image file is converted by the optional Docling bridge (`--docling-url` / `docling-serve`, or `--docling-bin` / the `docling` CLI) and cached under `.lean-anything/cache/docling/<sha256>.dclg`. For a converted file, read `unknowns`: it lists text of the original that the conversion does not have. Convert again another way (`--docling-to json`, or a `.dclg` from another tool) before you model anything, and commit the converted file that `ingest` writes beside the manifest. Read the manifest. Do not paraphrase passage text. Quotes in Lean are copied from `text`, and `contentHash` is the SHA-256 of that quote. For a decision table, also copy rule ids, the hit policy constructor, and every numeric unary-test literal into the Lean model. When `pages`, `bbox`, `row`, or `col` are present, copy them onto `SourceSpan` if you cite geometry; they are optional and default to empty.
2. **Vocabulary and model.** One `Rule` per normative passage. Give it a stable `id`, a `RuleKind`, a `FidelityStatus`, a `PassageRef`, any `OverrideEdge`s, and `some amount` when the passage states one quantity. Define the operative condition as a `Formula` or a `Bool` built from `Amount`, so the boundary is exact.
3. **Elaborate and repair.** `lean-anything check <file> --json`. On an error, `lean-anything goals <file> --line N --column N --json` at the `by` or `decide` and `lean-anything hover` on the identifier you do not understand. Fix the Lean. Repeat. The server is `lake serve`: the project elaborates once and later queries reuse `.olean` files.
4. **Prove.** For every rule, a `NonVacuousWitness` whose formula holds on a concrete assignment (`by decide`). Then:
   - **Boundaries.** A `BoundarySuite` whose `allPass` is `by decide`, covering the stated threshold and the values immediately on each side.
   - **Conflicts.** When two rules can both apply (a prohibition and a notwithstanding permission, two approval duties above the higher threshold), a `ConflictFinding` whose `overlaps` proof shows a concrete situation.
   - **Gaps.** When the source says a case is uncovered, a `GapFinding` that cites the sentence and proves the encoding.
   - **Counterexamples.** When two stated amounts disagree, a `Counterexample` with `distinct := by decide`, fidelity `counterexample`, and a `contestable` entry in `formalization.yaml`.
   - **Custom claims.** Any extra theorem the user asked for, still without `sorry`.
   - **Cross-references.** Import `LeanAnything.CrossRef` when the source cites other sections or defines terms from each other. A `FaultWitness` proves a citation only when every reading fails. A `CircularWitness` records a cycle and uses `circular_no_topological_order`. A `CompletenessCheck` says a list is exactly the failing citations. Do not treat missing source text as a fault: `checkLocator` returns `none`, and `checkLocator_none_of_missing` is the general reason.
   - **Versions.** Import `LeanAnything.Timeline` when the source has effective dates, amendments, or a voided text. `activeVersionAt` and `clauseStatusAt` are the status on a date. An `InForceTrace` proves `rules_cite_text_in_force` and `rules_cover_text` for every date by checking `probes`. Voiding a later version restores the earlier one (`voiding_restores_prior`). Optional `formalization.yaml` expectations `require_cross_ref_fault`, `require_circular_definition`, `require_completeness_check`, and `require_in_force_trace` ask the gate for these witnesses. They default to off, so existing projects stay valid.
5. **Audit.** `lean-anything audit <project> --json`. Read `failures` before editing. A `:refine` pass closes every unaccounted quantity, comparator pair, override, missing witness, and uncited passage. Prefer modeling the item. A `dismissals` entry is allowed only with a reason a reviewer can check, and it makes the result `Contestable`.
6. **Gate.** `lean-anything gate <project> --json`. Done means status `pass` and an empty `failures` list. A `mathlib` profile runs `lake exe cache get` before `lake build --wfail`.

## Projects this harness did not create

`gate` is the contract for a project scaffolded by `init`. For any other Lake project, done means `lean-anything verify <project> --clean --json` exits 0 and you have read `unknowns`. Report what is listed there; a pass does not cover it. Do not move a project onto `LeanAnything`, edit its `lean-toolchain`, or change its dependencies to make `verify` pass unless you were asked to.

The same anti-cheating rules apply. In addition: do not delete a seeded mistake, a `.rev` pin, or a quoted source to clear a failure.

## Profiles

`formalization.yaml` `profile` is `core` or `mathlib`. `core` is the default: Lean `v4.37.0`, no Mathlib requirement, same strict Lake options. `mathlib` keeps that Lean pin and requires `mathlib` at `rev = "v4.37.0"`, with `allowNonModules = true` so the project can import Mathlib beside `LeanAnything`. Create it with `lean-anything init <dir> --name <Name> --profile mathlib`. The axiom allowlist does not grow with the profile.

## Decision tables

A DMN manifest's `decisions` list is part of the freshness check. `gate` fails when a decision id, table id, column id, or rule id is missing from Lean string literals, when a hit policy constructor is missing (`.unique`, `.first`, `.priority`, `.any`, `.collect`, `.ruleOrder`, `.outputOrder`), or when a numeric literal or comparator from a unary test or output is unaccounted for.

Model the table with `LeanAnything.Dmn`. `evaluate` implements every hit policy, including COLLECT aggregation `sum`, `count`, `min`, and `max`. Prove an overlap with `DmnOverlap`, a gap with `DmnGap` (quote and `contentHash` required), and threshold ±1 probes with `DmnBoundary`. Those three satisfy `require_conflict_check`, `require_gap_check`, and `require_boundary_suite`. Unary tests are `decide`d: `-`, comparisons, half-open intervals, `not`, `and`, and `or`. A concrete input is the witness; do not claim completeness of an infinite domain without one.

## Definition of done

- `lake build` is clean under `autoImplicit = false`, `warn.sorry = true`, and `warningAsError = true`.
- `formalization.yaml` matches the source hash and the fresh ingest.
- Every normative passage is cited, or explicitly out of scope.
- Quotes match the manifest and hashes match the quotes.
- Source quantities, comparator pairs, and override cues are accounted for in Lean terms, not only inside quotation marks.
- `#print axioms` reports only `propext`, `Classical.choice`, and `Quot.sound`.
- Every rule has a non-vacuous witness. Boundary, conflict, gap, and counterexample obligations in `expectations` are present.
- The Evidence record is the thing you show the user. Authority `KernelProved` means the kernel accepted the proofs and nothing was dismissed or marked contestable. Authority `Contestable` means the proofs are checked and a disagreement is on the record. That is a pass, not a silent failure.

## Anti-cheating

These fail `gate`, or they fail review if a scanner cannot see them:

- `sorry`, `admit`, and custom `axiom` (including `«sorry»` and `«axiom»`). `lake build` is the backstop for `sorry` that appears only after macro expansion.
- A witness whose formula is `Formula.bool true`, or a proof that is `trivial`.
- Quoting the source without using its numbers in Lean. The accounting scan ignores string literals.
- A comparator or override that appears only in a comment or a quote. Put `.gt` / `.le` / `.subjectTo` / `.notwithstanding` / `.exception` / `.deeming` / `.supersedes` in the model, on the same line as the numeral when it is a threshold.
- Listing missing text under `unread` without opening the original at that place and reading it. The reason says what is there.
- Editing the manifest or the converted file beside it. `gate` parses the converted file again and compares.
- Dropping an unaccounted `999` (or any other quantity) instead of modeling it or dismissing it in yaml.
- Treating a vacuous theorem (`True`, an equality of a term with itself that is the whole claim and is not a boundary) as the proof of a duty. Reflexive `Amount` equalities are acceptable inside a boundary suite that also proves the crossing on each side.
- Re-elaborating the whole specification through `lean --stdin` for every claim. Axiom checks import compiled modules.

`unset` formula variables do not hold. If a witness forgets an assignment, `decide` fails closed. Do not "fix" that by changing the evaluator to return zero.

## Cross-model faithfulness review

After the first gate pass, run a second pass with a different coding agent, or a fresh session that does not see the first agent's scratch notes. The reviewer:

1. Re-reads the source and the manifest, not the model's docstrings.
2. Checks each `Rule.quote` against the passage and each override quote against the cue that justified it.
3. Checks that `FidelityStatus.counterexample` and `«partial»` items are listed under `contestable` or explained in the rule description.
4. Tries to break a boundary: the value named by the source, one unit below, one unit above.
5. Runs `lean-anything gate` again. A reviewer who edits Lean still has to leave the gate green.

Disagreements that survive this pass stay in the model as `Counterexample` or `contestable` entries. They are not edited out of the source to make the authority `KernelProved`.

## Refine

`:refine` means: take the current `audit` or `gate` Evidence, and for each string in `failures` either change the Lean, change the manifest by re-ingesting an edited source, or add a reasoned dismissal. Then run `gate` again. Stop when `failures` is empty. Do not delete a failure from the report by hand. The report is rewritten by the binary.
