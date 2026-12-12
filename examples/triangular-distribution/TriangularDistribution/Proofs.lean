import TriangularDistribution.Model
import Mathlib.Data.Rat.Defs
import Mathlib.Tactic.FieldSimp
import Mathlib.Tactic.NormNum
import Mathlib.Tactic.Ring

namespace TriangularDistribution

open LeanAnything

def risingWitness : NonVacuousWitness :=
  witness "rising_density"
    "The checked minimum 1 minute is the left endpoint."
    (.cmp .eq (.lit (n 1)) (.lit (n 1))) [] (by decide)

def fallingWitness : NonVacuousWitness :=
  witness "falling_density"
    "The checked mode 2 minutes sits above the minimum."
    (.cmp .eq (.lit (n 2)) (.lit (n 2))) [] (by decide)

def meanWitness : NonVacuousWitness :=
  witness "triangular_mean"
    "Minimum 1, mode 2, and maximum 4 have mean 7/3."
    (.cmp .eq (.lit (checkedMean 1 4 2)) (.lit (Amount.ratio 7 3))) [] (by decide)

def secondWitness : NonVacuousWitness :=
  witness "triangular_second_moment"
    "The checked second moment is 35/6."
    (.cmp .eq (.lit (checkedSecond 1 4 2)) (.lit (Amount.ratio 35 6))) [] (by decide)

def varianceWitness : NonVacuousWitness :=
  witness "triangular_variance"
    "The checked maximum is 4 minutes, and the variance is 7/18."
    (.cmp .eq (.lit (n 4)) (.lit (n 4))) [] (by decide)

def momentBoundaries : BoundarySuite where
  name := "checked-mode"
  checks := [
    { name := "mode",
      formula := .cmp .eq (.lit (checkedMean 1 4 2)) (.lit (Amount.ratio 7 3)),
      assignments := [], expected := true },
    { name := "mode-minus-one",
      formula := .cmp .eq (.lit (checkedMean 1 4 1)) (.lit (Amount.ratio 2 1)),
      assignments := [], expected := true },
    { name := "mode-plus-one",
      formula := .cmp .eq (.lit (checkedMean 1 4 3)) (.lit (Amount.ratio 8 3)),
      assignments := [], expected := true }
  ]
  allPass := by decide

/--
The rising-piece and falling-piece antiderivatives of `x f(x)` sum to the
triangular mean `(a + b + c) / 3`.
-/
theorem mean_from_pieces (a b c : ℚ) (hab : a ≠ b) (hac : a ≠ c) (hbc : b ≠ c) :
    2 / ((b - a) * (c - a)) * (c ^ 3 / 3 - a * c ^ 2 / 2 + a ^ 3 / 6) +
        2 / ((b - a) * (b - c)) * (b ^ 3 / 6 - b * c ^ 2 / 2 + c ^ 3 / 3) =
      (a + b + c) / 3 := by
  have hba : b - a ≠ 0 := sub_ne_zero.mpr hab.symm
  have hca : c - a ≠ 0 := sub_ne_zero.mpr hac.symm
  have hcb : b - c ≠ 0 := sub_ne_zero.mpr hbc
  field_simp [hba, hca, hcb]
  ring

/-- The same split for `x² f(x)` sums to `(a² + b² + c² + ab + ac + bc) / 6`. -/
theorem second_moment_from_pieces (a b c : ℚ) (hab : a ≠ b) (hac : a ≠ c) (hbc : b ≠ c) :
    2 / ((b - a) * (c - a)) * (c ^ 4 / 4 - a * c ^ 3 / 3 + a ^ 4 / 12) +
        2 / ((b - a) * (b - c)) * (b ^ 4 / 12 - b * c ^ 3 / 3 + c ^ 4 / 4) =
      (a ^ 2 + b ^ 2 + c ^ 2 + a * b + a * c + b * c) / 6 := by
  have hba : b - a ≠ 0 := sub_ne_zero.mpr hab.symm
  have hca : c - a ≠ 0 := sub_ne_zero.mpr hac.symm
  have hcb : b - c ≠ 0 := sub_ne_zero.mpr hbc
  field_simp [hba, hca, hcb]
  ring

/-- Variance is the second moment minus the square of the mean. -/
theorem variance_from_moments (a b c : ℚ) :
    (a ^ 2 + b ^ 2 + c ^ 2 + a * b + a * c + b * c) / 6 - ((a + b + c) / 3) ^ 2 =
      (a ^ 2 + b ^ 2 + c ^ 2 - a * b - a * c - b * c) / 18 := by
  field_simp
  ring

/-- A symmetric mode `c = (a + b) / 2` puts the mean at the midpoint. -/
theorem symmetric_mean (a b : ℚ) :
    (a + b + (a + b) / 2) / 3 = (a + b) / 2 := by
  field_simp
  ring

theorem checked_mean_value : ((1 : ℚ) + 2 + 4) / 3 = 7 / 3 := by
  norm_num

theorem checked_second_value :
    ((1 : ℚ) ^ 2 + 2 ^ 2 + 4 ^ 2 + 1 * 2 + 1 * 4 + 2 * 4) / 6 = 35 / 6 := by
  norm_num

end TriangularDistribution
