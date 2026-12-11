use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::formalization::{Dismissal, DismissalClass};
use crate::ingest::Manifest;
use crate::kinds::{ComparatorKind, OverrideKind};
use crate::scan::ModelFacts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFacts {
    pub quantities: BTreeSet<String>,
    pub pairs: BTreeSet<(ComparatorKind, String)>,
    pub overrides: BTreeMap<OverrideKind, u32>,
    pub normative_ids: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountingReport {
    pub unaccounted_quantities: Vec<String>,
    pub unaccounted_comparators: Vec<String>,
    pub unaccounted_overrides: Vec<String>,
    pub model_only_quantities: Vec<String>,
    pub dismissed: Vec<String>,
}

pub fn source_facts(manifest: &Manifest) -> SourceFacts {
    let mut facts = SourceFacts {
        quantities: BTreeSet::new(),
        pairs: BTreeSet::new(),
        overrides: BTreeMap::new(),
        normative_ids: BTreeSet::new(),
    };
    for passage in &manifest.passages {
        if passage.normative {
            facts.normative_ids.insert(passage.id.clone());
        }
        for number in &passage.numbers {
            if number.role == crate::ingest::NumberRole::Quantity {
                facts.quantities.insert(number.canonical.clone());
            }
        }
        for comparator in &passage.comparators {
            if let Some(value) = &comparator.value {
                facts.pairs.insert((comparator.kind, value.clone()));
            }
        }
        for item in &passage.overrides {
            *facts.overrides.entry(item.kind).or_insert(0) += 1;
        }
    }
    facts
}

pub fn account(
    source: &SourceFacts,
    model: &ModelFacts,
    dismissals: &[Dismissal],
) -> AccountingReport {
    let mut report = AccountingReport {
        unaccounted_quantities: Vec::new(),
        unaccounted_comparators: Vec::new(),
        unaccounted_overrides: Vec::new(),
        model_only_quantities: model
            .quantities
            .difference(&source.quantities)
            .cloned()
            .collect(),
        dismissed: Vec::new(),
    };
    let mut unused = dismissals.to_vec();
    for quantity in &source.quantities {
        if model.quantities.contains(quantity) {
            continue;
        }
        if take_dismissal(&mut unused, DismissalClass::Quantity, quantity) {
            report.dismissed.push(format!("quantity {quantity}"));
        } else {
            report.unaccounted_quantities.push(quantity.clone());
        }
    }
    for (kind, value) in &source.pairs {
        if model.pairs.contains(&(*kind, value.clone())) {
            continue;
        }
        let key = format!("{}:{value}", kind.as_str());
        if take_dismissal(&mut unused, DismissalClass::Comparator, &key) {
            report.dismissed.push(format!("comparator {key}"));
        } else {
            report.unaccounted_comparators.push(key);
        }
    }
    for (kind, count) in &source.overrides {
        let modeled = model.overrides.get(kind).copied().unwrap_or(0);
        let mut missing = count.saturating_sub(modeled);
        while missing > 0 {
            if take_dismissal(&mut unused, DismissalClass::Override, kind.as_str()) {
                report.dismissed.push(format!("override {}", kind.as_str()));
            } else {
                report
                    .unaccounted_overrides
                    .push(format!("{} (missing {missing} of {count})", kind.as_str()));
                break;
            }
            missing -= 1;
        }
    }
    for dismissal in unused {
        report.dismissed.push(format!(
            "unused dismissal {} {}",
            dismissal.class_name(),
            dismissal.key
        ));
    }
    report
}

fn take_dismissal(dismissals: &mut Vec<Dismissal>, class: DismissalClass, key: &str) -> bool {
    if let Some(index) = dismissals
        .iter()
        .position(|item| item.class == class && item.key == key)
    {
        dismissals.remove(index);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{account, source_facts, SourceFacts};
    use crate::formalization::{Dismissal, DismissalClass};
    use crate::ingest::ingest_text;
    use crate::kinds::{ComparatorKind, OverrideKind};
    use crate::scan::ModelFacts;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn dismissal_accounts_for_one_missing_quantity() {
        let manifest = ingest_text("fee.md", "1.1 The filing fee is 999 dollars.\n");
        let facts = source_facts(&manifest);
        assert!(facts.quantities.contains("999"));
        assert!(facts
            .pairs
            .contains(&(ComparatorKind::Eq, "999".to_string())));
        let model = ModelFacts {
            quantities: BTreeSet::new(),
            pairs: BTreeSet::new(),
            overrides: BTreeMap::new(),
        };
        let open = account(&facts, &model, &[]);
        assert_eq!(open.unaccounted_quantities, vec!["999".to_string()]);
        let dismissed = account(
            &facts,
            &model,
            &[Dismissal {
                class: DismissalClass::Quantity,
                key: "999".to_string(),
                passage_id: None,
                reason: "out of scope for this slice".to_string(),
            }],
        );
        assert!(dismissed.unaccounted_quantities.is_empty());
        assert!(!dismissed.dismissed.is_empty());
    }

    #[test]
    fn override_counts_are_compared() {
        let source = SourceFacts {
            quantities: BTreeSet::new(),
            pairs: BTreeSet::new(),
            overrides: BTreeMap::from([(OverrideKind::SubjectTo, 2)]),
            normative_ids: BTreeSet::new(),
        };
        let model = ModelFacts {
            quantities: BTreeSet::new(),
            pairs: BTreeSet::new(),
            overrides: BTreeMap::from([(OverrideKind::SubjectTo, 1)]),
        };
        let report = account(&source, &model, &[]);
        assert_eq!(report.unaccounted_overrides.len(), 1);
    }
}
