/-! Appended to the probe when the project uses a `RuleCore.Rule` record library. -/
open Lean
namespace LeanAnythingProbe

unsafe def records : CoreM Unit := do
  let env ← getEnv
  let mut out : Array Json := #[]
  for (m, declared) in projectNames env do
    for n in declared do
      if n.isInternal then continue
      let some ci := env.find? n | continue
      let rules : List RuleCore.Rule ←
        if ci.type.isConstOf ``RuleCore.Rule then
          pure [← ofExcept (env.evalConst RuleCore.Rule {} n)]
        else if ci.type.isAppOfArity ``List 1 && ci.type.appArg!.isConstOf ``RuleCore.Rule then
          ofExcept (env.evalConst (List RuleCore.Rule) {} n)
        else pure []
      for r in rules do
        out := out.push <| Json.mkObj [("id", r.id), ("doc", r.docId), ("page", r.page),
          ("quote", r.quote), ("module", toString m)]
  IO.println s!"LEAN_ANYTHING_RECORDS {(Json.arr out).compress}"

#eval records

end LeanAnythingProbe
