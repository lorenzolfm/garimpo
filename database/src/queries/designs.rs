use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::design_screens::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::design_comments::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::design_versions::table, crate::schema::suggestions::table);

pub const VERSIONS_PER_OPTION_MAX: u16 = 8;
pub const VERSIONS_MAX: u16 = VERSIONS_PER_OPTION_MAX * crate::queries::suggestions::OPTIONS_MAX;
pub const COMMENTS_MAX: u16 = 100;

const VIEWPORTS: u16 = 2;
const SCREENS_MAX: u16 = (VERSIONS_MAX + 1) * VIEWPORTS;

const _: () = assert!(crate::types::design::DesignViewport::ALL.len() == 2);

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::design_pages, check_for_backend(diesel::pg::Pg))]
pub struct DesignPage {
    pub url: crate::types::loops::ContextUrl,
    pub system_json: serde_json::Value,
    pub captured_at: time::OffsetDateTime,
}

#[expect(clippy::struct_excessive_bools, reason = "each is one column of design_versions")]
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::design_versions, check_for_backend(diesel::pg::Pg))]
pub struct Improves {
    pub improves_clarity: bool,
    pub improves_conversion: bool,
    pub improves_accessibility: bool,
    pub improves_consistency: bool,
}

impl Improves {
    #[must_use]
    pub const fn something(self) -> bool {
        self.improves_clarity
            || self.improves_conversion
            || self.improves_accessibility
            || self.improves_consistency
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::design_versions, check_for_backend(diesel::pg::Pg))]
pub struct DesignVersion {
    pub id: crate::types::DesignVersionId,
    pub public_id: crate::types::Uuidv7,
    pub suggestion_id: crate::types::SuggestionId,
    pub position: crate::types::NonNegativeSmallint,
    pub number: crate::types::PositiveSmallint,
    pub revises_id: Option<crate::types::DesignVersionId>,
    pub rationale: crate::types::analyses::AnalystProse,
    #[diesel(embed)]
    pub improves: Improves,
    pub html: crate::types::design::DesignCode,
    pub css: crate::types::design::DesignCode,
    pub findings_json: serde_json::Value,
    pub accessible: bool,
    pub created_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::design_screens, check_for_backend(diesel::pg::Pg))]
pub struct DesignScreen {
    pub public_id: crate::types::Uuidv7,
    pub version_id: Option<crate::types::DesignVersionId>,
    pub viewport: crate::types::design::DesignViewport,
    pub width: crate::types::PositiveSmallint,
    pub height: crate::types::PositiveSmallint,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::design_comments, check_for_backend(diesel::pg::Pg))]
