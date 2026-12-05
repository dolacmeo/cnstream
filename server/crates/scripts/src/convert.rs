//! serde_json::Value <-> QuickJS value conversion.

use rquickjs::{Array, Ctx, IntoJs, Object, Value};
use serde_json::Value as J;

/// Convert JSON into a JS value.
pub fn json_to_js<'js>(ctx: &Ctx<'js>, v: &J) -> rquickjs::Result<Value<'js>> {
    Ok(match v {
        J::Null => Value::new_null(ctx.clone()),
        J::Bool(b) => Value::new_bool(ctx.clone(), *b),
        J::Number(n) => {
            if let Some(i) = n.as_i64() {
                if let Ok(i) = i32::try_from(i) { Value::new_int(ctx.clone(), i) } else { Value::new_float(ctx.clone(), i as f64) }
            } else {
                Value::new_float(ctx.clone(), n.as_f64().unwrap_or(0.0))
            }
        }
        J::String(s) => {
            let js: Value = s.as_str().into_js(ctx)?;
            js
        }
        J::Array(a) => {
            let arr = Array::new(ctx.clone())?;
            for (i, x) in a.iter().enumerate() {
                arr.set(i, json_to_js(ctx, x)?)?;
            }
            arr.into_value()
        }
        J::Object(o) => {
            let obj = Object::new(ctx.clone())?;
            for (k, x) in o {
                obj.set(k.as_str(), json_to_js(ctx, x)?)?;
            }
            obj.into_value()
        }
    })
}

/// Convert a JS value into JSON (undefined becomes null).
pub fn js_to_json(v: &Value<'_>) -> rquickjs::Result<J> {
    use rquickjs::Type;
    if v.is_undefined() || v.is_null() {
        return Ok(J::Null);
    }
    match v.type_of() {
        Type::Bool => Ok(J::Bool(v.as_bool().unwrap_or(false))),
        Type::Int => Ok(J::Number(v.as_int().unwrap_or(0).into())),
        Type::Float => {
            let f = v.as_float().unwrap_or(0.0);
            Ok(J::Number(serde_json::Number::from_f64(f).unwrap_or_else(|| serde_json::Number::from(0))))
        }
        Type::String => Ok(J::String(v.as_string().map(|s| s.to_string().unwrap_or_default()).unwrap_or_default())),
        Type::Array => {
            let arr = v.as_array().ok_or_else(|| weird(v))?;
            let mut out = Vec::new();
            for x in arr.iter::<Value>() {
                out.push(js_to_json(&x?)?);
            }
            Ok(J::Array(out))
        }
        Type::Object => {
            let obj = v.as_object().ok_or_else(|| weird(v))?;
            let mut m = serde_json::Map::new();
            for prop in obj.props::<String, Value>() {
                let (k, val) = prop?;
                m.insert(k, js_to_json(&val)?);
            }
            Ok(J::Object(m))
        }
        _ => Err(weird(v)),
    }
}

fn weird(v: &Value<'_>) -> rquickjs::Error {
    rquickjs::Error::FromJs { from: "js value", to: "json", message: Some(format!("unsupported type {:?}", v.type_of())) }
}
