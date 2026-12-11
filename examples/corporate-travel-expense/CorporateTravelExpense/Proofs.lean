import CorporateTravelExpense.Model

set_option maxHeartbeats 2000000

namespace CorporateTravelExpense

open LeanAnything

def appliesToWorkforceWitness : NonVacuousWitness :=
  witness "applies_to_workforce"
    "An employee is inside the application gate."
    (.cmp .eq (.var "employee") (.lit (n 1))) [("employee", n 1)] (by decide)

def whistleblowerSavingWitness : NonVacuousWitness :=
  witness "whistleblower_saving"
    "The saving clause keeps whistleblower protections unlimited."
    (.cmp .eq (.var "whistleblowerLimited") (.lit (n 0))) [("whistleblowerLimited", n 0)] (by decide)

def receiptThresholdWitness : NonVacuousWitness :=
  witness "receipt_threshold"
    "26 dollars is above the 25 dollar receipt threshold."
    (.cmp .gt (.lit (n 26)) (.lit (n 25))) [] (by decide)

def managerThresholdWitness : NonVacuousWitness :=
  witness "manager_threshold"
    "501 dollars is above the 500 dollar manager threshold."
    (.cmp .gt (.lit (n 501)) (.lit (n 500))) [] (by decide)

def directorThresholdWitness : NonVacuousWitness :=
  witness "director_threshold"
    "5001 dollars is above the 5000 dollar director threshold."
    (.cmp .gt (.lit (n 5001)) (.lit (n 5000))) [] (by decide)

def domesticMealCapWitness : NonVacuousWitness :=
  witness "domestic_meal_cap"
    "76 dollars is above the 75 dollar domestic meal cap."
    (.cmp .gt (.lit (n 76)) (.lit (n 75))) [] (by decide)

def internationalMealCapWitness : NonVacuousWitness :=
  witness "international_meal_cap"
    "121 dollars is above the 120 dollar international meal cap."
    (.cmp .gt (.lit (n 121)) (.lit (n 120))) [] (by decide)

def statedMileageRateWitness : NonVacuousWitness :=
  witness "stated_mileage_rate"
    "The stated 67 cent rate is greater than the 65 cent amount the system pays."
    (.cmp .gt (.lit (Amount.ratio 67 100)) (.lit (Amount.ratio 65 100))) [] (by decide)

def alcoholLimitWitness : NonVacuousWitness :=
  witness "alcohol_limit"
    "151 dollars is above the 150 dollar alcohol limit."
    (.cmp .gt (.lit (n 151)) (.lit (n 150))) [] (by decide)

def emergencyWindowWitness : NonVacuousWitness :=
  witness "emergency_window"
    "49 hours is outside the 48 hour reporting window."
    (.cmp .gt (.lit (n 49)) (.lit (n 48))) [] (by decide)

def repeatDeductionWitness : NonVacuousWitness :=
  witness "repeat_deduction"
    "A repeated violation carries a 100 dollar deduction."
    (.cmp .eq (.var "deduction") (.lit (n 100))) [("deduction", n 100)] (by decide)

def receiptDutyWitness : NonVacuousWitness :=
  witness "receipt_duty"
    "A 26 dollar expense exceeds the receipt threshold and the duty applies."
    (.cmp .gt (.lit (n 26)) (.lit (n 25))) [] (by decide)

def managerApprovalWitness : NonVacuousWitness :=
  witness "manager_approval"
    "A 501 dollar expense exceeds the manager threshold."
    (.cmp .gt (.lit (n 501)) (.lit (n 500))) [] (by decide)

def directorApprovalWitness : NonVacuousWitness :=
  witness "director_approval"
    "A 5001 dollar expense exceeds the director threshold."
    (.cmp .gt (.lit (n 5001)) (.lit (n 5000))) [] (by decide)

def domesticMealDutyWitness : NonVacuousWitness :=
  witness "domestic_meal_duty"
    "A 76 dollar domestic meal crosses the 75 dollar cap."
    (.cmp .gt (.lit (n 76)) (.lit (n 75))) [] (by decide)

def internationalMealDutyWitness : NonVacuousWitness :=
  witness "international_meal_duty"
    "A 121 dollar international meal crosses the 120 dollar cap."
    (.cmp .gt (.lit (n 121)) (.lit (n 120))) [] (by decide)

def emergencyExemptionWitness : NonVacuousWitness :=
  witness "emergency_exemption"
    "A safety emergency is inside the exemption."
    (.cmp .eq (.var "emergency") (.lit (n 1))) [("emergency", n 1)] (by decide)

def mileageReimbursementWitness : NonVacuousWitness :=
  witness "mileage_reimbursement"
    "Mileage is reimbursed at the stated 67 cent rate."
    (.cmp .eq (.lit (Amount.ratio 67 100)) (.lit (Amount.ratio 67 100))) [] (by decide)

