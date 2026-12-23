pub mod operators;
pub mod symbols;

use operators::Operator;
use symbols::Symbol;

use crate::utils::_len;

macro_rules! _if {
    (true, true, $name:ident, $n:expr) => {
        $name::AppliedGeneral($n)
    };
    (true, false, $name:ident, $n:expr) => {
        $name::Applied($n)
    };
    (false, true, $name:ident, $n:expr) => {
        $name::General($n)
    };
    (false, false, $name:ident, $n:expr) => {
        $name::Nil($n)
    };
}

macro_rules! define_syms {
    ($($rep:ident => ($tok:literal, $rm:literal, $am:ident, $vm:ident, $monad:expr; $rd:expr, $ad:ident, $vd:ident, $dyad:expr));*;) => {
        impl Symbol {
            #[inline]
            pub fn get_symbol(s: &str) -> Option<Self> {
                match s.as_bytes() {
                    $($tok => Some(Self::$rep)),*,
                    _ => None,
                }
            }

            #[inline(always)]
            pub fn getfn(&self) -> $crate::function::Function {
                match self {
                    $(Self::$rep => {
                        $crate::function::Function::Builtin($crate::function::Builtin::new(*self))
                    }),*
                }
            }

            // FIXME: Kinda hacky
            #[inline]
            pub fn is_foldable(&self) -> bool {
                match self {
                    Self::Tilde | Self::TildeColon | Self::PipeColon | Self::LeftArrow => false,
                    _ => true,
                }
            }
        }

        impl $crate::function::FunctionDef for Symbol {
            #[inline(always)]
            fn def(self) -> &'static $crate::function::Def {
                use $crate::function::*;
                static DEFS: [$crate::function::Def; LEN] = const {
                    use std::mem::MaybeUninit;
                    let mut slots: [MaybeUninit<Def>; LEN] = [const { MaybeUninit::uninit() }; LEN];
                    $({
                        let i = Symbol::$rep as usize;
                        const FM: MonadImpl = _if!($am, $vm, MonadImpl, $monad);
                        const FD: DyadImpl = _if!($ad, $vd, DyadImpl, $dyad);
                        slots[i] = const { MaybeUninit::new(Def { m: (FM, $rm), d: (FD, $rd) }) };
                    })*
                    unsafe { std::mem::transmute(slots) }
                };
                unsafe { DEFS.get_unchecked(self as usize) }
            }

            #[inline]
            fn get_name(&self) -> &'static [u8] {
                match &self {
                    $(Self::$rep => $tok),*,
                }
            }
        }

        impl Into<$crate::function::WrappedDef> for Symbol {
            #[inline(always)]
            fn into(self) -> $crate::function::WrappedDef {
                $crate::function::WrappedDef::Symbol(self)
            }
        }

        const LEN: usize = $crate::utils::_len!($($tok),*);
        pub const SYMBOLS: [&[u8]; LEN] = [$($tok),*];
    }
}

macro_rules! define_op {
    (@emit, $self:ident, $rep:ident, true, $func:expr, $l:expr, $r:expr, $a:expr, $s:expr) => {
        if *$self == Self::$rep {
            return $func($l, $a, $s);
        }
    };

    (@emit, $self:ident, $rep:ident, false, $func:expr, $l:expr, $r:expr, $a:expr, $s:expr) => {
        if *$self == Self::$rep {
            return $func($l, $r.unwrap(), $a, $s);
        }
    };

    ($($rep:ident => ($tok:literal, $flag:ident, $func:expr));*;) => {
        impl Operator {
            pub fn get_operator(s: &str) -> Option<Self> {
                match s.as_bytes() {
                    $($tok => Some(Self::$rep)),*,
                    _ => None
                }
            }

            pub fn get_name(&self) -> &[u8] {
                match &self {
                    $(Self::$rep => $tok),*,
                    _ => unreachable!()
                }
            }

            pub fn is_monadic(&self) -> bool {
                match &self {
                    $(Self::$rep => $flag),*,
                    _ => unreachable!()
                }
            }

            pub fn getop(
                &self,
                l: $crate::types::Type,
                r: Option<$crate::types::Type>,
                a: &$crate::utils::Arena,
                s: &$crate::scope::Scope,
            ) -> $crate::utils::error::Status<$crate::function::Function> {
                $(define_op!(@emit, self, $rep, $flag, $func, l, r, a, s));*;
                crate::utils::error::err!(Internal, "TODO: <builtins.rs> @ Operator::getop")
            }
        }

        pub const OPERATORS: [&[u8]; _len!($($tok),*)] = [$($tok),*];
    }
}

