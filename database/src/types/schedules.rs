pub const CAPACITY_UNIT_ID_BYTES_MAX: usize = 64;
pub const IANA_TIME_ZONE_BYTES_MAX: usize = 64;
pub const DAYS_OF_WEEK_MASK_MIN: i16 = 1;
pub const DAYS_OF_WEEK_MASK_MAX: i16 = 127;
pub const MINUTE_OF_DAY_MIN: i16 = 0;
pub const MINUTE_OF_DAY_MAX: i16 = 1_439;
pub const SCHEDULE_DURATION_SECONDS_MIN: i32 = 1;
pub const SCHEDULE_DURATION_SECONDS_MAX: i32 = 86_400;
pub const MUTATION_SHARD_COUNT_MIN: i16 = 1;
pub const MUTATION_SHARD_COUNT_MAX: i16 = 31;
pub const MUTATION_SHARD_COUNT_DEFAULT: i16 = 7;
pub const MUTATION_SHARD_INDEX_MIN: i16 = 0;
pub const MUTATION_SHARD_INDEX_MAX: i16 = MUTATION_SHARD_COUNT_MAX - 1;

const _: () = assert!(CAPACITY_UNIT_ID_BYTES_MAX > 0);
const _: () = assert!(IANA_TIME_ZONE_BYTES_MAX > 0);
const _: () = assert!(DAYS_OF_WEEK_MASK_MIN == 1);
const _: () = assert!(DAYS_OF_WEEK_MASK_MAX == 127);
const _: () = assert!(MINUTE_OF_DAY_MIN == 0);
const _: () = assert!(MINUTE_OF_DAY_MAX == 24 * 60 - 1);
const _: () = assert!(SCHEDULE_DURATION_SECONDS_MIN == 1);
const _: () = assert!(SCHEDULE_DURATION_SECONDS_MAX == 24 * 60 * 60);
const _: () = assert!(MUTATION_SHARD_COUNT_MIN == 1);
const _: () = assert!(MUTATION_SHARD_COUNT_MAX == 31);
const _: () = assert!(MUTATION_SHARD_COUNT_DEFAULT >= MUTATION_SHARD_COUNT_MIN);
const _: () = assert!(MUTATION_SHARD_COUNT_DEFAULT <= MUTATION_SHARD_COUNT_MAX);
const _: () = assert!(MUTATION_SHARD_INDEX_MIN == 0);
const _: () = assert!(MUTATION_SHARD_INDEX_MAX == 30);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::BatchKind)]
pub enum BatchKind {
    Fuzz,
    Mutation,
}

impl BatchKind {
    pub const ALL: &[Self] = &[Self::Fuzz, Self::Mutation];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }

    #[must_use]
    pub const fn into_job_kind(self) -> crate::types::JobKind {
        match self {
            Self::Fuzz => crate::types::JobKind::Fuzz,
            Self::Mutation => crate::types::JobKind::Mutation,
        }
    }
}

impl std::fmt::Display for BatchKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for BatchKind {
    type Err = crate::types::UnknownEnumValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "fuzz" => Ok(Self::Fuzz),
            "mutation" => Ok(Self::Mutation),
            _ => Err(crate::types::enums::unknown_enum_value("batch_kind", text)),
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::BatchKind, diesel::pg::Pg> for BatchKind {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        std::io::Write::write_all(out, self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::BatchKind, diesel::pg::Pg>
    for BatchKind
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        text.parse::<Self>().map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::SlotStatus)]
pub enum SlotStatus {
    Scheduled,
    Active,
    Completed,
    Cancelled,
    Missed,
}

impl SlotStatus {
    pub const ALL: &[Self] =
        &[Self::Scheduled, Self::Active, Self::Completed, Self::Cancelled, Self::Missed];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Missed => "missed",
        }
    }

    #[must_use]
    pub const fn holds_reservation(self) -> bool {
        matches!(self, Self::Scheduled | Self::Active | Self::Completed)
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Missed)
    }
}

impl std::fmt::Display for SlotStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for SlotStatus {
    type Err = crate::types::UnknownEnumValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "scheduled" => Ok(Self::Scheduled),
            "active" => Ok(Self::Active),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            "missed" => Ok(Self::Missed),
            _ => Err(crate::types::enums::unknown_enum_value("slot_status", text)),
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::SlotStatus, diesel::pg::Pg> for SlotStatus {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        std::io::Write::write_all(out, self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::SlotStatus, diesel::pg::Pg>
    for SlotStatus
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        text.parse::<Self>().map_err(Into::into)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleValueError(&'static str);

impl std::fmt::Display for ScheduleValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for ScheduleValueError {}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::CapacityUnitId)]
pub struct CapacityUnitId(String);

impl CapacityUnitId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::ops::Deref for CapacityUnitId {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl TryFrom<String> for CapacityUnitId {
    type Error = ScheduleValueError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let bytes = value.as_bytes();
        let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
            return Err(ScheduleValueError("capacity_unit must not be empty"));
        };
        if bytes.len() > CAPACITY_UNIT_ID_BYTES_MAX {
            return Err(ScheduleValueError("capacity_unit exceeds 64 bytes"));
        }
        let is_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let is_inner = |byte: u8| is_edge(byte) || byte == b'-' || byte == b'_';
        if !is_edge(first) || !is_edge(last) || !bytes.iter().copied().all(is_inner) {
            return Err(ScheduleValueError(
                "capacity_unit must use lowercase ASCII letters, digits, '-', or '_', and start \
                 and end with a letter or digit",
            ));
        }
        Ok(Self(value))
    }
}

impl std::str::FromStr for CapacityUnitId {
    type Err = ScheduleValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

impl std::fmt::Display for CapacityUnitId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::CapacityUnitId, diesel::pg::Pg>
    for CapacityUnitId
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::CapacityUnitId, diesel::pg::Pg>
    for CapacityUnitId
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(text).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::IanaTimeZone)]
pub struct IanaTimeZone(String);

