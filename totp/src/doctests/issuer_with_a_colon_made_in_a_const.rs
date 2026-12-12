const ISSUER: totp::Issuer<'static> = totp::Issuer::new_or_panic("ci-server:admin");

let _ = ISSUER;
