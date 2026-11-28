use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};

use super::super::Selector;

/// Attribute record of a Read Attributes Structured command.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream)]
pub struct Record {
    attribute_id: u16,
    selector: ReadSelector,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(transparent))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct ReadSelector(Selector);

impl TryFrom<Selector> for ReadSelector {
    type Error = &'static str;

    fn try_from(selector: Selector) -> Result<Self, Self::Error> {
        if selector.operation() == 0 {
            Ok(Self(selector))
        } else {
            Err("a structured read selector only identifies an element")
        }
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for ReadSelector {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Self::try_from(Selector::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl FromLeStream for ReadSelector {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(Selector::from_le_stream(bytes)?).ok()
    }
}

impl Record {
    /// Create a structured read attribute record when the selector has no write operation.
    #[must_use]
    pub fn new(attribute_id: u16, selector: Selector) -> Option<Self> {
        Some(Self {
            attribute_id,
            selector: selector.try_into().ok()?,
        })
    }

    /// Return the attribute identifier.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }

    /// Return the selector.
    #[must_use]
    pub const fn selector(&self) -> &Selector {
        &self.selector.0
    }
}

impl ToLeStream for Record {
    type Iter = Chain<<u16 as ToLeStream>::Iter, <Selector as ToLeStream>::Iter>;

    fn to_le_stream(self) -> Self::Iter {
        self.attribute_id
            .to_le_stream()
            .chain(self.selector.0.to_le_stream())
    }
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use alloc::string::ToString;

    use serde::de::Visitor;
    use serde::ser::{self, Impossible};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{ReadSelector, Record, Selector};

    const ATTR_ID: u16 = 0x1234;
    const INDEX: u16 = 5;

    struct StructNameSerializer;

    struct NamedSelector<'a>(&'a str);

    // Report the outer Serde name before processing any fields.
    macro_rules! reject_other_shapes {
        ($($method:ident $(<$item:ident>)? ($($arg:ident: $typ:ty),*) -> $output:ident;)*) => {
            $(
                fn $method $(<$item>)? (self, $($arg: $typ),*) -> Result<Self::$output, Self::Error>
                $(where $item: Serialize + ?Sized)?
                {
                    Err(ser::Error::custom(stringify!($method)))
                }
            )*
        };
    }

    impl Serializer for StructNameSerializer {
        type Ok = ();
        type Error = serde::de::value::Error;
        type SerializeSeq = Impossible<Self::Ok, Self::Error>;
        type SerializeTuple = Impossible<Self::Ok, Self::Error>;
        type SerializeTupleStruct = Impossible<Self::Ok, Self::Error>;
        type SerializeTupleVariant = Impossible<Self::Ok, Self::Error>;
        type SerializeMap = Impossible<Self::Ok, Self::Error>;
        type SerializeStruct = Impossible<Self::Ok, Self::Error>;
        type SerializeStructVariant = Impossible<Self::Ok, Self::Error>;

        fn serialize_struct(
            self,
            name: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStruct, Self::Error> {
            Err(ser::Error::custom(name))
        }

        reject_other_shapes! {
            serialize_bool(_value: bool) -> Ok;
            serialize_i8(_value: i8) -> Ok;
            serialize_i16(_value: i16) -> Ok;
            serialize_i32(_value: i32) -> Ok;
            serialize_i64(_value: i64) -> Ok;
            serialize_u8(_value: u8) -> Ok;
            serialize_u16(_value: u16) -> Ok;
            serialize_u32(_value: u32) -> Ok;
            serialize_u64(_value: u64) -> Ok;
            serialize_f32(_value: f32) -> Ok;
            serialize_f64(_value: f64) -> Ok;
            serialize_char(_value: char) -> Ok;
            serialize_str(_value: &str) -> Ok;
            serialize_bytes(_value: &[u8]) -> Ok;
            serialize_none() -> Ok;
            serialize_some<T>(_value: &T) -> Ok;
            serialize_unit() -> Ok;
            serialize_unit_struct(_name: &'static str) -> Ok;
            serialize_unit_variant(_name: &'static str, _index: u32, _variant: &'static str) -> Ok;
            serialize_newtype_struct<T>(_name: &'static str, _value: &T) -> Ok;
            serialize_newtype_variant<T>(_name: &'static str, _index: u32, _variant: &'static str, _value: &T) -> Ok;
            serialize_seq(_len: Option<usize>) -> SerializeSeq;
            serialize_tuple(_len: usize) -> SerializeTuple;
            serialize_tuple_struct(_name: &'static str, _len: usize) -> SerializeTupleStruct;
            serialize_tuple_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> SerializeTupleVariant;
            serialize_map(_len: Option<usize>) -> SerializeMap;
            serialize_struct_variant(_name: &'static str, _index: u32, _variant: &'static str, _len: usize) -> SerializeStructVariant;
        }
    }

    impl<'de> Deserializer<'de> for NamedSelector<'_> {
        type Error = serde_json::Error;

        fn deserialize_any<V>(self, _visitor: V) -> Result<V::Value, Self::Error>
        where
            V: Visitor<'de>,
        {
            Err(serde::de::Error::custom("expected a named struct"))
        }

        fn deserialize_struct<V>(
            self,
            name: &'static str,
            fields: &'static [&'static str],
            visitor: V,
        ) -> Result<V::Value, Self::Error>
        where
            V: Visitor<'de>,
        {
            if name != self.0 {
                return Err(serde::de::Error::custom(format_args!(
                    "expected the struct {}, got {name}",
                    self.0
                )));
            }
            serde_json::json!({"operation": 0, "indexes": [INDEX]})
                .deserialize_struct(name, fields, visitor)
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes
            byte_buf option unit unit_struct newtype_struct seq tuple tuple_struct map enum
            identifier ignored_any
        }
    }

    #[test]
    fn read_selector_uses_the_same_named_struct_in_both_directions() {
        const SELECTOR_NAME: &str = "Selector";
        let record = Record::new(ATTR_ID, Selector::new(0, [INDEX].into()).unwrap()).unwrap();
        let name = record
            .selector
            .serialize(StructNameSerializer)
            .unwrap_err()
            .to_string();
        assert_eq!(name, SELECTOR_NAME);
        assert_eq!(
            ReadSelector::deserialize(NamedSelector(&name)).unwrap(),
            record.selector
        );
    }

    #[test]
    fn read_selector_preserves_legacy_json_and_rejects_write_operations() {
        let json = serde_json::json!({
            "attribute_id": ATTR_ID,
            "selector": {"operation": 0, "indexes": [INDEX]}
        });
        let record: Record = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(record).unwrap(), json);

        let mut write = json;
        write["selector"]["operation"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Record>(write).is_err());
    }
}
