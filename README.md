# lean-anything

`lean-anything` is a general agent skill and Lean 4 CLI/MCP harness for turning an arbitrary document — a policy, a statute, a spec, a paper — into a verified Lean 4 model.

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
| `lean/LeanAnything` | Domain library. No Mathlib by default, so builds stay small. |
| `HARNESS.md` | The pipeline, the definition of done, and the anti-cheating rules. |
| `skills/lean-anything/SKILL.md` | Instructions the host agent follows. |
| `examples/corporate-travel-expense` | A multi-clause policy that passes `gate`. |

Evidence from every tool is one JSON record: a content-addressed `sha256:` id, a subject, a status, an authority (`KernelProved`, `ExecutableCheck`, `AgentReviewed`, or `Contestable`), provenance spans, coverage, limitations, and unknowns.

## Quickstart

Pin and install the toolchain named in `lean/LeanAnything/lean-toolchain` (`leanprover/lean4:v4.36.0`):

```bash
curl -sSf https://elan.lean-lang.org/elan-init.sh | sh
cargo build --release
export PATH="$PWD/target/release:$PATH"

lean-anything init /tmp/my-policy --name ExpensePolicy \
  --lean-lib "$PWD/lean/LeanAnything"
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

## DocLang and Docling

`lean-anything` parses two structured document formats itself, with no Python in the binary:

- **DocLang** (`.dclg`), the XML markup from [doclang](https://github.com/doclang-project/doclang). Headings, paragraphs, lists, tables (OTSL cells), formulas, and code become passages. `<location value>` runs of 4 or 8 integers become a top-left bounding box (eight values are a clockwise quadrilateral). `<loc_N>` tokens are accepted too. Each `<page_break/>` advances a 1-based page counter.
- **DoclingDocument JSON** (`schema_name` is `DoclingDocument`). The `body` `$ref` tree is walked in order. `prov.page_no` and `bbox` (`l`, `t`, `r`, `b`, `coord_origin`) land on the passage, and table cells keep `start_row_offset_idx` / `start_col_offset_idx`.

Markdown and plain text are unchanged. New manifest and Evidence fields (`section_path`, `pages`, `bbox`, `row`, `col`, `formula`) are omitted when empty, so existing manifests stay valid. A Lean `SourceSpan` can carry the same `pages`, `bbox`, `row`, and `col`, all defaulted, so current `span := none` rules still elaborate.

Raw formats (`.pdf`, `.docx`, `.pptx`, `.xlsx`, `.html`, `.tex`, `.xbrl`, `.odt`, `.epub`, images, and others) are not parsed in-process. `ingest` hashes the file, checks `.lean-anything/cache/docling/<sha256>.dclg` (or `.json`), and on a miss calls one optional backend:

1. **docling-serve**, when `--docling-url` or `LEAN_ANYTHING_DOCLING_URL` is set. The client `POST`s the file to `{url}/v1/convert/file` and reads `doclang_content` or `json_content`.
2. **The `docling` CLI**, from `--docling-bin`, `LEAN_ANYTHING_DOCLING_BIN`, or `PATH`. The invocation is `docling --quiet --to doclang|json --output-file <cache> <source>`.

A URL wins when both are set. If neither is available, ingest returns Evidence status `unknown` and names three fixes: install `docling`, point at `docling-serve`, or pass a `.dclg` / DoclingDocument JSON file you already converted. `--converter docling` forces that bridge even for a file that could be parsed natively. `--docling-to json` asks Docling for DoclingDocument JSON instead of DocLang.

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

## Verified example

`examples/corporate-travel-expense` formalizes a travel-and-expense policy: receipt, manager, and director thresholds, meal caps, an alcohol prohibition with a notwithstanding permission, a CFO waiver, a penalty, a proved 67-cent versus 65-cent mileage discrepancy, a declared gap for taxi fares, and `decide`d boundary tests at the threshold and at ±1.

```bash
lake build
# from examples/corporate-travel-expense, or from the repo root:
lean-anything gate examples/corporate-travel-expense
```

A passing gate on this example is `Contestable` on purpose: the mileage counterexample is kernel-checked, and the reading that the paid rate is not the policy rate is recorded rather than smoothed over.

`fixtures/negative/unfaithful` contains `sorry`, a custom `axiom`, and an unmodeled `999`. `lean-anything gate` on that directory exits non-zero.

## CLI

| Command | What it does |
| --- | --- |
| `init <dir> --name <Name> [--lean-lib <path>] [--force]` | Writes `lean-toolchain`, a strict `lakefile.toml`, `formalization.yaml`, and a starter module. |
| `ingest <file> [--out manifest.json] [--converter docling] [--docling-url URL] [--docling-bin PATH] [--docling-to doclang\|json] [--cache-dir DIR]` | Parses Markdown, DocLang (`.dclg`), or DoclingDocument JSON into hierarchical passages. Raw PDF, Office, HTML, LaTeX, XBRL, and image files go through an optional Docling bridge. Extracts quantities, comparators, override cues, cross-references, and, when the source has them, page and bounding-box provenance. |
| `check <file-or-project>` | Elaborates a file on the persistent Lean server, or builds a project with `lake build --wfail`. Falls back to `lake env lean` if the server cannot start. |
| `goals <file> --line N --column N` | `$/lean/plainGoal` and `$/lean/plainTermGoal`. Lines and columns are 1-based. |
| `hover <file> --line N --column N` | Elaborator hover type. |
| `audit <project>` | Source scan plus `#print axioms` on cached imports. |
| `gate <project>` | Validates `formalization.yaml`, runs `lake build --wfail`, runs `audit`, writes `formalization.report.json`. |
| `mcp` | Serves those operations as MCP tools. |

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
- Normative passages are cited, unless `formalization.yaml` lists them under `out_of_scope` with a reason.
- Optional expectations: a `BoundarySuite`, a `ConflictFinding`, a `GapFinding`, a `Counterexample`.

