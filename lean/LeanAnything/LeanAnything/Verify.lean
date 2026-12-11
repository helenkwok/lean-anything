/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
import LeanAnything.Formula
import LeanAnything.Deontic

namespace LeanAnything

/-- A concrete situation in which a rule's triggering condition holds. -/
structure NonVacuousWitness where
  ruleId : String
  description : String
  formula : Formula
  assignments : List (String × Amount)
  holds : Formula.holds assignments formula = true

def witness (ruleId description : String) (formula : Formula)
    (assignments : List (String × Amount))
    (holds : Formula.holds assignments formula = true) : NonVacuousWitness where
  ruleId := ruleId
  description := description
  formula := formula
  assignments := assignments
  holds := holds

/-- One boundary probe. `expected` is the formula's value on `assignments`. -/
structure BoundaryCheck where
  name : String
  formula : Formula
  assignments : List (String × Amount)
  expected : Bool

def BoundaryCheck.passes (b : BoundaryCheck) : Bool :=
  Formula.holds b.assignments b.formula == b.expected

def suitePasses (checks : List BoundaryCheck) : Bool :=
  checks.all BoundaryCheck.passes

/-- A kernel-checked boundary suite. `allPass` is the `decide` proof. -/
structure BoundarySuite where
  name : String
  checks : List BoundaryCheck
  allPass : suitePasses checks = true

/--
Two rules both apply in `situation`. That is an overlap the override graph
must resolve; it is not yet a claim that the rules contradict.
-/
structure ConflictFinding where
  leftRuleId : String
  rightRuleId : String
  description : String
  situation : Formula
  assignments : List (String × Amount)
  overlaps : Formula.holds assignments situation = true

/--
A source-identified hole: `situation` is the formal reading of a passage that
states a case the surrounding rules do not decide.
-/
structure GapFinding where
  description : String
  passageId : String
  quote : String
  /-- SHA-256 hex digest of `quote`. -/
  contentHash : String
  situation : Formula
  assignments : List (String × Amount)
  uncovered : Formula.holds assignments situation = true

/-- Proved disagreement between a stated amount and an observed amount. -/
structure Counterexample where
  description : String
  stated : Amount
  observed : Amount
  quote : String
  passageId : String
  /-- SHA-256 hex digest of `quote`. -/
  contentHash : String
  distinct : Amount.bne stated observed = true

/-! Kernel checks for the evaluator itself. -/

theorem amount_half_equiv :
    Amount.beq (Amount.div (Amount.ofInt 1) (Amount.ofInt 2)) (Amount.ratio 2 4) = true := by
  decide

theorem amount_cents_distinct :
    Amount.bne (Amount.ratio 67 100) (Amount.ratio 65 100) = true := by
  decide

theorem closed_gt :
    Formula.holds [] (.cmp .gt (.lit (Amount.ofInt 26)) (.lit (Amount.ofInt 25))) = true := by
  decide

theorem missing_var_does_not_hold :
    Formula.holds [] (.cmp .gt (.var "amount") (.lit (Amount.ofInt 25))) = false := by
  decide

theorem assigned_var :
    Formula.holds [("amount", Amount.ofInt 76)]
      (.cmp .le (.var "amount") (.lit (Amount.ofInt 75))) = false := by
  decide

def evaluatorSuite : List BoundaryCheck := [
  { name := "gt-26-25",
    formula := .cmp .gt (.lit (Amount.ofInt 26)) (.lit (Amount.ofInt 25)),
    assignments := [], expected := true },
  { name := "gt-25-25",
    formula := .cmp .gt (.lit (Amount.ofInt 25)) (.lit (Amount.ofInt 25)),
    assignments := [], expected := false },
  { name := "le-var-over",
    formula := .cmp .le (.var "amount") (.lit (Amount.ofInt 75)),
    assignments := [("amount", Amount.ofInt 76)], expected := false },
  { name := "missing-var",
    formula := .cmp .gt (.var "amount") (.lit (Amount.ofInt 1)),
    assignments := [], expected := false }
]

theorem evaluator_suite_ok : suitePasses evaluatorSuite = true := by
  decide

end LeanAnything
