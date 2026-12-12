/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
namespace LeanAnything

/--
Exact integer ratio `num / den`.

`den` is a positive natural. Constructors below repair a zero denominator to
`0/1` so evaluation stays total. Comparison is cross-multiplication, which
reduces under `decide`. Lean's `Rat` division does not: `Rat.inv` gets stuck
in the kernel, so boundary proofs go through `Amount` and `Amount.toRat`
projects back to `Rat` when a caller wants the standard type.
-/
structure Amount where
  num : Int
  den : Nat
  deriving Repr, BEq, DecidableEq

namespace Amount

def ofInt (n : Int) : Amount :=
  { num := n, den := 1 }

def ofNat (n : Nat) : Amount :=
  ofInt (Int.ofNat n)

def ratio (num : Int) (den : Nat) : Amount :=
  if den = 0 then
    { num := 0, den := 1 }
  else
    { num := num, den := den }

def add (a b : Amount) : Amount :=
  { num := a.num * (b.den : Int) + b.num * (a.den : Int)
    den := a.den * b.den }

def sub (a b : Amount) : Amount :=
  { num := a.num * (b.den : Int) - b.num * (a.den : Int)
    den := a.den * b.den }

def mul (a b : Amount) : Amount :=
  { num := a.num * b.num
    den := a.den * b.den }

/-- Division by zero yields `0/1`. The sign of the divisor moves to the numerator. -/
def div (a b : Amount) : Amount :=
  if b.num = 0 then
    { num := 0, den := 1 }
  else if b.den = 0 then
    { num := 0, den := 1 }
  else
    let signed := a.num * (b.den : Int)
    let den := a.den * b.num.natAbs
    if b.num < 0 then
      { num := -signed, den := den }
    else
      { num := signed, den := den }

def neg (a : Amount) : Amount :=
  { a with num := -a.num }

/-- `a.num * b.den - b.num * a.den`, the sign of `a - b`. -/
def cmpInt (a b : Amount) : Int :=
  a.num * (b.den : Int) - b.num * (a.den : Int)

def lt (a b : Amount) : Bool := decide (a.cmpInt b < 0)
def le (a b : Amount) : Bool := decide (a.cmpInt b ≤ 0)
def gt (a b : Amount) : Bool := decide (a.cmpInt b > 0)
def ge (a b : Amount) : Bool := decide (a.cmpInt b ≥ 0)
def beq (a b : Amount) : Bool := decide (a.cmpInt b = 0)
def bne (a b : Amount) : Bool := decide (a.cmpInt b ≠ 0)

def toRat (a : Amount) : Rat :=
  a.num / (a.den : Int)

end Amount

end LeanAnything
