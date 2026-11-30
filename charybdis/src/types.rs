use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use bigdecimal::BigDecimal;
use chrono::{NaiveDate, Utc};
use scylla::cluster::metadata::NativeType;
use scylla::deserialize::value::DeserializeValue;
use scylla::deserialize::{DeserializationError, FrameSlice, TypeCheckError};
use scylla::errors::SerializationError;
use scylla::frame::response::result::ColumnType;
use scylla::serialize::value::{BuiltinTypeCheckError, SerializeValue};
use scylla::serialize::writers::{CellWriter, WrittenCellProof};
use scylla::value::{Counter as CqlCounter, CqlDuration, CqlTimeuuid};
use serde::{Deserialize, Serialize};

pub type Ascii = String;
pub type BigInt = i64;
pub type Boolean = bool;
pub type Blob = Vec<u8>;
pub type Date = NaiveDate;
pub type Decimal = BigDecimal;
pub type Double = f64;
pub type Float = f32;
pub type Inet = IpAddr;
pub type Int = i32;
pub type SmallInt = i16;
pub type Text = String;
pub type Time = chrono::NaiveTime;
pub type Timestamp = chrono::DateTime<Utc>;
pub type TinyInt = i8;
pub type Uuid = uuid::Uuid;
pub type Varchar = String;
// collections
pub type Map<K, V> = HashMap<K, V>;
pub type List<T> = Vec<T>;
pub type Set<T> = HashSet<T>;
pub type Tuple<T1, T2> = (T1, T2);
// TODO: Tuple with more than 2 elements

pub type Frozen<T> = T;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Counter(pub i64);

impl<'frame, 'metadata> DeserializeValue<'frame, 'metadata> for Counter {
    fn type_check(typ: &ColumnType) -> Result<(), TypeCheckError> {
        CqlCounter::type_check(typ)
    }

    fn deserialize(
        typ: &'metadata ColumnType<'metadata>,
        v: Option<FrameSlice<'frame>>,
    ) -> Result<Self, DeserializationError> {
        let counter = <CqlCounter as DeserializeValue<'frame, 'metadata>>::deserialize(typ, v)?;
        Ok(Counter(counter.0))
    }
}

impl SerializeValue for Counter {
    fn serialize<'b>(
        &self,
        typ: &ColumnType,
        writer: CellWriter<'b>,
    ) -> Result<WrittenCellProof<'b>, SerializationError> {
        if typ != &ColumnType::Native(NativeType::Counter) {
            return Err(SerializationError::new(BuiltinTypeCheckError {
                rust_name: std::any::type_name::<Counter>(),
                got: typ.clone().into_owned(),
                kind: scylla::serialize::value::BuiltinTypeCheckErrorKind::MismatchedType {
                    expected: &[ColumnType::Native(NativeType::Counter)],
                },
            }));
        }

        let proof = writer.set_value(self.0.to_be_bytes().as_slice()).unwrap();

        Ok(proof)
    }
}

#[derive(Clone, Debug, Copy, PartialEq, Eq)]
pub struct Duration(pub CqlDuration);

impl Duration {
    pub fn new(months: i32, days: i32, nanoseconds: i64) -> Self {
        Duration(CqlDuration {
            months,
            days,
            nanoseconds,
        })
    }
}

impl Default for Duration {
    fn default() -> Self {
        Duration(CqlDuration {
            months: 0,
            days: 0,
            nanoseconds: 0,
        })
    }
}
impl Serialize for Duration {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        #[derive(Serialize)]
        struct Helper {
            months: i32,
            days: i32,
            nanoseconds: i64,
        }

        let helper = Helper {
            months: self.0.months,
            days: self.0.days,
            nanoseconds: self.0.nanoseconds,
        };

        helper.serialize(serializer)
    }
}

// Implementing Deserialize for Duration
impl<'de> Deserialize<'de> for Duration {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Helper {
            months: i32,
            days: i32,
            nanoseconds: i64,
        }

        let helper = Helper::deserialize(deserializer)?;

        Ok(Duration(CqlDuration {
            months: helper.months,
            days: helper.days,
            nanoseconds: helper.nanoseconds,
        }))
    }
}

impl<'frame, 'metadata> DeserializeValue<'frame, 'metadata> for Duration {
    fn type_check(typ: &ColumnType) -> Result<(), TypeCheckError> {
        CqlDuration::type_check(typ)
    }

