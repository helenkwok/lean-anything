import LeanAnything

namespace CorporateTravelExpense

open LeanAnything

/-
Flags in witnesses are exact 0/1 amounts, not source quantities:
`employee`, `contractor`, `international`, `alcoholDollars`, `clientEntertainment`,
`preApproved`, `emergency`, `cfoWaiver`, `repeated`, `whistleblowerLimited`, and `taxiCap`.
`taxiCap = 0` encodes clause 8.1, which states that taxi fares have no numeric cap.
Mileage rates are exact cent/dollar ratios (`Amount.ratio cents 100`).
-/

def n (x : Int) : Amount :=
  Amount.ofInt x

def statedMileage : Amount :=
  Amount.ratio 67 100

def paidMileage : Amount :=
  Amount.ratio 65 100

def appliesToWorkforce : Rule where
  id := "applies_to_workforce"
  kind := .applicationGate
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.1",
    quote := "This policy applies to employees and contractors who incur costs on behalf of the company.",
    contentHash := "4b6c915d6d13573a41a3a26af52a1aec0c96799ecfd3e791c0aae04a064939e3"
  }
  span := none
  overrides := []
  amount := none

def whistleblowerSaving : Rule where
  id := "whistleblower_saving"
  kind := .saving
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.2",
    quote := "Nothing in this policy limits statutory whistleblower protections.",
    contentHash := "3de9e2666d3c14fc5058a939fed151ea0e10f6a019b621aa1c8b3fe7eec17c18"
  }
  span := none
  overrides := []
  amount := none

def receiptThreshold : Rule where
  id := "receipt_threshold"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.1",
    quote := "The receipt threshold is 25 dollars.",
    contentHash := "1a35c64a8e3d34c2ad5d9c06fed8ceae20dc2bd2e33550c5161820772e3d4059"
  }
  span := none
  overrides := []
  amount := some (n 25)

def managerThreshold : Rule where
  id := "manager_threshold"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.2",
    quote := "The manager approval threshold is 500 dollars.",
    contentHash := "b66115c8d7741e6256495769383779845244e8e0c839f9c3e0776d3634d1459d"
  }
  span := none
  overrides := []
  amount := some (n 500)

def directorThreshold : Rule where
  id := "director_threshold"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.3",
    quote := "The director approval threshold is 5000 dollars.",
    contentHash := "d65c7769b0db50712b2d94e1f6a711df5245e0a827a8b18fe26bc10dcb8739a4"
  }
  span := none
  overrides := []
  amount := some (n 5000)

def domesticMealCap : Rule where
  id := "domestic_meal_cap"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.4",
    quote := "The domestic daily meal cap is 75 dollars.",
    contentHash := "843228346381f1316600611839232ae6fac4997193a9209987d7756b416f6541"
  }
  span := none
  overrides := []
  amount := some (n 75)

def internationalMealCap : Rule where
  id := "international_meal_cap"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.5",
    quote := "The international daily meal cap is 120 dollars.",
    contentHash := "7a8123b67c63a2c6ed97916304c7e649c0fa50a9dc47220b6619d37b25747567"
  }
  span := none
  overrides := []
  amount := some (n 120)

def statedMileageRate : Rule where
  id := "stated_mileage_rate"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.6",
    quote := "The stated mileage reimbursement rate is 67 cents per mile.",
    contentHash := "db935c81018381802538d151fddc394ccabff90ca3a9567ba66b59f2a9eb084c"
  }
  span := none
  overrides := []
  amount := some (Amount.ratio 67 100)

def alcoholLimit : Rule where
  id := "alcohol_limit"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.7",
    quote := "The client entertainment alcohol limit is 150 dollars per person.",
    contentHash := "8aa3771cc6468c4b7d8e9e1577cb76a634b728080b0b90ce51ec4a3aec8b98e4"
  }
  span := none
  overrides := []
  amount := some (n 150)

