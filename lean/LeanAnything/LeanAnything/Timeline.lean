/-
Copyright 2026 lean-anything contributors
SPDX-License-Identifier: Apache-2.0
-/
/-!
# Versions in force on a date

A total order on calendar dates, a list of versions of one instrument, and the
status of a clause on a date. Voiding a later version restores the earlier one.
Properties of every date reduce to the finite list of regime probes, because
the version in force depends only on which boundary dates have been reached.
-/

namespace LeanAnything.Timeline

/-- A calendar date. Order is the `yyyymmdd` key, so it is total and decidable. -/
structure Date where
  year : Nat
  month : Nat
  day : Nat
  deriving DecidableEq, Repr

def Date.toNat (d : Date) : Nat :=
  d.year * 10000 + d.month * 100 + d.day

def Date.zero : Date :=
  ⟨0, 0, 0⟩

instance : LE Date :=
  ⟨fun a b => a.toNat ≤ b.toNat⟩

instance : LT Date :=
  ⟨fun a b => a.toNat < b.toNat⟩

theorem Date.le_def {a b : Date} : a ≤ b ↔ a.toNat ≤ b.toNat :=
  Iff.rfl

theorem Date.lt_def {a b : Date} : a < b ↔ a.toNat < b.toNat :=
  Iff.rfl

instance (a b : Date) : Decidable (a ≤ b) :=
  decidable_of_decidable_of_iff (p := a.toNat ≤ b.toNat) Date.le_def.symm

instance (a b : Date) : Decidable (a < b) :=
  decidable_of_decidable_of_iff (p := a.toNat < b.toNat) Date.lt_def.symm

theorem Date.le_refl (a : Date) : a ≤ a :=
  Nat.le_refl _

theorem Date.le_trans {a b c : Date} (h1 : a ≤ b) (h2 : b ≤ c) : a ≤ c :=
  Nat.le_trans h1 h2

theorem Date.le_total (a b : Date) : a ≤ b ∨ b ≤ a :=
  Nat.le_total a.toNat b.toNat

theorem Date.le_antisymm_key {a b : Date} (h1 : a ≤ b) (h2 : b ≤ a) : a.toNat = b.toNat :=
  Nat.le_antisymm h1 h2

theorem Date.lt_iff_not_le {a b : Date} : a < b ↔ ¬ b ≤ a := by
  rw [Date.lt_def, Date.le_def]
  constructor
  · intro hlt hle
    exact Nat.not_le_of_gt hlt hle
  · intro h
    exact Nat.gt_of_not_le h

theorem Date.not_lt_of_le {a b : Date} (h : b ≤ a) : ¬ a < b := by
  intro hlt
  exact (Date.lt_iff_not_le.mp hlt) h

theorem Date.zero_le (a : Date) : Date.zero ≤ a := by
  rw [Date.le_def]
  exact Nat.zero_le _

/-- What a version does to one clause. -/
inductive ClauseAction where
  | original
  | override
  | suspend
  | repeal
  deriving DecidableEq, Repr

/-- The status of a clause on a date. -/
inductive ClauseStatus where
  | notYetInForce
  | original
  | modified
  | suspended
  | repealed
  deriving DecidableEq, Repr

structure ClauseChange where
  clauseId : String
  action : ClauseAction
  deriving DecidableEq, Repr

/-- One promulgated version. `voidedOn` drops it from that date on, which brings
the previous still-effective version back into force. -/
structure Version where
  id : String
  effective : Date
  repealOn : Option Date := none
  voidedOn : Option Date := none
  changes : List ClauseChange := []
  deriving DecidableEq, Repr

/-- An instrument is the sequence of its versions, listed from earliest to latest. -/
structure Instrument where
  id : String
  versions : List Version
  deriving DecidableEq, Repr

def Version.inForce (v : Version) (d : Date) : Bool :=
  decide (v.effective ≤ d) &&
    (match v.repealOn with
      | none => true
      | some r => decide (d < r)) &&
    (match v.voidedOn with
      | none => true
      | some vd => decide (d < vd))

