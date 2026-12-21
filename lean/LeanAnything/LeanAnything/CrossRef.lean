/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
/-!
# Cross-references and definition order

A corpus of documents, a locator inside one of them, and a citation that may
have several readings. A fault is proved only when every reading fails, and a
missing source text never becomes a fault. A separate dependency graph says
that a cycle of definitions has no topological order.
-/

namespace LeanAnything.CrossRef

/-- Whether the text of a target can be consulted. -/
inductive TargetStatus where
  | active
  | deleted
  | repealed
  | missingText
  deriving DecidableEq, Repr

/-- Optional paragraph, item, and sub-item under a section. Numbers are 1-based. -/
structure ItemPath where
  paragraph : Option Nat := none
  item : Option Nat := none
  subitem : Option Nat := none
  deriving DecidableEq, Repr

/-- A place in a document: instrument id, section or article id, and an optional path. -/
structure Locator where
  docId : String
  sectionId : String
  path : ItemPath := {}
  deriving DecidableEq, Repr

/-- One section. `shape = none` means the source text is not available.
`some shape` lists paragraphs; each paragraph lists its items; each item is a sub-item count. -/
structure Section where
  id : String
  deleted : Bool := false
  shape : Option (List (List Nat)) := none
  deriving DecidableEq, Repr

/-- One document or other instrument the corpus knows about. -/
structure DocTarget where
  id : String
  status : TargetStatus := .active
  sections : List Section := []
  deriving DecidableEq, Repr

/-- The documents a citation is resolved against. -/
structure Corpus where
  docs : List DocTarget := []
  deriving DecidableEq, Repr

/-- Why a reading does not land on text that is present and in force. -/
inductive RefFault where
  | repealedDocument
  | missingSection
  | deletedSection
  | missingParagraph
  | missingItem
  | missingSubitem
  | badRelative
  | badNumbering
  deriving DecidableEq, Repr

/-- One way of reading a citation. `relative` is a "previous" reference at position `pos`,
looking `back` steps. `numbering` is the printed labels of a list. -/
inductive Reading where
  | at (loc : Locator)
  | relative (docId sectionId : String) (back pos : Nat)
  | numbering (docId sectionId : String) (labels : List Nat)
  deriving DecidableEq, Repr

/-- A citation together with every reading that was considered. -/
structure Citation where
  readings : List Reading
  deriving DecidableEq, Repr

def Corpus.findDoc (c : Corpus) (docId : String) : Option DocTarget :=
  c.docs.find? fun doc => doc.id == docId

def DocTarget.findSection (doc : DocTarget) (sectionId : String) : Option Section :=
  doc.sections.find? fun sec => sec.id == sectionId

/-- `1 ≤ i ≤ n`. -/
def within (i n : Nat) : Bool :=
  decide (1 ≤ i ∧ i ≤ n)

def checkShape (shape : List (List Nat)) (path : ItemPath) : Option RefFault :=
  match path.paragraph, path.item, path.subitem with
  | none, none, none => none
  | some p, none, none =>
    if within p shape.length then none else some .missingParagraph
  | some p, some i, none =>
    if !within p shape.length then some .missingParagraph
    else if within i (shape.getD (p - 1) []).length then none else some .missingItem
  | some p, some i, some s =>
    let items := shape.getD (p - 1) []
    if !within p shape.length then some .missingParagraph
    else if !within i items.length then some .missingItem
    else if within s (items.getD (i - 1) 0) then none else some .missingSubitem
  | none, _, _ => some .missingParagraph
  | some _, none, some _ => some .missingItem

/-- The fault at `loc`, or `none` when the locator is present. A missing text
or an unavailable shape contributes no fault. -/
def checkLocator (c : Corpus) (loc : Locator) : Option RefFault :=
  match c.findDoc loc.docId with
  | none => some .missingSection
  | some doc =>
    match doc.status with
    | .repealed => some .repealedDocument
    | .missingText => none
    | .deleted => some .deletedSection
    | .active =>
      match doc.findSection loc.sectionId with
      | none => some .missingSection
      | some sec =>
        if sec.deleted then some .deletedSection
        else
          match sec.shape with
          | none => none
          | some shape => checkShape shape loc.path

