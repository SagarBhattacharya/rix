use crate::frontend::lexer::Token;

/// Compact `u64` bitmask of `Token` variants for O(1) recovery boundary checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TokenSet(u64);

impl TokenSet {
	pub(crate) const fn new(tokens: &[Token]) -> Self {
		let mut mask = 0u64;
		let mut i = 0;
		while i < tokens.len() {
			mask |= token_bit(tokens[i]);
			i += 1;
		}
		Self(mask)
	}

	#[inline]
	pub(crate) const fn contains(self, tok: Token) -> bool {
		(self.0 & token_bit(tok)) != 0
	}
}

const fn token_bit(tok: Token) -> u64 {
	let idx: u32 = match tok {
		Token::Var => 0,
		Token::Final => 1,
		Token::Fn => 2,
		Token::Struct => 3,
		Token::Enum => 4,
		Token::Interface => 5,
		Token::Impl => 6,
		Token::SelfLower => 7,
		Token::Move => 8,
		Token::If => 9,
		Token::Else => 10,
		Token::While => 11,
		Token::For => 12,
		Token::In => 13,
		Token::Break => 14,
		Token::Continue => 15,
		Token::Return => 16,
		Token::Match => 17,
		Token::True => 18,
		Token::False => 19,
		Token::Int(_) => 20,
		Token::Float(_) => 21,
		Token::Str => 22,
		Token::Underscore => 23,
		Token::Ident => 24,
		Token::LParen => 25,
		Token::RParen => 26,
		Token::LBrace => 27,
		Token::RBrace => 28,
		Token::LBracket => 29,
		Token::RBracket => 30,
		Token::Comma => 31,
		Token::ColonColon => 32,
		Token::Colon => 33,
		Token::Semi => 34,
		Token::DotDot => 35,
		Token::Dot => 36,
		Token::Arrow => 37,
		Token::FatArrow => 38,
		Token::Question => 39,
		Token::Eq => 40,
		Token::PlusEq => 41,
		Token::MinusEq => 42,
		Token::StarEq => 43,
		Token::SlashEq => 44,
		Token::EqEq => 45,
		Token::BangEq => 46,
		Token::LtEq => 47,
		Token::Lt => 48,
		Token::GtEq => 49,
		Token::Gt => 50,
		Token::AndAnd => 51,
		Token::OrOr => 52,
		Token::Bang => 53,
		Token::Plus => 54,
		Token::Minus => 55,
		Token::Star => 56,
		Token::Slash => 57,
		Token::Percent => 58,
		Token::Eof => 59,
	};
	1u64 << idx
}

pub(crate) const STMT_RECOVERY: TokenSet = TokenSet::new(&[
	Token::Semi,
	Token::RBrace,
	Token::Var,
	Token::Final,
	Token::Fn,
	Token::Struct,
	Token::Enum,
	Token::Interface,
	Token::Impl,
	Token::While,
	Token::For,
	Token::Return,
]);

pub(crate) const ITEM_RECOVERY: TokenSet = TokenSet::new(&[
	Token::Fn,
	Token::Struct,
	Token::Enum,
	Token::Interface,
	Token::Impl,
]);

pub(crate) const MEMBER_RECOVERY: TokenSet = TokenSet::new(&[
	Token::Fn, 
	Token::RBrace
]);