def Version.actionOn (v : Version) (clauseId : String) : ClauseAction :=
  match v.changes.find? fun c => c.clauseId == clauseId with
  | some c => c.action
  | none => .original

/-- `versionInForce d` takes the version second so list filters do not confuse it
with a predicate on the date. -/
def versionInForce (d : Date) (v : Version) : Bool :=
  v.inForce d

/-- The last version in the list that is in force on `d`. Later entries win. -/
def activeVersionAt (versions : List Version) (d : Date) : Option Version :=
  (versions.filter (versionInForce d)).getLast?

def clauseStatusAt (versions : List Version) (clauseId : String) (d : Date) : ClauseStatus :=
  if versions.all fun v => decide (d < v.effective) then
    .notYetInForce
  else
    match activeVersionAt versions d with
    | none => .repealed
    | some v =>
      match v.actionOn clauseId with
      | .original => .original
      | .override => .modified
      | .suspend => .suspended
      | .repeal => .repealed

def Instrument.activeVersionAt (i : Instrument) (d : Date) : Option Version :=
  LeanAnything.Timeline.activeVersionAt i.versions d

def Instrument.clauseStatusAt (i : Instrument) (clauseId : String) (d : Date) : ClauseStatus :=
  LeanAnything.Timeline.clauseStatusAt i.versions clauseId d

theorem Version.not_inForce_of_voided {v : Version} {d voidAt : Date}
    (hv : v.voidedOn = some voidAt) (hd : voidAt ≤ d) : v.inForce d = false := by
  simp [Version.inForce, hv, decide_eq_false (Date.not_lt_of_le hd)]