    fn deserialize(
        typ: &'metadata ColumnType<'metadata>,
        v: Option<FrameSlice<'frame>>,
    ) -> Result<Self, DeserializationError> {
        let duration = <CqlDuration as DeserializeValue<'frame, 'metadata>>::deserialize(typ, v)?;

        Ok(Duration(duration))
    }
}

impl SerializeValue for Duration {
    fn serialize<'b>(
        &self,
        typ: &ColumnType,
        writer: CellWriter<'b>,
    ) -> Result<WrittenCellProof<'b>, SerializationError> {
        SerializeValue::serialize(&self.0, typ, writer)
    }
}

/// An integer of any size, unlike [`BigInt`], which is the 64-bit CQL `bigint`.
///
/// It is written to JSON as a string, the way [`Decimal`] is, because a JSON number cannot be relied
/// on to hold a value of this size. A string or a whole number is accepted when reading.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Varint(pub num_bigint::BigInt);

impl std::str::FromStr for Varint {
    type Err = num_bigint::ParseBigIntError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse().map(Self)
    }
}

impl std::fmt::Display for Varint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl AsRef<num_bigint::BigInt> for Varint {
    fn as_ref(&self) -> &num_bigint::BigInt {
        &self.0
    }
}

impl From<num_bigint::BigInt> for Varint {
    fn from(value: num_bigint::BigInt) -> Self {
        Self(value)
    }
}

impl From<Varint> for num_bigint::BigInt {
    fn from(value: Varint) -> Self {
        value.0
    }
}

macro_rules! impl_varint_from_integer {
    ($($integer:ty),*) => {
        $(
            impl From<$integer> for Varint {
                fn from(value: $integer) -> Self {
                    Self(num_bigint::BigInt::from(value))
                }
            }
        )*
    };
}

impl_varint_from_integer!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

impl Serialize for Varint {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Varint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct VarintVisitor;

        impl serde::de::Visitor<'_> for VarintVisitor {
            type Value = Varint;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "a whole number or a string of digits")
            }

            fn visit_str<E>(self, value: &str) -> Result<Varint, E>
            where
                E: serde::de::Error,
            {
                value
                    .parse()
                    .map_err(|error| E::custom(format!("{}: {:?}", error, value)))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Varint, E> {
                Ok(Varint::from(value))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Varint, E> {
                Ok(Varint::from(value))
            }

            fn visit_i128<E>(self, value: i128) -> Result<Varint, E> {
                Ok(Varint::from(value))
            }

            fn visit_u128<E>(self, value: u128) -> Result<Varint, E> {
                Ok(Varint::from(value))
            }
        }

        deserializer.deserialize_any(VarintVisitor)
    }
}

impl<'frame, 'metadata> DeserializeValue<'frame, 'metadata> for Varint {
    fn type_check(typ: &ColumnType) -> Result<(), TypeCheckError> {
        <num_bigint::BigInt as DeserializeValue<'frame, 'metadata>>::type_check(typ)
    }

    fn deserialize(
        typ: &'metadata ColumnType<'metadata>,
        v: Option<FrameSlice<'frame>>,
    ) -> Result<Self, DeserializationError> {
        let big_int = <num_bigint::BigInt as DeserializeValue<'frame, 'metadata>>::deserialize(typ, v)?;

        Ok(Varint(big_int))
    }
}

impl SerializeValue for Varint {
    fn serialize<'b>(
        &self,
        typ: &ColumnType,
        writer: CellWriter<'b>,
    ) -> Result<WrittenCellProof<'b>, SerializationError> {
        SerializeValue::serialize(&self.0, typ, writer)
    }
}

/// Bellow is copy paste from scylla's CqlTimeuuid, with serde support added.
#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, Eq)]
pub struct Timeuuid(Uuid);

/// [`Uuid`] delegate methods
impl Timeuuid {
    pub fn now_v1(node_id: &[u8; 6]) -> Self {
        Self(Uuid::now_v1(node_id))
    }

    pub fn new_v1(ts: uuid::Timestamp, node_id: &[u8; 6]) -> Self {
        Self(Uuid::new_v1(ts, node_id))
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }

    pub fn as_u128(&self) -> u128 {
        self.0.as_u128()
    }

    pub fn as_fields(&self) -> (u32, u16, u16, &[u8; 8]) {
        self.0.as_fields()
    }

