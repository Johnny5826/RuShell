use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn from_hex(s: &str) -> Option<Self> {
        let value = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if !value.is_ascii() {
            return None;
        }
        let value = match value.len() {
            3 => {
                let mut expanded = String::with_capacity(6);
                for c in value.chars() {
                    expanded.extend([c, c]);
                }
                expanded
            }
            6 => value.to_owned(),
            8 => value[2..].to_owned(),
            _ => return None,
        };
        if !value.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self(
            u8::from_str_radix(&value[0..2], 16).ok()?,
            u8::from_str_radix(&value[2..4], 16).ok()?,
            u8::from_str_radix(&value[4..6], 16).ok()?,
        ))
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    pub fn to_array(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }
}