impl IanaTimeZone {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::ops::Deref for IanaTimeZone {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl TryFrom<String> for IanaTimeZone {
    type Error = ScheduleValueError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() || value.len() > IANA_TIME_ZONE_BYTES_MAX {
            return Err(ScheduleValueError("time_zone must be 1..=64 bytes"));
        }
        for segment in value.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(ScheduleValueError("time_zone has invalid path segment"));
            }
            if !segment.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'.' | b'-')
            }) {
                return Err(ScheduleValueError("time_zone contains invalid characters"));
            }
        }
        Ok(Self(value))
    }
}

impl std::str::FromStr for IanaTimeZone {
    type Err = ScheduleValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

impl std::fmt::Display for IanaTimeZone {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::IanaTimeZone, diesel::pg::Pg>
    for IanaTimeZone
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::IanaTimeZone, diesel::pg::Pg>
    for IanaTimeZone
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(text).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::DaysOfWeekMask)]
pub struct DaysOfWeekMask(i16);

impl DaysOfWeekMask {
    pub const MONDAY: i16 = 1 << 0;
    pub const TUESDAY: i16 = 1 << 1;
    pub const WEDNESDAY: i16 = 1 << 2;
    pub const THURSDAY: i16 = 1 << 3;
    pub const FRIDAY: i16 = 1 << 4;
    pub const SATURDAY: i16 = 1 << 5;
    pub const SUNDAY: i16 = 1 << 6;
    pub const EVERY_DAY: Self = Self(DAYS_OF_WEEK_MASK_MAX);

    pub const fn new(mask: i16) -> Result<Self, ScheduleValueError> {
        if mask < DAYS_OF_WEEK_MASK_MIN || mask > DAYS_OF_WEEK_MASK_MAX {
            return Err(ScheduleValueError("days_of_week must select at least one day"));
        }
        Ok(Self(mask))
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }

    #[must_use]
    pub const fn contains(self, weekday: time::Weekday) -> bool {
        let bit = match weekday {
            time::Weekday::Monday => Self::MONDAY,
            time::Weekday::Tuesday => Self::TUESDAY,
            time::Weekday::Wednesday => Self::WEDNESDAY,
            time::Weekday::Thursday => Self::THURSDAY,
            time::Weekday::Friday => Self::FRIDAY,
            time::Weekday::Saturday => Self::SATURDAY,
            time::Weekday::Sunday => Self::SUNDAY,
        };
        (self.0 & bit) != 0
    }
}

impl TryFrom<i16> for DaysOfWeekMask {
    type Error = ScheduleValueError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::DaysOfWeekMask, diesel::pg::Pg>
    for DaysOfWeekMask
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::DaysOfWeekMask, diesel::pg::Pg>
    for DaysOfWeekMask
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::MinuteOfDay)]
pub struct MinuteOfDay(i16);

impl MinuteOfDay {
    pub const fn new(minutes: i16) -> Result<Self, ScheduleValueError> {
        if minutes < MINUTE_OF_DAY_MIN || minutes > MINUTE_OF_DAY_MAX {
            return Err(ScheduleValueError("start time must be within 00:00..=23:59"));
        }
        Ok(Self(minutes))
    }

    pub fn from_hour_minute(hour: u32, minute: u32) -> Result<Self, ScheduleValueError> {
        if hour > 23 {
            return Err(ScheduleValueError("start_hour must be in 0..=23"));
        }
        if minute > 59 {
            return Err(ScheduleValueError("start_minute must be in 0..=59"));
        }
        let total = i16::try_from(hour * 60 + minute)
            .unwrap_or_else(|_| unreachable!("23 * 60 + 59 fits in i16"));
        Self::new(total)
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }

    #[must_use]
    pub fn hour(self) -> u32 {
        u32::try_from(self.0 / 60).unwrap_or_else(|_| unreachable!("0..=23 fits in u32"))
    }

    #[must_use]
    pub fn minute(self) -> u32 {
        u32::try_from(self.0 % 60).unwrap_or_else(|_| unreachable!("0..=59 fits in u32"))
    }
}

