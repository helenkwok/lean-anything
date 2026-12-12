import LeanAnything

namespace ClinicRouting

open LeanAnything

def n (x : Int) : Amount :=
  Amount.ofInt x

def resusRule : Dmn.DmnRule where
  id := "r-resus"
  tests := [.cmp .ge (n 5), .any]
  outputs := [.str "resus", .num (n 10)]
  annotation := "Acuity at or above the resuscitation threshold is the resus queue."

def premiumRule : Dmn.DmnRule where
  id := "r-premium"
  tests := [.cmp .ge (n 4), .bool true]
  outputs := [.str "acute", .num (n 15)]
  annotation := "A premium patient at or above the acute threshold uses the shorter acute target."

def acuteRule : Dmn.DmnRule where
  id := "r-acute"
  tests := [.and (.cmp .ge (n 4)) (.cmp .lt (n 5)), .bool false]
  outputs := [.str "acute", .num (n 30)]
  annotation := "A non-premium patient in the acute band uses the longer acute target."

def fastRule : Dmn.DmnRule where
  id := "r-fast"
  tests := [.and (.cmp .ge (n 2)) (.cmp .lt (n 4)), .any]
  outputs := [.str "fasttrack", .num (n 45)]
  annotation := "Acuity in the fast-track band uses the fast-track queue."

def standardRule : Dmn.DmnRule where
  id := "r-standard"
  tests := [.cmp .lt (n 2), .bool false]
  outputs := [.str "standard", .num (n 60)]
  annotation := "Acuity below the fast-track band without premium status uses the standard queue."

def routeTable : Dmn.DecisionTable where
  id := "route-table"
  name := "Route and SLA"
  hitPolicy := .unique
  inputs := [
    { id := "in-acuity", name := "acuity", typeRef := "number" },
    { id := "in-premium", name := "premium", typeRef := "boolean" }
  ]
  outputs := [
    { id := "out-queue", name := "queue", typeRef := "string" },
    { id := "out-target", name := "targetMinutes", typeRef := "number" }
  ]
  rules := [resusRule, premiumRule, acuteRule, fastRule, standardRule]

def routeDecision : Rule where
  id := "route-and-sla"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla",
    quote := "Premium patients with acuity below 2 are covered by no rule.",
    contentHash := "fec07cc0a215bb7e0a0a13db403cfa15a058a60f578cbec13389b0b6c2c44a67"
  }
  span := none
  overrides := []
  amount := none

def resusDuty : Rule where
  id := "r-resus"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla/rule/r-resus",
    quote := "r-resus: >= 5 | - => \"resus\" | 10\nAcuity at or above the resuscitation threshold is the resus queue.",
    contentHash := "44f931676f5a50b676f31bad3a17f4df7750942b5d796bb910d28e7866bcddc4"
  }
  span := none
  overrides := []
  amount := some (n 5)

def premiumDuty : Rule where
  id := "r-premium"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla/rule/r-premium",
    quote := "r-premium: >= 4 | true => \"acute\" | 15\nA premium patient at or above the acute threshold uses the shorter acute target.",
    contentHash := "06f35e6c46548f32f2249dbe2eb652ad61a9512b1577e7d3abd25bc6fa37e9d3"
  }
  span := none
  overrides := []
  amount := some (n 4)

def acuteDuty : Rule where
  id := "r-acute"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla/rule/r-acute",
    quote := "r-acute: [4..5) | false => \"acute\" | 30\nA non-premium patient in the acute band uses the longer acute target.",
    contentHash := "10e950ff06ed038a8deb05a5543a7446a09f3d8fb41d1580c7f73d31adf1ec76"
  }
  span := none
  overrides := []
  amount := some (n 30)

def fastDuty : Rule where
  id := "r-fast"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla/rule/r-fast",
    quote := "r-fast: [2..4) | - => \"fasttrack\" | 45\nAcuity in the fast-track band uses the fast-track queue.",
    contentHash := "93c148254697411eba57dda14d9c9faabe467875518ecaf59108ce9e9bf15901"
  }
  span := none
  overrides := []
  amount := some (n 45)

def standardDuty : Rule where
  id := "r-standard"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "dmn/route-and-sla/rule/r-standard",
    quote := "r-standard: < 2 | false => \"standard\" | 60\nAcuity below the fast-track band without premium status uses the standard queue.",
    contentHash := "ab519feb78e915b7df97b539e6fa4e4e51df99785f274ca917c170a238e7937f"
  }
  span := none
  overrides := []
  amount := some (n 60)

end ClinicRouting
