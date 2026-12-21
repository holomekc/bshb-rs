//! JSON values between Rust and Python: plain `dict`/`list`/`str`/`int`/`float`/`bool`/`None`.

use bshb_ha::HaValue;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use serde_json::{Map, Number, Value};

/// A JSON value as Python object.
pub(crate) fn to_py(py: Python<'_>, value: &Value) -> PyResult<Py<PyAny>> {
    Ok(match value {
        Value::Null => py.None(),
        Value::Bool(b) => PyBool::new(py, *b).to_owned().into_any().unbind(),
        Value::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.into_pyobject(py)?.into_any().unbind(),
            (None, Some(f)) => f.into_pyobject(py)?.into_any().unbind(),
            (None, None) => n.to_string().into_pyobject(py)?.into_any().unbind(),
        },
        Value::String(s) => s.into_pyobject(py)?.into_any().unbind(),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(to_py(py, item)?)?;
            }
            list.into_any().unbind()
        }
        Value::Object(map) => {
            let dict = PyDict::new(py);
            for (key, item) in map {
                dict.set_item(key, to_py(py, item)?)?;
            }
            dict.into_any().unbind()
        }
    })
}

/// A Python object (JSON-like) as JSON value.
pub(crate) fn from_py(object: &Bound<'_, PyAny>) -> PyResult<Value> {
    if object.is_none() {
        return Ok(Value::Null);
    }
    // bool before int: bool is a subclass of int.
    if let Ok(b) = object.cast::<PyBool>() {
        return Ok(Value::Bool(b.is_true()));
    }
    if object.is_instance_of::<PyInt>() {
        let i: i64 = object.extract()?;
        return Ok(Value::from(i));
    }
    if object.is_instance_of::<PyFloat>() {
        let f: f64 = object.extract()?;
        return Number::from_f64(f)
            .map(Value::Number)
            .ok_or_else(|| PyTypeError::new_err("NaN and infinity are not valid values"));
    }
    if let Ok(s) = object.cast::<PyString>() {
        return Ok(Value::String(s.to_str()?.to_owned()));
    }
    if let Ok(dict) = object.cast::<PyDict>() {
        let mut map = Map::new();
        for (key, item) in dict.iter() {
            let key: String = key
                .extract()
                .map_err(|_| PyTypeError::new_err("dictionary keys must be strings"))?;
            map.insert(key, from_py(&item)?);
        }
        return Ok(Value::Object(map));
    }
    if let Ok(list) = object.cast::<PyList>() {
        return list.iter().map(|item| from_py(&item)).collect();
    }
    if let Ok(tuple) = object.cast::<PyTuple>() {
        return tuple.iter().map(|item| from_py(&item)).collect();
    }
    Err(PyTypeError::new_err(format!(
        "not a JSON value: {}",
        object.get_type().name()?
    )))
}

/// An entity value as Python object: `None` (unknown), `bool`, `float`, `str` (option keys,
/// timestamps, alarm states) or a `dict` (climate, cover, light, event).
pub(crate) fn value_to_py(py: Python<'_>, value: &HaValue) -> PyResult<Py<PyAny>> {
    let json = match value {
        HaValue::Unknown => Value::Null,
        HaValue::Bool(b) => Value::Bool(*b),
        HaValue::Number(n) => {
            return Ok(PyFloat::new(py, *n).into_any().unbind());
        }
        HaValue::Text(s) => Value::String(s.clone()),
        HaValue::Alarm(state) => serde_json::to_value(state).unwrap_or(Value::Null),
        HaValue::Climate(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        HaValue::Cover(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        HaValue::Light(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        HaValue::Event(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        HaValue::Update(v) => serde_json::to_value(v).unwrap_or(Value::Null),
    };
    to_py(py, &json)
}
