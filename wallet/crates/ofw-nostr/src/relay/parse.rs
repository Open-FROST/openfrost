use super::{check_id, Explanation, Hints, Relay, ESCAPED_ID, MAX_FRAME};
use crate::{
    event::{lower_hex, Event},
    Error, Result,
};
use ofw_json::{parse, ErrorKind, Limits, Value};

const MAX_HINTS: usize = 16;
// Array, command, subscription id and the hint array.
const EOSE: Limits = Limits {
    max_values: 4 + MAX_HINTS,
    ..CONTROL
};
const COMMAND_BYTES: usize = 6 * 6 + 2;
const CONTROL: Limits = Limits {
    max_bytes: 4096,
    max_values: 7,
    max_depth: 2,
};
const JSON_SPACE: &[char] = &[' ', '\t', '\n', '\r'];

fn bounded(s: &str, limits: Limits) -> Result<Value> {
    parse(s.as_bytes(), limits).map_err(|e| match e.kind {
        ErrorKind::TooLarge | ErrorKind::TooDeep => Error::Limit,
        _ => Error::Message,
    })
}

// Locate only the two header strings. Leave the event in the input so its
// content goes straight to the event parser's wiping buffer.
fn header(input: &str, max_bytes: usize) -> Result<(String, &str)> {
    let input = input.trim_start_matches(JSON_SPACE);
    let body = input.strip_prefix('"').ok_or(Error::Message)?;
    let mut escaped = false;
    for (i, b) in body.bytes().enumerate() {
        if i + 2 > max_bytes {
            return Err(Error::Limit);
        }
        if b == b'"' && !escaped {
            let (token, rest) = input.split_at(i + 2);
            let limits = Limits {
                max_bytes,
                max_values: 1,
                max_depth: 0,
            };
            let Value::String(s) = bounded(token, limits)? else {
                return Err(Error::Message);
            };
            let rest = rest.trim_start_matches(JSON_SPACE);
            return Ok((s, rest.strip_prefix(',').ok_or(Error::Message)?));
        }
        escaped = b == b'\\' && !escaped;
    }
    Err(Error::Message)
}

impl Relay {
    /// Parse exactly one UTF-8 text frame and verify any attached event.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_FRAME {
            return Err(Error::Limit);
        }
        let frame = std::str::from_utf8(bytes).map_err(|_| Error::Message)?;
        let inner = frame
            .trim_matches(JSON_SPACE)
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .ok_or(Error::Message)?;
        let (name, rest) = header(inner, COMMAND_BYTES)?;
        if name == "EVENT" {
            let (id, object) = header(rest, ESCAPED_ID)?;
            check_id(&id)?;
            return Ok(Self::Event(
                id,
                Event::parse(object.trim_matches(JSON_SPACE).as_bytes())?,
            ));
        }
        let limits = if name == "EOSE" { EOSE } else { CONTROL };
        let Value::Array(fields) = bounded(frame, limits)? else {
            return Err(Error::Message);
        };
        control(&name, &fields)
    }
}

fn control(name: &str, fields: &[Value]) -> Result<Relay> {
    let [_, Value::String(key), tail @ ..] = fields else {
        return Err(Error::Message);
    };
    match (name, tail) {
        ("NOTICE", []) => return Ok(Relay::Notice(key.clone())),
        ("AUTH", []) => return Ok(Relay::Auth(key.clone())),
        ("OK", [Value::Bool(accepted), rest @ ..]) => {
            return Ok(Relay::Ok(
                lower_hex(key)?,
                *accepted,
                explanation(rest, *accepted)?,
            ));
        }
        _ => {}
    }
    check_id(key)?;
    match (name, tail) {
        ("EOSE", rest) => Ok(Relay::Eose(key.clone(), hints(rest)?)),
        ("CLOSED", rest) => Ok(Relay::Closed(key.clone(), explanation(rest, false)?)),
        ("COUNT", [obj]) => count(key, obj),
        _ => Err(Error::Message),
    }
}

fn explanation(fields: &[Value], accepted: bool) -> Result<Explanation> {
    let [Value::String(message), tail @ ..] = fields else {
        return Err(Error::Message);
    };
    if !accepted || !message.is_empty() {
        let (prefix, _) = message.split_once(':').ok_or(Error::Message)?;
        if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Message);
        }
    }
    let params = match tail {
        [] => None,
        [Value::String(s)] => Some(s.clone()),
        _ => return Err(Error::Message),
    };
    Ok(Explanation {
        message: message.clone(),
        params,
    })
}

fn count(id: &str, obj: &Value) -> Result<Relay> {
    const HLL_HEX: usize = 512;
    let Some(Value::Number(n)) = obj.get("count") else {
        return Err(Error::Message);
    };
    let n = n.as_u64().ok_or(Error::Message)?;
    let approximate = match obj.get("approximate") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(Error::Message),
    };
    if let Some(hll) = obj.get("hll") {
        if !matches!(hll,Value::String(s) if s.len()==HLL_HEX && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::Message);
        }
    }
    Ok(Relay::Count(id.to_owned(), n, approximate))
}

fn hints(fields: &[Value]) -> Result<Hints> {
    let mut hints = Hints::default();
    let values = match fields {
        [] => return Ok(hints),
        [Value::Array(values)] => values,
        _ => return Err(Error::Message),
    };
    for value in values {
        let Value::String(value) = value else {
            return Err(Error::Message);
        };
        match value.as_str() {
            "finish" => hints.finish = true,
            "more" => hints.more = true,
            "auth" => hints.auth = true,
            _ => {}
        }
    }
    Ok(hints)
}
