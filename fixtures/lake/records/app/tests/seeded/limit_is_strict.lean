-- expect: receipt_at_limit
import Demo
/-- False: exactly 25 needs no receipt. -/
theorem receipt_at_limit : Demo.needsReceipt 25 = true := by decide
