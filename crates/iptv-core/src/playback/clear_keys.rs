//! The content keys of a stream encrypted with W3C ClearKey.

/// How many keys one stream may name. Each is part of a player option.
const MAX_KEYS: usize = 64;

/// Content keys by key id, both as 32 lowercase hex digits, in the order the
/// playlist named them. Only [`ClearKeys::insert`] adds one, so a value from
/// here is safe inside a player's option string.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ClearKeys(Vec<(String, String)>);

impl std::fmt::Debug for ClearKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // How many, never which.
        f.debug_struct("ClearKeys")
            .field("count", &self.0.len())
            .finish()
    }
}

impl ClearKeys {
    /// Adds a key. Both parts are 16 bytes of hex, in any case; the id may
    /// have the dashes of a UUID. Whether they were (a value that is not
    /// leaves the keys as they are, and so does one key too many).
    pub fn insert(&mut self, id: &str, key: &str) -> bool {
        let (Some(id), Some(key)) = (hex16(&id.replace('-', "")), hex16(key)) else {
            return false;
        };
        if let Some(slot) = self.0.iter_mut().find(|(known, _)| *known == id) {
            slot.1 = key;
        } else if self.0.len() < MAX_KEYS {
            self.0.push((id, key));
        } else {
            return false;
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `(key id, key)` pairs.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(id, key)| (id.as_str(), key.as_str()))
    }
}

/// On the wire: an object of keys by key id.
impl serde::Serialize for ClearKeys {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

/// Leaves out what is no key, as [`ClearKeys::insert`] does.
impl<'de> serde::Deserialize<'de> for ClearKeys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let named = std::collections::BTreeMap::<String, String>::deserialize(deserializer)?;
        let mut keys = Self::default();
        for (id, key) in &named {
            keys.insert(id, key);
        }
        Ok(keys)
    }
}

fn hex16(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00112233445566778899aabbccddeeff";
    const KEY: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

    #[test]
    fn keys_are_normalized_and_a_later_one_replaces_its_id() {
        let mut keys = ClearKeys::default();
        assert!(keys.insert("00112233-4455-6677-8899-AABBCCDDEEFF", &KEY.to_uppercase()));
        assert_eq!(keys.iter().collect::<Vec<_>>(), [(ID, KEY)]);
        assert!(keys.insert(ID, ID));
        assert_eq!(keys.iter().collect::<Vec<_>>(), [(ID, ID)]);
    }

    #[test]
    fn keys_cross_the_wire_as_an_object_and_bad_ones_are_left_out() {
        let mut keys = ClearKeys::default();
        assert!(keys.insert(ID, KEY));
        let wire = serde_json::json!({ (ID): KEY });
        assert_eq!(serde_json::to_value(&keys).unwrap(), wire);
        assert_eq!(serde_json::from_value::<ClearKeys>(wire).unwrap(), keys);
        let mixed = serde_json::json!({ (ID): KEY, (KEY): "x,other=1" });
        assert_eq!(serde_json::from_value::<ClearKeys>(mixed).unwrap(), keys);
    }

    #[test]
    fn anything_but_sixteen_bytes_of_hex_is_refused() {
        let mut keys = ClearKeys::default();
        for bad in [
            "",
            "0011",
            "zz112233445566778899aabbccddeeff",
            &ID[1..],
            &format!("{ID}00"),
        ] {
            assert!(!keys.insert(bad, KEY), "id {bad}");
            assert!(!keys.insert(ID, bad), "key {bad}");
        }
        assert!(keys.is_empty());
    }

    #[test]
    fn the_number_of_keys_is_bounded() {
        let mut keys = ClearKeys::default();
        for n in 0..MAX_KEYS {
            assert!(keys.insert(&format!("{n:032x}"), KEY));
        }
        assert!(!keys.insert(ID, KEY));
        assert!(
            keys.insert(&format!("{:032x}", 0), ID),
            "a known id is no new key"
        );
        assert_eq!(keys.iter().count(), MAX_KEYS);
    }

    #[test]
    fn debug_shows_no_key() {
        let mut keys = ClearKeys::default();
        keys.insert(ID, KEY);
        assert_eq!(format!("{keys:?}"), "ClearKeys { count: 1 }");
    }
}
