use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const SERVER_ERROR: i64 = -32000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    pub fn success(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedRequest {
    // `None` when `id` is omitted (notification); `Some(Value::Null)` when `"id": null`.
    pub id: Option<Value>,
    pub method: String,
    pub params: Option<Value>,
}

fn is_valid_id(v: &Value) -> bool {
    v.is_string() || v.is_number() || v.is_null()
}

pub fn parse_single_request(value: Value) -> Result<ParsedRequest, JsonRpcResponse> {
    let obj = match value {
        Value::Object(map) => map,
        _ => {
            return Err(JsonRpcResponse::error(
                Value::Null,
                INVALID_REQUEST,
                "Invalid Request: expected JSON object",
                None,
            ));
        }
    };

    let id = match obj.get("id") {
        None => None,
        Some(v) if is_valid_id(v) => Some(v.clone()),
        Some(_) => {
            return Err(JsonRpcResponse::error(
                Value::Null,
                INVALID_REQUEST,
                "Invalid Request: 'id' must be a string, number, or null",
                None,
            ));
        }
    };

    let err_id = id.clone().unwrap_or(Value::Null);

    match obj.get("jsonrpc") {
        Some(Value::String(s)) if s == "2.0" => {}
        _ => {
            return Err(JsonRpcResponse::error(
                err_id,
                INVALID_REQUEST,
                "Invalid Request: 'jsonrpc' must be \"2.0\"",
                None,
            ));
        }
    }

    let method = match obj.get("method") {
        Some(Value::String(m)) => m.clone(),
        _ => {
            return Err(JsonRpcResponse::error(
                err_id,
                INVALID_REQUEST,
                "Invalid Request: 'method' must be a string",
                None,
            ));
        }
    };

    let params = match obj.get("params") {
        None | Some(Value::Null) => None,
        Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => Some(v.clone()),
        Some(_) => {
            return Err(JsonRpcResponse::error(
                err_id,
                INVALID_PARAMS,
                "Invalid params: 'params' must be an object or array",
                None,
            ));
        }
    };

    Ok(ParsedRequest { id, method, params })
}

pub fn extract_request_id(raw: &str) -> Option<Value> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let obj = val.as_object()?;
    let id = obj.get("id")?;
    if is_valid_id(id) {
        Some(id.clone())
    } else {
        None
    }
}
