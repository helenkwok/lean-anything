/-! A minimal stand-in for a shared rule library: the fields `verify` reads, nothing else. -/
namespace RuleCore

structure Rule where
  id : String
  docId : String
  page : Nat
  quote : String
  deriving Repr, DecidableEq

end RuleCore
