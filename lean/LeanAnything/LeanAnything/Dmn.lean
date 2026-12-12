/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
import LeanAnything.Amount

namespace LeanAnything.Dmn

/-- DMN 1.6 decision-table hit policies. `ruleOrder` and `outputOrder` keep the space-separated XML names out of Lean identifiers. -/
inductive HitPolicy where
  | unique
  | first
  | priority
  | any
  | collect
  | ruleOrder
  | outputOrder
  deriving DecidableEq, Repr, BEq, Inhabited

/-- COLLECT aggregation. `none` returns every hit instead of reducing them. -/
inductive Aggregation where
  | none
  | sum
  | count
  | min
  | max
  deriving DecidableEq, Repr, BEq, Inhabited

/-- Comparison on an exact `Amount`. The value is on the left and the bound is on the right. -/
inductive Cmp where
  | lt
  | le
  | gt
  | ge
  | eq
  | ne
  deriving DecidableEq, Repr, BEq

def Cmp.holds (op : Cmp) (value bound : Amount) : Bool :=
  match op with
  | .lt => value.lt bound
  | .le => value.le bound
  | .gt => value.gt bound
  | .ge => value.ge bound
  | .eq => value.beq bound
  | .ne => value.bne bound

/-- A cell value. Numbers are exact ratios, so `decide` does not go through floating point. -/
inductive CellValue where
  | num : Amount → CellValue
  | str : String → CellValue
  | bool : Bool → CellValue
  deriving DecidableEq, Repr, BEq

/--
A FEEL-style unary test.

`interval lo loClosed hi hiClosed` is half-open when the matching flag is `false`.
A missing endpoint (`none`) is unbounded on that side. A list of alternatives is nested `or`.
-/
inductive UnaryTest where
  | any
  | bool : Bool → UnaryTest
  | str : String → UnaryTest
  | num : Amount → UnaryTest
  | cmp : Cmp → Amount → UnaryTest
  | interval : Option Amount → Bool → Option Amount → Bool → UnaryTest
  | not : UnaryTest → UnaryTest
  | and : UnaryTest → UnaryTest → UnaryTest
  | or : UnaryTest → UnaryTest → UnaryTest
  deriving DecidableEq, Repr, BEq

def UnaryTest.holds : UnaryTest → CellValue → Bool
  | .any, _ => true
  | .bool b, .bool v => b == v
  | .bool _, _ => false
  | .str s, .str v => s == v
  | .str _, _ => false
  | .num n, .num v => n.beq v
  | .num _, _ => false
  | .cmp op bound, .num v => op.holds v bound
  | .cmp _ _, _ => false
  | .interval lo loClosed hi hiClosed, .num v =>
      let left := match lo with
        | none => true
        | some bound => if loClosed then v.ge bound else v.gt bound
      let right := match hi with
        | none => true
        | some bound => if hiClosed then v.le bound else v.lt bound
      left && right
  | .interval _ _ _ _, _ => false
  | .not t, v => !t.holds v
  | .and a b, v => a.holds v && b.holds v
  | .or a b, v => a.holds v || b.holds v

structure Column where
  id : String
  name : String
  typeRef : String
  deriving DecidableEq, Repr, BEq

/-- One rule. `priority` is a rank for PRIORITY and OUTPUT ORDER: smaller is higher. -/
structure DmnRule where
  id : String
  tests : List UnaryTest
  outputs : List CellValue
  annotation : String
  priority : Nat := 0
  deriving DecidableEq, Repr, BEq

structure DecisionTable where
  id : String
  name : String
  hitPolicy : HitPolicy
  aggregation : Aggregation := .none
  inputs : List Column
  outputs : List Column
  rules : List DmnRule
  deriving DecidableEq, Repr, BEq

def ruleMatches (rule : DmnRule) (input : List CellValue) : Bool :=
  rule.tests.length == input.length &&
    (rule.tests.zip input).all fun pair => pair.fst.holds pair.snd

def matchingRules (table : DecisionTable) (input : List CellValue) : List DmnRule :=
  table.rules.filter fun rule => ruleMatches rule input

def findRule (table : DecisionTable) (id : String) : Option DmnRule :=
  table.rules.find? fun rule => rule.id == id

/-- UNIQUE overlap, or ANY overlap whose matched outputs disagree. -/
def overlapWitness (table : DecisionTable) (left right : String) (input : List CellValue) : Bool :=
  if left == right then
    false
  else
    match findRule table left, findRule table right with
    | some l, some r =>
        ruleMatches l input && ruleMatches r input &&
          (table.hitPolicy == .unique || (table.hitPolicy == .any && l.outputs != r.outputs))
    | _, _ => false