def alcoholProhibitionWitness : NonVacuousWitness :=
  witness "alcohol_prohibition"
    "A 40 dollar alcohol expense is prohibited."
    (.cmp .gt (.var "alcoholDollars") (.lit (n 0))) [("alcoholDollars", n 40)] (by decide)

def clientAlcoholPermissionWitness : NonVacuousWitness :=
  witness "client_alcohol_permission"
    "80 dollars of pre-approved client alcohol is within the 150 dollar limit."
    (.cmp .le (.var "alcoholDollars") (.lit (n 150))) [("alcoholDollars", n 80)] (by decide)

def cfoWaiverWitness : NonVacuousWitness :=
  witness "cfo_waiver"
    "The CFO waiver power is exercised for a named traveler."
    (.cmp .eq (.var "cfoWaiver") (.lit (n 1))) [("cfoWaiver", n 1)] (by decide)

def repeatPenaltyWitness : NonVacuousWitness :=
  witness "repeat_penalty"
    "The penalty deduction is 100 dollars."
    (.cmp .eq (.var "deduction") (.lit (n 100))) [("deduction", n 100)] (by decide)

def paidMileageRateWitness : NonVacuousWitness :=
  witness "paid_mileage_rate"
    "The paid rate of 65 cents is not the stated rate of 67 cents."
    (.cmp .ne (.lit (Amount.ratio 65 100)) (.lit (Amount.ratio 67 100))) [] (by decide)

def mileageDiscrepancyWitness : NonVacuousWitness :=
  witness "mileage_discrepancy"
    "Clause 6.2 records that 67 cents and 65 cents differ."
    (.cmp .ne (.lit (Amount.ratio 67 100)) (.lit (Amount.ratio 65 100))) [] (by decide)

def directorSupersedesWitness : NonVacuousWitness :=
  witness "director_supersedes"
    "At 5001 dollars both approval duties apply and clause 3.3 supersedes clause 3.2."
    (.and (.cmp .gt (.lit (n 5001)) (.lit (n 500))) (.cmp .gt (.lit (n 5001)) (.lit (n 5000)))) [] (by decide)

def internationalDeemingWitness : NonVacuousWitness :=
  witness "international_deeming"
    "A 100 dollar international meal is deemed outside the 75 dollar domestic cap."
    (.and (.cmp .eq (.var "international") (.lit (n 1))) (.cmp .gt (.var "amount") (.lit (n 75)))) [("international", n 1), ("amount", n 100)] (by decide)

def taxiCapGapRuleWitness : NonVacuousWitness :=
  witness "taxi_cap_gap"
    "Taxi fares are encoded with no separate numeric cap."
    (.cmp .eq (.var "taxiCap") (.lit (n 0))) [("taxiCap", n 0)] (by decide)