    pub fn as_u64_pair(&self) -> (u64, u64) {
        self.0.as_u64_pair()
    }

    pub fn from_slice(b: &[u8]) -> Result<Self, uuid::Error> {
        Ok(Self(Uuid::from_slice(b)?))
    }

    pub fn from_slice_le(b: &[u8]) -> Result<Self, uuid::Error> {
        Ok(Self(Uuid::from_slice_le(b)?))
    }

    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(Uuid::from_bytes(bytes))
    }

    pub fn from_bytes_le(bytes: [u8; 16]) -> Self {
        Self(Uuid::from_bytes_le(bytes))
    }

    pub fn from_fields(d1: u32, d2: u16, d3: u16, d4: &[u8; 8]) -> Self {
        Self(Uuid::from_fields(d1, d2, d3, d4))
    }

    pub fn from_fields_le(d1: u32, d2: u16, d3: u16, d4: &[u8; 8]) -> Self {
        Self(Uuid::from_fields_le(d1, d2, d3, d4))
    }

    pub fn from_u128(v: u128) -> Self {
        Self(Uuid::from_u128(v))
    }

    pub fn from_u128_le(v: u128) -> Self {
        Self(Uuid::from_u128_le(v))
    }

    pub fn from_u64_pair(high_bits: u64, low_bits: u64) -> Self {
        Self(Uuid::from_u64_pair(high_bits, low_bits))
    }
}

impl Timeuuid {
    /// Read 8 most significant bytes of timeuuid from serialized bytes
    fn msb(&self) -> u64 {
        // Scylla and Cassandra use a standard UUID memory layout for MSB:
        // 4 bytes    2 bytes    2 bytes
        // time_low - time_mid - time_hi_and_version
        let bytes = self.0.as_bytes();
        ((bytes[6] & 0x0F) as u64) << 56
            | (bytes[7] as u64) << 48
            | (bytes[4] as u64) << 40
            | (bytes[5] as u64) << 32
            | (bytes[0] as u64) << 24
            | (bytes[1] as u64) << 16
            | (bytes[2] as u64) << 8
            | (bytes[3] as u64)
    }

    fn lsb(&self) -> u64 {
        let bytes = self.0.as_bytes();
        (bytes[8] as u64) << 56
            | (bytes[9] as u64) << 48
            | (bytes[10] as u64) << 40
            | (bytes[11] as u64) << 32
            | (bytes[12] as u64) << 24
            | (bytes[13] as u64) << 16
            | (bytes[14] as u64) << 8
            | (bytes[15] as u64)
    }

    fn lsb_signed(&self) -> u64 {
        self.lsb() ^ 0x8080808080808080
    }
}

impl std::str::FromStr for Timeuuid {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::from_str(s)?))
    }
}

impl std::fmt::Display for Timeuuid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl AsRef<Uuid> for Timeuuid {
    fn as_ref(&self) -> &Uuid {
        &self.0
    }
}

impl From<Timeuuid> for Uuid {
    fn from(value: Timeuuid) -> Self {
        value.0
    }
}

impl From<Uuid> for Timeuuid {
    fn from(value: Uuid) -> Self {
        Self(value)
    }
}

/// Compare two values of timeuuid type.
///
/// Cassandra legacy requires:
/// - converting 8 most significant bytes to date, which is then compared.
/// - masking off UUID version from the 8 ms-bytes during compare, to
///   treat possible non-version-1 UUID the same way as UUID.
/// - using signed compare for least significant bits.
impl Ord for Timeuuid {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let mut res = self.msb().cmp(&other.msb());
        if let std::cmp::Ordering::Equal = res {
            res = self.lsb_signed().cmp(&other.lsb_signed());
        }
        res
    }
}

impl PartialOrd for Timeuuid {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Timeuuid {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

impl std::hash::Hash for Timeuuid {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.lsb_signed().hash(state);
        self.msb().hash(state);
    }
}

/// Driver traits
impl From<CqlTimeuuid> for Timeuuid {
    fn from(cql_timeuuid: CqlTimeuuid) -> Self {
        // we can not return CqlTimeuuid.0 as it's private
        let u128 = cql_timeuuid.as_u128();
        let uuid = Uuid::from_u128(u128);

        Timeuuid(uuid)
    }
}

impl<'frame, 'metadata> DeserializeValue<'frame, 'metadata> for Timeuuid {
    fn type_check(typ: &ColumnType) -> Result<(), TypeCheckError> {
        CqlTimeuuid::type_check(typ)
    }