def emergencyWindow : Rule where
  id := "emergency_window"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.8",
    quote := "The emergency reporting window is 48 hours.",
    contentHash := "dd8d0a184da2ce8a944d92ae8f96ecfaa5478e1e4a667fec22548351f4d0fc09"
  }
  span := none
  overrides := []
  amount := some (n 48)

def repeatDeduction : Rule where
  id := "repeat_deduction"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.9",
    quote := "The repeated-violation payroll deduction is 100 dollars.",
    contentHash := "9ab685e39b8e774abe52f254297a303b6414d201774ae8d60dd179aa7d9d1cfc"
  }
  span := none
  overrides := []
  amount := some (n 100)

def receiptDuty : Rule where
  id := "receipt_duty"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.1",
    quote := "Employees must submit receipts for any expense exceeding 25 dollars.",
    contentHash := "b27e13fa4d1f4c78fce3072f45dbc3b257cc96ec85019ecc0ab34e76dbe42323"
  }
  span := none
  overrides := []
  amount := some (n 25)

def managerApproval : Rule where
  id := "manager_approval"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.2",
    quote := "Expenses exceeding 500 dollars require manager approval.",
    contentHash := "de53b15a225f8a6a3c4342002dc1e21e8d52f602908a89b95a4a0895e7b6901f"
  }
  span := none
  overrides := []
  amount := some (n 500)

def directorApproval : Rule where
  id := "director_approval"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.3",
    quote := "Expenses exceeding 5000 dollars require director approval, notwithstanding the manager approval duty in clause 3.2.",
    contentHash := "f01a283f017ba9469dea443967338a1f36385061e3011ce381f4581920621c37"
  }
  span := none
  overrides := [
    { kind := .notwithstanding, targetRuleId := "manager_approval", quote := "notwithstanding the manager approval duty in clause 3.2" }
  ]
  amount := some (n 5000)

def domesticMealDuty : Rule where
  id := "domestic_meal_duty"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.4",
    quote := "Meal expenses are subject to the domestic daily meal cap of 75 dollars, except during international travel.",
    contentHash := "0387bb6eddedb3352ba42ebe439a3e1df1d5ba0742ec6753503d90cef314b6df"
  }
  span := none
  overrides := [
    { kind := .subjectTo, targetRuleId := "domestic_meal_cap", quote := "subject to the domestic daily meal cap of 75 dollars" },
    { kind := .exception, targetRuleId := "international_meal_duty", quote := "except during international travel" }
  ]
  amount := some (n 75)

def internationalMealDuty : Rule where
  id := "international_meal_duty"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.5",
    quote := "During international travel, meal expenses are subject to the international daily meal cap of 120 dollars.",
    contentHash := "d4d59ae9f87444d17c76a8ce7112aeaf2da31ed2e65927cf4eba697e20021d50"
  }
  span := none
  overrides := [
    { kind := .subjectTo, targetRuleId := "international_meal_cap", quote := "subject to the international daily meal cap of 120 dollars" }
  ]
  amount := some (n 120)

def emergencyExemption : Rule where
  id := "emergency_exemption"
  kind := .exemption
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.6",
    quote := "Safety-related emergency expenses are exempt from pre-approval, subject to a written report within 48 hours.",
    contentHash := "080fbe58a31e034b443f556f8618f0a4afc971fae5a0ed888a06db906c210c72"
  }
  span := none
  overrides := [
    { kind := .subjectTo, targetRuleId := "emergency_window", quote := "subject to a written report within 48 hours" }
  ]
  amount := some (n 48)

def mileageReimbursement : Rule where
  id := "mileage_reimbursement"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.7",
    quote := "Mileage is reimbursed at the stated rate of 67 cents per mile.",
    contentHash := "136f2692e808e6a7de5b64487837f7e0271b1a29ec3ffe5f1a52eaa2dcafef43"
  }
  span := none
  overrides := []
  amount := some (Amount.ratio 67 100)

def alcoholProhibition : Rule where
  id := "alcohol_prohibition"
  kind := .prohibition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-4/cl-4.1",
    quote := "Alcohol expenses are prohibited.",
    contentHash := "6a997b4e1b88b7602230499340956fea9ddd841e07413dbb36a96cddabac6ba6"
  }
  span := none
  overrides := []
  amount := none

