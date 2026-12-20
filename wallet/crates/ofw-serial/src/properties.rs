use crate::PortInfo;
use std::collections::BTreeMap;

pub(super) const CALLOUT: &str = "IOCalloutDevice";
pub(super) const VENDOR: &str = "idVendor";
pub(super) const PRODUCT: &str = "idProduct";
pub(super) const SERIAL: &str = "USB Serial Number";
pub(super) const NAME: &str = "USB Product Name";

pub(super) enum Property {
    Text(String),
    Integer(i64),
}

pub(super) type Properties = BTreeMap<&'static str, Property>;

fn number(props: &Properties, key: &str) -> Option<u16> {
    match props.get(key)? {
        Property::Integer(n) => u16::try_from(*n).ok(),
        _ => None,
    }
}

fn string<'a>(props: &'a Properties, key: &str) -> Option<&'a str> {
    match props.get(key)? {
        Property::Text(s) => super::text(s),
        _ => None,
    }
}

pub(super) fn callout(value: &str) -> Option<&str> {
    let suffix = super::text(value)?.strip_prefix("/dev/cu.")?;
    if suffix.is_empty() || suffix.contains('/') {
        return None;
    }
    Some(value)
}

pub(super) fn parse(props: &Properties) -> Option<PortInfo> {
    Some(PortInfo {
        path: callout(string(props, CALLOUT)?)?.into(),
        vendor_id: number(props, VENDOR)?,
        product_id: number(props, PRODUCT)?,
        serial_number: string(props, SERIAL).map(str::to_owned),
        product_name: string(props, NAME).map(str::to_owned),
    })
}
