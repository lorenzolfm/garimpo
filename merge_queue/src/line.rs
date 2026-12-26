pub const WORK_TRIES_MAX: u32 = 3;
pub const MAIN_MOVES_MAX: u32 = 3;

const _: () = assert!(WORK_TRIES_MAX > 0);
const _: () = assert!(MAIN_MOVES_MAX > 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineState {
    Running { main_moves_in_a_row: u32 },
    Paused(PauseCause),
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
    pub const STARTED: Self = Self::Running { main_moves_in_a_row: 0 };

    #[must_use]
    pub fn after(self, event: LineEvent) -> Self {
        match self {
            Self::Running { main_moves_in_a_row } => {
                assert!(main_moves_in_a_row < MAIN_MOVES_MAX);
                running_after(main_moves_in_a_row, event)
            },
            Self::Paused(cause) if cause.ends_at(event) => Self::STARTED,
            Self::Paused(cause) => match running_after(0, event) {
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

const fn running_after(main_moves_in_a_row: u32, event: LineEvent) -> LineState {
    let unchanged = LineState::Running { main_moves_in_a_row };
    match event {
        LineEvent::BatchLanded
        | LineEvent::BatchGivenUp(GiveUp::EntryLeft | GiveUp::NothingLands) => LineState::STARTED,
        LineEvent::BatchGivenUp(GiveUp::MainMoved) => {
            let moves = main_moves_in_a_row + 1;
            if moves < MAIN_MOVES_MAX {
                LineState::Running { main_moves_in_a_row: moves }
            } else {
                LineState::Paused(PauseCause::MainKeptMoving)
            }
        },
        LineEvent::BatchGivenUp(GiveUp::MainIsRed) => LineState::Paused(PauseCause::MainIsRed),
        LineEvent::BatchGivenUp(GiveUp::ClientTreeDiffers) => {
            LineState::Paused(PauseCause::ClientTreeDiffers)
        },
        LineEvent::LandedTreeDiffers => LineState::Paused(PauseCause::LandedTreeDiffers),
        LineEvent::WorkFailed { tries } => {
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
