#[derive(Debug)]
pub enum ReadBoundedError {
    Io(std::io::Error),
    TooLarge { max: usize },
    InvalidUtf8(std::string::FromUtf8Error),
}

impl std::fmt::Display for ReadBoundedError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => std::fmt::Display::fmt(error, formatter),
            Self::TooLarge { max } => write!(formatter, "over {max} bytes"),
            Self::InvalidUtf8(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for ReadBoundedError {}

pub fn read_bounded(path: &std::path::Path, max: usize) -> Result<String, ReadBoundedError> {
    let file = std::fs::File::open(path).map_err(ReadBoundedError::Io)?;
    let mut bytes = Vec::new();
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    std::io::Read::read_to_end(&mut std::io::Read::take(file, limit), &mut bytes)
        .map_err(ReadBoundedError::Io)?;
    if bytes.len() > max {
        return Err(ReadBoundedError::TooLarge { max });
    }
    String::from_utf8(bytes).map_err(ReadBoundedError::InvalidUtf8)
}
