use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComparatorKind {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl ComparatorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lt => "lt",
            Self::Le => "le",
            Self::Gt => "gt",
            Self::Ge => "ge",
            Self::Eq => "eq",
            Self::Ne => "ne",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "lt" => Some(Self::Lt),
            "le" => Some(Self::Le),
            "gt" => Some(Self::Gt),
            "ge" => Some(Self::Ge),
            "eq" => Some(Self::Eq),
            "ne" => Some(Self::Ne),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverrideKind {
    SubjectTo,
    Notwithstanding,
    Exception,
    Deeming,
    Supersedes,
}

impl OverrideKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SubjectTo => "subjectTo",
            Self::Notwithstanding => "notwithstanding",
            Self::Exception => "exception",
            Self::Deeming => "deeming",
            Self::Supersedes => "supersedes",
        }
    }

    pub fn lean_token(self) -> &'static str {
        match self {
            Self::SubjectTo => ".subjectTo",
            Self::Notwithstanding => ".notwithstanding",
            Self::Exception => ".exception",
            Self::Deeming => ".deeming",
            Self::Supersedes => ".supersedes",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "subjectTo" => Some(Self::SubjectTo),
            "notwithstanding" => Some(Self::Notwithstanding),
            "exception" => Some(Self::Exception),
            "deeming" => Some(Self::Deeming),
            "supersedes" => Some(Self::Supersedes),
            _ => None,
        }
    }
}

pub fn canonical_number(raw: &str) -> String {
    let stripped = raw.trim().trim_start_matches('$').replace(',', "");
    match stripped.split_once('.') {
        Some((whole, frac)) => {
            let frac = frac.trim_end_matches('0');
            if frac.is_empty() {
                whole.to_string()
            } else {
                format!("{whole}.{frac}")
            }
        }
        None => stripped,
    }
}

#[cfg(test)]
mod tests {
    use super::canonical_number;

    #[test]
    fn canonical_numbers_ignore_commas_and_trailing_zeros() {
        assert_eq!(canonical_number("$5,000"), "5000");
        assert_eq!(canonical_number("25.00"), "25");
        assert_eq!(canonical_number("1.10"), "1.1");
        assert_eq!(canonical_number("67"), "67");
    }
}