/-- No rule matches `input`. -/
def gapWitness (table : DecisionTable) (input : List CellValue) : Bool :=
  (matchingRules table input).isEmpty

inductive Eval where
  | miss
  | hit (ruleId : String) (outputs : List CellValue)
  | conflict (ruleIds : List String)
  | collected (rows : List (String × List CellValue))
  deriving DecidableEq, Repr, BEq

def rowsOf (hits : List DmnRule) : List (String × List CellValue) :=
  hits.map fun rule => (rule.id, rule.outputs)

def insertByPriority (rule : DmnRule) : List DmnRule → List DmnRule
  | [] => [rule]
  | current :: rest =>
      if decide (rule.priority ≤ current.priority) then
        rule :: current :: rest
      else
        current :: insertByPriority rule rest

def sortByPriority : List DmnRule → List DmnRule
  | [] => []
  | rule :: rest => insertByPriority rule (sortByPriority rest)

def sameOutputs (rules : List DmnRule) : Bool :=
  match rules with
  | [] => true
  | rule :: rest => rest.all fun other => other.outputs == rule.outputs

def outputNumbers : List DmnRule → Option (List Amount)
  | [] => some []
  | rule :: rest =>
      match rule.outputs, outputNumbers rest with
      | .num n :: _, some ns => some (n :: ns)
      | _, _ => none

def sumAmounts (ns : List Amount) : Amount :=
  ns.foldl (fun acc n => acc.add n) (Amount.ofInt 0)

def minAmount (a b : Amount) : Amount :=
  if a.le b then a else b

def maxAmount (a b : Amount) : Amount :=
  if b.le a then a else b

def evalUnique : List DmnRule → Eval
  | [] => .miss
  | [rule] => .hit rule.id rule.outputs
  | r1 :: r2 :: rest => .conflict ((r1 :: r2 :: rest).map fun rule => rule.id)

def evalFirst : List DmnRule → Eval
  | [] => .miss
  | rule :: _ => .hit rule.id rule.outputs

def evalAny : List DmnRule → Eval
  | [] => .miss
  | rule :: rest =>
      if rest.all fun other => other.outputs == rule.outputs then
        .hit rule.id rule.outputs
      else
        .conflict ((rule :: rest).map fun item => item.id)

def highestPriority : List DmnRule → Option DmnRule
  | [] => none
  | rule :: rest =>
      some <| rest.foldl (fun best current =>
        if decide (current.priority < best.priority) then current else best) rule

def evalPriority (hits : List DmnRule) : Eval :=
  match highestPriority hits with
  | none => .miss
  | some best =>
      let tied := hits.filter fun rule => rule.priority == best.priority
      match tied with
      | [] => .miss
      | [rule] => .hit rule.id rule.outputs
      | rules =>
          if sameOutputs rules then
            .hit best.id best.outputs
          else
            .conflict (rules.map fun rule => rule.id)

def evalCollect (aggregation : Aggregation) (hits : List DmnRule) : Eval :=
  match aggregation with
  | .none => .collected (rowsOf hits)
  | .count => .hit "count" [.num (Amount.ofInt (Int.ofNat hits.length))]
  | .sum =>
      match outputNumbers hits with
      | some ns => .hit "sum" [.num (sumAmounts ns)]
      | none => .miss
  | .min =>
      match outputNumbers hits with
      | some (n :: ns) => .hit "min" [.num (ns.foldl minAmount n)]
      | _ => .miss
  | .max =>
      match outputNumbers hits with
      | some (n :: ns) => .hit "max" [.num (ns.foldl maxAmount n)]
      | _ => .miss

def evaluate (table : DecisionTable) (input : List CellValue) : Eval :=
  let hits := matchingRules table input
  match table.hitPolicy with
  | .unique => evalUnique hits
  | .first => evalFirst hits
  | .priority => evalPriority hits
  | .any => evalAny hits
  | .collect => evalCollect table.aggregation hits
  | .ruleOrder => .collected (rowsOf hits)
  | .outputOrder => .collected (rowsOf (sortByPriority hits))

structure Probe where
  name : String
  input : List CellValue
  expected : Eval
  deriving Repr

def probesPass (table : DecisionTable) (probes : List Probe) : Bool :=
  probes.all fun probe => evaluate table probe.input == probe.expected