define_syms! {
    Plus            => (b"+", 0, true, false, symbols::abs; [0, 0], true, false, symbols::add);
    PlusColon       => (b"+:", 0, true, false, symbols::double; [0, 0], true, false, symbols::abssum);
    Dash            => (b"-", 0, true, false, symbols::negate; [0, 0], true, false, symbols::sub);
    DashColon       => (b"-:", 0, true, false, symbols::halve; [0, 0], true, false, symbols::absdiff);
    Star            => (b"*", 0, true, false, symbols::signum; [0, 0], true, false, symbols::mul);
    Percent         => (b"%", 0, true, false, symbols::reciprocal; [0, 0], true, false, symbols::div);
    PercentColon    => (b"%:", 0, true, false, symbols::sqrt; [0, 0], true, false, symbols::nth_root);
    Pipe            => (b"|", 0, true, false, symbols::not; [0, 0], true, false, symbols::residue);
    PipeColon       => (b"|:", 0, true, false, symbols::descend; [1, 99], true, false, symbols::axes);
    PipeDot         => (b"|.", 99, true, false, symbols::rev; [0, 99], true, false, symbols::rot);
    Exclamation     => (b"!", 0, true, false, symbols::factorial; [0, 0], true, true, symbols::binom);
    LeftArrow       => (b"<", 99, false, true, symbols::boxed; [0, 0], true, false, symbols::lt);
    LeftArrowColon  => (b"<:", 99, true, false, symbols::gradeup; [0, 0], true, false, symbols::lte);
    LeftArrowDot    => (b"<.", 0, true, false, symbols::floor; [0, 0], true, false, symbols::min);
    RightArrow      => (b">", 99, false, true, symbols::unbox; [0, 0], true, false, symbols::gt);
    RightArrowColon => (b">:", 99, true, false, symbols::gradedown; [0, 0], true, false, symbols::gte);
    RightArrowDot   => (b">.", 0, true, false, symbols::ceil; [0, 0], true, false, symbols::max);
    Caret           => (b"^", 0, true, false, symbols::exp; [0, 0], true, false, symbols::pow);
    Dollar          => (b"$", 99, true, false, symbols::shape; [1, 99], true, false, symbols::reshape);
    LeftBracket     => (b"[", 99, false, true, symbols::identity; [99, 99], true, true, symbols::left);
    RightBracket    => (b"]", 99, false, true, symbols::identity; [99, 99], true, true, symbols::right);
    Question        => (b"?", 99, true, false, symbols::dedup; [99, 1], true, false, symbols::group);
    QuestionColon   => (b"?:", 99, true, false, symbols::shuffle; [99, 99], true, false, symbols::without);
    QuestionDot     => (b"?.", 0, true, false, symbols::roll; [0, 99], true, false, symbols::deal);
    Equal           => (b"=", 2, true, true, symbols::transpose_keys; [0, 0], true, false, symbols::equal);
    Tilde           => (b"~", 0, true, false, symbols::range; [99, 0], true, false, symbols::index);
    TildeColon      => (b"~:", 0, true, false, symbols::id; [99, 0], true, false, symbols::find);
    Comma           => (b",", 99, true, true, symbols::ravel; [1, 1], true, false, symbols::concat);
    CommaColon      => (b",:", 99, true, false, symbols::squish; [99, 99], true, false, symbols::membership);
    Semicolon       => (b";", 1, false, false, symbols::mold; [99, 99], false, false, symbols::table);
    Hashtag         => (b"#", 99, true, true, symbols::tally; [99, 1], true, false, symbols::replicate);
    HashtagColon    => (b"#:", 0, true, false, symbols::encbin; [1, 0], true, false, symbols::enc);
    HashtagDot      => (b"#.", 1, true, false, symbols::decbin; [1, 1], true, false, symbols::decode);
    LeftCurly       => (b"{", 0, true, false, symbols::inc; [1, 99], true, false, symbols::take);
    RightCurly      => (b"}", 0, true, false, symbols::dec; [99, 99], false, false, symbols::drop);
}

define_op! {
    AtopBind => (b"&", false, operators::atop_bind);
    HookDefault => (b"&:", false, operators::hook_default);
    OverRank => (b"@", false, operators::over_rank);
    Otherwise => (b"@:", false, operators::otherwise);
    Fold => (b"/", true, operators::fold);
    ScanTable => (b"\\", true, operators::scan_table);
    TieCommute => (b"`", true, operators::tie_commute);
    Each => (b"\"", true, operators::each);
    EachAtom => (b"\":", true, operators::eachatom);
    RepeatUntil => (b"\".", false, operators::repeat_until);
    Wrapped => (b"$.", true, operators::wrapped);
}
