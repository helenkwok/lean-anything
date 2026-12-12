//! Page geometry shared by DocLang locations and DoclingDocument provenance.
//!
//! Coordinates stay decimal strings so integer DocLang `location` values and
//! Docling `bbox` floats compare exactly and the manifest stays `Eq`.

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// One coordinate. Serialized as a JSON number when the text is numeric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coord(pub String);

impl Coord {
    pub fn from_i64(value: i64) -> Self {
        Self(value.to_string())
    }

    pub fn from_json(value: &serde_json::Number) -> Self {
        Self(value.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for Coord {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if let Ok(number) = self.0.parse::<serde_json::Number>() {
            number.serialize(serializer)
        } else {
            serializer.serialize_str(&self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Coord {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct CoordVisitor;

        impl Visitor<'_> for CoordVisitor {
            type Value = Coord;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a coordinate number or string")
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Coord, E> {
                Ok(Coord::from_i64(value))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Coord, E> {
                Ok(Coord(value.to_string()))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Coord, E> {
                match serde_json::Number::from_f64(value) {
                    Some(number) => Ok(Coord::from_json(&number)),
                    None => Err(E::custom("coordinate is not a finite number")),
                }
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Coord, E> {
                Ok(Coord(value.to_string()))
            }
        }

        deserializer.deserialize_any(CoordVisitor)
    }
}

/// Axis-aligned box, plus the original corner list when DocLang gave eight points.
///
/// DocLang `<location>` order is x0, y0, x1, y1 from the top-left of the page
/// (or eight clockwise corners). Docling `bbox` maps `l,t,r,b` onto x0, y0, x1, y1
/// and records `coord_origin` (`TOPLEFT` or `BOTTOMLEFT`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BBox {
    pub x0: Coord,
    pub y0: Coord,
    pub x1: Coord,
    pub y1: Coord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coord_origin: Option<String>,
    /// Eight DocLang quadrilateral corners (x0,y0 … x3,y3), clockwise from the top-left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corners: Vec<Coord>,
}

impl BBox {
    /// Four DocLang locations are x0, y0, x1, y1. Eight are a clockwise quadrilateral;
    /// x0, y0 and x1, y1 are then the first corner and the opposite (third) corner.
    pub fn from_locations(values: &[i64]) -> Option<Self> {
        if values.len() >= 8 {
            let corners: Vec<Coord> = values
                .iter()
                .take(8)
                .copied()
                .map(Coord::from_i64)
                .collect();
            return Some(Self {
                x0: Coord::from_i64(values[0]),
                y0: Coord::from_i64(values[1]),
                x1: Coord::from_i64(values[4]),
                y1: Coord::from_i64(values[5]),
                coord_origin: Some("TOPLEFT".to_string()),
                corners,
            });
        }
        if values.len() >= 4 {
            return Some(Self {
                x0: Coord::from_i64(values[0]),
                y0: Coord::from_i64(values[1]),
                x1: Coord::from_i64(values[2]),
                y1: Coord::from_i64(values[3]),
                coord_origin: Some("TOPLEFT".to_string()),
                corners: Vec::new(),
            });
        }
        None
    }

    pub fn from_ltrb(
        left: &serde_json::Value,
        top: &serde_json::Value,
        right: &serde_json::Value,
        bottom: &serde_json::Value,
        origin: Option<&str>,
    ) -> Option<Self> {
        Some(Self {
            x0: coord_value(left)?,
            y0: coord_value(top)?,
            x1: coord_value(right)?,
            y1: coord_value(bottom)?,
            coord_origin: origin.map(normalize_origin),
            corners: Vec::new(),
        })
    }
}

fn coord_value(value: &serde_json::Value) -> Option<Coord> {
    match value {
        serde_json::Value::Number(number) => Some(Coord::from_json(number)),
        serde_json::Value::String(text) => Some(Coord(text.clone())),
        _ => None,
    }
}

fn normalize_origin(origin: &str) -> String {
    match origin.trim().to_ascii_uppercase().as_str() {
        "TOPLEFT" | "TOP_LEFT" => "TOPLEFT".to_string(),
        "BOTTOMLEFT" | "BOTTOM_LEFT" => "BOTTOMLEFT".to_string(),
        _ => origin.to_string(),
    }
}
