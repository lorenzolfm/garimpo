pub const DESIGN_CODE_BYTES_MAX: usize = 16_384;
pub const WEBP_IMAGE_BYTES_MAX: usize = 393_216;
pub const PERMILLE: i16 = 1_000;

const WEBP_HEADER_BYTES: usize = 12;

crate::types::diesel_macros::sql_enum! {
    pub DesignViewport as crate::schema::sql_types::DesignViewport, "design_viewport" {
        Desktop => "desktop",
        Mobile => "mobile",
    }
}

fn check_design_code(value: &str) -> Result<(), &'static str> {
    if value.len() > DESIGN_CODE_BYTES_MAX {
        return Err("must be at most 16384 bytes");
    }
    if value.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
        return Err("must not contain control characters");
    }
    Ok(())
}

crate::types::diesel_macros::validated_text_domain!(
    DesignCode as "design_code" over DesignCode,
    check: check_design_code
);

#[derive(
    Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WebpImage)]
pub struct WebpImage(Vec<u8>);

impl std::fmt::Debug for WebpImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "WebpImage({} bytes)", self.0.len())
    }
}

impl WebpImage {
    #[must_use]
    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAWebpImage;

impl std::fmt::Display for NotAWebpImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("must be a WebP image of at most 384 KiB")
    }
}

impl std::error::Error for NotAWebpImage {}

impl TryFrom<Vec<u8>> for WebpImage {
    type Error = NotAWebpImage;

    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        let is_webp = bytes.len() > WEBP_HEADER_BYTES
            && bytes.starts_with(b"RIFF")
            && bytes[8..].starts_with(b"WEBP");
        if !is_webp || bytes.len() > WEBP_IMAGE_BYTES_MAX {
            return Err(NotAWebpImage);
        }
        Ok(Self(bytes))
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::WebpImage, diesel::pg::Pg> for WebpImage {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Binary, diesel::pg::Pg>::to_sql(
            self.0.as_slice(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::WebpImage, diesel::pg::Pg>
    for WebpImage
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let bytes: Vec<u8> = diesel::deserialize::FromSql::<
            diesel::sql_types::Binary,
            diesel::pg::Pg,
        >::from_sql(bytes)?;
        Self::try_from(bytes).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    left: crate::types::NonNegativeSmallint,
    top: crate::types::NonNegativeSmallint,
    width: crate::types::PositiveSmallint,
    height: crate::types::PositiveSmallint,
}

impl Region {
    #[must_use]
    pub fn new(left: i16, top: i16, width: i16, height: i16) -> Option<Self> {
        let fits =
            |start: i16, length: i16| start.checked_add(length).is_some_and(|end| end <= PERMILLE);
        if !fits(left, width) || !fits(top, height) {
            return None;
        }
        Some(Self {
            left: left.try_into().ok()?,
            top: top.try_into().ok()?,
            width: width.try_into().ok()?,
            height: height.try_into().ok()?,
        })
    }

    #[must_use]
    pub const fn left(self) -> crate::types::NonNegativeSmallint {
        self.left
    }

    #[must_use]
    pub const fn top(self) -> crate::types::NonNegativeSmallint {
        self.top
    }

    #[must_use]
    pub const fn width(self) -> crate::types::PositiveSmallint {
        self.width
    }

    #[must_use]
    pub const fn height(self) -> crate::types::PositiveSmallint {
        self.height
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_image_is_a_small_webp() {
        let webp = |bytes: usize| {
            let mut image = b"RIFF\0\0\0\0WEBP".to_vec();
            image.resize(bytes, 0);
            image
        };
        assert!(super::WebpImage::try_from(webp(13)).is_ok());
        assert!(super::WebpImage::try_from(webp(super::WEBP_IMAGE_BYTES_MAX)).is_ok());
        for bad in [Vec::new(), webp(12), webp(super::WEBP_IMAGE_BYTES_MAX + 1), vec![b'a'; 40]] {
            assert!(super::WebpImage::try_from(bad).is_err());
        }
    }

    #[test]
    fn a_region_is_inside_its_screen() {
        assert!(super::Region::new(0, 0, 1_000, 1_000).is_some());
        for (left, top, width, height) in [
            (-1, 0, 10, 10),
            (0, 0, 0, 10),
            (1, 0, 1_000, 10),
            (0, 991, 10, 10),
            (i16::MAX, 0, i16::MAX, 1),
        ] {
            assert!(super::Region::new(left, top, width, height).is_none(), "{left} {top}");
        }
    }
}
