use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::location::BBox;
use crate::EVIDENCE_SCHEMA;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Fail,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Authority {
    #[serde(rename = "KernelProved")]
    KernelProved,
    #[serde(rename = "ExecutableCheck")]
    ExecutableCheck,
    #[serde(rename = "AgentReviewed")]
    AgentReviewed,
    #[serde(rename = "Contestable")]
    Contestable,
}

impl Authority {
    pub fn weaken(self, other: Self) -> Self {
        if rank(other) < rank(self) {
            other
        } else {
            self
        }
    }
}

fn rank(authority: Authority) -> u8 {
    match authority {
        Authority::KernelProved => 3,
        Authority::ExecutableCheck => 2,
        Authority::AgentReviewed => 1,
        Authority::Contestable => 0,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceSpan {
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passage_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    pub content_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// 1-based pages from DocLang `page_break` counting or Docling `prov.page_no`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<BBox>,
    /// 0-based table row when the span is a cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    /// 0-based table column when the span is a cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
}

impl ProvenanceSpan {
    pub fn new(
        source: impl Into<String>,
        passage_id: Option<String>,
        start_line: Option<u32>,
        end_line: Option<u32>,
        content_hash: impl Into<String>,
        quote: Option<String>,
    ) -> Self {
        Self {
            source: source.into(),
            passage_id,
            start_line,
            end_line,
            content_hash: content_hash.into(),
            quote,
            pages: Vec::new(),
            bbox: None,
            row: None,
            col: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub covered: u64,
    pub total: u64,
    /// `10_000` is full coverage. Absent when `total` is zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis_points: Option<u32>,
}

impl Coverage {
    pub fn new(covered: u64, total: u64) -> Self {
        let basis_points = covered
            .saturating_mul(10_000)
            .checked_div(total)
            .and_then(|value| u32::try_from(value).ok());
        Self {
            covered,
            total,
            basis_points,
        }
    }

    pub fn empty() -> Self {
        Self::new(0, 0)
    }
}

/// Content-addressed record emitted by every inspection, audit, and gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: String,
    pub schema: String,
    pub tool: String,
    pub subject: String,
    pub status: Status,
    pub authority: Authority,
    pub result: Value,
    pub provenance: Vec<ProvenanceSpan>,
    pub coverage: Coverage,
    pub limitations: Vec<String>,
    pub unknowns: Vec<String>,
}

impl Evidence {
    #[allow(clippy::too_many_arguments)]
    pub fn draft(
        tool: &str,
        subject: &str,
        status: Status,
        authority: Authority,
        result: Value,
        provenance: Vec<ProvenanceSpan>,
        coverage: Coverage,
        limitations: Vec<String>,
        unknowns: Vec<String>,
    ) -> Self {
        Self {
            id: String::new(),
            schema: EVIDENCE_SCHEMA.to_string(),
            tool: tool.to_string(),
            subject: subject.to_string(),
            status,
            authority,
            result,
            provenance,
            coverage,
            limitations,
            unknowns,
        }
        .seal()
    }

    /// Hash the record with object keys sorted and the id field omitted.
    pub fn seal(mut self) -> Self {
        self.id.clear();
        let mut value = serde_json::to_value(&self).expect("evidence serializes");
        if let Some(obj) = value.as_object_mut() {
            obj.remove("id");
        }
        self.id = format!("sha256:{}", sha256_hex(canonical_json(&value).as_bytes()));
        self
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

pub fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => serde_json::to_string(text).expect("string"),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => canonical_object(map),
    }
}

fn canonical_object(map: &Map<String, Value>) -> String {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let parts: Vec<String> = keys
        .into_iter()
        .map(|key| {
            let encoded = serde_json::to_string(key).expect("key");
            format!("{encoded}:{}", canonical_json(&map[key]))
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

pub fn file_provenance(path: &std::path::Path, bytes: &[u8]) -> ProvenanceSpan {
    ProvenanceSpan::new(
        path.display().to_string(),
        None,
        None,
        None,
        format!("sha256:{}", sha256_hex(bytes)),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::{Authority, Coverage, Evidence, Status};
    use serde_json::json;

    #[test]
    fn evidence_id_is_stable_and_content_addressed() {
        let first = Evidence::draft(
            "ingest",
            "doc.md",
            Status::Pass,
            Authority::ExecutableCheck,
            json!({"passages": 2}),
            Vec::new(),
            Coverage::new(2, 2),
            Vec::new(),
            Vec::new(),
        );
        let second = Evidence::draft(
            "ingest",
            "doc.md",
            Status::Pass,
            Authority::ExecutableCheck,
            json!({"passages": 2}),
            Vec::new(),
            Coverage::new(2, 2),
            Vec::new(),
            Vec::new(),
        );
        let changed = Evidence::draft(
            "ingest",
            "doc.md",
            Status::Pass,
            Authority::ExecutableCheck,
            json!({"passages": 3}),
            Vec::new(),
            Coverage::new(2, 2),
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(first.id, second.id);
        assert!(first.id.starts_with("sha256:"));
        assert_eq!(first.id.len(), "sha256:".len() + 64);
        assert_ne!(first.id, changed.id);
        assert_eq!(first.clone().seal().id, first.id);
    }

    #[test]
    fn authority_weaken_picks_the_lower_rank() {
        assert_eq!(
            Authority::KernelProved.weaken(Authority::Contestable),
            Authority::Contestable
        );
        assert_eq!(
            Authority::ExecutableCheck.weaken(Authority::KernelProved),
            Authority::ExecutableCheck
        );
    }
}
