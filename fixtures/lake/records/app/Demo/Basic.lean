import RuleCore

/-! The words sorry, axiom and native_decide in a comment are not findings. -/
namespace Demo
open RuleCore

def limit : Nat := 25

def rules : List Rule := [
  { id := "FEE-1", docId := "fees", page := 3, quote := "A fee over 25 dollars needs a receipt." }]

def single : Rule :=
  { id := "FEE-2", docId := "fees", page := 4, quote := "A fee of 25 dollars or less does not." }

def needsReceipt (fee : Nat) : Bool := decide (fee > limit)

theorem at_limit : needsReceipt 25 = false := by decide
theorem over_limit (n : Nat) (h : n > 25) : needsReceipt n = true := by
  simp [needsReceipt, limit, h]
theorem excluded (p : Prop) : p ∨ ¬ p := Classical.em p

end Demo
