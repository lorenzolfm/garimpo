pub const ITEMS_MAX: usize = 320;
pub const COMPARED_MAX: usize = 12;
pub const JSON_BYTES_MAX: usize = 131_072;

const MEASURES_MAX: usize = 32;
const ID_BYTES_MAX: usize = 16;
const COMPARED_BYTES_MAX: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Accessibility,
    Seo,
    Security,
    Broken,
    Element,
}

impl Area {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Accessibility => "accessibility",
            Self::Seo => "search and sharing",
            Self::Security => "security",
            Self::Broken => "broken",
            Self::Element => "element",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub area: Area,
    pub rule: String,
    pub element: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Measured {
    viewport: crate::designs::Viewport,
    name: String,
    value: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    items: Vec<Item>,
    measures: Vec<Measured>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Visited {
    page: usize,
    facts: Facts,
    screens: Vec<std::sync::Arc<database::queries::tours::NewScreen>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid(&'static str);

impl std::fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Invalid {}

impl Item {
    #[must_use]
    pub fn json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|error| unreachable!("text is JSON: {error}"))
    }

    #[must_use]
    pub fn stored(value: &serde_json::Value) -> Self {
        serde_json::from_value(value.clone())
            .unwrap_or_else(|error| unreachable!("garimpo stored this item of a page: {error}"))
    }
}

impl Visited {
    pub fn parse(
        page: usize,
        facts_json: &str,
        screens: Vec<database::queries::designs::NewScreen>,
    ) -> Result<Self, Invalid> {
        if page >= database::types::loops::TOUR_PAGES_MAX {
            return Err(Invalid("a tour has at most 8 pages"));
        }
        if facts_json.len() > JSON_BYTES_MAX {
            return Err(Invalid("the facts of a page are over 128 KiB"));
        }
        let mut facts: Facts = serde_json::from_str(facts_json)
            .map_err(|_| Invalid("the facts of a page don't have the expected fields"))?;
        if facts.items.len() > ITEMS_MAX || facts.measures.len() > MEASURES_MAX {
            return Err(Invalid("a page has too many facts"));
        }
        if facts.items.iter().any(|item| item.id.is_empty() || item.id.len() > ID_BYTES_MAX) {
            return Err(Invalid("a fact of a page has no short id"));
        }
        for item in &mut facts.items {
            for text in [&mut item.id, &mut item.rule, &mut item.element, &mut item.detail] {
                *text = crate::designs::tidy(text);
            }
        }
        let screens = screens
            .into_iter()
            .map(|screen| std::sync::Arc::new(database::queries::tours::NewScreen { page, screen }))
            .collect();
        Ok(Self { page, facts, screens })
    }

    #[must_use]
    pub const fn page(&self) -> usize {
        self.page
    }

    #[must_use]
    pub fn screen(
        &self,
        viewport: database::types::design::DesignViewport,
    ) -> Option<std::sync::Arc<database::queries::tours::NewScreen>> {
        self.screens.iter().find(|found| found.screen.viewport == viewport).cloned()
    }

    #[must_use]
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.facts.items.iter().find(|item| item.id == id)
    }

    #[must_use]
    pub fn measure(
        &self,
        viewport: database::types::design::DesignViewport,
        measure: database::types::loops::PageMeasure,
    ) -> Option<f64> {
        let found = self.facts.measures.iter().find(|value| {
            database::types::design::DesignViewport::from(value.viewport) == viewport
                && value.name == measure.label()
        });
        found.map(|value| value.value).filter(|value| value.is_finite())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compared {
    pub aspect: String,
    pub ours: String,
    pub theirs: String,
}

#[must_use]
pub fn comparison(rows: &[Compared]) -> Option<serde_json::Value> {
    if rows.len() > COMPARED_MAX {
        return None;
    }
    let cell = |text: &str| {
        let mut text = sentinel::redact::redact(text.trim())
            .text
            .replace(|found: char| found.is_control(), " ");
        text.truncate(text.floor_char_boundary(COMPARED_BYTES_MAX));
        (!text.is_empty()).then_some(text)
    };
    let rows: Option<Vec<Compared>> = rows
        .iter()
        .map(|row| {
            Some(Compared {
                aspect: cell(&row.aspect)?,
                ours: cell(&row.ours)?,
                theirs: cell(&row.theirs)?,
            })
        })
        .collect();
    Some(
        serde_json::to_value(rows?)
            .unwrap_or_else(|error| unreachable!("a table of text is JSON: {error}")),
    )
}

#[must_use]
pub fn stored_comparison(value: &serde_json::Value) -> Vec<Compared> {
    serde_json::from_value(value.clone())
        .unwrap_or_else(|error| unreachable!("garimpo stored this comparison: {error}"))
}

#[cfg(test)]
mod tests {
    fn facts(items: usize) -> String {
        let items: Vec<serde_json::Value> = (0..items)
            .map(|index| {
                serde_json::json!({
                    "id": format!("f{index}"), "area": "seo", "rule": "title", "element": "<title>",
                    "detail": "is\nlong",
                })
            })
            .collect();
        let measures = [serde_json::json!({ "viewport": "mobile", "name": "lcp_ms", "value": 9 })];
        serde_json::json!({ "items": items, "measures": measures }).to_string()
    }

    #[test]
    fn the_facts_of_a_page_are_found_by_id_and_size() {
        let visited = super::Visited::parse(1, &facts(2), Vec::new()).unwrap();
        assert_eq!(visited.item("f1").unwrap().detail, "is long");
        assert!(visited.item("f2").is_none());
        let measure = |viewport, measure| visited.measure(viewport, measure);
        let mobile = database::types::design::DesignViewport::Mobile;
        let desktop = database::types::design::DesignViewport::Desktop;
        let lcp = database::types::loops::PageMeasure::LcpMs;
        assert_eq!(measure(mobile, lcp), Some(9.0));
        assert_eq!(measure(desktop, lcp), None);
        assert_eq!(measure(mobile, database::types::loops::PageMeasure::Cls), None);
        for (page, json) in [(8, facts(1)), (0, facts(321)), (0, "{}".to_owned())] {
            assert!(super::Visited::parse(page, &json, Vec::new()).is_err());
        }
    }

    #[test]
    fn a_gap_table_is_small_and_whole() {
        let row = |ours: &str| super::Compared {
            aspect: "Search".to_owned(),
            ours: ours.to_owned(),
            theirs: "Rival: yes".to_owned(),
        };
        let stored = super::comparison(&[row("no\n")]).unwrap();
        assert_eq!(super::stored_comparison(&stored), [row("no")]);
        assert!(super::comparison(&[row(" ")]).is_none());
        assert!(super::comparison(&vec![row("no"); 13]).is_none());
        assert_eq!(super::comparison(&[]), Some(serde_json::json!([])));
    }
}
