#[derive(Debug, arbitrary::Arbitrary)]
enum SecretBytes<'bytes> {
    Valid([u8; totp::SECRET_BYTES]),
    Raw(&'bytes [u8]),
}

#[derive(Debug, Clone, Copy, arbitrary::Arbitrary)]
enum StepOffset {
    PreviousTwo,
    Previous,
    Current,
    Next,
    NextTwo,
}

impl StepOffset {
    fn apply(self, step: u64) -> u64 {
        match self {
            Self::PreviousTwo => step.saturating_sub(2),
            Self::Previous => step.saturating_sub(1),
            Self::Current => step,
            Self::Next => step.saturating_add(1),
            Self::NextTwo => step.saturating_add(2),
        }
    }

    fn accepted(self) -> bool {
        match self {
            Self::Previous | Self::Current | Self::Next => true,
            Self::PreviousTwo | Self::NextTwo => false,
        }
    }
}

#[derive(Debug, arbitrary::Arbitrary)]
enum CodeInput<'bytes> {
    AtOffset(StepOffset),
    Raw(&'bytes str),
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'bytes> {
    Code(&'bytes str),
    RecoveryCode(&'bytes str),
    Secret {
        bytes: SecretBytes<'bytes>,
        issuer: &'bytes str,
        account: &'bytes str,
        code: CodeInput<'bytes>,
        step: u64,
    },
}

pub fn run(data: &[u8]) {
    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };
    match input {
        Input::Code(text) => {
            let valid =
                text.len() == totp::DIGITS && text.bytes().all(|byte| byte.is_ascii_digit());
            assert_eq!(totp::Code::from_text(text).is_ok(), valid, "{text}");
        },
        Input::RecoveryCode(text) => {
            if let Ok(code) = totp::RecoveryCode::from_text(text) {
                let written = code.to_text();
                assert_eq!(written.len(), totp::RECOVERY_CODE_TEXT_BYTES);
                let read = totp::RecoveryCode::from_text(&written)
                    .unwrap_or_else(|error| unreachable!("{}: {error}", *written));
                assert_eq!(read.expose(), code.expose());
                let unsplit = |text: &str| text.replace('-', "").to_ascii_uppercase();
                assert_eq!(unsplit(&written), unsplit(text));
            }
        },
        Input::Secret { bytes, issuer, account, code, step } => {
            let bytes = match bytes {
                SecretBytes::Valid(ref fixed) => fixed.as_slice(),
                SecretBytes::Raw(raw) => raw,
            };
            let Ok(secret) = totp::Secret::from_bytes(bytes) else {
                assert_ne!(bytes.len(), totp::SECRET_BYTES);
                return;
            };
            assert_eq!(secret.expose(), bytes);
            let made_issuer = totp::Issuer::new(issuer);
            let valid_issuer = !issuer.is_empty()
                && issuer.len() <= totp::ISSUER_BYTES_MAX
                && !issuer.contains(':');
            assert_eq!(made_issuer.is_ok(), valid_issuer, "{issuer}");
            let made_account = totp::Account::new(account);
            let valid_account = !account.is_empty() && account.len() <= totp::ACCOUNT_BYTES_MAX;
            assert_eq!(made_account.is_ok(), valid_account, "{account}");
            if let (Ok(issuer), Ok(account)) = (made_issuer, made_account) {
                let uri = secret.uri(issuer, account);
                assert!(uri.starts_with("otpauth://totp/"), "{}", *uri);
                assert!(uri.is_ascii(), "{}", *uri);
            }
            let (code, accepted) = match code {
                CodeInput::AtOffset(offset) => {
                    let at = totp::Step::new(offset.apply(step));
                    let text = totp::testing::code_text(&secret, at);
                    let code = totp::Code::from_text(&text)
                        .unwrap_or_else(|error| unreachable!("{text}: {error}"));
                    (code, offset.accepted())
                },
                CodeInput::Raw(raw) => {
                    let Ok(code) = totp::Code::from_text(raw) else {
                        return;
                    };
                    (code, false)
                },
            };
            if (1..u64::MAX).contains(&step) {
                let matched = secret.matched(&code, totp::Step::new(step));
                if accepted {
                    assert!(matched.is_some(), "a code of a step beside {step} is accepted");
                }
                if let Some(matched) = matched {
                    assert!(matched.get().abs_diff(step) <= 1, "{matched:?} for {step}");
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_code_at_each_offset_is_matched_only_one_step_either_side() {
        let secret = totp::Secret::from_bytes(&[0x42; totp::SECRET_BYTES]).unwrap();
        for (selector, step_of_code) in
            [(0x00, 998), (0x40, 999), (0x80, 1000), (0xc0, 1001), (0xff, 1002)]
        {
            let mut data = vec![0, 0, 0, 0xff, 0, 0, 0, 0];
            data.extend_from_slice(&[0x42; totp::SECRET_BYTES]);
            data.extend_from_slice(b"ga");
            data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, selector]);
            data.extend_from_slice(&1000_u64.to_le_bytes());
            data.extend_from_slice(&[1, 1]);
            let input: crate::totp_codes::Input<'_> =
                arbitrary::Arbitrary::arbitrary_take_rest(arbitrary::Unstructured::new(&data))
                    .unwrap();
            let crate::totp_codes::Input::Secret {
                bytes: crate::totp_codes::SecretBytes::Valid(bytes),
                issuer: "g",
                account: "a",
                code: crate::totp_codes::CodeInput::AtOffset(offset),
                step: 1000,
            } = input
            else {
                panic!("{input:?}");
            };
            assert_eq!(bytes, [0x42; totp::SECRET_BYTES]);
            assert_eq!(offset.apply(1000), step_of_code);

            let code = totp::testing::code(&secret, totp::Step::new(step_of_code));
            let matched = secret.matched(&code, totp::Step::new(1000));
            assert_eq!(matched.is_some(), offset.accepted(), "{offset:?}");
            crate::totp_codes::run(&data);
        }
    }
}
