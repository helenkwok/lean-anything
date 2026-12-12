/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
import LeanAnything.Source
import LeanAnything.Amount

namespace LeanAnything

/-- The normative job of a rule, following the split used for statutes and policies. -/
inductive RuleKind where
  | duty
  | prohibition
  | permission
  | power
  | definition
  | penalty
  | exemption
  | applicationGate
  | saving
  deriving Repr, DecidableEq, BEq

/-- How one rule displaces, qualifies, or rewrites another. -/
inductive OverrideKind where
  | subjectTo
  | notwithstanding
  | exception
  | deeming
  | supersedes
  deriving Repr, DecidableEq, BEq

/-- A directed override. `quote` is the verbatim trigger in the source passage. -/
structure OverrideEdge where
  kind : OverrideKind
  targetRuleId : String
  quote : String
  deriving Repr, DecidableEq

/--
A formal rule tied to a verbatim passage.

`amount` is the passage's primary exact quantity when it has one. Flags,
windows, and rates that are not a single amount stay in the formula layer.
-/
structure Rule where
  id : String
  kind : RuleKind
  fidelity : FidelityStatus
  ref : PassageRef
  span : Option SourceSpan
  overrides : List OverrideEdge
  amount : Option Amount
  deriving Repr

end LeanAnything
