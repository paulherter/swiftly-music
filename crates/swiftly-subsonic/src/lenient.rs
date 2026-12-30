//! Lenient reading (`Nachsicht.swift`).
//!
//! Subsonic has many implementations and not every one writes the same types: ids come as text
//! from Navidrome and as numbers from older servers, numbers stand in quotes, empty lists are left
//! out. A derived decoder would drop the **whole answer** at each of these places, a misspelled
//! year would take the album with it. So every model reads its fields one by one through these
//! helpers: what does not fit is missing, and only a missing id drops an entry.

use serde_json::{Map, Value};

use crate::time::Timestamp;

/// A model that is read from one JSON value. `None` means the entry is dropped (no id).
pub(crate) trait FromJson: Sized {
    fn from_json(value: &Value) -> Option<Self>;
}

impl FromJson for String {
    fn from_json(value: &Value) -> Option<Self> {
        value.as_str().map(str::to_owned)
    }
}

impl FromJson for i64 {
    fn from_json(value: &Value) -> Option<Self> {
        match value {
            Value::Number(_) => int_of(value),
            _ => None,
        }
    }
}

/// Text, also from a number.
pub(crate) fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return Some(i.to_string());
            }
            if let Some(u) = n.as_u64() {
                return Some(u.to_string());
            }
            let d = n.as_f64()?;
            Some(if d.is_finite() && d.round() == d && d.abs() < 9.2e18 {
                (d as i64).to_string()
            } else {
                d.to_string()
            })
        }
        _ => None,
    }
}

/// A whole number, also from text or a fractional number.
pub(crate) fn int_of(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| {
            let d = n.as_f64()?;
            (d.is_finite() && d.abs() < 9.2e18).then(|| d.round() as i64)
        }),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn float_of(value: &Value) -> Option<f64> {
    let d = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.parse::<f64>().ok()?,
        _ => return None,
    };
    d.is_finite().then_some(d)
}

fn bool_of(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        Value::Number(n) => n.as_f64().map(|d| d != 0.0),
        _ => None,
    }
}

/// The fields of one JSON object. A `null` counts as missing.
#[derive(Clone, Copy)]
pub(crate) struct Fields<'a>(&'a Map<String, Value>);

impl<'a> Fields<'a> {
    pub(crate) fn new(value: &'a Value) -> Option<Self> {
        value.as_object().map(Self)
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        self.0.get(name).filter(|v| !v.is_null())
    }

    pub(crate) fn text(&self, name: &str) -> Option<String> {
        self.get(name).and_then(text_of)
    }

    /// One nested model; `None` if it is missing or broken.
    pub(crate) fn one<T: FromJson>(&self, name: &str) -> Option<T> {
        self.get(name).and_then(T::from_json)
    }

    /// The id every entry needs: present and not empty.
    pub(crate) fn id(&self) -> Option<String> {
        self.text("id").filter(|s| !s.is_empty())
    }

    /// Text where an empty string means "none".
    pub(crate) fn non_empty(&self, name: &str) -> Option<String> {
        self.text(name).filter(|s| !s.is_empty())
    }

    pub(crate) fn int(&self, name: &str) -> Option<i64> {
        self.get(name).and_then(int_of)
    }

    /// A number where 0 or less means "unknown" (Navidrome writes 0 for what it does not know).
    pub(crate) fn positive(&self, name: &str) -> Option<i64> {
        self.int(name).filter(|n| *n > 0)
    }

    pub(crate) fn float(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(float_of)
    }

    pub(crate) fn bool(&self, name: &str) -> Option<bool> {
        self.get(name).and_then(bool_of)
    }

    pub(crate) fn time(&self, name: &str) -> Option<Timestamp> {
        self.text(name).and_then(|t| Timestamp::parse(&t))
    }

    /// A list whose broken entries drop out one by one. A missing key is an empty list, which is
    /// how servers often write one. Some servers write a single entry as an object instead of a
    /// list with one element (a leftover of the XML translation); that becomes a list too.
    pub(crate) fn list<T: FromJson>(&self, name: &str) -> Vec<T> {
        match self.get(name) {
            Some(Value::Array(items)) => items.iter().filter_map(T::from_json).collect(),
            Some(single) => T::from_json(single).into_iter().collect(),
            None => Vec::new(),
        }
    }

    /// Names from a list of `{ "name": … }`, the way OpenSubsonic writes genres and moods.
    pub(crate) fn names(&self, name: &str) -> Vec<String> {
        self.list::<Named>(name)
            .into_iter()
            .map(|n| n.0)
            .filter(|n| !n.is_empty())
            .collect()
    }
}

struct Named(String);

impl FromJson for Named {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Self(Fields::new(value)?.text("name").unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(value: &Value) -> Fields<'_> {
        Fields::new(value).expect("object")
    }

    #[test]
    fn text_from_numbers_and_numbers_from_text() {
        let v = json!({"id": 123, "n": "42", "f": 2.0, "s": " 7 ", "x": 3.5, "b": true});
        let f = fields(&v);
        assert_eq!(f.text("id").as_deref(), Some("123"));
        assert_eq!(f.text("f").as_deref(), Some("2"));
        assert_eq!(f.text("x").as_deref(), Some("3.5"));
        assert_eq!(f.text("b"), None, "a bool is no text");
        assert_eq!(f.int("n"), Some(42));
        assert_eq!(f.int("s"), Some(7));
        assert_eq!(f.int("x"), Some(4), "a fraction rounds");
        assert_eq!(f.int("b"), None);
        assert_eq!(f.int("missing"), None);
    }

    #[test]
    fn bool_and_float_forms() {
        let v = json!({"a": "true", "b": "0", "c": 1, "d": "maybe", "g": "1.5", "h": "nan"});
        let f = fields(&v);
        assert_eq!(f.bool("a"), Some(true));
        assert_eq!(f.bool("b"), Some(false));
        assert_eq!(f.bool("c"), Some(true));
        assert_eq!(f.bool("d"), None);
        assert_eq!(f.float("g"), Some(1.5));
        assert_eq!(f.float("h"), None, "not finite");
    }

    #[test]
    fn lists_drop_broken_entries_and_accept_one_object() {
        let v = json!({
            "many": [{"id": "a"}, {"name": "no id"}, 5, {"id": 7}],
            "one": {"id": "solo"},
            "nulled": null,
        });
        let f = fields(&v);
        let many: Vec<String> = f.list::<Id>("many").into_iter().map(|i| i.0).collect();
        assert_eq!(many, ["a", "7"]);
        assert_eq!(f.list::<Id>("one").len(), 1);
        assert!(f.list::<Id>("nulled").is_empty());
        assert!(f.list::<Id>("absent").is_empty());
    }

    #[test]
    fn names_skip_empty() {
        let v = json!({"genres": [{"name": "Rock"}, {"name": ""}, {"x": 1}, {"name": "Pop"}]});
        assert_eq!(fields(&v).names("genres"), ["Rock", "Pop"]);
    }

    struct Id(String);
    impl FromJson for Id {
        fn from_json(value: &Value) -> Option<Self> {
            Fields::new(value)?.id().map(Self)
        }
    }
}