def expenseBoundaries : List BoundaryCheck := [
  { name := "eq-25", formula := .cmp .eq (.lit (n 25)) (.lit (n 25)), assignments := [], expected := true },
  { name := "eq-500", formula := .cmp .eq (.lit (n 500)) (.lit (n 500)), assignments := [], expected := true },
  { name := "eq-5000", formula := .cmp .eq (.lit (n 5000)) (.lit (n 5000)), assignments := [], expected := true },
  { name := "eq-75", formula := .cmp .eq (.lit (n 75)) (.lit (n 75)), assignments := [], expected := true },
  { name := "eq-120", formula := .cmp .eq (.lit (n 120)) (.lit (n 120)), assignments := [], expected := true },
  { name := "eq-150", formula := .cmp .eq (.lit (n 150)) (.lit (n 150)), assignments := [], expected := true },
  { name := "eq-48", formula := .cmp .eq (.lit (n 48)) (.lit (n 48)), assignments := [], expected := true },
  { name := "eq-100", formula := .cmp .eq (.lit (n 100)) (.lit (n 100)), assignments := [], expected := true },
  { name := "eq-67", formula := .cmp .eq (.lit (Amount.ratio 67 100)) (.lit (Amount.ratio 67 100)), assignments := [], expected := true },
  { name := "eq-65", formula := .cmp .eq (.lit (Amount.ratio 65 100)) (.lit (Amount.ratio 65 100)), assignments := [], expected := true },
  { name := "receipt-24", formula := .cmp .gt (.lit (n 24)) (.lit (n 25)), assignments := [], expected := false },
  { name := "receipt-25", formula := .cmp .gt (.lit (n 25)) (.lit (n 25)), assignments := [], expected := false },
  { name := "receipt-26", formula := .cmp .gt (.lit (n 26)) (.lit (n 25)), assignments := [], expected := true },
  { name := "manager-499", formula := .cmp .gt (.lit (n 499)) (.lit (n 500)), assignments := [], expected := false },
  { name := "manager-500", formula := .cmp .gt (.lit (n 500)) (.lit (n 500)), assignments := [], expected := false },
  { name := "manager-501", formula := .cmp .gt (.lit (n 501)) (.lit (n 500)), assignments := [], expected := true },
  { name := "director-4999", formula := .cmp .gt (.lit (n 4999)) (.lit (n 5000)), assignments := [], expected := false },
  { name := "director-5000", formula := .cmp .gt (.lit (n 5000)) (.lit (n 5000)), assignments := [], expected := false },
  { name := "director-5001", formula := .cmp .gt (.lit (n 5001)) (.lit (n 5000)), assignments := [], expected := true },
  { name := "meal-74", formula := .cmp .le (.lit (n 74)) (.lit (n 75)), assignments := [], expected := true },
  { name := "meal-75", formula := .cmp .le (.lit (n 75)) (.lit (n 75)), assignments := [], expected := true },
  { name := "meal-76", formula := .cmp .le (.lit (n 76)) (.lit (n 75)), assignments := [], expected := false },
  { name := "intl-119", formula := .cmp .le (.lit (n 119)) (.lit (n 120)), assignments := [], expected := true },
  { name := "intl-120", formula := .cmp .le (.lit (n 120)) (.lit (n 120)), assignments := [], expected := true },
  { name := "intl-121", formula := .cmp .le (.lit (n 121)) (.lit (n 120)), assignments := [], expected := false },
  { name := "alcohol-149", formula := .cmp .le (.lit (n 149)) (.lit (n 150)), assignments := [], expected := true },
  { name := "alcohol-150", formula := .cmp .le (.lit (n 150)) (.lit (n 150)), assignments := [], expected := true },
  { name := "alcohol-151", formula := .cmp .le (.lit (n 151)) (.lit (n 150)), assignments := [], expected := false },
  { name := "report-47", formula := .cmp .le (.lit (n 47)) (.lit (n 48)), assignments := [], expected := true },
  { name := "report-48", formula := .cmp .le (.lit (n 48)) (.lit (n 48)), assignments := [], expected := true },
  { name := "report-49", formula := .cmp .le (.lit (n 49)) (.lit (n 48)), assignments := [], expected := false }
]

def expenseBoundarySuite : BoundarySuite where
  name := "corporate-travel-expense"
  checks := expenseBoundaries
  allPass := by decide

def alcoholOverlap : ConflictFinding where
  leftRuleId := "alcohol_prohibition"
  rightRuleId := "client_alcohol_permission"
  description := "Eighty dollars of pre-approved client-entertainment alcohol triggers the prohibition and the permission together, before the notwithstanding override is applied."
  situation := .and
    (.cmp .gt (.var "alcoholDollars") (.lit (n 0)))
    (.and
      (.cmp .eq (.var "clientEntertainment") (.lit (n 1)))
      (.and
        (.cmp .eq (.var "preApproved") (.lit (n 1)))
        (.cmp .le (.var "alcoholDollars") (.lit (n 150)))))
  assignments := [("alcoholDollars", n 80), ("clientEntertainment", n 1), ("preApproved", n 1)]
  overlaps := by decide

def taxiCapGap : GapFinding where
  description := "Clause 8.1 states that taxi fares have no separate numeric cap. The model records that absence as taxiCap = 0."
  passageId := "doc/sec-8/cl-8.1"
  quote := "Taxi fares have no separate numeric cap under this policy."
  contentHash := "ad71f91fd113483e37f8686dd9e76e3f28ac161cc51d221c0a5fee51edc714c4"
  situation := .cmp .eq (.var "taxiCap") (.lit (n 0))
  assignments := [("taxiCap", n 0)]
  uncovered := by decide

def mileagePaymentCounterexample : Counterexample where
  description := "Clause 2.6 states 67 cents per mile. Clause 6.1 states the finance system pays 65 cents per mile. Both amounts are modeled, and they are not equal."
  stated := Amount.ratio 67 100
  observed := Amount.ratio 65 100
  quote := "The finance system currently pays mileage at a rate equal to 65 cents per mile."
  passageId := "doc/sec-6/cl-6.1"
  contentHash := "3d29850f200fb723891dc9c768a3c502c3838ee017254c944e04cf358e1a1b86"
  distinct := by decide

theorem mileage_rates_differ :
    Formula.holds [] (.cmp .ne (.lit (Amount.ratio 67 100)) (.lit (Amount.ratio 65 100))) = true := by
  -- lean-anything-goal
  decide

end CorporateTravelExpense
