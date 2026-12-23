const HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <title>Shop &amp; games</title>
  <meta name="description" content="Play &quot;now&quot;">
  <style>h1 { color: red }</style>
  <script>const secret = "</div>"; if (a < b) { alert("hidden") }</script>
</head>
<body>
  <!-- <h1>not this</h1> -->
  <h1>Play <em>today</em></h1>
  <p>Costs 3 &lt; 4. <a href="/pricing" title="a > b">Pricing</a> and
    <a href='/pricing'>again</a></p>
  <noscript>Turn on scripts</noscript>
  <h2></h2>
  <a href=/faq>FAQ</a>
  <p>password=hunter2</p>
</body>
</html>"#;

#[test]
fn a_page_gives_its_words_and_not_its_scripts() {
    let page = integrations::page::read(HTML);
    assert_eq!(page.title.as_deref(), Some("Shop & games"));
    assert_eq!(page.description.as_deref(), Some("Play \"now\""));
    assert_eq!(page.language.as_deref(), Some("en"));
    assert_eq!(page.headings, ["h1: Play today"]);
    assert_eq!(page.links, ["/pricing", "/faq"]);
    assert_eq!(
        page.text,
        "Shop & games\nPlay today\nCosts 3 < 4. Pricing and\nagain\nFAQ\npassword=[REDACTED]"
    );
    assert_eq!((page.cut, page.redacted), (false, 1));
}

#[test]
fn a_large_page_is_cut_and_says_so() {
    let links: Vec<String> = (0..=integrations::page::LINKS_MAX)
        .map(|index| format!("<a href=/{index}>x</a>"))
        .collect();
    let page = integrations::page::read(&links.concat());
    assert_eq!((page.links.len(), page.cut), (integrations::page::LINKS_MAX, true));
    let page = integrations::page::read_plain(&"it is ".repeat(integrations::page::TEXT_CHARS_MAX));
    assert!(page.cut);
    assert_eq!(page.text.chars().count(), integrations::page::TEXT_CHARS_MAX + 1);
}

#[test]
fn an_entity_is_looked_for_only_near_its_ampersand() {
    let page = integrations::page::read("a &#x1F600; b &nothing; c &amp d; e & f");
    assert_eq!(page.text, "a \u{1F600} b &nothing; c &amp d; e & f");
    let began = std::time::Instant::now();
    let page = integrations::page::read(&"&".repeat(integrations::page::HTML_BYTES_MAX));
    assert!(page.cut);
    assert!(began.elapsed() < std::time::Duration::from_secs(20), "{:?}", began.elapsed());
}

const PARTS: &[&str] = &[
    "<", ">", "/", "<!--", "-->", "\"", "'", "=", "&", ";", "&#x", "script", "h1", "<a href", "é",
    " ",
];

proptest::proptest! {
    #[test]
    fn any_text_can_be_read(
        parts in proptest::collection::vec(proptest::sample::select(PARTS), 0..60),
        other in r"\PC{0,20}",
    ) {
        let html = format!("{}{other}{}", parts.concat(), parts.concat());
        let page = integrations::page::read(&html);
        proptest::prop_assert!(page.text.chars().count() <= html.chars().count());
    }
}