Dismissals in `formalization.yaml` can account for a quantity, a `kind:value` comparator, or one override occurrence. A dismissal needs a reason. Using one lowers the gate's authority to `Contestable`.

## Lean library

`LeanAnything` provides:

- `SourceSpan`, `PassageRef`, `FidelityStatus` (`modeled`, `«partial»`, `contestable`, `counterexample`). `partial` is a Lean keyword, so the constructor is quoted.
- `RuleKind` (`duty`, `prohibition`, `permission`, `power`, `definition`, `penalty`, `exemption`, `applicationGate`, `saving`) and `OverrideKind` (`subjectTo`, `notwithstanding`, `exception`, `deeming`, `supersedes`).
- `Amount`, an exact integer ratio. Comparisons are cross-multiplication, so they reduce under `decide`. `Rat` division does not, on this toolchain. `Amount.toRat` projects into `Rat` when you want the standard type.
- A formula AST (`Expr`, `Comparator`, `Formula`) with a total evaluator. A missing variable does not hold.
- `NonVacuousWitness`, `BoundarySuite`, `ConflictFinding`, `GapFinding`, and `Counterexample`.

### Mathlib

The default package does not require Mathlib. To formalize a mathematics paper, create a project with Lake's math template so the Mathlib revision matches `lean-toolchain`, and depend on `LeanAnything` by path beside it:

```bash
lake new paper math.toml
```

```toml
[[require]]
name = "LeanAnything"
path = "../lean/LeanAnything"
```

Keep Mathlib off the core package. Every downstream build would pay for it.

## Develop

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
lake build    # in lean/LeanAnything and examples/corporate-travel-expense
```

`cargo test` includes the real Lean integration test: `gate` on the example, `gate` on the negative fixture, a goal query, a hover query, and a type-error `check` against `lake serve`.

## License

Apache-2.0. See `LICENSE`.