theorem activeVersionAt_skip_last {earlier later : Version} {d : Date}
    (he : earlier.inForce d = true) (hl : later.inForce d = false) :
    activeVersionAt [earlier, later] d = some earlier := by
  unfold activeVersionAt
  have he' : versionInForce d earlier = true := he
  have hl' : versionInForce d later = false := hl
  rw [List.filter_cons_of_pos he']
  rw [List.filter_cons_of_neg (by simp [hl'])]
  rw [List.filter_nil, List.getLast?_singleton]

/-- Voiding `later` on `d` restores `earlier` when `earlier` is still in force. -/
theorem voiding_restores_prior {earlier later : Version} {d voidAt : Date}
    (he : earlier.inForce d = true) (hv : later.voidedOn = some voidAt) (hd : voidAt ≤ d) :
    activeVersionAt [earlier, later] d = some earlier :=
  activeVersionAt_skip_last he (Version.not_inForce_of_voided hv hd)

/-- The same restoration when a base version sits under the one that returns. -/
theorem voiding_restores_prior_of_three {base mid later : Version} {d voidAt : Date}
    (hb : base.inForce d = true) (hm : mid.inForce d = true)
    (hv : later.voidedOn = some voidAt) (hd : voidAt ≤ d) :
    activeVersionAt [base, mid, later] d = some mid := by
  have hl : later.inForce d = false := Version.not_inForce_of_voided hv hd
  unfold activeVersionAt
  have hb' : versionInForce d base = true := hb
  have hm' : versionInForce d mid = true := hm
  have hl' : versionInForce d later = false := hl
  rw [List.filter_cons_of_pos hb']
  rw [List.filter_cons_of_pos hm']
  rw [List.filter_cons_of_neg (by simp [hl'])]
  rw [List.filter_nil, List.getLast?_cons_cons, List.getLast?_singleton]

/-! ## Regimes -/

def boundaryDates (versions : List Version) : List Date :=
  versions.flatMap fun v => v.effective :: v.repealOn.toList ++ v.voidedOn.toList

/-- The latest boundary date at or before `d`, if any boundary has been reached. -/
def maxBoundLE (bounds : List Date) (d : Date) : Option Date :=
  match bounds with
  | [] => none
  | b :: bs =>
    match maxBoundLE bs d with
    | none => if decide (b ≤ d) then some b else none
    | some m => if decide (b ≤ d) && decide (m ≤ b) then some b else some m

/-- Bool signature of which boundary dates are at or before `d`. -/
def signature (versions : List Version) (d : Date) : List Bool :=
  (boundaryDates versions).map fun b => decide (b ≤ d)

/-- One probe before every boundary, plus every boundary date.
A date shares its in-force version with one of these probes. -/
def probes (versions : List Version) : List Date :=
  let bounds := boundaryDates versions
  let head := if bounds.any fun b => decide (b ≤ Date.zero) then [] else [Date.zero]
  head ++ bounds

structure Regime where
  probe : Date
  activeId : Option String
  deriving DecidableEq, Repr

def regimes (versions : List Version) : List Regime :=
  (probes versions).map fun d =>
    { probe := d, activeId := (activeVersionAt versions d).map fun v => v.id }

theorem map_eq_on_mem {α β : Type} {f g : α → β} {xs : List α} {a : α}
    (h : xs.map f = xs.map g) (ha : a ∈ xs) : f a = g a := by
  induction xs with
  | nil => cases ha
  | cons x xs ih =>
    simp only [List.map_cons, List.cons.injEq] at h
    simp only [List.mem_cons] at ha
    cases ha with
    | inl heq =>
      cases heq
      exact h.1
    | inr hmem =>
      exact ih h.2 hmem

theorem boundary_mem_effective {versions : List Version} {v : Version}
    (hv : v ∈ versions) : v.effective ∈ boundaryDates versions := by
  induction versions with
  | nil => cases hv
  | cons x xs ih =>
    simp only [boundaryDates, List.flatMap_cons, List.mem_append, List.mem_cons] at hv ⊢
    cases hv with
    | inl heq =>
      cases heq
      exact Or.inl (by simp)
    | inr hmem =>
      exact Or.inr (ih hmem)

theorem boundary_mem_repeal {versions : List Version} {v : Version} {r : Date}
    (hv : v ∈ versions) (hr : v.repealOn = some r) : r ∈ boundaryDates versions := by
  induction versions with
  | nil => cases hv
  | cons x xs ih =>
    simp only [boundaryDates, List.flatMap_cons, List.mem_append, List.mem_cons] at hv ⊢
    cases hv with
    | inl heq =>
      cases heq
      simp [hr]
    | inr hmem =>
      exact Or.inr (ih hmem)

theorem boundary_mem_void {versions : List Version} {v : Version} {r : Date}
    (hv : v ∈ versions) (hr : v.voidedOn = some r) : r ∈ boundaryDates versions := by
  induction versions with
  | nil => cases hv
  | cons x xs ih =>
    simp only [boundaryDates, List.flatMap_cons, List.mem_append, List.mem_cons] at hv ⊢
    cases hv with
    | inl heq =>
      cases heq
      simp [hr]
    | inr hmem =>
      exact Or.inr (ih hmem)

theorem maxBoundLE_nil (d : Date) : maxBoundLE [] d = none := by
  rfl

theorem maxBoundLE_cons_none {b : Date} {bs : List Date} {d : Date}
    (hm : maxBoundLE bs d = none) :
    maxBoundLE (b :: bs) d = if decide (b ≤ d) then some b else none := by
  simp [maxBoundLE, hm]

theorem maxBoundLE_cons_some {b m : Date} {bs : List Date} {d : Date}
    (hm : maxBoundLE bs d = some m) :
    maxBoundLE (b :: bs) d = if decide (b ≤ d) && decide (m ≤ b) then some b else some m := by
  simp [maxBoundLE, hm]

theorem maxBoundLE_spec {bounds : List Date} {d : Date} :
    match maxBoundLE bounds d with
    | none => ∀ b ∈ bounds, ¬ b ≤ d
    | some g => g ∈ bounds ∧ g ≤ d ∧ ∀ b ∈ bounds, b ≤ d → b ≤ g := by
  induction bounds with
  | nil =>
    rw [maxBoundLE_nil]
    intro b hb
    cases hb
  | cons b bs ih =>
    cases hm : maxBoundLE bs d with
    | none =>
      have ih' : ∀ x ∈ bs, ¬ x ≤ d := by simpa [hm] using ih
      by_cases hb : b ≤ d
      · have step : maxBoundLE (b :: bs) d = some b := by
          rw [maxBoundLE_cons_none hm]
          simp [decide_eq_true hb]
        simp only [step]
        refine ⟨List.mem_cons_self .., hb, ?_⟩
        intro x hx hle
        simp only [List.mem_cons] at hx
        cases hx with
        | inl heq =>
          subst heq
          exact Date.le_refl _
        | inr hmem =>
          exact absurd hle (ih' x hmem)
      · have step : maxBoundLE (b :: bs) d = none := by
          rw [maxBoundLE_cons_none hm, decide_eq_false hb]
          simp [Bool.false_eq_true]
        simp only [step]
        intro x hx
        simp only [List.mem_cons] at hx
        cases hx with
        | inl heq =>
          subst heq
          exact hb
        | inr hmem =>
          exact ih' x hmem
    | some m =>
      have ih' : m ∈ bs ∧ m ≤ d ∧ ∀ x ∈ bs, x ≤ d → x ≤ m := by simpa [hm] using ih
      by_cases hb : b ≤ d
      · by_cases hmb : m ≤ b
        · have step : maxBoundLE (b :: bs) d = some b := by
            rw [maxBoundLE_cons_some hm]
            simp [decide_eq_true hb, decide_eq_true hmb]
          simp only [step]
          refine ⟨List.mem_cons_self .., hb, ?_⟩
          intro x hx hle
          simp only [List.mem_cons] at hx
          cases hx with
          | inl heq =>
            subst heq
            exact Date.le_refl _
          | inr hmem =>
            exact Date.le_trans (ih'.2.2 x hmem hle) hmb
        · have hbm : b ≤ m := Or.resolve_left (Date.le_total m b) hmb
          have step : maxBoundLE (b :: bs) d = some m := by
            rw [maxBoundLE_cons_some hm, decide_eq_true hb, decide_eq_false hmb, Bool.and_false]
            simp [Bool.false_eq_true]
          simp only [step]
          refine ⟨List.mem_cons_of_mem _ ih'.1, ih'.2.1, ?_⟩
          intro x hx hle
          simp only [List.mem_cons] at hx
          cases hx with
          | inl heq =>
            cases heq
            exact hbm
          | inr hmem =>
            exact ih'.2.2 x hmem hle
      · have step : maxBoundLE (b :: bs) d = some m := by
          rw [maxBoundLE_cons_some hm, decide_eq_false hb, Bool.false_and]
          simp [Bool.false_eq_true]
        simp only [step]
        refine ⟨List.mem_cons_of_mem _ ih'.1, ih'.2.1, ?_⟩
        intro x hx hle
        simp only [List.mem_cons] at hx
        cases hx with
        | inl heq =>
          subst heq
          exact absurd hle hb
        | inr hmem =>
          exact ih'.2.2 x hmem hle

theorem map_decide_eq {bounds : List Date} {d g : Date}
    (h : ∀ b ∈ bounds, decide (b ≤ d) = decide (b ≤ g)) :
    bounds.map (fun b => decide (b ≤ d)) = bounds.map (fun b => decide (b ≤ g)) :=
  List.map_congr_left h

theorem signature_eq_of_max {versions : List Version} {d g : Date}
    (h : maxBoundLE (boundaryDates versions) d = some g) :
    signature versions d = signature versions g := by
  have spec := maxBoundLE_spec (bounds := boundaryDates versions) (d := d)
  simp only [h] at spec
  obtain ⟨_, hgd, hmax⟩ := spec
  apply map_decide_eq
  intro b hb
  by_cases hbled : b ≤ d
  · exact (decide_eq_true hbled).trans (decide_eq_true (hmax b hb hbled)).symm
  · have hbgg : ¬ b ≤ g := fun hbg => hbled (Date.le_trans hbg hgd)
    exact (decide_eq_false hbled).trans (decide_eq_false hbgg).symm

theorem maxBoundLE_eq_none {bounds : List Date} {d : Date}
    (h : ∀ b ∈ bounds, ¬ b ≤ d) : maxBoundLE bounds d = none := by
  induction bounds with
  | nil => rfl
  | cons b bs ih =>
    have htail := ih fun x hx => h x (List.mem_cons_of_mem _ hx)
    rw [maxBoundLE_cons_none htail, decide_eq_false (h b (List.mem_cons_self ..))]
    simp [Bool.false_eq_true]

theorem maxBoundLE_none_of_zero {bounds : List Date} {d : Date}
    (h : maxBoundLE bounds d = none) : maxBoundLE bounds Date.zero = none := by
  have spec := maxBoundLE_spec (bounds := bounds) (d := d)
  simp only [h] at spec
  exact maxBoundLE_eq_none fun b hb hle => spec b hb (Date.le_trans hle (Date.zero_le d))

theorem signature_eq_of_none {versions : List Version} {d probe : Date}
    (hd : maxBoundLE (boundaryDates versions) d = none)
    (hp : maxBoundLE (boundaryDates versions) probe = none) :
    signature versions d = signature versions probe := by
  have specd := maxBoundLE_spec (bounds := boundaryDates versions) (d := d)
  have specp := maxBoundLE_spec (bounds := boundaryDates versions) (d := probe)
  simp only [hd] at specd
  simp only [hp] at specp
  apply map_decide_eq
  intro b hb
  exact (decide_eq_false (specd b hb)).trans (decide_eq_false (specp b hb)).symm

theorem any_false_of_not_le {bounds : List Date}
    (h : ∀ b ∈ bounds, ¬ b ≤ Date.zero) :
    bounds.any (fun b => decide (b ≤ Date.zero)) = false := by
  induction bounds with
  | nil => rfl
  | cons b bs ih =>
    simp only [List.any_cons, Bool.or_eq_false_iff]
    exact ⟨by simp [decide_eq_false (h b List.mem_cons_self)],
      ih fun x hx => h x (List.mem_cons_of_mem _ hx)⟩

/-- Every date shares its boundary signature with one probe. -/
theorem exists_probe (versions : List Version) (d : Date) :
    ∃ p, p ∈ probes versions ∧ signature versions d = signature versions p := by
  cases hm : maxBoundLE (boundaryDates versions) d with
  | some g =>
    have spec := maxBoundLE_spec (bounds := boundaryDates versions) (d := d)
    simp only [hm] at spec
    exact ⟨g, List.mem_append_right _ spec.1, signature_eq_of_max hm⟩
  | none =>
    have hzero := maxBoundLE_none_of_zero hm
    have specz := maxBoundLE_spec (bounds := boundaryDates versions) (d := Date.zero)
    simp only [hzero] at specz
    have hany := any_false_of_not_le specz
    have hmem : Date.zero ∈ probes versions := by
      simp [probes, hany]
    exact ⟨Date.zero, hmem, signature_eq_of_none hm hzero⟩

theorem decide_lt_iff_not_le (d e : Date) : decide (d < e) = !decide (e ≤ d) := by
  cases hlt : decide (d < e) <;> cases hle : decide (e ≤ d) <;> simp_all [Date.lt_iff_not_le]

theorem filter_congr {α : Type} {p q : α → Bool} {xs : List α}
    (h : ∀ a, a ∈ xs → p a = q a) : xs.filter p = xs.filter q := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    have hx : p x = q x := h x (List.mem_cons_self ..)
    have hxs : ∀ a, a ∈ xs → p a = q a := fun a ha => h a (List.mem_cons_of_mem _ ha)
    cases hpx : p x
    · have hqx : q x = false := by rw [← hx, hpx]
      rw [List.filter_cons_of_neg (by simp [hpx]), List.filter_cons_of_neg (by simp [hqx])]
      exact ih hxs
    · have hqx : q x = true := by rw [← hx, hpx]
      rw [List.filter_cons_of_pos (by simp [hpx]), List.filter_cons_of_pos (by simp [hqx])]
      exact congrArg (fun tail => x :: tail) (ih hxs)

theorem Version.inForce_of_signature {versions : List Version} {v : Version} {d1 d2 : Date}
    (hv : v ∈ versions) (hs : signature versions d1 = signature versions d2) :
    v.inForce d1 = v.inForce d2 := by
  have he := map_eq_on_mem (by simpa only [signature] using hs) (boundary_mem_effective hv)
  cases hrep : v.repealOn with
  | none =>
    cases hvoid : v.voidedOn with
    | none =>
      simp only [Version.inForce, hrep, hvoid]
      simp only [Bool.and_true]
      exact he
    | some vd =>
      have hvLe := map_eq_on_mem (by simpa only [signature] using hs) (boundary_mem_void hv hvoid)
      have hvLt : decide (d1 < vd) = decide (d2 < vd) := by
        rw [decide_lt_iff_not_le, decide_lt_iff_not_le, hvLe]
      simp only [Version.inForce, hrep, hvoid]
      rw [he, hvLt]
  | some r =>
    have hreLe := map_eq_on_mem (by simpa only [signature] using hs) (boundary_mem_repeal hv hrep)
    have hre : decide (d1 < r) = decide (d2 < r) := by
      rw [decide_lt_iff_not_le, decide_lt_iff_not_le, hreLe]
    cases hvoid : v.voidedOn with
    | none =>
      simp only [Version.inForce, hrep, hvoid]
      rw [he, hre]
    | some vd =>
      have hvLe := map_eq_on_mem (by simpa only [signature] using hs) (boundary_mem_void hv hvoid)
      have hvLt : decide (d1 < vd) = decide (d2 < vd) := by
        rw [decide_lt_iff_not_le, decide_lt_iff_not_le, hvLe]
      simp only [Version.inForce, hrep, hvoid]
      rw [he, hre, hvLt]

theorem activeVersionAt_of_signature {versions : List Version} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    activeVersionAt versions d1 = activeVersionAt versions d2 := by
  unfold activeVersionAt
  exact congrArg List.getLast?
    (filter_congr fun _ hv => Version.inForce_of_signature hv hs)

theorem lt_effective_eq {versions : List Version} {d1 d2 : Date} {v : Version}
    (hv : v ∈ versions) (hs : signature versions d1 = signature versions d2) :
    decide (d1 < v.effective) = decide (d2 < v.effective) := by
  have hle := map_eq_on_mem (by simpa only [signature] using hs) (boundary_mem_effective hv)
  rw [decide_lt_iff_not_le d1 v.effective, decide_lt_iff_not_le d2 v.effective, hle]

theorem all_congr {p q : Version → Bool} {xs : List Version}
    (h : ∀ v, v ∈ xs → p v = q v) : xs.all p = xs.all q := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    rw [List.all_cons, List.all_cons, h x (List.mem_cons_self ..)]
    exact congrArg (fun rest => q x && rest) (ih fun v hv => h v (List.mem_cons_of_mem _ hv))

theorem notYetFlag {versions : List Version} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    (versions.all fun v => decide (d1 < v.effective)) =
      (versions.all fun v => decide (d2 < v.effective)) :=
  all_congr fun _ hv => lt_effective_eq hv hs

theorem clauseStatusAt_of_signature {versions : List Version} {clauseId : String} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    clauseStatusAt versions clauseId d1 = clauseStatusAt versions clauseId d2 := by
  unfold clauseStatusAt
  rw [notYetFlag hs, activeVersionAt_of_signature hs]

/-- A predicate that depends only on the boundary signature holds for every date
once it holds on `probes`. -/
theorem regime_reduction {versions : List Version} {P : Date → Bool}
    (hagree : ∀ d1 d2 : Date, signature versions d1 = signature versions d2 → P d1 = P d2)
    (hall : (probes versions).all P = true) (d : Date) : P d = true := by
  obtain ⟨p, hp, hs⟩ := exists_probe versions d
  have hP : P p = true := (List.all_eq_true.mp hall) p hp
  rw [hagree d p hs]
  exact hP

/-! ## In-force traceability -/

structure ClauseText where
  clauseId : String
  text : String
  normative : Bool := true
  outOfScope : Bool := false
  deriving DecidableEq, Repr

structure VersionText where
  versionId : String
  clauses : List ClauseText
  deriving DecidableEq, Repr

structure CitationQuote where
  clauseId : String
  quote : String
  deriving DecidableEq, Repr

structure ModeledRule where
  id : String
  cites : List CitationQuote
  deriving DecidableEq, Repr

def clauseLive (status : ClauseStatus) : Bool :=
  match status with
  | .original => true
  | .modified => true
  | .suspended => false
  | .repealed => false
  | .notYetInForce => false

/-- `quote` occurs in `text`. Written with `==`, `take`, and `drop` so `decide` can
reduce it; `String.contains` does not reduce in the kernel. -/
def quoteInFuel (fuel : Nat) (quote text : String) : Bool :=
  match fuel with
  | 0 => false
  | n + 1 =>
    if quote == "" || quote == (text.take quote.length).copy then true
    else if text == "" then false
    else quoteInFuel n quote (text.drop 1).copy

def quoteIn (quote text : String) : Bool :=
  quote == "" || quote == text || quoteInFuel (text.length + 1) quote text

/-- The cited quote belongs to a live clause of the version in force on `d`. -/
def passageInForce (versions : List Version) (texts : List VersionText)
    (d : Date) (cite : CitationQuote) : Bool :=
  match activeVersionAt versions d with
  | none => false
  | some v =>
    if clauseLive (clauseStatusAt versions cite.clauseId d) then
      match texts.find? fun block => block.versionId == v.id with
      | none => false
      | some block =>
        match block.clauses.find? fun clause => clause.clauseId == cite.clauseId with
        | none => false
        | some clause => quoteIn cite.quote clause.text
    else
      false

/-- Every modeled quote is in force on `d`: active, and neither suspended nor repealed.
Superseded wording is absent from the active version, so it fails this check. -/
def rules_cite_text_in_force (versions : List Version) (texts : List VersionText)
    (rules : List ModeledRule) (d : Date) : Bool :=
  rules.all fun rule => rule.cites.all fun cite => passageInForce versions texts d cite

def activeNormativeClauses (versions : List Version) (texts : List VersionText)
    (d : Date) : List ClauseText :=
  match activeVersionAt versions d with
  | none => []
  | some v =>
    match texts.find? fun block => block.versionId == v.id with
    | none => []
    | some block =>
      block.clauses.filter fun clause =>
        clause.normative && clauseLive (clauseStatusAt versions clause.clauseId d)

/-- Every live normative clause is cited by some modeled rule, or marked out of scope. -/
def rules_cover_text (versions : List Version) (texts : List VersionText)
    (rules : List ModeledRule) (d : Date) : Bool :=
  (activeNormativeClauses versions texts d).all fun clause =>
    clause.outOfScope ||
      rules.any fun rule => rule.cites.any fun cite => cite.clauseId == clause.clauseId

def rules_cite_text_in_force_regimes (versions : List Version) (texts : List VersionText)
    (rulesAt : Date → List ModeledRule) : Bool :=
  (probes versions).all fun d => rules_cite_text_in_force versions texts (rulesAt d) d

def rules_cover_text_regimes (versions : List Version) (texts : List VersionText)
    (rulesAt : Date → List ModeledRule) : Bool :=
  (probes versions).all fun d => rules_cover_text versions texts (rulesAt d) d

theorem passageInForce_of_signature {versions : List Version} {texts : List VersionText}
    {d1 d2 : Date} {cite : CitationQuote}
    (hs : signature versions d1 = signature versions d2) :
    passageInForce versions texts d1 cite = passageInForce versions texts d2 cite := by
  unfold passageInForce
  rw [activeVersionAt_of_signature hs]
  rw [clauseStatusAt_of_signature (clauseId := cite.clauseId) hs]

theorem all_eq_of {α : Type} {xs : List α} {f g : α → Bool}
    (h : ∀ a, f a = g a) : xs.all f = xs.all g := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    rw [List.all_cons, List.all_cons, h x]
    exact congrArg (fun rest => g x && rest) ih

theorem cites_all_of_signature {versions : List Version} {texts : List VersionText}
    {cites : List CitationQuote} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    cites.all (passageInForce versions texts d1) = cites.all (passageInForce versions texts d2) :=
  all_eq_of fun cite => passageInForce_of_signature (cite := cite) hs

theorem rules_cite_text_in_force_of_signature {versions : List Version} {texts : List VersionText}
    {rules : List ModeledRule} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    rules_cite_text_in_force versions texts rules d1 =
      rules_cite_text_in_force versions texts rules d2 := by
  unfold rules_cite_text_in_force
  exact all_eq_of fun rule => cites_all_of_signature (cites := rule.cites) hs

theorem filter_live_of_signature {versions : List Version} {clauses : List ClauseText}
    {d1 d2 : Date} (hs : signature versions d1 = signature versions d2) :
    clauses.filter (fun clause =>
        clause.normative && clauseLive (clauseStatusAt versions clause.clauseId d1)) =
      clauses.filter (fun clause =>
        clause.normative && clauseLive (clauseStatusAt versions clause.clauseId d2)) :=
  filter_congr fun clause _ =>
    congrArg (fun status => clause.normative && clauseLive status)
      (clauseStatusAt_of_signature (clauseId := clause.clauseId) hs)

theorem activeNormative_of_signature {versions : List Version} {texts : List VersionText}
    {d1 d2 : Date} (hs : signature versions d1 = signature versions d2) :
    activeNormativeClauses versions texts d1 = activeNormativeClauses versions texts d2 := by
  simp only [activeNormativeClauses, activeVersionAt_of_signature hs]
  split
  · rfl
  · split
    · rfl
    · exact filter_live_of_signature (versions := versions) hs

theorem rules_cover_text_of_signature {versions : List Version} {texts : List VersionText}
    {rules : List ModeledRule} {d1 d2 : Date}
    (hs : signature versions d1 = signature versions d2) :
    rules_cover_text versions texts rules d1 = rules_cover_text versions texts rules d2 := by
  unfold rules_cover_text
  rw [activeNormative_of_signature hs]

theorem rules_cite_text_in_force_of_regimes {versions : List Version} {texts : List VersionText}
    {rulesAt : Date → List ModeledRule}
    (hagree : ∀ d1 d2 : Date, signature versions d1 = signature versions d2 → rulesAt d1 = rulesAt d2)
    (hall : rules_cite_text_in_force_regimes versions texts rulesAt = true) :
    ∀ d, rules_cite_text_in_force versions texts (rulesAt d) d = true := by
  have hbool : (probes versions).all
      (fun d => rules_cite_text_in_force versions texts (rulesAt d) d) = true := by
    simpa [rules_cite_text_in_force_regimes] using hall
  refine regime_reduction (P := fun d => rules_cite_text_in_force versions texts (rulesAt d) d)
    ?_ hbool
  intro d1 d2 hs
  have hr := hagree d1 d2 hs
  rw [hr]
  exact rules_cite_text_in_force_of_signature hs

theorem rules_cover_text_of_regimes {versions : List Version} {texts : List VersionText}
    {rulesAt : Date → List ModeledRule}
    (hagree : ∀ d1 d2 : Date, signature versions d1 = signature versions d2 → rulesAt d1 = rulesAt d2)
    (hall : rules_cover_text_regimes versions texts rulesAt = true) :
    ∀ d, rules_cover_text versions texts (rulesAt d) d = true := by
  have hbool : (probes versions).all
      (fun d => rules_cover_text versions texts (rulesAt d) d) = true := by
    simpa [rules_cover_text_regimes] using hall
  refine regime_reduction (P := fun d => rules_cover_text versions texts (rulesAt d) d) ?_ hbool
  intro d1 d2 hs
  have hr := hagree d1 d2 hs
  rw [hr]
  exact rules_cover_text_of_signature hs

/-- Two-way traceability on every date, reduced to the regime probes. -/
structure InForceTrace where
  description : String
  versions : List Version
  texts : List VersionText
  rulesAt : Date → List ModeledRule
  citesHold : ∀ d : Date, rules_cite_text_in_force versions texts (rulesAt d) d = true
  coversHold : ∀ d : Date, rules_cover_text versions texts (rulesAt d) d = true

end LeanAnything.Timeline
