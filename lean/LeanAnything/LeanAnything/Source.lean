/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
namespace LeanAnything

/-- A half-open region of a source document, in 1-based line/column coordinates. -/
structure SourceSpan where
  path : String
  startLine : Nat
  startCol : Nat
  endLine : Nat
  endCol : Nat
  deriving Repr, DecidableEq

/-- A verbatim quotation of an ingested passage, addressed by hierarchical id. -/
structure PassageRef where
  passageId : String
  /-- Exact substring of the ingested passage text. -/
  quote : String
  /-- SHA-256 hex digest of `quote` (UTF-8), computed by the harness. -/
  contentHash : String
  deriving Repr, DecidableEq

/--
How faithfully a formal object tracks the passage it cites.

`modeled` states the passage. `«partial»` covers only part of it.
`contestable` marks a reading a reviewer could reject.
`counterexample` records a concrete disagreement.
The constructor for a partial reading is quoted because `partial` is a Lean keyword.
-/
inductive FidelityStatus where
  | modeled
  | «partial»
  | contestable
  | counterexample
  deriving Repr, DecidableEq, BEq

end LeanAnything