struct CommentRow {
    public_id: crate::types::Uuidv7,
    version_id: Option<crate::types::DesignVersionId>,
    viewport: crate::types::design::DesignViewport,
    left_permille: Option<crate::types::NonNegativeSmallint>,
    top_permille: Option<crate::types::NonNegativeSmallint>,
    width_permille: Option<crate::types::PositiveSmallint>,
    height_permille: Option<crate::types::PositiveSmallint>,
    body: crate::types::analyses::AnalystProse,
    created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignComment {
    pub public_id: crate::types::Uuidv7,
    pub version_id: Option<crate::types::DesignVersionId>,
    pub viewport: crate::types::design::DesignViewport,
    pub region: Option<crate::types::design::Region>,
    pub body: crate::types::analyses::AnalystProse,
    pub created_at: time::OffsetDateTime,
}

impl From<CommentRow> for DesignComment {
    fn from(row: CommentRow) -> Self {
        let sides = (row.left_permille, row.top_permille, row.width_permille, row.height_permille);
        let region = match sides {
            (Some(left), Some(top), Some(width), Some(height)) => {
                let region = crate::types::design::Region::new(*left, *top, *width, *height);
                Some(region.unwrap_or_else(|| unreachable!("design_comments_region_inside")))
            },
            _ => None,
        };
        Self {
            public_id: row.public_id,
            version_id: row.version_id,
            viewport: row.viewport,
            region,
            body: row.body,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Design {
    pub page: DesignPage,
    pub versions: Vec<DesignVersion>,
    pub screens: Vec<DesignScreen>,
    pub comments: Vec<DesignComment>,
    pub revision: Option<crate::queries::analyses::Analysis>,
}

impl Design {
    #[must_use]
    pub fn version(&self, public_id: crate::types::Uuidv7) -> Option<&DesignVersion> {
        self.versions.iter().find(|version| version.public_id == public_id)
    }

    pub fn screens_of(
        &self,
        version_id: Option<crate::types::DesignVersionId>,
    ) -> impl Iterator<Item = &DesignScreen> {
        self.screens.iter().filter(move |screen| screen.version_id == version_id)
    }

    pub fn comments_on(
        &self,
        version_id: Option<crate::types::DesignVersionId>,
    ) -> impl Iterator<Item = &DesignComment> {
        self.comments.iter().filter(move |comment| comment.version_id == version_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScreen {
    pub viewport: crate::types::design::DesignViewport,
    pub width: crate::types::PositiveSmallint,
    pub height: crate::types::PositiveSmallint,
    pub image: crate::types::design::WebpImage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVersion {
    pub rationale: crate::types::analyses::AnalystProse,
    pub improves: Improves,
    pub html: crate::types::design::DesignCode,
    pub css: crate::types::design::DesignCode,
    pub findings_json: serde_json::Value,
    pub screens: Vec<NewScreen>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDesign {
    pub url: crate::types::loops::ContextUrl,
    pub system_json: serde_json::Value,
    pub screens: Vec<NewScreen>,
    pub versions: Vec<NewVersion>,
}

async fn insert_screens(
    connection: &mut crate::WriteConnection<'_>,
    suggestion_id: crate::types::SuggestionId,
    version_id: Option<crate::types::DesignVersionId>,
    screens: &[NewScreen],
) -> Result<(), crate::Error> {
    assert_eq!(screens.len(), usize::from(VIEWPORTS));
    let now = connection.now();
    let rows: Vec<_> = screens
        .iter()
        .map(|screen| {
            (
                crate::schema::design_screens::public_id.eq(crate::types::Uuidv7::new(now)),
                crate::schema::design_screens::suggestion_id.eq(suggestion_id),
                crate::schema::design_screens::version_id.eq(version_id),
                crate::schema::design_screens::viewport.eq(screen.viewport),
                crate::schema::design_screens::width.eq(screen.width),
                crate::schema::design_screens::height.eq(screen.height),
                crate::schema::design_screens::image.eq(&screen.image),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::design_screens::table)
        .values(rows)
        .execute_exact(connection, screens.len())
        .await
}

struct Place {
    suggestion_id: crate::types::SuggestionId,
    position: crate::types::NonNegativeSmallint,
    number: crate::types::PositiveSmallint,
    revises_id: Option<crate::types::DesignVersionId>,
}

async fn insert_one(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    place: &Place,
    new: &NewVersion,
) -> Result<(), crate::Error> {
    assert!(new.improves.something());
    let now = connection.now();
    let id: crate::types::DesignVersionId =
        diesel::insert_into(crate::schema::design_versions::table)
            .values((
                crate::schema::design_versions::public_id.eq(crate::types::Uuidv7::new(now)),
                crate::schema::design_versions::suggestion_id.eq(place.suggestion_id),
                crate::schema::design_versions::position.eq(place.position),
                crate::schema::design_versions::number.eq(place.number),
                crate::schema::design_versions::analysis_id.eq(analysis.id),
                crate::schema::design_versions::revises_id.eq(place.revises_id),
                crate::schema::design_versions::rationale.eq(&new.rationale),
                crate::schema::design_versions::improves_clarity.eq(new.improves.improves_clarity),
                crate::schema::design_versions::improves_conversion
                    .eq(new.improves.improves_conversion),
                crate::schema::design_versions::improves_accessibility
                    .eq(new.improves.improves_accessibility),
                crate::schema::design_versions::improves_consistency
                    .eq(new.improves.improves_consistency),
                crate::schema::design_versions::html.eq(&new.html),
                crate::schema::design_versions::css.eq(&new.css),
                crate::schema::design_versions::findings_json.eq(&new.findings_json),
                crate::schema::design_versions::created_at.eq(now),
            ))
            .returning(crate::schema::design_versions::id)
            .get_one(connection)
            .await?;
    insert_screens(connection, place.suggestion_id, Some(id), &new.screens).await
}

fn number(value: usize) -> crate::types::PositiveSmallint {
    i16::try_from(value)
        .ok()
        .and_then(|value| value.try_into().ok())
        .unwrap_or_else(|| unreachable!("an option has a few versions, counted from 1"))
}

pub(crate) async fn insert(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    suggestion_id: crate::types::SuggestionId,
    new: &NewDesign,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::design_pages::table)
        .values((
            crate::schema::design_pages::suggestion_id.eq(suggestion_id),
            crate::schema::design_pages::url.eq(&new.url),
            crate::schema::design_pages::system_json.eq(&new.system_json),
            crate::schema::design_pages::captured_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
    insert_screens(connection, suggestion_id, None, &new.screens).await?;
    for (index, version) in new.versions.iter().enumerate() {
        let place = Place {
            suggestion_id,
            position: crate::queries::suggestions::position(index),
            number: number(1),
            revises_id: None,
        };
        insert_one(connection, analysis, &place, version).await?;
    }
    Ok(())
}

pub async fn version_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::DesignVersionId,
) -> Result<DesignVersion, crate::Error> {
    crate::schema::design_versions::table
        .filter(crate::schema::design_versions::id.eq(id))
        .select(DesignVersion::as_select())
        .load_one(connection)
        .await
}

pub async fn count_versions(
    connection: &mut crate::ReadConnection<'_>,
    version: &DesignVersion,
) -> Result<usize, crate::Error> {
    let count: i64 = crate::schema::design_versions::table
        .filter(crate::schema::design_versions::suggestion_id.eq(version.suggestion_id))
        .filter(crate::schema::design_versions::position.eq(version.position))
        .count()
        .load_one(connection)
        .await?;
    Ok(usize::try_from(count).unwrap_or_else(|_| unreachable!("a count of {count} versions")))
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertRevisionOutcome {
    Inserted,
    TooMany,
}

pub async fn insert_revision(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    new: &NewVersion,
) -> Result<InsertRevisionOutcome, crate::Error> {
    let id = analysis
        .revises_version_id
        .unwrap_or_else(|| unreachable!("analyses_revision_by_kind gives a revision its version"));
    let revised = version_by_id(connection, id).await?;
    let count = count_versions(connection, &revised).await?;
    if count >= usize::from(VERSIONS_PER_OPTION_MAX) {
        return Ok(InsertRevisionOutcome::TooMany);
    }
    let place = Place {
        suggestion_id: revised.suggestion_id,
        position: revised.position,
        number: number(count + 1),
        revises_id: Some(revised.id),
    };
    insert_one(connection, analysis, &place, new)
        .await
        .map_err(|error| crate::queries::retried_on(error, &["design_versions_number_unique"]))?;
    Ok(InsertRevisionOutcome::Inserted)
}

pub async fn get(
    connection: &mut crate::ReadConnection<'_>,
    suggestion_id: crate::types::SuggestionId,
) -> Result<Option<Design>, crate::Error> {
    let page: Option<DesignPage> = crate::schema::design_pages::table
        .filter(crate::schema::design_pages::suggestion_id.eq(suggestion_id))
        .select(DesignPage::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(page) = page else {
        return Ok(None);
    };
    let versions: Vec<DesignVersion> = crate::schema::design_versions::table
        .filter(crate::schema::design_versions::suggestion_id.eq(suggestion_id))
        .order((
            crate::schema::design_versions::position.asc(),
            crate::schema::design_versions::number.asc(),
        ))
        .select(DesignVersion::as_select())
        .load_up_to(connection, const { nonzero(VERSIONS_MAX) })
        .await?;
    let screens = crate::schema::design_screens::table
        .filter(crate::schema::design_screens::suggestion_id.eq(suggestion_id))
        .order(crate::schema::design_screens::id.asc())
        .select(DesignScreen::as_select())
        .load_up_to(connection, const { nonzero(SCREENS_MAX) })
        .await?;
    let comments: Vec<CommentRow> = crate::schema::design_comments::table
        .filter(crate::schema::design_comments::suggestion_id.eq(suggestion_id))
        .order(crate::schema::design_comments::id.asc())
        .select(CommentRow::as_select())
        .load_up_to(connection, const { nonzero(COMMENTS_MAX) })
        .await?;
    let ids: Vec<crate::types::DesignVersionId> =
        versions.iter().map(|version| version.id).collect();
    let revision = crate::queries::analyses::latest_revision_of(connection, &ids).await?;
    Ok(Some(Design {
        page,
        versions,
        screens,
        comments: comments.into_iter().map(DesignComment::from).collect(),
        revision,
    }))
}

pub async fn image(
    connection: &mut crate::ReadConnection<'_>,
    suggestion: crate::types::Uuidv7,
    screen: crate::types::Uuidv7,
) -> Result<Option<crate::types::design::WebpImage>, crate::Error> {
    let owner = crate::schema::suggestions::table
        .filter(crate::schema::suggestions::public_id.eq(suggestion))
        .select(crate::schema::suggestions::id);
    let drawn: Option<crate::types::design::WebpImage> = crate::schema::design_screens::table
        .filter(crate::schema::design_screens::suggestion_id.eq_any(owner))
        .filter(crate::schema::design_screens::public_id.eq(screen))
        .select(crate::schema::design_screens::image)
        .load_at_most_one(connection)
        .await?;
    match drawn {
        Some(image) => Ok(Some(image)),
        None => crate::queries::tours::image(connection, suggestion, screen).await,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewComment {
    pub version: Option<crate::types::Uuidv7>,
    pub viewport: crate::types::design::DesignViewport,
    pub region: Option<crate::types::design::Region>,
    pub body: crate::types::analyses::AnalystProse,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentOutcome {
    Saved,
    NotFound,
    NotNew(crate::types::loops::SuggestionState),
    TooMany,
}

pub async fn comment(
    connection: &mut crate::WriteConnection<'_>,
    suggestion: crate::types::Uuidv7,
    new: &NewComment,
) -> Result<CommentOutcome, crate::Error> {
    let locked = crate::queries::suggestions::locked(connection, suggestion).await?;
    let Some(found) = locked else {
        return Ok(CommentOutcome::NotFound);
    };
    let Some(design) = get(connection, found.id).await? else {
        return Ok(CommentOutcome::NotFound);
    };
    if found.state != crate::types::loops::SuggestionState::New {
        return Ok(CommentOutcome::NotNew(found.state));
    }
    let version_id = match new.version {
        None => None,
        Some(public_id) => match design.version(public_id) {
            Some(version) => Some(version.id),
            None => return Ok(CommentOutcome::NotFound),
        },
    };
    if design.comments.len() >= usize::from(COMMENTS_MAX) {
        return Ok(CommentOutcome::TooMany);
    }
    let now = connection.now();
    let region = new.region;
    diesel::insert_into(crate::schema::design_comments::table)
        .values((
            crate::schema::design_comments::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::design_comments::suggestion_id.eq(found.id),
            crate::schema::design_comments::version_id.eq(version_id),
            crate::schema::design_comments::viewport.eq(new.viewport),
            crate::schema::design_comments::left_permille
                .eq(region.map(crate::types::design::Region::left)),
            crate::schema::design_comments::top_permille
                .eq(region.map(crate::types::design::Region::top)),
            crate::schema::design_comments::width_permille
                .eq(region.map(crate::types::design::Region::width)),
            crate::schema::design_comments::height_permille
                .eq(region.map(crate::types::design::Region::height)),
            crate::schema::design_comments::body.eq(&new.body),
            crate::schema::design_comments::created_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
    Ok(CommentOutcome::Saved)
}

pub async fn remove_comment(
    connection: &mut crate::WriteConnection<'_>,
    suggestion: crate::types::Uuidv7,
    comment: crate::types::Uuidv7,
) -> Result<CommentOutcome, crate::Error> {
    let locked = crate::queries::suggestions::locked(connection, suggestion).await?;
    let Some(found) = locked else {
        return Ok(CommentOutcome::NotFound);
    };
    if found.state != crate::types::loops::SuggestionState::New {
        return Ok(CommentOutcome::NotNew(found.state));
    }
    let removed = diesel::delete(
        crate::schema::design_comments::table
            .filter(crate::schema::design_comments::suggestion_id.eq(found.id))
            .filter(crate::schema::design_comments::public_id.eq(comment)),
    )
    .execute_at_most_one(connection)
    .await?;
    Ok(if removed { CommentOutcome::Saved } else { CommentOutcome::NotFound })
}