impl TryFrom<i16> for MinuteOfDay {
    type Error = ScheduleValueError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::MinuteOfDay, diesel::pg::Pg>
    for MinuteOfDay
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::MinuteOfDay, diesel::pg::Pg>
    for MinuteOfDay
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ScheduleDurationSeconds)]
pub struct ScheduleDurationSeconds(i32);

impl ScheduleDurationSeconds {
    pub const fn new(seconds: i32) -> Result<Self, ScheduleValueError> {
        if seconds < SCHEDULE_DURATION_SECONDS_MIN {
            return Err(ScheduleValueError("duration_seconds must be at least 1"));
        }
        if seconds > SCHEDULE_DURATION_SECONDS_MAX {
            return Err(ScheduleValueError("duration_seconds exceeds 24 hours maximum"));
        }
        Ok(Self(seconds))
    }

    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }

    #[must_use]
    pub fn as_duration(self) -> time::Duration {
        time::Duration::seconds(i64::from(self.0))
    }
}

impl TryFrom<i32> for ScheduleDurationSeconds {
    type Error = ScheduleValueError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::ScheduleDurationSeconds, diesel::pg::Pg>
    for ScheduleDurationSeconds
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Integer, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::ScheduleDurationSeconds, diesel::pg::Pg>
    for ScheduleDurationSeconds
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: i32 =
            diesel::deserialize::FromSql::<diesel::sql_types::Integer, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::MutationShardCount)]
pub struct MutationShardCount(i16);

impl MutationShardCount {
    pub const DEFAULT: Self = Self(MUTATION_SHARD_COUNT_DEFAULT);

    pub const fn new(count: i16) -> Result<Self, ScheduleValueError> {
        if count < MUTATION_SHARD_COUNT_MIN || count > MUTATION_SHARD_COUNT_MAX {
            return Err(ScheduleValueError("shard_count must be within 1..=31"));
        }
        Ok(Self(count))
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }
}

impl TryFrom<i16> for MutationShardCount {
    type Error = ScheduleValueError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::MutationShardCount, diesel::pg::Pg>
    for MutationShardCount
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::MutationShardCount, diesel::pg::Pg>
    for MutationShardCount
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::MutationShardIndex)]
pub struct MutationShardIndex(i16);

impl MutationShardIndex {
    pub const ZERO: Self = Self(0);

    pub const fn new(index: i16) -> Result<Self, ScheduleValueError> {
        if index < MUTATION_SHARD_INDEX_MIN || index > MUTATION_SHARD_INDEX_MAX {
            return Err(ScheduleValueError("shard_index must be within 0..=30"));
        }
        Ok(Self(index))
    }

    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }

    #[must_use]
    pub const fn next_wrapping(self, count: MutationShardCount) -> Self {
        assert!(count.0 >= MUTATION_SHARD_COUNT_MIN);
        assert!(count.0 <= MUTATION_SHARD_COUNT_MAX);
        assert!(self.0 >= MUTATION_SHARD_INDEX_MIN);
        assert!(self.0 < count.0);
        let next = self.0 + 1;
        let result = if next >= count.0 { Self(0) } else { Self(next) };
        assert!(result.0 >= MUTATION_SHARD_INDEX_MIN);
        assert!(result.0 < count.0);
        result
    }
}

impl TryFrom<i16> for MutationShardIndex {
    type Error = ScheduleValueError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::MutationShardIndex, diesel::pg::Pg>
    for MutationShardIndex
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::MutationShardIndex, diesel::pg::Pg>
    for MutationShardIndex
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw: i16 =
            diesel::deserialize::FromSql::<diesel::sql_types::SmallInt, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(raw).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MutationShard {
    index: MutationShardIndex,
    count: MutationShardCount,
}

impl MutationShard {
    pub const fn new(
        index: MutationShardIndex,
        count: MutationShardCount,
    ) -> Result<Self, ScheduleValueError> {
        if index.get() >= count.get() {
            return Err(ScheduleValueError("shard_index must be strictly less than shard_count"));
        }
        Ok(Self { index, count })
    }

    #[must_use]
    pub const fn initial(count: MutationShardCount) -> Self {
        assert!(count.0 >= MUTATION_SHARD_COUNT_MIN);
        assert!(count.0 <= MUTATION_SHARD_COUNT_MAX);
        Self { index: MutationShardIndex::ZERO, count }
    }

    #[must_use]
    pub fn from_spec_json(spec_json: &serde_json::Value) -> Option<Self> {
        let raw_index = i16::try_from(spec_json["shard_index"].as_u64()?).ok()?;
        let raw_count = i16::try_from(spec_json["shard_count"].as_u64()?).ok()?;
        let index = MutationShardIndex::new(raw_index).ok()?;
        let count = MutationShardCount::new(raw_count).ok()?;
        Self::new(index, count).ok()
    }

    #[must_use]
    pub const fn index(self) -> MutationShardIndex {
        self.index
    }

    #[must_use]
    pub const fn count(self) -> MutationShardCount {
        self.count
    }

    #[must_use]
    pub const fn next_index(self) -> MutationShardIndex {
        self.index.next_wrapping(self.count)
    }
}
