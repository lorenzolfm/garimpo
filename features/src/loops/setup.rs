pub const FILE_BYTES_MAX: usize = 262_144;

const PROJECTS_MAX: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    place: String,
    why: String,
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.place, self.why)
    }
}

impl std::error::Error for Invalid {}

fn invalid(place: impl Into<String>, why: impl std::fmt::Display) -> Invalid {
    Invalid { place: place.into(), why: why.to_string() }
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    projects: Vec<RawProject>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    slug: String,
    #[serde(default)]
    context: Vec<RawContext>,
    #[serde(default)]
    pages: Vec<RawPage>,
    #[serde(default)]
    loops: Vec<RawLoop>,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawContextKind {
    Link,
    Note,
    Instruction,
    RepoFile,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContext {
    kind: RawContextKind,
    title: String,
    url: Option<String>,
    body: Option<String>,
    file_path: Option<String>,
    #[serde(default)]
    as_instruction: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPage {
    url: String,
    label: String,
    #[serde(default)]
    competitor: bool,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawCadence {
    Manual,
    Daily,
    Weekly,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLoop {
    template: String,
    name: Option<String>,
    objective: Option<String>,
    cadence: Option<RawCadence>,
    pages: Option<Vec<String>>,
    redesign: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub title: database::types::loops::LoopName,
    pub new: database::queries::loops::NewContext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub slug: database::types::ProjectSlug,
    pub context: Vec<Context>,
    pub loops: Vec<database::queries::loops::LoopSettings>,
}

fn context(place: &str, raw: RawContext) -> Result<Context, Invalid> {
    let place = format!("{place}: context '{}'", raw.title);
    let url: Option<database::types::loops::ContextUrl> =
        raw.url.map(TryInto::try_into).transpose().map_err(|error| invalid(&place, error))?;
    let body: Option<database::types::loops::LoopText> = raw
        .body
        .map(|body| body.trim().to_owned().try_into())
        .transpose()
        .map_err(|error| invalid(&place, error))?;
    let file_path: Option<database::types::loops::ContextFilePath> =
        raw.file_path.map(TryInto::try_into).transpose().map_err(|error| invalid(&place, error))?;
    let new = match (raw.kind, url, body, file_path, raw.as_instruction) {
        (RawContextKind::Link, Some(url), body, None, false) => {
            database::queries::loops::NewContext::Link { url, body }
        },
        (RawContextKind::Note, None, Some(body), None, false) => {
            database::queries::loops::NewContext::Note(body)
        },
        (RawContextKind::Instruction, None, Some(body), None, false) => {
            database::queries::loops::NewContext::Instruction(body)
        },
        (RawContextKind::RepoFile, None, body, Some(file_path), as_instruction) => {
            database::queries::loops::NewContext::RepoFile { file_path, as_instruction, body }
        },
        (RawContextKind::Link, None, _, _, _) => {
            return Err(invalid(place, "a link needs its url"));
        },
        (RawContextKind::RepoFile, None, _, None, _) => {
            return Err(invalid(place, "a repo_file needs its file_path"));
        },
        (_, Some(_), _, _, _) => return Err(invalid(place, "only a link has a url")),
        (_, _, _, Some(_), _) => return Err(invalid(place, "only a repo_file has a file_path")),
        (_, _, _, _, true) => {
            return Err(invalid(place, "only a repo_file can set as_instruction"));
        },
        (_, None, None, None, false) => return Err(invalid(place, "it needs a body")),
    };
    let title = raw.title.try_into().map_err(|error| invalid(place, error))?;
    Ok(Context { title, new })
}

fn page(place: &str, raw: RawPage) -> Result<database::types::loops::TourPage, Invalid> {
    let place = format!("{place}: page '{}'", raw.label);
    Ok(database::types::loops::TourPage {
        url: raw.url.try_into().map_err(|error| invalid(&place, error))?,
        label: raw.label.try_into().map_err(|error| invalid(&place, error))?,
        is_competitor: raw.competitor,
    })
}

fn tour(
    place: &str,
    template: &crate::loops::templates::Template,
    all: &[database::types::loops::TourPage],
    wanted: Option<&[String]>,
) -> Result<database::types::loops::Tour, Invalid> {
    let pages: Vec<database::types::loops::TourPage> = match (template.pages, wanted) {
        (_, Some(wanted)) => {
            let mut pages = Vec::with_capacity(wanted.len());
            for label in wanted {
                let found = all.iter().find(|page| page.label.as_str() == label);
                pages.push(
                    found
                        .ok_or_else(|| invalid(place, format!("no page is labeled '{label}'")))?
                        .clone(),
                );
            }
            pages
        },
        (crate::loops::templates::Pages::Needed, None) => {
            all.iter().filter(|page| !page.is_competitor).cloned().collect()
        },
        (crate::loops::templates::Pages::NeededWithCompetitors, None) => all.to_vec(),
        (
            crate::loops::templates::Pages::Unused
            | crate::loops::templates::Pages::Optional
            | crate::loops::templates::Pages::Redesigned,
            None,
        ) => Vec::new(),
    };
    pages.try_into().map_err(|error| invalid(place, error))
}

fn settings(
    place: &str,
    all: &[database::types::loops::TourPage],
    raw: RawLoop,
) -> Result<database::queries::loops::LoopSettings, Invalid> {
    let place = format!("{place}: loop '{}'", raw.name.as_ref().unwrap_or(&raw.template));
    let template = crate::loops::templates::find(&raw.template)
        .ok_or_else(|| invalid(&place, format!("no template is named '{}'", raw.template)))?;
    let tour = tour(&place, template, all, raw.pages.as_deref())?;
    let redesign =
        raw.redesign.map(TryInto::try_into).transpose().map_err(|error| invalid(&place, error))?;
    let name =
        raw.name.map(TryInto::try_into).transpose().map_err(|error| invalid(&place, error))?;
    let mut settings = template.settings(name, redesign, tour);
    if let Some(objective) = raw.objective {
        settings.objective =
            objective.trim().to_owned().try_into().map_err(|error| invalid(&place, error))?;
    }
    if let Some(cadence) = raw.cadence {
        settings.cadence = match cadence {
            RawCadence::Manual => database::types::loops::LoopCadence::Manual,
            RawCadence::Daily => database::types::loops::LoopCadence::Daily,
            RawCadence::Weekly => database::types::loops::LoopCadence::Weekly,
        };
    }
    template.check(&settings).map_err(|misfit| invalid(place, misfit))?;
    Ok(settings)
}

fn are_distinct<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> bool {
    let count = names.len();
    names.collect::<std::collections::BTreeSet<&str>>().len() == count
}

fn project(raw: RawProject) -> Result<Project, Invalid> {
    let place = format!("project '{}'", raw.slug);
    let slug = raw.slug.try_into().map_err(|error| invalid(&place, error))?;
    let context = raw
        .context
        .into_iter()
        .map(|raw| context(&place, raw))
        .collect::<Result<Vec<Context>, Invalid>>()?;
    let pages = raw
        .pages
        .into_iter()
        .map(|raw| page(&place, raw))
        .collect::<Result<Vec<database::types::loops::TourPage>, Invalid>>()?;
    let loops = raw
        .loops
        .into_iter()
        .map(|raw| settings(&place, &pages, raw))
        .collect::<Result<Vec<database::queries::loops::LoopSettings>, Invalid>>()?;
    if context.len() > usize::from(database::queries::loops::CONTEXT_ITEMS_PER_PROJECT_MAX)
        || loops.len() > usize::from(database::queries::loops::LOOPS_PER_PROJECT_MAX)
    {
        return Err(invalid(place, "it has more than 20 loops or context items"));
    }
    if !are_distinct(context.iter().map(|item| item.title.as_str()))
        || !are_distinct(loops.iter().map(|settings| settings.name.as_str()))
        || !are_distinct(pages.iter().map(|page| page.label.as_str()))
    {
        return Err(invalid(place, "two loops, context items or pages have the same name"));
    }
    Ok(Project { slug, context, loops })
}

pub fn parse(toml: &str) -> Result<Vec<Project>, Invalid> {
    if toml.len() > FILE_BYTES_MAX {
        return Err(invalid("the file", "it is over 256 KiB"));
    }
    let raw: RawFile = toml::from_str(toml).map_err(|error| invalid("the file", error))?;
    if raw.projects.len() > PROJECTS_MAX {
        return Err(invalid("the file", "it has more than 100 projects"));
    }
    let projects =
        raw.projects.into_iter().map(project).collect::<Result<Vec<Project>, Invalid>>()?;
    if !are_distinct(projects.iter().map(|project| project.slug.as_str())) {
        return Err(invalid("the file", "it has a project twice"));
    }
    Ok(projects)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: Vec<String>,
    pub kept: Vec<String>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    Applied(Applied),
    ProjectNotFound,
    TooMany,
}

pub async fn apply(
    pool: &database::Pool,
    project: &Project,
) -> Result<ApplyOutcome, database::Error> {
    let slug = crate::observability::ProjectLookup::Slug(project.slug.clone());
    let (context, loops) = (&project.context, &project.loops);
    pool.write(async move |connection| {
        let found = crate::observability::resolve_project(connection, &slug).await?;
        let Some(found) = found else {
            return Ok(ApplyOutcome::ProjectNotFound);
        };
        let kept_context = database::queries::loops::list_context(connection, found.id).await?;
        let titles: std::collections::BTreeSet<&database::types::loops::LoopName> =
            kept_context.iter().map(|item| &item.title).collect();
        let names: std::collections::BTreeSet<database::types::loops::LoopName> =
            database::queries::loops::list_for_project(connection, found.id)
                .await?
                .into_iter()
                .map(|found| found.name)
                .collect();
        let new_context: Vec<&Context> =
            context.iter().filter(|item| !titles.contains(&item.title)).collect();
        let new_loops: Vec<&database::queries::loops::LoopSettings> =
            loops.iter().filter(|settings| !names.contains(&settings.name)).collect();
        if kept_context.len() + new_context.len()
            > usize::from(database::queries::loops::CONTEXT_ITEMS_PER_PROJECT_MAX)
            || names.len() + new_loops.len()
                > usize::from(database::queries::loops::LOOPS_PER_PROJECT_MAX)
        {
            return Ok(ApplyOutcome::TooMany);
        }
        let mut applied = Applied::default();
        for item in new_context {
            let added =
                database::queries::loops::add_context(connection, found.id, &item.title, &item.new);
            match added.await? {
                database::queries::loops::AddContextOutcome::Added(_) => {
                    applied.added.push(format!("context '{}'", item.title.as_str()));
                },
                database::queries::loops::AddContextOutcome::TooMany => {
                    unreachable!("this transaction counted the context items")
                },
            }
        }
        for settings in new_loops {
            match database::queries::loops::create(connection, found.id, settings).await? {
                database::queries::loops::SaveLoopOutcome::Saved(_) => {
                    applied.added.push(format!("loop '{}'", settings.name.as_str()));
                },
                database::queries::loops::SaveLoopOutcome::NameTaken
                | database::queries::loops::SaveLoopOutcome::TooMany => {
                    unreachable!("this transaction read the names of the loops")
                },
            }
        }
        applied.kept.extend(
            context
                .iter()
                .filter(|item| titles.contains(&item.title))
                .map(|item| format!("context '{}'", item.title.as_str())),
        );
        applied.kept.extend(
            loops
                .iter()
                .filter(|settings| names.contains(&settings.name))
                .map(|settings| format!("loop '{}'", settings.name.as_str())),
        );
        Ok(ApplyOutcome::Applied(applied))
    })
    .await
}

#[cfg(test)]
mod tests {
    const PAGES: &str = r#"
        [[projects]]
        slug = "shop"
        [[projects.pages]]
        url = "https://shop.example/"
        label = "Home"
        [[projects.pages]]
        url = "https://rival.example/"
        label = "Rival"
        competitor = true
    "#;

    #[test]
    fn a_loop_gets_the_pages_that_its_template_needs() {
        let file = format!(
            "{PAGES}
            [[projects.loops]]
            template = 'ux-review'
            [[projects.loops]]
            template = 'competitor-parity'
            cadence = 'manual'
            [[projects.loops]]
            template = 'ci-speed'
            [[projects.loops]]
            template = 'better-page'
            name = 'Better home'
            redesign = 'https://shop.example/'
            "
        );
        let projects = super::parse(&file).unwrap();
        let loops = &projects[0].loops;
        let pages: Vec<usize> = loops.iter().map(|settings| settings.tour.pages().len()).collect();
        assert_eq!(pages, [1, 2, 0, 0]);
        assert_eq!(loops[0].name.as_str(), "UX review");
        assert_eq!(loops[1].cadence, database::types::loops::LoopCadence::Manual);
        assert_eq!(loops[3].page_url.as_deref(), Some("https://shop.example/"));
    }

    #[test]
    fn a_wrong_file_says_where() {
        for (wrong, place) in [
            ("[[projects.loops]]\ntemplate = 'nope'", "project 'shop': loop 'nope'"),
            ("[[projects.loops]]\ntemplate = 'better-page'", "loop 'better-page'"),
            ("[[projects.loops]]\ntemplate = 'ci-speed'\npages = ['Home']", "don't fit"),
            ("[[projects.loops]]\ntemplate = 'ux-review'\npages = ['Rival']", "itself"),
            ("[[projects.loops]]\ntemplate = 'ux-review'\npages = ['Cart']", "'Cart'"),
            ("[[projects.context]]\nkind = 'link'\ntitle = 'Docs'", "context 'Docs'"),
            ("[[projects.context]]\nkind = 'note'\ntitle = 'Tone'", "needs a body"),
            ("[[projects.context]]\nkind = 'repo_file'\ntitle = 'Arch'", "file_path"),
            (
                "[[projects.context]]\nkind = 'repo_file'\ntitle = 'Bad'\nfile_path = '../a.md'",
                "context 'Bad'",
            ),
            ("[[projects]]\nslug = 'shop'", "twice"),
            ("[[projects.pages]]\nurl = 'https://a.example'\nlabel = 'Home'", "same name"),
        ] {
            let error = super::parse(&format!("{PAGES}\n{wrong}")).unwrap_err().to_string();
            assert!(error.contains(place), "{wrong}: {error}");
        }
    }

    #[test]
    fn parses_repo_file_context_items() {
        let file = format!(
            "{PAGES}
            [[projects.context]]
            kind = 'repo_file'
            title = 'Architecture'
            file_path = 'docs/architecture.md'
            body = 'System overview'

            [[projects.context]]
            kind = 'repo_file'
            title = 'Review skill'
            file_path = '.claude/skills/review.md'
            as_instruction = true
            "
        );
        let projects = super::parse(&file).unwrap();
        let context = &projects[0].context;
        assert_eq!(context.len(), 2);
        assert_eq!(context[0].title.as_str(), "Architecture");
        assert!(matches!(
            &context[0].new,
            database::queries::loops::NewContext::RepoFile {
                file_path,
                as_instruction: false,
                body: Some(body),
            } if file_path.as_str() == "docs/architecture.md" && body.as_str() == "System overview"
        ));
        assert_eq!(context[1].title.as_str(), "Review skill");
        assert!(matches!(
            &context[1].new,
            database::queries::loops::NewContext::RepoFile {
                file_path,
                as_instruction: true,
                body: None,
            } if file_path.as_str() == ".claude/skills/review.md"
        ));
    }
}