/-- Proved double match, with the concrete input that fires both rules. -/
structure DmnOverlap where
  description : String
  table : DecisionTable
  leftId : String
  rightId : String
  input : List CellValue
  witnessed : overlapWitness table leftId rightId input = true

/-- Proved uncovered input. `quote` is a verbatim substring of the cited passage. -/
structure DmnGap where
  description : String
  passageId : String
  quote : String
  contentHash : String
  table : DecisionTable
  input : List CellValue
  uncovered : gapWitness table input = true

/-- Threshold and ±1 probes for one table. `allPass` is the `decide` proof. -/
structure DmnBoundary where
  name : String
  table : DecisionTable
  probes : List Probe
  allPass : probesPass table probes = true

/-! Kernel checks for every hit policy, on a two-rule table. -/

def ge (n : Int) : UnaryTest :=
  .cmp .ge (Amount.ofInt n)

def numOut (n : Int) : List CellValue :=
  [.num (Amount.ofInt n)]

def toyRule (id : String) (threshold : Int) (out : Int) (priority : Nat := 0) : DmnRule where
  id := id
  tests := [ge threshold]
  outputs := numOut out
  annotation := ""
  priority := priority

def toy (policy : HitPolicy) (rules : List DmnRule) (aggregation : Aggregation := .none) : DecisionTable where
  id := "toy"
  name := "toy"
  hitPolicy := policy
  aggregation := aggregation
  inputs := [{ id := "in", name := "x", typeRef := "number" }]
  outputs := [{ id := "out", name := "y", typeRef := "number" }]
  rules := rules

def low : DmnRule :=
  toyRule "low" 0 1 1

def high : DmnRule :=
  toyRule "high" 5 2 0

def five : List CellValue :=
  [.num (Amount.ofInt 5)]

def three : List CellValue :=
  [.num (Amount.ofInt 3)]

theorem unique_single :
    evaluate (toy .unique [low, high]) three = .hit "low" (numOut 1) := by
  decide

theorem unique_conflict :
    evaluate (toy .unique [low, high]) five = .conflict ["low", "high"] := by
  decide

theorem unique_miss :
    evaluate (toy .unique [low, high]) [.num (Amount.ofInt (-1))] = .miss := by
  decide

theorem first_keeps_rule_order :
    evaluate (toy .first [low, high]) five = .hit "low" (numOut 1) := by
  decide

theorem priority_prefers_smaller_rank :
    evaluate (toy .priority [low, high]) five = .hit "high" (numOut 2) := by
  decide

theorem any_conflict_on_different_outputs :
    evaluate (toy .any [low, high]) five = .conflict ["low", "high"] := by
  decide

theorem any_accepts_equal_outputs :
    evaluate (toy .any [toyRule "a" 0 7, toyRule "b" 5 7]) five = .hit "a" (numOut 7) := by
  decide

theorem collect_sums_numeric_hits :
    evaluate (toy .collect [low, high] .sum) five = .hit "sum" (numOut 3) := by
  decide

theorem collect_counts_hits :
    evaluate (toy .collect [low, high] .count) five = .hit "count" [.num (Amount.ofInt 2)] := by
  decide

theorem rule_order_lists_hits :
    evaluate (toy .ruleOrder [low, high]) five =
      .collected [("low", numOut 1), ("high", numOut 2)] := by
  decide

theorem output_order_sorts_by_priority :
    evaluate (toy .outputOrder [low, high]) five =
      .collected [("high", numOut 2), ("low", numOut 1)] := by
  decide

theorem interval_includes_closed_end :
    UnaryTest.holds (.interval (some (Amount.ofInt 4)) true (some (Amount.ofInt 5)) false)
        (.num (Amount.ofInt 4)) = true := by
  decide

theorem interval_excludes_open_end :
    UnaryTest.holds (.interval (some (Amount.ofInt 4)) true (some (Amount.ofInt 5)) false)
        (.num (Amount.ofInt 5)) = false := by
  decide

theorem negation_and_list :
    UnaryTest.holds (.not (.cmp .ge (Amount.ofInt 5))) (.num (Amount.ofInt 4)) = true ∧
      UnaryTest.holds (.or (.num (Amount.ofInt 1)) (.num (Amount.ofInt 2)))
          (.num (Amount.ofInt 2)) = true := by
  decide

theorem wildcard_matches_every_kind :
    UnaryTest.holds .any (.bool true) && UnaryTest.holds .any (.str "x") &&
        UnaryTest.holds .any (.num (Amount.ofInt 0)) = true := by
  decide

end LeanAnything.Dmn
