/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
import LeanAnything.Amount

namespace LeanAnything

inductive Comparator where
  | lt
  | le
  | gt
  | ge
  | eq
  | ne
  deriving Repr, DecidableEq, BEq

inductive Expr where
  | lit : Amount → Expr
  | var : String → Expr
  | add : Expr → Expr → Expr
  | sub : Expr → Expr → Expr
  | mul : Expr → Expr → Expr
  | div : Expr → Expr → Expr
  | neg : Expr → Expr
  deriving Repr

inductive Formula where
  | cmp : Comparator → Expr → Expr → Formula
  | and : Formula → Formula → Formula
  | or : Formula → Formula → Formula
  | not : Formula → Formula
  | implies : Formula → Formula → Formula
  | bool : Bool → Formula
  deriving Repr

/-- Lookup that fails closed: a missing variable is `none`, not zero. -/
def lookup (assignments : List (String × Amount)) (name : String) : Option Amount :=
  match assignments.find? (fun a => a.fst == name) with
  | some a => some a.snd
  | none => none

namespace Expr

def eval? (env : String → Option Amount) : Expr → Option Amount
  | .lit q => some q
  | .var name => env name
  | .add a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x.add y)
    | _, _ => none
  | .sub a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x.sub y)
    | _, _ => none
  | .mul a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x.mul y)
    | _, _ => none
  | .div a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x.div y)
    | _, _ => none
  | .neg a =>
    match a.eval? env with
    | some x => some x.neg
    | none => none

end Expr

def Comparator.holds : Comparator → Amount → Amount → Bool
  | .lt, a, b => a.lt b
  | .le, a, b => a.le b
  | .gt, a, b => a.gt b
  | .ge, a, b => a.ge b
  | .eq, a, b => a.beq b
  | .ne, a, b => a.bne b

namespace Formula

def eval? (env : String → Option Amount) : Formula → Option Bool
  | .cmp c a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (c.holds x y)
    | _, _ => none
  | .and a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x && y)
    | _, _ => none
  | .or a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (x || y)
    | _, _ => none
  | .not a =>
    match a.eval? env with
    | some x => some (!x)
    | none => none
  | .implies a b =>
    match a.eval? env, b.eval? env with
    | some x, some y => some (!x || y)
    | _, _ => none
  | .bool b => some b

/-- `true` only when every variable is assigned and the formula evaluates to `true`. -/
def holds (assignments : List (String × Amount)) (f : Formula) : Bool :=
  f.eval? (lookup assignments) == some true

end Formula

end LeanAnything