def clientAlcoholPermission : Rule where
  id := "client_alcohol_permission"
  kind := .permission
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-4/cl-4.2",
    quote := "Notwithstanding clause 4.1, a client entertainment meal that includes alcohol is permitted when the alcohol portion does not exceed 150 dollars per person and the meal was pre-approved.",
    contentHash := "c2399b4f28536c50607c60ba555869e50cbc76db8738c3567463d304de135913"
  }
  span := none
  overrides := [
    { kind := .notwithstanding, targetRuleId := "alcohol_prohibition", quote := "Notwithstanding clause 4.1" }
  ]
  amount := some (n 150)

def cfoWaiver : Rule where
  id := "cfo_waiver"
  kind := .power
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.1",
    quote := "The Chief Financial Officer may waive the domestic daily meal cap for a named traveler.",
    contentHash := "26f12e6c94976900b3abb42cfe2dc5c79db4fb3d747ae74ef5c92a0527adc864"
  }
  span := none
  overrides := []
  amount := none

def repeatPenalty : Rule where
  id := "repeat_penalty"
  kind := .penalty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.2",
    quote := "A repeated violation of this policy results in a payroll deduction of 100 dollars.",
    contentHash := "ecb1578212d3e952533cdab6b2f2dd199f38885c84ee25c12fba866a78cc083b"
  }
  span := none
  overrides := []
  amount := some (n 100)

def paidMileageRate : Rule where
  id := "paid_mileage_rate"
  kind := .definition
  fidelity := .counterexample
  ref := {
    passageId := "doc/sec-6/cl-6.1",
    quote := "The finance system currently pays mileage at a rate equal to 65 cents per mile.",
    contentHash := "3d29850f200fb723891dc9c768a3c502c3838ee017254c944e04cf358e1a1b86"
  }
  span := none
  overrides := []
  amount := some (Amount.ratio 65 100)

def mileageDiscrepancy : Rule where
  id := "mileage_discrepancy"
  kind := .definition
  fidelity := .counterexample
  ref := {
    passageId := "doc/sec-6/cl-6.2",
    quote := "The difference between the stated rate of 67 cents and the paid rate of 65 cents is an identified discrepancy.",
    contentHash := "a41c0a9c4793592af300398248ee5fd891b5ef3fe7b879f0c4028999c453a84f"
  }
  span := none
  overrides := []
  amount := none

def directorSupersedes : Rule where
  id := "director_supersedes"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-7/cl-7.1",
    quote := "Clause 3.3 supersedes clause 3.2 when the director approval threshold is met.",
    contentHash := "cb85b6fe2b7ca3c5066fcd0490d9d690dae28ec0e446512f90b5cdd4ed021345"
  }
  span := none
  overrides := [
    { kind := .supersedes, targetRuleId := "manager_approval", quote := "supersedes clause 3.2" }
  ]
  amount := none

def internationalDeeming : Rule where
  id := "international_deeming"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-7/cl-7.2",
    quote := "International meals under clause 3.5 are deemed not to be governed by the domestic cap in clause 3.4.",
    contentHash := "87a541f5c56a6b58ac16fdf01b357474bd4f588a4677dce3526a246fcc5f84b8"
  }
  span := none
  overrides := [
    { kind := .deeming, targetRuleId := "domestic_meal_duty", quote := "deemed not to be governed by the domestic cap in clause 3.4" }
  ]
  amount := none

def taxiCapGapRule : Rule where
  id := "taxi_cap_gap"
  kind := .definition
  fidelity := .«partial»
  ref := {
    passageId := "doc/sec-8/cl-8.1",
    quote := "Taxi fares have no separate numeric cap under this policy.",
    contentHash := "ad71f91fd113483e37f8686dd9e76e3f28ac161cc51d221c0a5fee51edc714c4"
  }
  span := none
  overrides := []
  amount := none

end CorporateTravelExpense