def checkReading (c : Corpus) : Reading → Option RefFault
  | .at loc => checkLocator c loc
  | .relative docId _ back pos =>
    match c.findDoc docId with
    | some doc =>
      if doc.status == .missingText then none
      else if decide (pos ≤ back) then some .badRelative else none
    | none =>
      if decide (pos ≤ back) then some .badRelative else none
  | .numbering docId sectionId labels =>
    match c.findDoc docId with
    | none => some .missingSection
    | some doc =>
      match doc.status with
      | .missingText => none
      | .repealed => some .repealedDocument
      | .deleted => some .deletedSection
      | .active =>
        match doc.findSection sectionId with
        | none => some .missingSection
        | some sec =>
          if sec.deleted then some .deletedSection
          else
            match sec.shape with
            | none => none
            | some _ =>
              if labels == List.range' 1 labels.length then none else some .badNumbering

/-- The target's text cannot be read: the document is marked `missingText`, or the
section is present and not deleted but its shape is `none`. -/
def textUnavailable (c : Corpus) (loc : Locator) : Bool :=
  match c.findDoc loc.docId with
  | none => false
  | some doc =>
    match doc.status with
    | .missingText => true
    | .active =>
      match doc.findSection loc.sectionId with
      | none => false
      | some sec => !sec.deleted && sec.shape.isNone
    | .deleted => false
    | .repealed => false

/-- A missing source text is not reported as a fault. -/
theorem checkLocator_none_of_missing {c : Corpus} {loc : Locator}
    (h : textUnavailable c loc = true) : checkLocator c loc = none := by
  unfold textUnavailable at h
  cases hdoc : c.findDoc loc.docId with
  | none => simp [hdoc] at h
  | some doc =>
    simp only [hdoc] at h
    cases hst : doc.status with
    | missingText => simp [checkLocator, hdoc, hst]
    | active =>
      simp only [hst] at h
      cases hsec : doc.findSection loc.sectionId with
      | none => simp [hsec] at h
      | some sec =>
        simp only [hsec, Bool.and_eq_true] at h
        have hdel : sec.deleted = false := by simpa using h.1
        cases hsh : sec.shape with
        | none => simp [checkLocator, hdoc, hst, hsec, hdel, hsh]
        | some _ => simp [hsh] at h
    | repealed => simp [hst] at h
    | deleted => simp [hst] at h

/-- `kind` is the fault of `readings` when the list is non-empty, the first reading
fails as `kind`, and every reading fails in some way. -/
def provedFault (c : Corpus) (kind : RefFault) (readings : List Reading) : Bool :=
  match readings with
  | [] => false
  | r :: _ => checkReading c r == some kind && readings.all fun s => (checkReading c s).isSome

