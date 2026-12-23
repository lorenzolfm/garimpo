use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::suggestion_pages::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::tour_screens::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::tour_screens::table, crate::schema::suggestion_pages::table);

const CITED_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(crate::queries::suggestions::EVIDENCE_PER_SUGGESTION_MAX).unwrap();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScreen {
    pub page: usize,
    pub screen: crate::queries::designs::NewScreen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub measure: crate::types::loops::PageMeasure,
    pub cited: f64,
    pub observed: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CitedPage {
    pub at: crate::types::loops::TourPage,
    pub screen: std::sync::Arc<NewScreen>,
    pub note: crate::types::analyses::AnalystProse,
    pub finding_json: Option<serde_json::Value>,
    pub measured: Option<Measured>,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct PageEvidence {
    #[diesel(select_expression = crate::schema::suggestion_pages::url)]
    pub url: crate::types::loops::ContextUrl,
    #[diesel(select_expression = crate::schema::suggestion_pages::label)]
    pub label: crate::types::loops::LoopName,
    #[diesel(select_expression = crate::schema::suggestion_pages::is_competitor)]
    pub is_competitor: bool,
    #[diesel(select_expression = crate::schema::suggestion_pages::note)]
    pub note: crate::types::analyses::AnalystProse,
    #[diesel(select_expression = crate::schema::suggestion_pages::finding_json)]
    pub finding_json: Option<serde_json::Value>,
    #[diesel(select_expression = crate::schema::suggestion_pages::measure)]
    pub measure: Option<crate::types::loops::PageMeasure>,
    #[diesel(select_expression = crate::schema::suggestion_pages::cited_value)]
    pub cited_value: Option<f64>,
    #[diesel(select_expression = crate::schema::suggestion_pages::observed_value)]
    pub observed_value: Option<f64>,
    #[diesel(select_expression = crate::schema::tour_screens::public_id)]
    pub screen_public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::tour_screens::viewport)]
    pub viewport: crate::types::design::DesignViewport,
    #[diesel(select_expression = crate::schema::tour_screens::width)]
    pub width: crate::types::PositiveSmallint,
    #[diesel(select_expression = crate::schema::tour_screens::height)]
    pub height: crate::types::PositiveSmallint,
    #[diesel(select_expression = crate::schema::tour_screens::captured_at)]
    pub captured_at: time::OffsetDateTime,
}

impl PageEvidence {
    #[must_use]
    pub fn measured(&self) -> Option<Measured> {
        let (measure, cited, observed) = (self.measure?, self.cited_value?, self.observed_value?);
        Some(Measured { measure, cited, observed })
    }
}

async fn screen_id(
    connection: &mut crate::WriteConnection<'_>,
    analysis_id: crate::types::AnalysisId,
    new: &NewScreen,
) -> Result<crate::types::TourScreenId, crate::Error> {
    let page = crate::queries::suggestions::position(new.page);
    let stored: Option<crate::types::TourScreenId> = crate::schema::tour_screens::table
        .filter(crate::schema::tour_screens::analysis_id.eq(analysis_id))
        .filter(crate::schema::tour_screens::page.eq(page))
        .filter(crate::schema::tour_screens::viewport.eq(new.screen.viewport))
        .select(crate::schema::tour_screens::id)
        .load_at_most_one(connection)
        .await?;
    if let Some(stored) = stored {
        return Ok(stored);
    }
    let now = connection.now();
    diesel::insert_into(crate::schema::tour_screens::table)
        .values((
            crate::schema::tour_screens::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::tour_screens::analysis_id.eq(analysis_id),
            crate::schema::tour_screens::page.eq(page),
            crate::schema::tour_screens::viewport.eq(new.screen.viewport),
            crate::schema::tour_screens::width.eq(new.screen.width),
            crate::schema::tour_screens::height.eq(new.screen.height),
            crate::schema::tour_screens::image.eq(&new.screen.image),
            crate::schema::tour_screens::captured_at.eq(now),
        ))
        .returning(crate::schema::tour_screens::id)
        .get_one(connection)
        .await
}

pub(crate) async fn insert(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    suggestion_id: crate::types::SuggestionId,
    cited: &[CitedPage],
) -> Result<(), crate::Error> {
    assert!(cited.len() <= usize::from(CITED_MAX.get()));
    for (index, cited) in cited.iter().enumerate() {
        assert!(cited.screen.page < analysis.tour.pages().len());
        let screen_id = screen_id(connection, analysis.id, &cited.screen).await?;
        diesel::insert_into(crate::schema::suggestion_pages::table)
            .values((
                crate::schema::suggestion_pages::suggestion_id.eq(suggestion_id),
                crate::schema::suggestion_pages::position
                    .eq(crate::queries::suggestions::position(index)),
                crate::schema::suggestion_pages::screen_id.eq(screen_id),
                crate::schema::suggestion_pages::url.eq(&cited.at.url),
                crate::schema::suggestion_pages::label.eq(&cited.at.label),
                crate::schema::suggestion_pages::is_competitor.eq(cited.at.is_competitor),
                crate::schema::suggestion_pages::note.eq(&cited.note),
                crate::schema::suggestion_pages::finding_json.eq(cited.finding_json.as_ref()),
                crate::schema::suggestion_pages::measure
                    .eq(cited.measured.map(|measured| measured.measure)),
                crate::schema::suggestion_pages::cited_value
                    .eq(cited.measured.map(|measured| measured.cited)),
                crate::schema::suggestion_pages::observed_value
                    .eq(cited.measured.map(|measured| measured.observed)),
            ))
            .execute_one(connection)
            .await?;
    }
    Ok(())
}

pub(crate) async fn cited_by(
    connection: &mut crate::ReadConnection<'_>,
    suggestion_id: crate::types::SuggestionId,
) -> Result<Vec<PageEvidence>, crate::Error> {
    crate::schema::suggestion_pages::table
        .inner_join(crate::schema::tour_screens::table)
        .filter(crate::schema::suggestion_pages::suggestion_id.eq(suggestion_id))
        .order(crate::schema::suggestion_pages::position.asc())
        .select(PageEvidence::as_select())
        .load_up_to(connection, CITED_MAX)
        .await
}

pub(crate) async fn image(
    connection: &mut crate::ReadConnection<'_>,
    suggestion: crate::types::Uuidv7,
    screen: crate::types::Uuidv7,
) -> Result<Option<crate::types::design::WebpImage>, crate::Error> {
    let owner = crate::schema::suggestions::table
        .filter(crate::schema::suggestions::public_id.eq(suggestion))
        .select(crate::schema::suggestions::id);
    let cited = crate::schema::suggestion_pages::table
        .filter(crate::schema::suggestion_pages::suggestion_id.eq_any(owner))
        .select(crate::schema::suggestion_pages::screen_id);
    crate::schema::tour_screens::table
        .filter(crate::schema::tour_screens::id.eq_any(cited))
        .filter(crate::schema::tour_screens::public_id.eq(screen))
        .select(crate::schema::tour_screens::image)
        .load_at_most_one(connection)
        .await
}
