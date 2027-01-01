# lean-anything

`lean-anything` is a general agent skill and Lean 4 CLI/MCP harness for turning an arbitrary document — a policy, a statute, a spec, a paper — into a verified Lean 4 model.

It also checks Lean projects it did not create. `lean-anything verify <project>` works on any Lake project, whatever library its rules are written in, and needs no configuration. See [Any Lean project](#any-lean-project).

The host coding agent (Cursor, Claude Code, Codex, or anything else that can run a process) is the language model. The Rust binary does the deterministic work: structural ingestion, a persistent Lean language server, Lake builds that keep `.olean` caches, axiom and faithfulness audits, and a single pass/fail `gate`.

The binary never calls an LLM API, and it does not re-elaborate the specification from scratch for every claim.

## Architecture

```
document  --ingest-->  manifest (passage ids, hashes, numbers, overrides)
                              |
                              v
                    LeanAnything + project Lake package
                              |
              persistent `lake serve`  (diagnostics, hover, goals)
                              |
                    audit  (sorry, axioms, quotes, accounting, witnesses)
                              |
                           gate
```

| Piece | Role |
| --- | --- |
| `lean-anything` | Rust CLI and MCP server. |
| `lean/LeanAnything` | Domain library, including `LeanAnything.Dmn`. No Mathlib in this package, so the default build stays small. |
| `HARNESS.md` | The pipeline, the definition of done, and the anti-cheating rules. |
| `skills/lean-anything/SKILL.md` | Instructions the host agent follows. |
| `examples/corporate-travel-expense` | A multi-clause policy that passes `gate`. |
| `examples/clinic-routing-sla` | An OMG DMN 1.6 routing table with a proved overlap and gap. |
| `examples/triangular-distribution` | Mathlib profile: triangular mean and second moment. |

Evidence from every tool is one JSON record: a content-addressed `sha256:` id, a subject, a status, an authority (`KernelProved`, `ExecutableCheck`, `AgentReviewed`, or `Contestable`), provenance spans, coverage, limitations, and unknowns.

## Quickstart

Pin and install the toolchain named in `lean/LeanAnything/lean-toolchain` (`leanprover/lean4:v4.37.0`):

```bash
curl -sSf https://elan.lean-lang.org/elan-init.sh | sh
cargo build --release
export PATH="$PWD/target/release:$PATH"

lean-anything init /tmp/my-policy --name ExpensePolicy \
  --lean-lib "$PWD/lean/LeanAnything"
# optional Mathlib profile (same Lean pin, mathlib v4.37.0, `lake exe cache get` on build):
# lean-anything init /tmp/my-paper --name TriangularMoments --profile mathlib \
#   --lean-lib "$PWD/lean/LeanAnything"
# edit sources/document.md, then:
lean-anything ingest /tmp/my-policy/sources/document.md \
  --out /tmp/my-policy/ingest/manifest.json
```

Model the passages in Lean, importing `LeanAnything`. Then:

```bash
lean-anything check  /tmp/my-policy/ExpensePolicy.lean --json
lean-anything goals  /tmp/my-policy/ExpensePolicy.lean --line 12 --column 3 --json
lean-anything audit  /tmp/my-policy --json
lean-anything gate   /tmp/my-policy --json
```

`gate` exits `0` on success and non-zero on failure. `--json` prints only the Evidence record. The same operations are MCP tools when you run `lean-anything mcp` (stdio, newline-delimited JSON-RPC, with Content-Length framing accepted).

## Any Lean project

`gate` holds a project built on `LeanAnything` to its `formalization.yaml`. `verify` asks for nothing: it finds out what the project has and checks that.

```bash
lean-anything projects ~/code                 # every Lake project, and where Lean versions disagree
lean-anything verify path/to/project --clean  # check a throwaway copy of the committed HEAD
```

| Check | What must hold |
| --- | --- |
| `toolchain` | Path dependencies pin the same Lean version (a difference is a warning) |
| `pins` | If `<dependency>.rev` exists, that dependency is at that commit with no local changes |
| `sources` | No `sorry`, `admit`, `axiom` or `native_decide`, ignoring comments and strings |
| `build` | `lake build` succeeds. Warnings are listed; `--strict` makes them failures |
| `axioms` | Everything the build compiles, not just named theorems, rests only on `propext`, `Classical.choice` and `Quot.sound` |
| `reach` | Every library module is part of the default build. One that is not was never checked, and is named |
| `records`, `quotes` | Every rule record names a document and has a quote; page 0 means the whole document; an id with more than one version is a warning. With `--sources`, each quote is on the page it cites |
| `tests` | Each `tests/*.lean` file elaborates |
| `seeded` | Each file in `tests/seeded` states something false and is rejected for that reason, not for a typo |
| `kernels`, `comparator` | With `--kernels` (Lean 4.35+): `lake check --paranoid` runs every kernel bundled with Lean, and `lake comparator` judges `comparator.json` in a fresh copy |

A check that could not finish, for example because the system stopped Lean for lack of memory, makes the result `unknown` (exit 2), not `fail`.

Anything `verify` finds but does not check is listed under `not checked`: skipped checks, the project's own scripts (run them with `--script tools/build-all.sh`), and test folders it does not recognize. A pass never hides them.

`--clean` clones the project and its path dependencies into a temporary folder that keeps their layout, so nobody else's checkout is touched. A folder that is not a Git repository is copied. Without `--clean`, Lake builds in place as usual.

**Seeded mistakes.** Start the file with `-- expect: <name>`. It passes when Lean reports errors, all inside that declaration, and none of them is an unknown name or a syntax error. Files in `tests/seeded-broken` check the runner itself: each must *not* count as a rejection. A `.py` seed passes when it exits 0.

**Rule records.** `verify` reads every `RuleCore.Rule` and `List RuleCore.Rule` in the compiled project, where `RuleCore.Rule` is a structure with at least `id`, `docId`, `page` and `quote`. To compare the quotes, list the documents in a YAML file, which can live anywhere:

```yaml
sources:
  - doc: fees            # the record's docId
    file: fees.pdf       # relative to this file; PDFs need `pdftotext`
    sha256: 9f2c...
    unit: page           # or `line`, for source code
replace: {"\uF065": "ε"}  # optional: characters a PDF font extracts wrongly
```

`fixtures/lake/records` is a small project with all of these.

`verify` checks proofs, not meaning. It cannot tell whether a theorem says what its source says.

It builds and runs the project's own code without a sandbox, so use it on projects you trust. To judge an untrusted proof, run `lake comparator` yourself with `bubblewrap` installed.

## DocLang and Docling

`lean-anything` parses two structured document formats itself, with no Python in the binary:

- **DocLang** (`.dclg`), the XML markup from [doclang](https://github.com/doclang-project/doclang). Headings, paragraphs, lists, tables (OTSL cells), formulas, and code become passages. `<location value>` runs of 4 or 8 integers become a top-left bounding box (eight values are a clockwise quadrilateral). `<loc_N>` tokens are accepted too. Each `<page_break/>` advances a 1-based page counter.
- **DoclingDocument JSON** (`schema_name` is `DoclingDocument`). The `body` `$ref` tree is walked in order. `prov.page_no` and `bbox` (`l`, `t`, `r`, `b`, `coord_origin`) land on the passage, and table cells keep `start_row_offset_idx` / `start_col_offset_idx`.

Markdown and plain text are unchanged. New manifest and Evidence fields (`section_path`, `pages`, `bbox`, `row`, `col`, `formula`) are omitted when empty, so existing manifests stay valid. A Lean `SourceSpan` can carry the same `pages`, `bbox`, `row`, and `col`, all defaulted, so current `span := none` rules still elaborate.

Raw formats (`.pdf`, `.docx`, `.pptx`, `.xlsx`, `.html`, `.tex`, `.xbrl`, `.odt`, `.epub`, images, and others) are not parsed in-process. `ingest` hashes the file, checks `.lean-anything/cache/docling/<sha256>.dclg` (or `.json`), and on a miss calls one optional backend. A `.note` beside each cached file records the converter and its version. A conversion made by a different executable or URL is not reused, and `--refresh` converts again after an upgrade.

1. **docling-serve**, when `--docling-url` or `LEAN_ANYTHING_DOCLING_URL` is set. The client `POST`s the file to `{url}/v1/convert/file` and reads `doclang_content` or `json_content`.
2. **The `docling` CLI**, from `--docling-bin`, `LEAN_ANYTHING_DOCLING_BIN`, or `PATH`. The invocation is `docling --quiet --to doclang|json --output-file <cache> <source>`.

A URL wins when both are set. If neither is available, ingest returns Evidence status `unknown` and names three fixes: install `docling`, point at `docling-serve`, or pass a `.dclg` / DoclingDocument JSON file you already converted. `--converter docling` forces that bridge even for a file that could be parsed natively. `--docling-to json` asks Docling for DoclingDocument JSON instead of DocLang. A conversion is stopped after 1800 seconds for the CLI and 180 for a URL; `--convert-timeout` changes that. There is no memory limit.

For Word and HTML files, prefer `--docling-to json`. In Docling 2.159.2, DocLang joins two neighboring paragraphs when both have formatting inside them, and joins such a paragraph to a heading just above it. The JSON keeps them apart.

Docling's own MCP server can sit beside this one. It converts the raw file; `lean-anything mcp` then ingests the result and runs the Lean gate:

```json
{
  "mcpServers": {
    "docling": {
      "command": "uvx",
      "args": ["--from=docling-mcp", "docling-mcp-server", "--transport", "stdio"]
    },
    "lean-anything": {
      "command": "lean-anything",
      "args": ["mcp"]
    }
  }
}
```

Ask Docling to convert the PDF into a DoclingDocument (or export `.dclg` with the CLI / `docling-serve`). Then call lean-anything's `ingest` tool on that file. The two servers stay separate: this binary never embeds Docling.

### What a conversion lost

A quote check compares Lean with the converter's output. If the converter left a clause out, every quote still matches. So for a converted file, `ingest`, `audit`, and `gate` read the original a second time without the converter and compare the numbers and the rule words ("must", "not", "except", and so on) of the two readings:

| Original | Second reading |
| --- | --- |
| `.pdf` | `pdftotext`, if it is installed |
| `.docx`, `.pptx`, `.odt`, `.ods`, `.odp` | the text in the file's own XML |
| `.html`, `.htm`, `.xhtml` | the text outside tags, scripts, and hidden elements |
| anything else | none. The result lists the file under `unknowns` |

- `ingest` lists what is missing under `unknowns`, by page or by part (`word/footnotes.xml`), and saves the comparison in the manifest.
- `gate` compares again and fails with `unread page 3: the original has 1 number (30) and 1 rule word (except) that the converted text does not`. Convert the file another way, or read that part yourself and account for each item in `formalization.yaml`, which makes the result `Contestable`:

  ```yaml
  unread:
    - location: page 3
      items: ["30", except]
      reason: A footnote on tips, which this model leaves out.
  ```

- With `--out`, the converter's output is kept beside the manifest (`manifest.converted.dclg`). Commit it: `gate` parses it again, and fails if the manifest no longer matches.
- A cited passage with a number that only the converter saw is listed under `unknowns`. So are pictures without text, and pages with no text layer.

The limits of this check: it counts words and numbers and does not know where in a page they belong, so a value moved to the wrong table row passes. A second reading cannot see text inside an image. Rule words are English. Ordinary words are not compared.

A `.dclg` or DoclingDocument JSON file you converted yourself has no original to compare with. Ingest the original to get this check.

On the 200 PDFs of [opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench), compared with the Docling 2.84.0 output that project publishes, the second reading reported 854 numbers and 20 rule words as missing. The benchmark's reference texts agree on 847 and 20. By the same references that output lacks 1,504 numbers, so the check found a little over half; the others are not in the PDFs' text layer. That output is Markdown, which leaves out page headers and footers; DocLang and JSON keep them.

## Verified example

`examples/corporate-travel-expense` formalizes a travel-and-expense policy: receipt, manager, and director thresholds, meal caps, an alcohol prohibition with a notwithstanding permission, a CFO waiver, a penalty, a proved 67-cent versus 65-cent mileage discrepancy, a declared gap for taxi fares, and `decide`d boundary tests at the threshold and at ±1.

```bash
lake build
# from examples/corporate-travel-expense, or from the repo root:
lean-anything gate examples/corporate-travel-expense
```

A passing gate on this example is `Contestable` on purpose: the mileage counterexample is kernel-checked, and the reading that the paid rate is not the policy rate is recorded rather than smoothed over.

`examples/clinic-routing-sla` ingests `sources/routing.dmn` (OMG DMN 1.6). The UNIQUE table routes by acuity and premium status. `gate` is `KernelProved`: acuity 5 with premium status is a proved overlap of `r-resus` and `r-premium`, premium patients below acuity 2 are a proved gap, and the boundary suite checks each threshold and the values at ±1.

`examples/policy-amendment-audit` is a versioned records policy. Amendment 2 is later voided, which restores Amendment 1. The formalization proves a dangling cross-reference (and an ambiguous citation that is not a fault, because one reading succeeds), a circular pair of definitions, an exact failure list, and two-way in-force traceability across regimes. `gate` is `KernelProved` with only `propext`, `Classical.choice`, and `Quot.sound`.

`examples/triangular-distribution` is the `mathlib` profile. It proves that the rising and falling pieces of a triangular density integrate to the mean `(a + b + c) / 3` and the second moment `(a² + b² + c² + ab + ac + bc) / 6`, the closed forms a three-point service time uses, plus the checked case minimum 1, mode 2, maximum 4. `gate` is `KernelProved` with only `propext`, `Classical.choice`, and `Quot.sound`. The first build runs `lake exe cache get` so Mathlib's `.olean` files are downloaded instead of compiled.

`fixtures/negative/unfaithful` contains `sorry`, a custom `axiom`, and an unmodeled `999`. `lean-anything gate` on that directory exits non-zero.

## CLI

| Command | What it does |
| --- | --- |
| `init <dir> --name <Name> [--profile core\|mathlib] [--lean-lib <path>] [--force]` | Writes `lean-toolchain`, a strict `lakefile.toml`, `formalization.yaml`, and a starter module. `mathlib` also requires `mathlib` at `v4.37.0`. |
| `ingest <file> [--out manifest.json] [--converter docling] [--docling-url URL] [--docling-bin PATH] [--docling-to doclang\|json] [--cache-dir DIR] [--refresh] [--convert-timeout SECONDS]` | Markdown becomes hierarchical passages. A `.dmn` file becomes DMN 1.6 decisions. DocLang (`.dclg`) and DoclingDocument JSON keep section paths, pages, bounding boxes, table cells, and formulas. Raw PDF, Office, HTML, LaTeX, XBRL, and image files go through an optional Docling bridge. |
| `check <file-or-project>` | Elaborates a file on the persistent Lean server, or builds a project with `lake build --wfail`. Falls back to `lake env lean` if the server cannot start. |
| `goals <file> --line N --column N` | `$/lean/plainGoal` and `$/lean/plainTermGoal`. Lines and columns are 1-based. |
| `hover <file> --line N --column N` | Elaborator hover type. |
| `audit <project>` | Source scan plus `#print axioms` on cached imports. |
| `gate <project>` | Validates `formalization.yaml`, runs `lake build --wfail`, runs `audit`, writes `formalization.report.json`. |
| `verify <project> [--clean] [--strict] [--kernels] [--sources FILE] [--script PATH]...` | Checks any Lake project. See [Any Lean project](#any-lean-project). |
| `projects <folder>... [--depth N]` | Lists Lake projects and where their Lean versions disagree. |
| `mcp` | Serves those operations as MCP tools (`verify` without `--script`: an MCP client cannot make it run project scripts). |

Lake options written by `init`, and used by the library and the example:

```toml
[leanOptions]
autoImplicit = false
warn.sorry = true
warningAsError = true
```

## What `audit` checks

- No `sorry` or `admit` in source, and no custom `axiom` declarations. Macros that expand to `sorry` are caught by `lake build`, which is the backstop.
- `#print axioms` on every theorem and witness, after `import` of the compiled modules. The allowed set is `propext`, `Classical.choice`, and `Quot.sound`.
- Every `Rule`, gap, and counterexample quote is a verbatim substring of the cited passage, and `contentHash` is the SHA-256 of that quote.
- Every source quantity, comparator/number pair, and override cue is present in Lean outside comments and strings. A comparator counts when its constructor (`.gt`, `.le`, …) or operator sits on the same line as the numeral. Override counts use `.subjectTo`, `.notwithstanding`, `.exception`, `.deeming`, and `.supersedes`.
- Every `Rule` has a `NonVacuousWitness`. `.bool true` and `trivial` proofs are rejected.
- For a source that a converter read: the manifest matches the kept conversion, and every number and rule word of a second reading of the original is in it. See [What a conversion lost](#what-a-conversion-lost).
- Normative passages are cited, unless `formalization.yaml` lists them under `out_of_scope` with a reason.
- Optional expectations: a `BoundarySuite`, a `ConflictFinding`, a `GapFinding`, a `Counterexample`. `DmnBoundary`, `DmnOverlap`, and `DmnGap` satisfy the boundary, conflict, and gap expectations.
- When the manifest has DMN decisions: every decision, table, column, and rule id appears as a Lean string; every hit policy appears as its `HitPolicy` constructor (`.unique`, `.first`, `.priority`, `.any`, `.collect`, `.ruleOrder`, `.outputOrder`); every numeric literal and comparator from a unary test or output is accounted for like any other quantity.

Dismissals in `formalization.yaml` can account for a quantity, a `kind:value` comparator, or one override occurrence. A dismissal needs a reason. Using one lowers the gate's authority to `Contestable`.

## Lean library

`LeanAnything` provides:

- `SourceSpan`, `PassageRef`, `FidelityStatus` (`modeled`, `«partial»`, `contestable`, `counterexample`). `partial` is a Lean keyword, so the constructor is quoted.
- `RuleKind` (`duty`, `prohibition`, `permission`, `power`, `definition`, `penalty`, `exemption`, `applicationGate`, `saving`) and `OverrideKind` (`subjectTo`, `notwithstanding`, `exception`, `deeming`, `supersedes`).
- `Amount`, an exact integer ratio. Comparisons are cross-multiplication, so they reduce under `decide`. `Rat` division does not, on this toolchain. `Amount.toRat` projects into `Rat` when you want the standard type.
- A formula AST (`Expr`, `Comparator`, `Formula`) with a total evaluator. A missing variable does not hold.
- `NonVacuousWitness`, `BoundarySuite`, `ConflictFinding`, `GapFinding`, and `Counterexample`.
- `LeanAnything.CrossRef`: locators, ambiguous citations, and definition order. A fault is proved only when every reading fails (`provedFault_sound`, `provedFault_all_fail`). Missing text or a missing shape produces no fault (`checkLocator_none_of_missing`). `exactFailures` is the claim that a list is exactly the failing citations. `circular_no_topological_order` says a cycle of definitions has no order in which each term uses only earlier terms.
- `LeanAnything.Timeline`: dates, versions, and the clause in force on a date. `voiding_restores_prior` puts the previous version back when a later one is voided. `regime_reduction` turns a property of every date into a check of the finite probe list. `rules_cite_text_in_force` and `rules_cover_text` are the two directions of in-force traceability.

### Mathlib profile

The default profile is `core`: `LeanAnything` does not require Mathlib, and neither do projects created without `--profile mathlib`. `formalization.yaml` records `profile: core` and `gate` rejects a `mathlib` requirement on that profile.

```bash
lean-anything init paper --name TriangularMoments --profile mathlib \
  --lean-lib "$PWD/lean/LeanAnything"
```

The mathlib profile keeps the same Lean pin (`leanprover/lean4:v4.37.0`) and adds

```toml
allowNonModules = true

[[require]]
name = "mathlib"
scope = "leanprover-community"
rev = "v4.37.0"
```

`allowNonModules` lets the project import both Mathlib and `LeanAnything` (which is not a Lean module package). `check` and `gate` run `lake exe cache get` before `lake build` so the build uses Mathlib's prebuilt `.olean` cache. Strict options and the standard-axiom audit are unchanged. `examples/triangular-distribution` is a complete run.

### Decision tables

`lean-anything ingest policy.dmn` parses OMG DMN 1.6 (`https://www.omg.org/spec/DMN/20240513/MODEL/`). The manifest records each decision and decision table: id, name, hit policy (`UNIQUE`, `FIRST`, `PRIORITY`, `ANY`, `COLLECT`, `RULE ORDER`, `OUTPUT ORDER`), optional COLLECT aggregation, input and output columns, and rules. Unary tests cover `-`, comparisons, intervals such as `[0..100)`, lists, strings, booleans, and `not(...)`. Each element has a 1-based line span and the SHA-256 of its XML slice. `LeanAnything.Dmn` evaluates the table with `decide`: overlap witnesses, gap witnesses, hit-policy results, and boundary probes at a threshold and at ±1. `examples/clinic-routing-sla` is a complete run.

## Develop

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
lake build    # in lean/LeanAnything and examples/corporate-travel-expense
```

`cargo test` includes the real Lean integration tests: `gate` on the travel, clinic, and policy-amendment examples, `gate` on the negative fixture, a goal query, a hover query, and a type-error `check` against `lake serve`. The Mathlib example is `#[ignore]`d there so the default run does not download Mathlib; CI runs `lean-anything gate examples/triangular-distribution` in a separate job after `lake exe cache get`.

## License

Apache-2.0. See `LICENSE`.
