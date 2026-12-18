use ofw_codec::hex;
use ofw_json::{parse, Limits, Value};

pub fn json(data: &[u8]) -> Value {
    parse(data, Limits::default()).unwrap()
}

pub fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    v.get(name).unwrap_or_else(|| panic!("missing {name}"))
}

pub fn values(v: &Value) -> &[Value] {
    let Value::Array(items) = v else {
        panic!("expected array")
    };
    items
}

pub fn text(v: &Value) -> &str {
    let Value::String(s) = v else {
        panic!("expected string")
    };
    s
}

pub fn string<'a>(v: &'a Value, name: &str) -> &'a str {
    text(field(v, name))
}

pub fn bytes<const N: usize>(v: &Value, name: &str) -> [u8; N] {
    hex::decode(string(v, name)).unwrap().try_into().unwrap()
}

pub fn count(v: &Value) -> usize {
    let Value::Number(n) = v else {
        panic!("expected integer")
    };
    n.as_u64().unwrap().try_into().unwrap()
}
