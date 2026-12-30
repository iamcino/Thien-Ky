//! Game-independent search seam. Does not implement a search algorithm.
use std::{
    num::NonZeroU64,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    Nodes(NonZeroU64),
    Millis(NonZeroU64),
}

#[derive(Debug, Default, Clone)]
pub struct StopToken(Arc<AtomicBool>);

impl StopToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Score {
    Centipawns(i32),
    MateIn(i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report<M> {
    pub best: Option<M>,
    pub pv: Vec<M>,
    pub score: Option<Score>,
    pub nodes: u64,
    pub depth: u16,
    pub stopped: bool,
    pub model_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchError {
    InvalidPosition,
    Unavailable,
    Cancelled,
}

pub trait SearchEngine {
    type Position;
    type Move;

    fn search(
        &mut self,
        position: &Self::Position,
        budget: Budget,
        stop: &StopToken,
    ) -> Result<Report<Self::Move>, SearchError>;
}
