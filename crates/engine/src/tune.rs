//! The numbers of the search in one place, so that a tool can change several at
//! once and play two sets against each other in one build. 0 switches a part off.

macro_rules! tune {
    ($($(#[$about:meta])* $name:ident = $now:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Tune {
            $($(#[$about])* pub $name: i32,)*
        }

        impl Tune {
            pub const OFF: Self = Self { $($name: 0,)* };
            /// The set in use.
            pub const BEST: Self = Self { $($name: $now,)* };
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name),)*];

            /// The number called `name`, for tools.
            pub fn named(&mut self, name: &str) -> Option<&mut i32> {
                match name {
                    $(stringify!($name) => Some(&mut self.$name),)*
                    _ => None,
                }
            }
        }
    };
}

tune! {
    /// Correct the static score by what it missed with the same pawns, in 1024ths.
    fix_pawns = 440;
    /// The same by the other pieces of each side.
    fix_sides = 440;
    /// The same by the last move.
    fix_follow = 440;
    /// History of captures, in 1024ths.
    taken = 692;
    /// Skip a capture that loses more than this per depth.
    swap_take = 110;
    /// Skip a quiet move that hangs more than this times depth squared.
    swap_quiet = 25;
    /// Search one ply less from this depth when the table knows no move.
    no_hint = 0;
    /// Extend a table move that beats all others, from this depth.
    single = 0;
    /// Its lead over the others per depth, in 16ths.
    single_gap = 32;
    /// Extend twice when the lead is this much larger still.
    single_twice = 0;
    /// Reductions, all in 1024ths of a ply: fixed part, factor of log times log,
    late_base = 256;
    late_slope = 460;
    /// more when the position is not improving,
    late_worse = 700;
    /// less on the main line,
    late_main = 900;
    /// more where a cut is expected,
    late_cut = 1100;
    /// more when the table move is a capture,
    late_take = 300;
    /// more when most replies have refuted earlier moves,
    late_hopeless = 300;
    /// and by history: this much is worth one ply.
    late_history = 13_747;
    /// Captures are reduced by this share of a quiet move.
    late_captures = 0;
    /// Give up on a node this far above the window, per depth,
    margin = 80;
    /// up to this depth,
    margin_depth = 6;
    /// and by this much less when improving.
    margin_better = 60;
    /// Skip quiet moves this far below the window: fixed part and per depth,
    quiet_base = 120;
    quiet_slope = 110;
    /// up to this depth,
    quiet_depth = 8;
    /// and those after this many, in 16ths of depth squared.
    quiet_count = 22;
    /// Drop to captures at once when this far below the window, per depth.
    razor = 0;
    /// Try captures against a window raised by this much, from depth 5.
    probe = 0;
    /// Passing: fixed reduction, divisor of depth, divisor of the lead.
    pass_base = 3;
    pass_slope = 3;
    pass_score = 200;
    /// Captures at the leaves must come within this of the window.
    take_margin = 150;
    /// Reward for history per depth and at most.
    praise = 300;
    praise_most = 1_748;
    /// Reward the last quiet move when nothing refutes it, in 1024ths.
    blame = 1_024;
    /// History by the move four plies back, in 1024ths.
    follow_far = 176;
    /// Reward or punish a reduced move by its second search, in 1024ths.
    praise_late = 1_024;
    /// Reward the last quiet move by the gain in static score, in 16ths.
    praise_gain = 0;
    /// Search one ply deeper when a reduced move beats the best by this much.
    deeper = 0;
    /// Half the first window of each round.
    window = 25;
    /// Try quiet checks at the first leaf ply.
    checks = 0;
}

impl Tune {
    pub(crate) fn fixing(&self) -> bool {
        self.fix_pawns > 0 || self.fix_sides > 0 || self.fix_follow > 0
    }
}
