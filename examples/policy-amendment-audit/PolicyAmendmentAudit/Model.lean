import LeanAnything

namespace PolicyAmendmentAudit

open LeanAnything

def n (x : Int) : Amount :=
  Amount.ofInt x

def coveredRecord : Rule where
  id := "covered-record"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.1",
    quote := "A covered record means a record the office must keep, and that record is a retained record.",
    contentHash := "8d3f4caa69ef80a7033191c9ef5737d1368f51d9c7f098cb2345b803b1041fe4"
  }
  span := none
  overrides := []
  amount := none

def retainedRecord : Rule where
  id := "retained-record"
  kind := .definition
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-1/cl-1.2",
    quote := "The retained-record rule applies to every covered record.",
    contentHash := "45e64379c35497066865a8f60d72a10997fce5f2a27872dc948be10f5278fb9f"
  }
  span := none
  overrides := []
  amount := none

def baseInvoices : Rule where
  id := "base-invoices"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.1",
    quote := "The office must keep invoices for the base period.",
    contentHash := "941a670e667677344ca043612da73f039bdd37ee6b8bb80959c19c5c45e29eb7"
  }
  span := none
  overrides := []
  amount := none

def baseContracts : Rule where
  id := "base-contracts"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-2/cl-2.2",
    quote := "The office must keep contracts for the base period.",
    contentHash := "4c07649b19ffb129f8e96e148f699054696d56289d6ac76be8eee2ae47739e4e"
  }
  span := none
  overrides := []
  amount := none

def amendment1Invoices : Rule where
  id := "amendment-1-invoices"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-3/cl-3.1",
    quote := "Amendment 1 requires the office to keep invoices for the shorter period.",
    contentHash := "4dfb742986610a22d00262af25bb75e9fd97292fe0f465e65184157ae67fcde4"
  }
  span := none
  overrides := []
  amount := none

def amendment2Invoices : Rule where
  id := "amendment-2-invoices"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-4/cl-4.1",
    quote := "Amendment 2 requires the office to keep invoices for the shortest period.",
    contentHash := "e70aa453e658c8188dec79c744cef91ba9063c4b665c7ae27abd709bf5d78e7b"
  }
  span := none
  overrides := []
  amount := none

def voidRestores : Rule where
  id := "void-restores"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-4/cl-4.2",
    quote := "After Amendment 2 is voided the office must keep invoices for the shorter period again.",
    contentHash := "634f5ee6455c3c8564905bbf5fde3042fd5414cbd152c4d1512a13132ebbec93"
  }
  span := none
  overrides := []
  amount := none

def archiveRef : Rule where
  id := "archive-ref"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.1",
    quote := "Storage must follow clause 9 of the repealed Archive Act.",
    contentHash := "6cf3097a85d9261be8b7a35fb6c7db23d4e4444ae7cffcf374085d1b8f8c9c44"
  }
  span := none
  overrides := []
  amount := none

def previousParagraph : Rule where
  id := "previous-paragraph"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.2",
    quote := "This clause is paragraph 1 and must cite the previous paragraph.",
    contentHash := "428fca7edb05045ae874e5912c7eda0d3fe5ef327eb43ea509580bc5b23d59c0"
  }
  span := none
  overrides := []
  amount := none

def ambiguousRef : Rule where
  id := "ambiguous-ref"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.3",
    quote := "Invoice keeping must follow clause 2.1 or clause 3.1.",
    contentHash := "9144fce6b579d99eb73c58b0e81d63d2f4654e4f25e4870f35edd6b97d4be4b4"
  }
  span := none
  overrides := []
  amount := none

def contractRef : Rule where
  id := "contract-ref"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.4",
    quote := "Contract keeping must follow clause 2.2.",
    contentHash := "39b7db47dcf8a6c44a848ddd8068e38d8c5477dd378052ebd9cafcb8e0092f3c"
  }
  span := none
  overrides := []
  amount := none

def annexDuty : Rule where
  id := "annex-duty"
  kind := .duty
  fidelity := .modeled
  ref := {
    passageId := "doc/sec-5/cl-5.5",
    quote := "The annex must stay outside the invoice and contract duties.",
    contentHash := "2c4ebf10c5ac6ed03890fa322b1f59404ed0dc5a7539cbac3908bada99d2cea2"
  }
  span := none
  overrides := []
  amount := none

def coveredRecordWitness : NonVacuousWitness :=
  witness "covered-record" "The modeled duty flag is set." (.cmp .eq (.var "covered-record") (.lit (n 1))) [("covered-record", n 1)] (by decide)

def retainedRecordWitness : NonVacuousWitness :=
  witness "retained-record" "The modeled duty flag is set." (.cmp .eq (.var "retained-record") (.lit (n 1))) [("retained-record", n 1)] (by decide)

def baseInvoicesWitness : NonVacuousWitness :=
  witness "base-invoices" "The modeled duty flag is set." (.cmp .eq (.var "base-invoices") (.lit (n 1))) [("base-invoices", n 1)] (by decide)

def baseContractsWitness : NonVacuousWitness :=
  witness "base-contracts" "The modeled duty flag is set." (.cmp .eq (.var "base-contracts") (.lit (n 1))) [("base-contracts", n 1)] (by decide)

def amendment1InvoicesWitness : NonVacuousWitness :=
  witness "amendment-1-invoices" "The modeled duty flag is set." (.cmp .eq (.var "amendment-1-invoices") (.lit (n 1))) [("amendment-1-invoices", n 1)] (by decide)

def amendment2InvoicesWitness : NonVacuousWitness :=
  witness "amendment-2-invoices" "The modeled duty flag is set." (.cmp .eq (.var "amendment-2-invoices") (.lit (n 1))) [("amendment-2-invoices", n 1)] (by decide)

def voidRestoresWitness : NonVacuousWitness :=
  witness "void-restores" "The modeled duty flag is set." (.cmp .eq (.var "void-restores") (.lit (n 1))) [("void-restores", n 1)] (by decide)

def archiveRefWitness : NonVacuousWitness :=
  witness "archive-ref" "The modeled duty flag is set." (.cmp .eq (.var "archive-ref") (.lit (n 1))) [("archive-ref", n 1)] (by decide)

def previousParagraphWitness : NonVacuousWitness :=
  witness "previous-paragraph" "The modeled duty flag is set." (.cmp .eq (.var "previous-paragraph") (.lit (n 1))) [("previous-paragraph", n 1)] (by decide)

def ambiguousRefWitness : NonVacuousWitness :=
  witness "ambiguous-ref" "The modeled duty flag is set." (.cmp .eq (.var "ambiguous-ref") (.lit (n 1))) [("ambiguous-ref", n 1)] (by decide)

def contractRefWitness : NonVacuousWitness :=
  witness "contract-ref" "The modeled duty flag is set." (.cmp .eq (.var "contract-ref") (.lit (n 1))) [("contract-ref", n 1)] (by decide)

def annexDutyWitness : NonVacuousWitness :=
  witness "annex-duty" "The modeled duty flag is set." (.cmp .eq (.var "annex-duty") (.lit (n 1))) [("annex-duty", n 1)] (by decide)

end PolicyAmendmentAudit
