import PolicyAmendmentAudit.Model

set_option maxHeartbeats 4000000

namespace PolicyAmendmentAudit

open LeanAnything.CrossRef
open LeanAnything.Timeline

/-! ## Corpus -/

def archiveAct : DocTarget where
  id := "archive-act"
  status := .repealed
  sections := [{ id := "9", shape := some [] }]

def lostManual : DocTarget where
  id := "lost-manual"
  status := .missingText

def retention : DocTarget where
  id := "retention"
  status := .active
  sections := [
    { id := "2.1", shape := some [[]] },
    { id := "2.2", shape := some [[]] },
    { id := "4.9", deleted := true },
    { id := "8.8", shape := none },
    { id := "list", shape := some [[]] }
  ]

def corpus : Corpus where
  docs := [archiveAct, lostManual, retention]

def atLoc (doc sectionId : String) (path : ItemPath := {}) : Reading :=
  .at { docId := doc, sectionId := sectionId, path := path }

def danglingReadings : List Reading := [
  atLoc "archive-act" "9",
  atLoc "retention" "99"
]

def ambiguousCitation : Citation where
  readings := [atLoc "retention" "3.1", atLoc "retention" "2.1"]

def danglingCitation : Citation where
  readings := danglingReadings

def badRelativeCitation : Citation where
  readings := [.relative "retention" "2.2" 1 1]

def goodRelativeCitation : Citation where
  readings := [.relative "retention" "2.2" 1 2]

def badNumberingCitation : Citation where
  readings := [.numbering "retention" "list" [1, 3]]

def goodNumberingCitation : Citation where
  readings := [.numbering "retention" "list" [1, 2]]

def deletedCitation : Citation where
  readings := [atLoc "retention" "4.9"]

def missingParagraphCitation : Citation where
  readings := [atLoc "retention" "2.2" { paragraph := some 2 }]

def lostCitation : Citation where
  readings := [atLoc "lost-manual" "1" { paragraph := some 3 }]

def missingShapeCitation : Citation where
  readings := [atLoc "retention" "8.8" { paragraph := some 5 }]

def goodSectionCitation : Citation where
  readings := [atLoc "retention" "2.2"]

def citations : List Citation := [
  danglingCitation, ambiguousCitation, badRelativeCitation, goodRelativeCitation,
  badNumberingCitation, goodNumberingCitation, deletedCitation, missingParagraphCitation,
  lostCitation, missingShapeCitation, goodSectionCitation
]

def badCitations : List Citation := [
  danglingCitation, badRelativeCitation, badNumberingCitation, deletedCitation,
  missingParagraphCitation
]

def policyDefs : List Definition := [
  { term := "covered record", uses := ["retained record"] },
  { term := "retained record", uses := ["covered record"] }
]

def policyCycle : List String := ["covered record", "retained record"]

/-! ## Timeline -/

def dBase : Date := ⟨2020, 1, 1⟩
def dAmend1 : Date := ⟨2022, 1, 1⟩
def dAmend2 : Date := ⟨2024, 6, 1⟩
def dVoid : Date := ⟨2025, 3, 1⟩

def baseText : Version where
  id := "base"
  effective := dBase

def amendment1 : Version where
  id := "amendment-1"
  effective := dAmend1
  changes := [{ clauseId := "invoices", action := .override }]

def amendment2 : Version where
  id := "amendment-2"
  effective := dAmend2
  voidedOn := some dVoid
  changes := [{ clauseId := "invoices", action := .override }]

def versions : List Version := [baseText, amendment1, amendment2]

def retentionInstrument : Instrument where
  id := "retention"
  versions := versions

def invoiceBase := "The office must keep invoices for the base period."
def invoiceAmend1 := "Amendment 1 requires the office to keep invoices for the shorter period."
def invoiceAmend2 := "Amendment 2 requires the office to keep invoices for the shortest period."
def contractText := "The office must keep contracts for the base period."
def annexText := "The annex must stay outside the invoice and contract duties."

def versionBody (versionId invoice : String) : VersionText where
  versionId := versionId
  clauses := [
    { clauseId := "invoices", text := invoice },
    { clauseId := "contracts", text := contractText },
    { clauseId := "annex", text := annexText, outOfScope := true }
  ]

