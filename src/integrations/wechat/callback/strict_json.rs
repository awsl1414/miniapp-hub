use std::{cell::Cell, collections::HashSet, fmt};

use serde::{
    Deserialize,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
};

use super::{CallbackError, MAX_BODY_BYTES};

const MAX_DEPTH: usize = 16;
const MAX_CONTAINER_ITEMS: usize = 1024;
const MAX_KEY_BYTES: usize = 128;
pub(super) const MAX_STRING_BYTES: usize = 8 * 1024;

pub(super) fn parse<'de, T: Deserialize<'de>>(
    input: &'de [u8],
    max_string: usize,
) -> Result<T, CallbackError> {
    if input.len() > MAX_BODY_BYTES {
        return Err(CallbackError::LimitExceeded);
    }
    if input.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
        return Err(CallbackError::Malformed);
    }
    // 先遍历整个对象：派生反序列化会跳过未知字段，无法发现其中的重复键。
    let limited = Cell::new(false);
    let mut deserializer = serde_json::Deserializer::from_slice(input);
    let guard = Guard {
        depth: 0,
        max_string,
        limited: &limited,
    };
    guard
        .deserialize(&mut deserializer)
        .and_then(|()| deserializer.end())
        .map_err(|_| {
            if limited.get() {
                CallbackError::LimitExceeded
            } else {
                CallbackError::Malformed
            }
        })?;
    serde_json::from_slice(input).map_err(|_| CallbackError::Malformed)
}

#[derive(Clone, Copy)]
struct Guard<'a> {
    depth: usize,
    max_string: usize,
    limited: &'a Cell<bool>,
}

impl Guard<'_> {
    fn ensure_limit<E: de::Error>(self, allowed: bool) -> Result<(), E> {
        if !allowed {
            self.limited.set(true);
            return Err(E::custom("JSON 超过解析上限"));
        }
        Ok(())
    }

    fn child<E: de::Error>(self) -> Result<Self, E> {
        self.ensure_limit(self.depth < MAX_DEPTH)?;
        Ok(Self {
            depth: self.depth + 1,
            ..self
        })
    }
}

impl<'de> DeserializeSeed<'de> for Guard<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
        de.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Guard<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("受限 JSON 值")
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<(), E> {
        self.ensure_limit(value.len() <= self.max_string)
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<(), M::Error> {
        let child = self.child()?;
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            self.ensure_limit(key.len() <= MAX_KEY_BYTES && keys.len() < MAX_CONTAINER_ITEMS)?;
            if !keys.insert(key) {
                return Err(de::Error::custom("JSON 对象含重复键"));
            }
            map.next_value_seed(child)?;
        }
        Ok(())
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<(), S::Error> {
        let child = self.child()?;
        let mut count = 0;
        while seq.next_element_seed(child)?.is_some() {
            count += 1;
            self.ensure_limit(count <= MAX_CONTAINER_ITEMS)?;
        }
        Ok(())
    }
}
