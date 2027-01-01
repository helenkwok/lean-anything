---
name: lean-anything
description: >
  Formalize a spec, policy, statute, paper, or other document into a verified
  Lean 4 model by driving the lean-anything CLI or MCP server. Use when
  ingesting a source, repairing Lean diagnostics and goals, closing
  faithfulness or coverage gaps, or running audit and gate. Also use to check
  any existing Lean 4 / Lake project (build, axioms, tests, seeded mistakes,
  quotes, kernels) or to find Lean version drift between projects.
---

# lean-anything

You are the language model. `lean-anything` is the deterministic harness. Do not call an LLM API from the project, and do not shell out to `lean --stdin` with the whole specification for each claim.

Read `HARNESS.md` before the first edit. The run is finished only when `lean-anything gate <project> --json` exits 0.

## Which command

- The project has `formalization.yaml`, or you are formalizing a new document: follow the loop below and finish with `gate`.
- Any other Lean project: `lean-anything verify <project> --clean --json`. It needs no configuration and does not write to the project. Fix what is in `result.failures`, then report `unknowns` to the user. Add `--kernels` before a release (Lean 4.35+), and `--sources <yaml>` when rule records quote documents.
- Several projects: `lean-anything projects <folder>` first. `drift` lists projects whose dependency pins another Lean version.

## Setup

From the repo (or after `cargo install --path .`):

```bash
lean-anything init <dir> --name <PascalOrKebab> --lean-lib <path-to-lean/LeanAnything>
# mathematics that needs Mathlib:
lean-anything init <dir> --name <PascalOrKebab> --profile mathlib --lean-lib <path-to-lean/LeanAnything>
```

The scaffold pins `leanprover/lean4:v4.37.0` and Lake options `autoImplicit = false`, `warn.sorry = true`, `warningAsError = true`. `--profile mathlib` also requires `mathlib` at `v4.37.0` and sets `allowNonModules = true`. `gate` runs `lake exe cache get` before the build. If LeanAnything is not found, pass `--lean-lib`. The default profile is `core` and must not require Mathlib.

## Loop

1. Put the source at the path in `formalization.yaml` (`source`). Run:

   ```bash
   lean-anything ingest <source> --out <manifest> --json
   ```

   Markdown, `.dmn` (OMG DMN 1.6), `.dclg` (DocLang), and DoclingDocument JSON are parsed natively. For a PDF, Office file, HTML, LaTeX, XBRL, or image, either pass a pre-converted `.dclg` / DoclingDocument JSON, or let ingest call Docling:

   ```bash
   lean-anything ingest policy.pdf --out ingest/manifest.json --json \
     --docling-url http://127.0.0.1:5001
   # or: --docling-bin docling
   # or: --converter docling   # also when `docling` is already on PATH
   ```

   Unchanged bytes are served from `.lean-anything/cache/docling/<sha256>.dclg` (or `.json` with `--docling-to json`) and Docling is not run again. If neither backend is configured, the Evidence `limitations` say how to install `docling`, point at `docling-serve`, or pass `.dclg` / JSON yourself.

   You can also run Docling's MCP server next to this one (`uvx --from=docling-mcp docling-mcp-server --transport stdio`). Docling converts the raw file; then call this server's `ingest` tool on the `.dclg` or DoclingDocument JSON it wrote.

   Trust the manifest's passage ids, `text`, quantities, comparators, and overrides. A `.dmn` source also has `decisions`: ids, hit policy, columns, rules, and parsed unary tests, each with a line span and `sha256`. For DocLang and DoclingDocument passages, also trust `section_path`, `pages`, `bbox` (`x0`,`y0`,`x1`,`y1`,`coord_origin`), `row`/`col` on table cells, and `formula` (the raw formula text). Re-run ingest after every source edit. `gate` fails when the manifest hash or the decision list is stale. A raw file that went through Docling is checked three ways: the SHA-256 of its bytes, a second parse of the converted file kept beside the manifest, and a second reading of the original without Docling. Native Markdown, `.dmn`, `.dclg`, and DoclingDocument JSON are re-parsed.

2. Import `LeanAnything`. For each normative passage, add a `Rule` whose `ref.quote` is exactly `text` and whose `ref.contentHash` is the SHA-256 hex of that quote (no `sha256:` prefix). Map cues:

   | Source | Lean |
   | --- | --- |
   | must, shall, require | `RuleKind.duty` |
   | prohibit | `RuleKind.prohibition` |
   | permitted, may (when it grants) | `RuleKind.permission` or `RuleKind.power` |
   | threshold, cap, rate | `RuleKind.definition` plus the operative rule |
   | exempt | `RuleKind.exemption` |
   | deduction, penalty | `RuleKind.penalty` |
   | applies to | `RuleKind.applicationGate` |
   | limits (a saving clause) | `RuleKind.saving` |
   | notwithstanding | `OverrideKind.notwithstanding` |
   | subject to | `OverrideKind.subjectTo` |
   | except, unless, exception | `OverrideKind.exception` |
   | deemed | `OverrideKind.deeming` |
   | supersedes | `OverrideKind.supersedes` |

   Amounts are `Amount.ofInt` or `Amount.ratio num den`. Do not use `Rat` division inside a `decide` proof; it does not reduce. `Amount.toRat` is available outside proofs.

3. Repair with the persistent server. Lines and columns are 1-based.

   ```bash
   lean-anything check <file> --json
   lean-anything goals <file> --line <n> --column <n> --json
   lean-anything hover <file> --line <n> --column <n> --json
   ```

   `plain_goal.rendered` is the tactic state. A null goal means the cursor is not on a tactic. `check` on a directory runs `lake build --wfail`. If the server cannot start, `check` falls back to `lake env lean` and says so in `limitations`.