    fn deserialize(
        typ: &'metadata ColumnType<'metadata>,
        v: Option<FrameSlice<'frame>>,
    ) -> Result<Self, DeserializationError> {
        let uuid = <CqlTimeuuid as DeserializeValue<'frame, 'metadata>>::deserialize(typ, v)?;
        Ok(Timeuuid::from(uuid))
    }
}

impl SerializeValue for Timeuuid {
    fn serialize<'b>(
        &self,
        typ: &ColumnType,
        writer: CellWriter<'b>,
    ) -> Result<WrittenCellProof<'b>, SerializationError> {
        if typ != &ColumnType::Native(NativeType::Timeuuid) {
            return Err(SerializationError::new(BuiltinTypeCheckError {
                rust_name: std::any::type_name::<Timeuuid>(),
                got: typ.clone().into_owned(),
                kind: scylla::serialize::value::BuiltinTypeCheckErrorKind::MismatchedType {
                    expected: &[ColumnType::Native(NativeType::Timeuuid)],
                },
            }));
        }

        let proof = writer.set_value(self.as_bytes().as_ref()).unwrap();

        Ok(proof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::str::FromStr;

    const NODE_ID: [u8; 6] = [1, 2, 3, 4, 5, 6];
    const UUID: &str = "8e14e760-7fa8-11eb-bc66-000000000001";

    fn timeuuid_at(unix_seconds: u64, node_id: &[u8; 6]) -> Timeuuid {
        Timeuuid::new_v1(uuid::Timestamp::from_unix(uuid::NoContext, unix_seconds, 0), node_id)
    }

    fn hash_of(timeuuid: &Timeuuid) -> u64 {
        let mut hasher = DefaultHasher::new();
        timeuuid.hash(&mut hasher);

        hasher.finish()
    }

    #[test]
    fn timeuuid_sorts_by_time_and_not_by_bytes() {
        // the first bytes of a time based uuid are the low bits of its timestamp, which wrap around
        // several times over this range
        let chronological = (0..20)
            .map(|i| timeuuid_at(1_700_000_000 + i * 100, &NODE_ID))
            .collect::<Vec<Timeuuid>>();

        let mut sorted = chronological.clone();
        sorted.reverse();
        sorted.sort();

        assert_eq!(sorted, chronological);

        // the same values sorted as plain uuids end up in a different order
        let uuids = chronological.iter().map(|timeuuid| Uuid::from(*timeuuid));
        let mut sorted_uuids = uuids.clone().collect::<Vec<Uuid>>();
        sorted_uuids.sort();

        assert_ne!(sorted_uuids, uuids.collect::<Vec<Uuid>>());
    }

    #[test]
    fn timeuuid_compares_like_the_driver() {
        // the same moments on different nodes, among them node ids with the high bit set: the database
        // compares those bytes as signed
        let node_ids = [
            [0, 0, 0, 0, 0, 1],
            [0x7f, 0, 0, 0, 0, 0],
            [0x80, 0, 0, 0, 0, 0],
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ];
        let timeuuids = [1_600_000_000, 1_700_000_000, 1_700_000_100]
            .into_iter()
            .flat_map(|unix_seconds| node_ids.iter().map(move |node_id| timeuuid_at(unix_seconds, node_id)))
            .collect::<Vec<Timeuuid>>();

        for a in &timeuuids {
            for b in &timeuuids {
                let driver_a = CqlTimeuuid::from(Uuid::from(*a));
                let driver_b = CqlTimeuuid::from(Uuid::from(*b));

                assert_eq!(a.cmp(b), driver_a.cmp(&driver_b), "{} compared with {}", a, b);
                assert_eq!(a == b, driver_a == driver_b, "{} compared with {}", a, b);
            }
        }
    }

    #[test]
    fn equal_timeuuids_have_equal_hashes() {
        let timeuuid = timeuuid_at(1_700_000_000, &NODE_ID);
        let same = Timeuuid::from(Uuid::from(timeuuid));

        assert_eq!(timeuuid, same);
        assert_eq!(hash_of(&timeuuid), hash_of(&same));
        assert_ne!(timeuuid, timeuuid_at(1_700_000_001, &NODE_ID));
    }

    #[test]
    fn timeuuid_converts_to_and_from_uuid() {
        let uuid = Uuid::from_str(UUID).expect("valid uuid");
        let timeuuid = Timeuuid::from(uuid);

        assert_eq!(Uuid::from(timeuuid), uuid);
        assert_eq!(timeuuid.as_ref(), &uuid);
        assert_eq!(timeuuid.as_bytes(), uuid.as_bytes());
        assert_eq!(Timeuuid::from_bytes(*uuid.as_bytes()), timeuuid);
        assert_eq!(Timeuuid::from(CqlTimeuuid::from(uuid)), timeuuid);
    }

    #[test]
    fn timeuuid_is_parsed_and_printed_as_a_uuid() {
        let timeuuid = Timeuuid::from_str(UUID).expect("valid uuid");

        assert_eq!(timeuuid.to_string(), UUID);
        assert!(Timeuuid::from_str("not a uuid").is_err());
    }

    // the JSON written by `to_json` for models with these fields
    #[test]
    fn json_representations() {
        let timeuuid = Timeuuid::from_str(UUID).expect("valid uuid");
        let timeuuid_json = format!("\"{}\"", UUID);

        assert_eq!(serde_json::to_string(&timeuuid).expect("serializable"), timeuuid_json);
        assert_eq!(
            serde_json::from_str::<Timeuuid>(&timeuuid_json).expect("deserializable"),
            timeuuid
        );

        let duration = Duration::new(1, 2, 3);
        let duration_json = r#"{"months":1,"days":2,"nanoseconds":3}"#;

        assert_eq!(serde_json::to_string(&duration).expect("serializable"), duration_json);
        assert_eq!(
            serde_json::from_str::<Duration>(duration_json).expect("deserializable"),
            duration
        );

        assert_eq!(serde_json::to_string(&Counter(42)).expect("serializable"), "42");
        assert_eq!(
            serde_json::from_str::<Counter>("42").expect("deserializable"),
            Counter(42)
        );
    }

    #[test]
    fn varint_is_written_to_json_as_a_string_like_decimal() {
        let varint = Varint::from_str("-123456789012345678901234567890").expect("valid integer");
        let varint_json = "\"-123456789012345678901234567890\"";

        assert_eq!(serde_json::to_string(&varint).expect("serializable"), varint_json);
        assert_eq!(
            serde_json::from_str::<Varint>(varint_json).expect("deserializable"),
            varint
        );

        let decimal = Decimal::from_str("-12.50").expect("valid decimal");

        assert_eq!(serde_json::to_string(&decimal).expect("serializable"), "\"-12.50\"");
    }

    #[test]
    fn varint_is_read_from_json_strings_and_whole_numbers() {
        let parse = serde_json::from_str::<Varint>;

        assert_eq!(parse("\"-42\"").expect("a string of digits"), Varint::from(-42));
        assert_eq!(parse("-42").expect("a negative number"), Varint::from(-42));
        assert_eq!(
            parse("18446744073709551615").expect("a number above i64::MAX"),
            Varint::from(u64::MAX)
        );
        assert_eq!(serde_json::from_str::<Option<Varint>>("null").expect("null"), None);

        assert!(parse("1.5").is_err());
        assert!(parse("\"1.5\"").is_err());
        assert!(parse("\"twelve\"").is_err());
        assert!(parse("null").is_err());
    }

    #[test]
    fn varint_is_not_limited_to_64_bits() {
        let varint = Varint::from_str("123456789012345678901234567890").expect("valid integer");

        assert!(varint > Varint::from(i64::MAX));
        assert!(varint > Varint::from(u128::from(u64::MAX)));
        assert_eq!(varint.to_string(), "123456789012345678901234567890");
        assert_eq!(Varint::default(), Varint::from(0));
        assert!(Varint::from_str("12.5").is_err());
    }

    #[test]
    fn varint_converts_to_and_from_a_big_integer() {
        let big_int = num_bigint::BigInt::from(-42);
        let varint = Varint::from(big_int.clone());

        assert_eq!(varint.0, big_int);
        assert_eq!(varint.as_ref(), &big_int);
        assert_eq!(num_bigint::BigInt::from(varint), big_int);
    }

    #[test]
    fn duration_defaults_to_zero() {
        assert_eq!(Duration::default(), Duration::new(0, 0, 0));
    }
}
