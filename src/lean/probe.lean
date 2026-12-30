/-! Written by `lean-anything verify` to a temporary file and run with `lake env lean`.
`ROOTS` is replaced by the project's library roots; the project itself is only imported. -/
open Lean
namespace LeanAnythingProbe

def roots : List Name := [ROOTS]

/-- Every axiom reachable from `start`, by walking types, values and constructors. -/
def axiomsOf (env : Environment) (start : Array Name) : NameSet := Id.run do
  let mut seen : NameSet := {}
  let mut found : NameSet := {}
  let mut todo := start
  while !todo.isEmpty do
    let c := todo.back!
    todo := todo.pop
    if seen.contains c then continue
    seen := seen.insert c
    let some ci := env.find? c | continue
    todo := todo ++ ci.type.getUsedConstants
    match ci with
    | .axiomInfo _ => found := found.insert c
    | .thmInfo v => todo := todo ++ v.value.getUsedConstants
    | .defnInfo v => todo := todo ++ v.value.getUsedConstants
    | .opaqueInfo v => todo := todo ++ v.value.getUsedConstants
    | .inductInfo v => todo := todo ++ v.ctors.toArray
    | _ => pure ()
  return found

/-- The project's modules in the environment, with the names each one declares. -/
def projectNames (env : Environment) : Array (Name × Array Name) :=
  (env.header.moduleNames.zip (env.header.moduleData.map (·.constNames))).filter
    fun (m, _) => roots.any (·.isPrefixOf m)

def standard : List Name := [``propext, ``Classical.choice, ``Quot.sound]

def names (s : List Name) : Json := toJson (s.map toString)

#eval show CoreM Unit from do
  let env ← getEnv
  let mods := projectNames env
  let all := mods.flatMap (·.2)
  let theorems := all.filter fun n =>
    !n.isInternal && ((env.find? n).map (·.isTheorem)).getD false
  let found := (axiomsOf env all).toList
  let extra := found.filter (!standard.contains ·)
  -- Name the culprits only when there is something to name: this walks once per declaration.
  let mut users : Array Json := #[]
  if !extra.isEmpty then
    for n in all do
      if users.size ≥ 20 then break
      if n.isInternal then continue
      let bad := (axiomsOf env #[n]).toList.filter (!standard.contains ·)
      unless bad.isEmpty do
        users := users.push <| Json.mkObj [("name", toString n), ("axioms", names bad)]
  IO.println s!"LEAN_ANYTHING_PROBE {(Json.mkObj [
    ("theorems", theorems.size), ("declarations", all.size), ("axioms", names found),
    ("nonstandard", names extra), ("users", Json.arr users),
    ("control", names (axiomsOf env #[``Classical.em]).toList),
    ("records", env.contains `RuleCore.Rule), ("modules", names (mods.toList.map (·.1)))]).compress}"

end LeanAnythingProbe
