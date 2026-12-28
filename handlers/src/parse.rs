pub(crate) trait FromWire<W>: Sized {
    fn from_wire(wire: W) -> Result<Self, String>;
}

#[derive(Debug)]
pub(crate) struct FieldError {
    field: &'static str,
    error: String,
}

impl std::fmt::Display for FieldError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {}", self.field, self.error)
    }
}

pub(crate) fn parse_field<W, T: FromWire<W>>(
    field: &'static str,
    wire: W,
) -> Result<T, FieldError> {
    T::from_wire(wire).map_err(|error| FieldError { field, error })
}

macro_rules! parse {
    ($field:ident) => {
        $crate::parse::parse_field(stringify!($field), $field)
    };
}
pub(crate) use parse;

impl FromWire<String> for database::types::Uuidv7 {
    fn from_wire(wire: String) -> Result<Self, String> {
        wire.parse().map_err(|error: database::types::Uuidv7TextError| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    fn refusal<T: std::fmt::Debug>(parsed: Result<T, crate::parse::FieldError>) -> String {
        parsed.unwrap_err().to_string()
    }

    #[test]
    fn a_field_is_its_type_or_an_error_naming_it() {
        let public_id = "0195b8f0-7c4e-7a10-8c3d-123456789abc".to_owned();
        let parsed: database::types::Uuidv7 = parse!(public_id).unwrap();
        assert_eq!(parsed.to_string(), "0195b8f0-7c4e-7a10-8c3d-123456789abc");

        let public_id = "not-a-uuid".to_owned();
        assert_eq!(
            refusal::<database::types::Uuidv7>(parse!(public_id)),
            "public_id is not a uuid"
        );

        let public_id = "0195b8f0-7c4e-4a10-8c3d-123456789abc".to_owned();
        assert_eq!(
            refusal::<database::types::Uuidv7>(parse!(public_id)),
            "public_id is not a version 7 uuid"
        );
    }
}
