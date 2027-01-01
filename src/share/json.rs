//! JSON of other devices: Aniko says `null` for a list with nothing in it.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Reads what another device said, with what it left empty as if left out.
pub fn read<T: DeserializeOwned>(bytes: &[u8]) -> serde_json::Result<T> {
    let mut value = serde_json::from_slice(bytes)?;
    leave_out_nulls(&mut value);
    serde_json::from_value(value)
}

fn leave_out_nulls(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|_, field| !field.is_null());
            fields.values_mut().for_each(leave_out_nulls);
        }
        Value::Array(items) => items.iter_mut().for_each(leave_out_nulls),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    #[serde(default)]
    struct Told {
        name: String,
        tracks: Vec<i32>,
    }

    impl Default for Told {
        fn default() -> Self {
            Self {
                name: "nobody".to_owned(),
                tracks: Vec::new(),
            }
        }
    }

    #[test]
    fn a_null_is_as_if_left_out() {
        let told: Vec<Told> =
            read(br#"[{"name":null,"tracks":null},{"name":"Den","tracks":[2]}]"#).unwrap();
        assert_eq!(told[0].name, "nobody");
        assert!(told[0].tracks.is_empty());
        assert_eq!(
            (told[1].name.as_str(), &told[1].tracks[..]),
            ("Den", &[2][..])
        );
        assert!(read::<Option<Vec<i32>>>(b"null").unwrap().is_none());
        assert!(read::<Told>(b"{").is_err());
    }
}
