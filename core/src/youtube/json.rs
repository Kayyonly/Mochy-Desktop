// zero copy borrowed view wrapper around serde json value for navigating youtube responses without cloning subtrees

use serde_json::Value;
use std::ops::Index;

#[repr(transparent)]
#[derive(Clone, Debug)]
pub struct Json(pub Value);

static NULL: Json = Json(Value::Null);

impl Json {
    pub fn null() -> Self {
        Json(Value::Null)
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map(Json).map_err(|e| e.to_string())
    }

    pub fn from_str(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map(Json).map_err(|e| e.to_string())
    }

    #[inline]
    fn wrap_ref(value: &Value) -> &Json {
        // sound because json is repr transparent over value
        unsafe { &*(value as *const Value as *const Json) }
    }

    #[inline]
    fn wrap_slice(values: &[Value]) -> &[Json] {
        // sound because json is repr transparent over value
        unsafe { std::slice::from_raw_parts(values.as_ptr() as *const Json, values.len()) }
    }

    pub fn get(&self, key: &str) -> &Json {
        match &self.0 {
            Value::Object(map) => map.get(key).map(Self::wrap_ref).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    pub fn at(&self, index: usize) -> &Json {
        match &self.0 {
            Value::Array(arr) => arr.get(index).map(Self::wrap_ref).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    pub fn exists(&self) -> bool {
        !self.0.is_null()
    }

    pub fn array(&self) -> &[Json] {
        match &self.0 {
            Value::Array(arr) => Self::wrap_slice(arr),
            _ => &[],
        }
    }

    pub fn first(&self) -> &Json {
        self.at(0)
    }

    pub fn last(&self) -> &Json {
        match &self.0 {
            Value::Array(arr) => arr.last().map(Self::wrap_ref).unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    pub fn string(&self) -> Option<String> {
        match &self.0 {
            Value::String(s) => Some(s.clone()),
            _ => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        self.0.as_str()
    }

    pub fn bool(&self) -> Option<bool> {
        match &self.0 {
            Value::Bool(b) => Some(*b),
            Value::Number(n) => n.as_i64().map(|v| v != 0),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i64> {
        match &self.0 {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            Value::String(s) => s.parse::<i64>().ok(),
            _ => None,
        }
    }

    pub fn double(&self) -> Option<f64> {
        match &self.0 {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.parse::<f64>().ok(),
            _ => None,
        }
    }

    pub fn first_child(&self, key: &str) -> &Json {
        for item in self.array() {
            let child = item.get(key);
            if child.exists() {
                return child;
            }
        }
        &NULL
    }

    pub fn children<'a>(&'a self, key: &'a str) -> Vec<&'a Json> {
        self.array()
            .iter()
            .filter_map(|item| {
                let child = item.get(key);
                child.exists().then_some(child)
            })
            .collect()
    }
}

impl Index<&str> for Json {
    type Output = Value;
    fn index(&self, key: &str) -> &Self::Output {
        match &self.0 {
            Value::Object(map) => map.get(key).unwrap_or(&NULL.0),
            _ => &NULL.0,
        }
    }
}