def texts : List VersionText := [
  versionBody "base" invoiceBase,
  versionBody "amendment-1" invoiceAmend1,
  versionBody "amendment-2" invoiceAmend2
]

def modeled (id invoice : String) : List ModeledRule := [
  { id := id, cites := [
      { clauseId := "invoices", quote := invoice },
      { clauseId := "contracts", quote := contractText }
    ] }
]

def baseRules : List ModeledRule := modeled "base-rule" invoiceBase
def amend1Rules : List ModeledRule := modeled "amendment-1-rule" invoiceAmend1
def amend2Rules : List ModeledRule := modeled "amendment-2-rule" invoiceAmend2

def rulesAt (d : Date) : List ModeledRule :=
  match (activeVersionAt versions d).map (·.id) with
  | some "base" => baseRules
  | some "amendment-1" => amend1Rules
  | some "amendment-2" => amend2Rules
  | _ => []

theorem rulesAt_agrees (d1 d2 : Date)
    (h : signature versions d1 = signature versions d2) : rulesAt d1 = rulesAt d2 := by
  simp only [rulesAt, activeVersionAt_of_signature h]

/-! ## Witnesses -/

def danglingRef : FaultWitness where
  description := "Clause 9 of the repealed Archive Act fails on every reading."
  fault := .repealedDocument
  corpus := corpus
  readings := danglingReadings
  proved := by decide

def definedInCircle : CircularWitness where
  description := "covered record and retained record are defined from each other."
  defs := policyDefs
  cycle := policyCycle
  cyclic := by decide
  noOrder := circular_no_topological_order (cycle := policyCycle) (by decide)

def onlyBrokenRefs : CompletenessCheck where
  description := "Those five citations are the only broken references."
  corpus := corpus
  citations := citations
  bad := badCitations
  exact := by decide

theorem ambiguous_is_not_a_fault : citationFails corpus ambiguousCitation = false := by
  decide

theorem lost_manual_is_not_a_fault :
    checkLocator corpus
        { docId := "lost-manual", sectionId := "1", path := { paragraph := some 3 } } = none :=
  checkLocator_none_of_missing (by decide)

theorem missing_shape_is_not_a_fault :
    checkLocator corpus
        { docId := "retention", sectionId := "8.8", path := { paragraph := some 5 } } = none :=
  checkLocator_none_of_missing (by decide)

theorem voiding_restores_amendment1 :
    activeVersionAt versions dVoid = some amendment1 :=
  voiding_restores_prior_of_three (by decide) (by decide) rfl (by decide)

theorem instrument_status_matches :
    retentionInstrument.clauseStatusAt "invoices" dVoid =
      clauseStatusAt versions "invoices" dVoid := by
  rfl

theorem restored_invoice_in_force :
    passageInForce versions texts dVoid { clauseId := "invoices", quote := invoiceAmend1 } = true := by
  decide

theorem cite_base : rules_cite_text_in_force versions texts (rulesAt dBase) dBase = true := by
  decide

theorem cite_amend1 : rules_cite_text_in_force versions texts (rulesAt dAmend1) dAmend1 = true := by
  decide

theorem cite_amend2 : rules_cite_text_in_force versions texts (rulesAt dAmend2) dAmend2 = true := by
  decide

theorem cite_void : rules_cite_text_in_force versions texts (rulesAt dVoid) dVoid = true := by
  decide

theorem cite_before : rules_cite_text_in_force versions texts (rulesAt ⟨0, 0, 0⟩) ⟨0, 0, 0⟩ = true := by
  decide

theorem citeRegimes : rules_cite_text_in_force_regimes versions texts rulesAt = true := by
  decide

theorem coverRegimes : rules_cover_text_regimes versions texts rulesAt = true := by
  decide

theorem invoices_not_yet_in_force :
    clauseStatusAt versions "invoices" ⟨2019, 12, 31⟩ = .notYetInForce := by
  decide

def regimeTrace : InForceTrace where
  description := "Every regime's quotes are in force, and every live clause is cited or out of scope."
  versions := versions
  texts := texts
  rulesAt := rulesAt
  citesHold := rules_cite_text_in_force_of_regimes rulesAt_agrees citeRegimes
  coversHold := rules_cover_text_of_regimes rulesAt_agrees coverRegimes

end PolicyAmendmentAudit
