pub const LINE_ENTRIES_MAX: usize = 100;
pub const BATCH_ENTRIES_MAX: usize = 4;

const _: () = assert!(BATCH_ENTRIES_MAX > 1);
const _: () = assert!(BATCH_ENTRIES_MAX <= LINE_ENTRIES_MAX);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainHealth {
    Green,
    Red,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    NotReady,
    Ready,
    ReadyOnTipOfMain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<Id> {
    pub id: Id,
    pub readiness: Readiness,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch<Id>(Vec<Id>);

impl<Id: Copy + Eq> Batch<Id> {
    #[must_use]
    pub fn new(entries: Vec<Id>) -> Option<Self> {
        assert!(entries.len() <= BATCH_ENTRIES_MAX);
        for (place, id) in entries.iter().enumerate() {
            assert!(!entries.iter().take(place).any(|earlier| earlier == id));
        }
        if entries.is_empty() { None } else { Some(Self(entries)) }
    }

    #[must_use]
    pub fn entries(&self) -> &[Id] {
        &self.0
    }

    pub fn combine(&self, merges: &[Merge]) -> Result<Combined<Id>, CombineError> {
        if merges.len() != self.0.len() {
            return Err(CombineError::WrongNumberOfMerges);
        }
        let mut combined = Vec::new();
        let mut leaving = Vec::new();
        let mut staying = Vec::new();
        for (&id, merge) in self.0.iter().zip(merges) {
            match merge {
                Merge::Clean => combined.push(id),
                Merge::ConflictsWithMain => leaving.push(id),
                Merge::ConflictsWithEarlierEntry if combined.is_empty() => {
                    return Err(CombineError::NoEarlierEntry);
                },
                Merge::ConflictsWithEarlierEntry => staying.push(id),
            }
        }
        assert_eq!(combined.len() + leaving.len() + staying.len(), self.0.len());
        Ok(Combined { batch: Self::new(combined), leaving, staying })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merge {
    Clean,
    ConflictsWithMain,
    ConflictsWithEarlierEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combined<Id> {
    pub batch: Option<Batch<Id>>,
    pub leaving: Vec<Id>,
    pub staying: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombineError {
    WrongNumberOfMerges,
    NoEarlierEntry,
}

impl std::fmt::Display for CombineError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::WrongNumberOfMerges => "a batch needs one merge for each of its entries",
            Self::NoEarlierEntry => {
                "an entry can't conflict with an earlier one when none before it merged"
            },
        })
    }
}

impl std::error::Error for CombineError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextBatch<Id> {
    LandWithoutRun(Id),
    Test(Batch<Id>),
}

#[must_use]
pub fn form_batch<Id: Copy + Eq>(
    line: crate::line::LineState,
    main: MainHealth,
    entries: &[Entry<Id>],
) -> Option<NextBatch<Id>> {
    assert!(entries.len() <= LINE_ENTRIES_MAX);

    if let crate::line::LineState::Paused(_) = line {
        return None;
    }
    let entries_max = match main {
        MainHealth::Green => BATCH_ENTRIES_MAX,
        MainHealth::Red => 1,
    };
    let ready: Vec<&Entry<Id>> = entries
        .iter()
        .filter(|entry| entry.readiness != Readiness::NotReady)
        .take(entries_max)
        .collect();
    if let Some(first) = ready.first()
        && first.readiness == Readiness::ReadyOnTipOfMain
    {
        return Some(NextBatch::LandWithoutRun(first.id));
    }
    Batch::new(ready.into_iter().map(|entry| entry.id).collect()).map(NextBatch::Test)
}