/-- A proved fault names a real first reading, and no reading resolves. -/
theorem provedFault_sound {c : Corpus} {kind : RefFault} {readings : List Reading}
    (h : provedFault c kind readings = true) :
    (∃ r rest, readings = r :: rest ∧ checkReading c r = some kind) ∧
      ∀ r ∈ readings, checkReading c r ≠ none := by
  cases readings with
  | nil => simp [provedFault] at h
  | cons r rest =>
    simp only [provedFault, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
    refine ⟨⟨r, rest, rfl, h.1⟩, fun s hs => ?_⟩
    have hs' := h.2 s hs
    intro hn
    simp [hn] at hs'

/-- Every reading of a proved fault fails. An empty reading list is not a fault. -/
theorem provedFault_all_fail {c : Corpus} {kind : RefFault} {readings : List Reading}
    (h : provedFault c kind readings = true) :
    readings ≠ [] ∧ ∀ r ∈ readings, ∃ f, checkReading c r = some f := by
  obtain ⟨⟨r, rest, hr, _⟩, hall⟩ := provedFault_sound h
  refine ⟨?_, ?_⟩
  · intro hempty
    simp [hr] at hempty
  · intro s hs
    cases hf : checkReading c s with
    | none => exact absurd hf (hall s hs)
    | some f => exact ⟨f, rfl⟩

def readingFails (c : Corpus) (r : Reading) : Bool :=
  (checkReading c r).isSome

/-- A citation fails when it has a reading and every reading fails.
One successful reading is enough to keep it off the failure list. -/
def citationFails (c : Corpus) (cit : Citation) : Bool :=
  !cit.readings.isEmpty && cit.readings.all (readingFails c)

/-- `bad` is exactly the set of failing citations in `citations`. -/
def exactFailures (c : Corpus) (citations bad : List Citation) : Bool :=
  bad.all (citationFails c) &&
    citations.all (fun cit => citationFails c cit == bad.contains cit) &&
    bad.all (citations.contains ·)

theorem exactFailures_complete {c : Corpus} {citations bad : List Citation}
    (h : exactFailures c citations bad = true) :
    (∀ cit ∈ bad, citationFails c cit = true) ∧
      (∀ cit ∈ citations, citationFails c cit = true ↔ cit ∈ bad) ∧
      (∀ cit ∈ bad, cit ∈ citations) := by
  simp only [exactFailures, Bool.and_eq_true, List.all_eq_true] at h
  obtain ⟨⟨hbad, hiff⟩, hsub⟩ := h
  refine ⟨hbad, ?_, ?_⟩
  · intro cit hcit
    have hbool : citationFails c cit == bad.contains cit := hiff cit hcit
    have heq : citationFails c cit = bad.contains cit := eq_of_beq hbool
    constructor
    · intro hf
      have hcontains : bad.contains cit = true := by simpa [heq] using hf
      exact (List.contains_iff_mem).mp hcontains
    · intro hmem
      have hcontains : bad.contains cit = true := (List.contains_iff_mem).mpr hmem
      simpa [heq] using hcontains
  · intro cit hcit
    exact (List.contains_iff_mem).mp (hsub cit hcit)

/-! ## Definition order -/

/-- A defined term and the terms its definition uses. -/
structure Definition where
  term : String
  uses : List String
  deriving DecidableEq, Repr

def defined (defs : List Definition) (term : String) : Bool :=
  defs.any fun d => d.term == term

def usesTerm (defs : List Definition) (src dst : String) : Bool :=
  match defs.find? fun d => d.term == src with
  | some d => d.uses.contains dst
  | none => false

/-- Consecutive pairs of a cycle, including the edge from the last term back to the first. -/
def cyclePairs (cycle : List String) : List (String × String) :=
  match cycle with
  | [] => []
  | t :: rest => (t :: rest).zip (rest ++ [t])

/-- `cycle` is a dependency cycle when it is non-empty and each term uses the next. -/
def isCycle (defs : List Definition) (cycle : List String) : Bool :=
  match cycle with
  | [] => false
  | _ :: _ => (cyclePairs cycle).all fun p => usesTerm defs p.1 p.2

def indexFrom (i : Nat) (order : List String) (term : String) : Option Nat :=
  match order with
  | [] => none
  | x :: xs => if x == term then some i else indexFrom (i + 1) xs term

def indexOf? (order : List String) (term : String) : Option Nat :=
  indexFrom 0 order term

def indexOf! (order : List String) (term : String) : Nat :=
  (indexOf? order term).getD 0

/-- `order` defines every term, and each defined dependency appears strictly earlier. -/
def validOrder (defs : List Definition) (order : List String) : Bool :=
  defs.all fun d =>
    match indexOf? order d.term with
    | none => false
    | some i =>
      d.uses.all fun u =>
        if defined defs u then
          match indexOf? order u with
          | none => false
          | some j => decide (j < i)
        else
          true

theorem find?_mem {α : Type} {p : α → Bool} {xs : List α} {a : α}
    (h : xs.find? p = some a) : a ∈ xs ∧ p a = true := by
  induction xs with
  | nil => simp at h
  | cons x xs ih =>
    simp only [List.find?_cons] at h
    cases hp : p x with
    | true =>
      simp only [hp] at h
      cases h
      exact ⟨List.mem_cons_self .., hp⟩
    | false =>
      simp only [hp] at h
      obtain ⟨hm, ht⟩ := ih h
      exact ⟨List.mem_cons_of_mem _ hm, ht⟩

theorem usesTerm_spec {defs : List Definition} {src dst : String}
    (h : usesTerm defs src dst = true) :
    ∃ d, d ∈ defs ∧ d.term = src ∧ d.uses.contains dst = true := by
  unfold usesTerm at h
  cases hf : defs.find? fun d => d.term == src with
  | none => simp [hf] at h
  | some d =>
    simp only [hf] at h
    obtain ⟨hm, hterm⟩ := find?_mem hf
    exact ⟨d, hm, eq_of_beq hterm, h⟩

theorem defined_spec {defs : List Definition} {term : String}
    (h : defined defs term = true) : ∃ d, d ∈ defs ∧ d.term = term := by
  simp only [defined, List.any_eq_true] at h
  obtain ⟨d, hd, hbeq⟩ := h
  exact ⟨d, hd, eq_of_beq hbeq⟩

theorem isCycle_pairs {defs : List Definition} {cycle : List String}
    (h : isCycle defs cycle = true) :
    cycle ≠ [] ∧ ∀ p ∈ cyclePairs cycle, usesTerm defs p.1 p.2 = true := by
  cases cycle with
  | nil => simp [isCycle] at h
  | cons _ _ =>
    simp only [isCycle, List.all_eq_true] at h
    exact ⟨by simp, h⟩

theorem length_rot {t : String} {rest : List String} :
    (t :: rest).length = (rest ++ [t]).length := by
  simp [List.length_append]

theorem zip_fst_mem {xs ys : List String} {a : String}
    (ha : a ∈ xs) (hlen : xs.length = ys.length) : ∃ b, (a, b) ∈ xs.zip ys := by
  induction xs generalizing ys with
  | nil => cases ha
  | cons x xs ih =>
    cases ys with
    | nil => simp at hlen
    | cons y ys =>
      have hlen' : xs.length = ys.length := by
        simp only [List.length_cons] at hlen
        exact Nat.succ.inj hlen
      simp only [List.mem_cons] at ha
      cases ha with
      | inl heq =>
        subst heq
        exact ⟨y, by simp [List.zip_cons_cons]⟩
      | inr hmem =>
        obtain ⟨b, hb⟩ := ih hmem hlen'
        exact ⟨b, by simp [List.zip_cons_cons, hb]⟩

theorem zip_snd_mem {xs ys : List String} {a b : String}
    (h : (a, b) ∈ xs.zip ys) : b ∈ ys := by
  induction xs generalizing ys with
  | nil => simp [List.zip] at h
  | cons x xs ih =>
    cases ys with
    | nil => simp [List.zip] at h
    | cons y ys =>
      simp only [List.zip_cons_cons, List.mem_cons] at h
      cases h with
      | inl heq =>
        cases heq
        exact List.mem_cons_self ..
      | inr hmem =>
        exact List.mem_cons_of_mem _ (ih hmem)

theorem mem_rot {t : String} {rest : List String} {b : String}
    (h : b ∈ rest ++ [t]) : b ∈ t :: rest := by
  simp only [List.mem_append, List.mem_cons] at h
  cases h with
  | inl hrest =>
    exact List.mem_cons_of_mem _ hrest
  | inr htail =>
    cases htail with
    | inl heq =>
      subst heq
      exact List.mem_cons_self ..
    | inr hnil =>
      cases hnil

theorem mem_cycle_pair {cycle : List String} {a : String}
    (hne : cycle ≠ []) (ha : a ∈ cycle) :
    ∃ b, (a, b) ∈ cyclePairs cycle ∧ b ∈ cycle := by
  cases cycle with
  | nil => exact absurd rfl hne
  | cons t rest =>
    obtain ⟨b, hb⟩ := zip_fst_mem ha (length_rot (t := t) (rest := rest))
    exact ⟨b, hb, mem_rot (zip_snd_mem hb)⟩

theorem isCycle_defined {defs : List Definition} {cycle : List String} {a : String}
    (hc : isCycle defs cycle = true) (ha : a ∈ cycle) : defined defs a = true := by
  obtain ⟨hne, hpairs⟩ := isCycle_pairs hc
  obtain ⟨b, hb, _⟩ := mem_cycle_pair hne ha
  obtain ⟨d, hd, hterm, _⟩ := usesTerm_spec (hpairs (a, b) hb)
  simp only [defined, List.any_eq_true]
  exact ⟨d, hd, by simp [hterm]⟩

theorem validOrder_index {defs : List Definition} {order : List String} {d : Definition}
    (ho : validOrder defs order = true) (hd : d ∈ defs) :
    ∃ i, indexOf? order d.term = some i := by
  simp only [validOrder, List.all_eq_true] at ho
  have h := ho d hd
  cases hidx : indexOf? order d.term with
  | none => simp [hidx] at h
  | some i => exact ⟨i, rfl⟩

theorem validOrder_earlier {defs : List Definition} {order : List String} {d : Definition}
    {u : String} {i j : Nat} (ho : validOrder defs order = true) (hd : d ∈ defs)
    (hu : u ∈ d.uses) (hdef : defined defs u = true)
    (hi : indexOf? order d.term = some i) (hj : indexOf? order u = some j) : j < i := by
  simp only [validOrder, List.all_eq_true] at ho
  have h := ho d hd
  simp only [hi, List.all_eq_true] at h
  have hu' := h u hu
  rw [hdef, hj] at hu'
  simp only [ite_true, decide_eq_true_eq] at hu'
  exact hu'

theorem indexOf!_some {order : List String} {term : String} {i : Nat}
    (h : indexOf? order term = some i) : indexOf! order term = i := by
  simp [indexOf!, h]

theorem exists_le_min {cycle : List String} {idx : String → Nat} (hne : cycle ≠ []) :
    ∃ t, t ∈ cycle ∧ ∀ u, u ∈ cycle → idx t ≤ idx u := by
  induction cycle with
  | nil => exact absurd rfl hne
  | cons a rest ih =>
    cases rest with
    | nil =>
      refine ⟨a, List.mem_cons_self .., ?_⟩
      intro u hu
      cases hu with
      | head => exact Nat.le_refl _
      | tail _ hmem => cases hmem
    | cons b bs =>
      obtain ⟨t, ht, hmin⟩ := ih (List.cons_ne_nil b bs)
      by_cases hle : idx a ≤ idx t
      · refine ⟨a, List.mem_cons_self .., ?_⟩
        intro u hu
        cases hu with
        | head => exact Nat.le_refl _
        | tail _ hmem => exact Nat.le_trans hle (hmin u hmem)
      · have hback : idx t ≤ idx a := Or.resolve_left (Nat.le_total (idx a) (idx t)) hle
        refine ⟨t, List.mem_cons_of_mem _ ht, ?_⟩
        intro u hu
        cases hu with
        | head => exact hback
        | tail _ hmem => exact hmin u hmem

/-- A cyclic family of definitions has no order in which each term uses only earlier terms. -/
theorem circular_no_topological_order {defs : List Definition} {cycle : List String}
    (hc : isCycle defs cycle = true) (order : List String) : validOrder defs order = false := by
  cases hvo : validOrder defs order with
  | false => rfl
  | true =>
    obtain ⟨hne, hpairs⟩ := isCycle_pairs hc
    obtain ⟨t, ht, hmin⟩ := exists_le_min (cycle := cycle) (idx := indexOf! order) hne
    obtain ⟨b, hbpair, hbmem⟩ := mem_cycle_pair hne ht
    obtain ⟨d, hd, hterm, huses⟩ := usesTerm_spec (hpairs (t, b) hbpair)
    have hdefb : defined defs b = true := isCycle_defined hc hbmem
    obtain ⟨i, hi⟩ := validOrder_index hvo hd
    have htIdx : indexOf? order t = some i := by simpa [hterm] using hi
    obtain ⟨db, hdb, hdbTerm⟩ := defined_spec hdefb
    obtain ⟨j, hj⟩ := validOrder_index hvo hdb
    have hbIdx : indexOf? order b = some j := by simpa [hdbTerm] using hj
    have hlt : j < i :=
      validOrder_earlier hvo hd ((List.contains_iff_mem).mp huses) hdefb hi hbIdx
    have hminj : i ≤ j := by
      have hle := hmin b hbmem
      simpa [indexOf!_some htIdx, indexOf!_some hbIdx] using hle
    omega

/-- The two-term case of `circular_no_topological_order`, checked by `decide` on the cycle. -/
theorem mutual_cycle_no_order (order : List String) :
    validOrder [{ term := "A", uses := ["B"] }, { term := "B", uses := ["A"] }] order = false :=
  circular_no_topological_order (cycle := ["A", "B"]) (by decide) order

/-! ## Witnesses the harness records -/

/-- A proved cross-reference fault. `proved` is the `decide` proof. -/
structure FaultWitness where
  description : String
  fault : RefFault
  corpus : Corpus
  readings : List Reading
  proved : provedFault corpus fault readings = true

/-- A cycle of definitions, together with the theorem that it has no definition order. -/
structure CircularWitness where
  description : String
  defs : List Definition
  cycle : List String
  cyclic : isCycle defs cycle = true
  noOrder : ∀ order : List String, validOrder defs order = false

/-- `bad` is exactly the failing citations of `citations`. -/
structure CompletenessCheck where
  description : String
  corpus : Corpus
  citations : List Citation
  bad : List Citation
  exact : exactFailures corpus citations bad = true

end LeanAnything.CrossRef
