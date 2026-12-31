pub(super) const SERVICE: &str = "resource.service.name";
pub(super) fn reports(query: &str) -> Option<String> {
    let (_, rest) = query.split_once(SERVICE)?;
    let rest = rest.trim_start();
    let (operator, rest) = match rest.strip_prefix("=~") {
        Some(rest) => ("=~", rest),
        None => ("=", rest.strip_prefix('=')?),
    };
    let (service, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
    let is_plain = !service.is_empty() && !service.contains('\\');
    is_plain.then(|| format!(r#"{{ {SERVICE} {operator} "{service}" }}"#))
}
