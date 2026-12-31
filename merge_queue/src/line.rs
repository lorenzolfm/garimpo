pub const WORK_TRIES_MAX: u32 = 3;
pub const MAIN_MOVES_MAX: u32 = 3;

const _: () = assert!(WORK_TRIES_MAX > 0);
const _: () = assert!(MAIN_MOVES_MAX > 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineState {
    Running { main_moves_in_a_row: MainMoves },
    Paused(PauseCause),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainMoves(u32);

impl MainMoves {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(count: u32) -> Option<Self> {
        if count < MAIN_MOVES_MAX { Some(Self(count)) } else { None }
    }

    #[must_use]
    pub const fn count(self) -> u32 {
        self.0
    }

    const fn one_more(self) -> Option<Self> {
        Self::new(self.0 + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseCause {
    WorkFailed,
    ClientTreeDiffers,
    LandedTreeDiffers,
    MainKeptMoving,
    RuleMissing,
    MainIsRed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEvent {
    BatchLanded,
    BatchGivenUp(GiveUp),
    LandedTreeDiffers,
    WorkFailed { tries: u32 },
    RuleMissing,
    RulesComplete,
    MainPassed,
    PersonResumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiveUp {
    MainMoved,
    EntryLeft,
    NothingLands,
    MainIsRed,
    ClientTreeDiffers,
}

impl LineState {
    pub const STARTED: Self = Self::Running { main_moves_in_a_row: MainMoves::ZERO };

    #[must_use]
    pub fn after(self, event: LineEvent) -> Self {
        match self {
            Self::Running { main_moves_in_a_row } => running_after(main_moves_in_a_row, event),
            Self::Paused(cause) if cause.ends_at(event) => Self::STARTED,
            Self::Paused(cause) => match running_after(MainMoves::ZERO, event) {
                Self::Paused(new) if cause.can_end_alone() && !new.can_end_alone() => {
                    Self::Paused(new)
                },
                Self::Running { .. } | Self::Paused(_) => self,
            },
        }
    }
}

impl PauseCause {
    fn ends_at(self, event: LineEvent) -> bool {
        match event {
            LineEvent::RulesComplete => self == Self::RuleMissing,
            LineEvent::MainPassed => self == Self::MainIsRed,
            LineEvent::PersonResumed => self != Self::RuleMissing,
            LineEvent::BatchLanded
            | LineEvent::BatchGivenUp(_)
            | LineEvent::LandedTreeDiffers
            | LineEvent::WorkFailed { .. }
            | LineEvent::RuleMissing => false,
        }
    }

    const fn can_end_alone(self) -> bool {
        match self {
            Self::RuleMissing | Self::MainIsRed => true,
            Self::WorkFailed
            | Self::ClientTreeDiffers
            | Self::LandedTreeDiffers
            | Self::MainKeptMoving => false,
        }
    }
}

const fn running_after(main_moves_in_a_row: MainMoves, event: LineEvent) -> LineState {
    let unchanged = LineState::Running { main_moves_in_a_row };
    match event {
        LineEvent::BatchLanded
        | LineEvent::BatchGivenUp(GiveUp::EntryLeft | GiveUp::NothingLands) => LineState::STARTED,
        LineEvent::BatchGivenUp(GiveUp::MainMoved) => match main_moves_in_a_row.one_more() {
            Some(main_moves_in_a_row) => LineState::Running { main_moves_in_a_row },
            None => LineState::Paused(PauseCause::MainKeptMoving),
        },
        LineEvent::BatchGivenUp(GiveUp::MainIsRed) => LineState::Paused(PauseCause::MainIsRed),
        LineEvent::BatchGivenUp(GiveUp::ClientTreeDiffers) => {
            LineState::Paused(PauseCause::ClientTreeDiffers)
        },
        LineEvent::LandedTreeDiffers => LineState::Paused(PauseCause::LandedTreeDiffers),
        LineEvent::WorkFailed { tries } => {
            assert!(tries > 0);
            if tries < WORK_TRIES_MAX {
                unchanged
            } else {
                LineState::Paused(PauseCause::WorkFailed)
            }
        },
        LineEvent::RuleMissing => LineState::Paused(PauseCause::RuleMissing),
        LineEvent::RulesComplete | LineEvent::MainPassed | LineEvent::PersonResumed => unchanged,
    }
}
