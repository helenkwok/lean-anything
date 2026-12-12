/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
namespace LeanAnything

/-- Axis-aligned region copied from a DocLang `location` run or a Docling `bbox`.
Coordinates are decimal strings so integers and floats stay exact. `origin` is
`TOPLEFT` (DocLang, and the Docling default) or `BOTTOMLEFT`. -/
structure BBox where
  x0 : String
  y0 : String
  x1 : String
  y1 : String
  origin : String := "TOPLEFT"
  deriving Repr, DecidableEq

/-- A half-open region of a source document, in 1-based line/column coordinates.
`pages`, `bbox`, `row`, and `col` are filled from DocLang or DoclingDocument
provenance when the manifest has them. They default to empty so existing
`span := none` rules stay valid. -/
structure SourceSpan where
  path : String
  startLine : Nat
  startCol : Nat
  endLine : Nat
  endCol : Nat
  /-- 1-based page numbers. DocLang counts each `page_break` from 1.
  Docling uses `prov.page_no`. -/
  pages : List Nat := []
  bbox : Option BBox := none
  /-- 0-based table row when the span is a cell. -/
  row : Option Nat := none
  /-- 0-based table column when the span is a cell. -/
  col : Option Nat := none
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
