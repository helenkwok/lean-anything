import ClinicRouting.Model

set_option maxHeartbeats 4000000

namespace ClinicRouting

open LeanAnything

def routeDecisionWitness : NonVacuousWitness :=
  witness "route-and-sla"
    "Acuity 1 is below the uncovered premium threshold of 2."
    (.cmp .lt (.lit (n 1)) (.lit (n 2))) [] (by decide)

def resusWitness : NonVacuousWitness :=
  witness "r-resus"
    "Acuity 5 meets the resuscitation threshold."
    (.cmp .ge (.lit (n 5)) (.lit (n 5))) [] (by decide)

def premiumWitness : NonVacuousWitness :=
  witness "r-premium"
    "Acuity 4 meets the premium acute threshold."
    (.cmp .ge (.lit (n 4)) (.lit (n 4))) [] (by decide)

def acuteWitness : NonVacuousWitness :=
  witness "r-acute"
    "Acuity 4 is inside the half-open acute band ending at 5."
    (.cmp .lt (.lit (n 4)) (.lit (n 5))) [] (by decide)

def fastWitness : NonVacuousWitness :=
  witness "r-fast"
    "Acuity 2 meets the fast-track threshold."
    (.cmp .ge (.lit (n 2)) (.lit (n 2))) [] (by decide)

def standardWitness : NonVacuousWitness :=
  witness "r-standard"
    "Acuity 1 is below the fast-track threshold of 2."
    (.cmp .lt (.lit (n 1)) (.lit (n 2))) [] (by decide)

def premiumResusOverlap : Dmn.DmnOverlap where
  description := "Acuity 5 and premium status matches resuscitation and the premium acute rule."
  table := routeTable
  leftId := "r-resus"
  rightId := "r-premium"
  input := [.num (n 5), .bool true]
  witnessed := by decide

def premiumLowGap : Dmn.DmnGap where
  description := "Premium patients below acuity 2 match no rule."
  passageId := "dmn/route-and-sla"
  quote := "Premium patients with acuity below 2 are covered by no rule."
  contentHash := "fec07cc0a215bb7e0a0a13db403cfa15a058a60f578cbec13389b0b6c2c44a67"
  table := routeTable
  input := [.num (n 1), .bool true]
  uncovered := by decide

def resusOut : List Dmn.CellValue :=
  [.str "resus", .num (n 10)]

def premiumOut : List Dmn.CellValue :=
  [.str "acute", .num (n 15)]

def acuteOut : List Dmn.CellValue :=
  [.str "acute", .num (n 30)]

def fastOut : List Dmn.CellValue :=
  [.str "fasttrack", .num (n 45)]

def standardOut : List Dmn.CellValue :=
  [.str "standard", .num (n 60)]

def row (acuity : Int) (premium : Bool) : List Dmn.CellValue :=
  [.num (n acuity), .bool premium]

def routeBoundaries : Dmn.DmnBoundary where
  name := "route-thresholds"
  table := routeTable
  probes := [
    { name := "resus-threshold", input := row 5 false, expected := .hit "r-resus" resusOut },
    { name := "resus-minus-one", input := row 4 false, expected := .hit "r-acute" acuteOut },
    { name := "resus-plus-one", input := row 6 false, expected := .hit "r-resus" resusOut },
    { name := "premium-threshold", input := row 4 true, expected := .hit "r-premium" premiumOut },
    { name := "premium-minus-one", input := row 3 true, expected := .hit "r-fast" fastOut },
    { name := "premium-plus-one-overlap", input := row 5 true, expected := .conflict ["r-resus", "r-premium"] },
    { name := "fast-threshold", input := row 2 false, expected := .hit "r-fast" fastOut },
    { name := "fast-minus-one", input := row 1 false, expected := .hit "r-standard" standardOut },
    { name := "fast-plus-one", input := row 3 false, expected := .hit "r-fast" fastOut },
    { name := "premium-gap", input := row 1 true, expected := .miss }
  ]
  allPass := by decide

end ClinicRouting