4. Prove with `decide`:

   - `NonVacuousWitness` for every rule id (`witness "<id>" "<why>" <formula> <assignments> (by decide)`).
   - `BoundarySuite` with the threshold, one unit under, and one unit over, on a single line each so accounting can see `.gt` / `.le` / `.eq` next to the numeral.
   - `ConflictFinding` when two rules overlap.
   - `GapFinding` when the source names a hole.
   - `Counterexample` when two amounts in the source disagree. Set fidelity to `counterexample` and add a `contestable` entry.
   - For citations and defined terms, import `LeanAnything.CrossRef`. Prove a `FaultWitness` only when every reading fails. An ambiguous citation with one successful reading is not a fault. A `CircularWitness` uses `circular_no_topological_order`. A `CompletenessCheck` shows the failing citations are exactly a given list. If the text is missing, `checkLocator` returns no fault.
   - For amendments and effective dates, import `LeanAnything.Timeline`. `activeVersionAt` and `clauseStatusAt` resolve a date. Voiding a later version restores the previous one. An `InForceTrace` proves `rules_cite_text_in_force` and `rules_cover_text` on every date from the finite regime probes. Set `require_cross_ref_fault`, `require_circular_definition`, `require_completeness_check`, or `require_in_force_trace` in `formalization.yaml` when the gate should demand those witnesses.
   - For a `.dmn` table, import `LeanAnything.Dmn` and define the `DecisionTable`. Prove `DmnOverlap` for a double match (`UNIQUE`, or `ANY` with different outputs), `DmnGap` for an input that matches nothing (cite the passage that states the hole), and `DmnBoundary` whose probes are the threshold and ±1. `evaluate` returns `.hit`, `.conflict`, `.miss`, or `.collected`. Put `.ge` / `.lt` / `.eq` on the same line as the numeral. Every decision, table, column, and rule id must appear as a Lean string, and the hit policy must appear as `.unique`, `.first`, `.priority`, `.any`, `.collect`, `.ruleOrder`, or `.outputOrder`.

5. `:refine`. Run `lean-anything audit <project> --json`. For each entry in `result.failures`:

   - `unaccounted quantity N` — use `N` in a Lean term, not only in a string.
   - `unaccounted comparator gt:25` — put `.gt` and `25` on the same line of code.
   - `unaccounted override subjectTo` — add another `.subjectTo` edge whose quote is the source cue.
   - `no NonVacuousWitness` — add the witness.
   - `quote is not a substring` — copy the passage `text` again.
   - `contentHash` mismatch — recompute SHA-256 of the quote.
   - `normative passages not cited` — cite them or add `out_of_scope` with a reason.
   - `unaccounted dmn id` — copy that id into a Lean string in the table or the `Rule`.
   - `unaccounted dmn hit policy` — set `hitPolicy := .unique` (or the constructor for that policy) in the model, once per table that uses it.
   - `unaccounted dmn literal` — use the numeral, and for a comparator the constructor, outside comments and strings.
   - `unread page 3: the original has ...` — the converter lost text. Open the original there. Convert again with `--docling-to json`, or, if what is missing does not belong in the model, add an `unread` entry with `location`, `items`, and `reason`. That forces authority `Contestable`. The full list is in `audit.second_reading.missing`.
   - `do not match the kept conversion` — re-run ingest. Do not edit the manifest.
   - `nonstandard axiom` — delete the axiom and prove the claim. The mathlib profile does not add axioms.
   - `sorry` / `admit` — close the proof. Do not suppress the warning.

   A `dismissals` entry (`class: quantity | comparator | override`, `key`, `reason`) is a last resort. It forces authority `Contestable`.

6. `lean-anything gate <project> --json`. Exit 0 and `"failures": []` is the stop condition. Read `authority`, `limitations`, and `contestable` to the user. Do not claim `KernelProved` when the record says `Contestable`.

## Evidence

Every `--json` response is one object:

- `id` — `sha256:` of the canonical record. It changes when the result changes and stays put when you repeat the command.
- `status` — `pass`, `fail`, or `unknown`.
- `authority` — `KernelProved`, `ExecutableCheck`, `AgentReviewed`, `Contestable`.
- `provenance` — source paths, passage ids, line spans, content hashes, and, when the source has them, `pages`, `bbox`, `row`, and `col`.
- `coverage` — `covered`, `total`, `basis_points` (10000 is complete).
- `limitations` — what this tool did not establish.
- `unknowns` — checks that did not run.
- `result.failures` — the actionable list for `audit` and `gate`.

`unknown` with exit code 2 means the toolchain failed (no `lake`, server timeout), not that the formalization is false.

## MCP

`lean-anything mcp` speaks newline-delimited JSON-RPC on stdio and also accepts `Content-Length` framing. Tools: `init`, `ingest`, `check`, `goals`, `hover`, `audit`, `gate`, `verify`, `projects`. Tool results put the Evidence JSON in `content[0].text`. `isError` is true when status is not `pass`. The Lean server is reused across calls in one MCP process.

## Example

`examples/corporate-travel-expense` is a complete policy run: witnesses, a boundary suite, an overlap, a gap, and a mileage counterexample. `examples/clinic-routing-sla` is the DMN run, and `examples/triangular-distribution` is the mathlib-profile run. Use them as the shape of a finished project, then run `lean-anything gate` on your own project rather than copying their theorems.
