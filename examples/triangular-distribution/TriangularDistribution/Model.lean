import LeanAnything

namespace TriangularDistribution

open LeanAnything

def n (x : Int) : Amount :=
  Amount.ofInt x

def risingDensity : Rule where
  id := "rising_density"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.1",
    quote := "The rising piece from the minimum to the mode must be 2 (x - a) / ((b - a) (c - a)), and the checked minimum is 1 minute.",
    contentHash := "7627f1cd00d17aaef667662b9fb73453686f83eda5e79d4b351883fbda36d57c"
  }
  span := none
  overrides := []
  amount := some (n 1)

def fallingDensity : Rule where
  id := "falling_density"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.2",
    quote := "The falling piece from the mode to the maximum must be 2 (b - x) / ((b - a) (b - c)), and the checked mode is 2 minutes.",
    contentHash := "d186edac19a860914cac5587656c67a8814846cfe38fcc931e322f4c7869bc6a"
  }
  span := none
  overrides := []
  amount := some (n 2)

def triangularMean : Rule where
  id := "triangular_mean"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.1",
    quote := "The mean must equal (a + b + c) / 3.",
    contentHash := "a135e208fee0026630e3e1ad1eb4a231062493d5b7604458450be640abd8cc5f"
  }
  span := none
  overrides := []
  amount := none

def triangularSecondMoment : Rule where
  id := "triangular_second_moment"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.2",
    quote := "The second moment must equal (a^2 + b^2 + c^2 + ab + ac + bc) / 6.",
    contentHash := "19cffceddddfbecb58028244a37fa73646f910f02c46fa8cc68091a13a8edf49"
  }
  span := none
  overrides := []
  amount := none

def triangularVariance : Rule where
  id := "triangular_variance"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.3",
    quote := "The variance must equal (a^2 + b^2 + c^2 - ab - ac - bc) / 18, and the checked maximum is 4 minutes.",
    contentHash := "b04deebded8c73b4225803aef07ed18689c2b3806ca815d77ba76af38f216bf9"
  }
  span := none
  overrides := []
  amount := some (n 4)

/-- `(a + b + c) / 3` for the checked integers, as an exact ratio. -/
def checkedMean (a b c : Int) : Amount :=
  Amount.div (Amount.add (Amount.add (n a) (n b)) (n c)) (n 3)

def checkedSecond (a b c : Int) : Amount :=
  Amount.div
    (Amount.add
      (Amount.add (Amount.add (Amount.mul (n a) (n a)) (Amount.mul (n b) (n b)))
        (Amount.mul (n c) (n c)))
      (Amount.add (Amount.add (Amount.mul (n a) (n b)) (Amount.mul (n a) (n c)))
        (Amount.mul (n b) (n c))))
    (n 6)

end TriangularDistribution
