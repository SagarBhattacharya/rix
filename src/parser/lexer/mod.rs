#[cfg(test)]
mod tests;

use enumset::EnumSetType;
use logos::{Lexer, Logos};

#[derive(Logos, Debug, Clone, Copy, PartialEq)]
#[logos(skip r"[ \t\r\n\f]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
#[logos(skip r"/\*([^*]|\*+[^*/])*\*+/")]
pub enum Token {
	// Keywords
	#[token("var")]
	Var,
	#[token("final")]
	Final,
	#[token("fn")]
	Fn,
	#[token("struct")]
	Struct,
	#[token("enum")]
	Enum,
	#[token("interface")]
	Interface,
	#[token("impl")]
	Impl,
	#[token("self")]
	SelfLower,
	#[token("move")]
	Move,
	#[token("if")]
	If,
	#[token("else")]
	Else,
	#[token("while")]
	While,
	#[token("for")]
	For,
	#[token("in")]
	In,
	#[token("break")]
	Break,
	#[token("continue")]
	Continue,
	#[token("return")]
	Return,
	#[token("match")]
	Match,
	#[token("throws")]
	Throws,
	#[token("pub")]
	Pub,
	#[token("import")]
	Import,
	#[token("as")]
	As,

	// Literals & Identifiers
	#[token("true")]
	True,
	#[token("false")]
	False,
	#[regex(r"[0-9][0-9_]*", parse_int)]
	Int(i64),
	#[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*", parse_float)]
	Float(f64),
	#[token("\"", lex_string)]
	Str,
	#[token("_", priority = 3)]
	Underscore,
	#[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")]
	Ident,

	// Delimiters & Punctuation
	#[token("(")]
	LParen,
	#[token(")")]
	RParen,
	#[token("{")]
	LBrace,
	#[token("}")]
	RBrace,
	#[token("[")]
	LBracket,
	#[token("]")]
	RBracket,
	#[token(",")]
	Comma,
	#[token("::")]
	ColonColon,
	#[token(":")]
	Colon,
	#[token(";")]
	Semi,
	#[token("..")]
	DotDot,
	#[token(".")]
	Dot,
	#[token("->")]
	Arrow,
	#[token("=>")]
	FatArrow,
	#[token("?")]
	Question,

	// Operators
	#[token("=")]
	Eq,
	#[token("+=")]
	PlusEq,
	#[token("-=")]
	MinusEq,
	#[token("*=")]
	StarEq,
	#[token("/=")]
	SlashEq,
	#[token("==")]
	EqEq,
	#[token("!=")]
	BangEq,
	#[token("<=")]
	LtEq,
	#[token("<")]
	Lt,
	#[token(">=")]
	GtEq,
	#[token(">")]
	Gt,
	#[token("&&")]
	AndAnd,
	#[token("||")]
	OrOr,
	#[token("!")]
	Bang,
	#[token("+")]
	Plus,
	#[token("-")]
	Minus,
	#[token("*")]
	Star,
	#[token("/")]
	Slash,
	#[token("%")]
	Percent,

	Eof,
}

fn parse_int(lex: &mut Lexer<'_, Token>) -> Option<i64> {
	lex.slice().replace('_', "").parse().ok()
}

fn parse_float(lex: &mut Lexer<'_, Token>) -> Option<f64> {
	lex.slice().replace('_', "").parse().ok()
}

pub(crate) fn scan_interpolation_brace(bytes: &[u8], start: usize) -> Option<usize> {
	let mut depth = 1usize;
	let mut i = start;

	while i < bytes.len() {
		match bytes[i] {
			b'\\' => i += 2,
			b'"' => i = scan_quoted_string(bytes, i)?,
			b'{' => {
				depth += 1;
				i += 1;
			}
			b'}' => {
				depth -= 1;
				if depth == 0 {
					return Some(i);
				}
				i += 1;
			}
			_ => i += 1,
		}
	}

	None
}

fn scan_quoted_string(bytes: &[u8], start: usize) -> Option<usize> {
	let mut i = start + 1;

	while i < bytes.len() {
		match bytes[i] {
			b'\\' => i += 2,
			b'"' => return Some(i + 1),
			b'$' if bytes.get(i + 1) == Some(&b'{') => {
				let close = scan_interpolation_brace(bytes, i + 2)?;
				i = close + 1;
			}
			_ => i += 1,
		}
	}

	None
}

fn lex_string(lex: &mut Lexer<'_, Token>) -> bool {
	let bytes = lex.remainder().as_bytes();
	let mut i = 0usize;

	while i < bytes.len() {
		match bytes[i] {
			b'\\' => i += 2,
			b'"' => {
				lex.bump(i + 1);
				return true;
			}
			b'$' if bytes.get(i + 1) == Some(&b'{') => {
				let Some(close) = scan_interpolation_brace(bytes, i + 2) else {
					lex.bump(bytes.len());
					return true;
				};
				i = close + 1;
			}
			_ => i += 1,
		}
	}

	lex.bump(bytes.len());
	true
}

/// Fieldless token discriminant suitable for `EnumSet<TokenKind>` bitmasks.
#[derive(EnumSetType, Debug)]
pub enum TokenKind {
	Var,
	Final,
	Fn,
	Struct,
	Enum,
	Interface,
	Impl,
	SelfLower,
	Move,
	If,
	Else,
	While,
	For,
	In,
	Break,
	Continue,
	Return,
	Match,
	Throws,
	Pub,
	Import,
	As,
	True,
	False,
	Int,
	Float,
	Str,
	Underscore,
	Ident,
	LParen,
	RParen,
	LBrace,
	RBrace,
	LBracket,
	RBracket,
	Comma,
	ColonColon,
	Colon,
	Semi,
	DotDot,
	Dot,
	Arrow,
	FatArrow,
	Question,
	Eq,
	PlusEq,
	MinusEq,
	StarEq,
	SlashEq,
	EqEq,
	BangEq,
	LtEq,
	Lt,
	GtEq,
	Gt,
	AndAnd,
	OrOr,
	Bang,
	Plus,
	Minus,
	Star,
	Slash,
	Percent,
	Eof,
}

impl Token {
	#[inline]
	pub const fn kind(self) -> TokenKind {
		match self {
			Self::Var => TokenKind::Var,
			Self::Final => TokenKind::Final,
			Self::Fn => TokenKind::Fn,
			Self::Struct => TokenKind::Struct,
			Self::Enum => TokenKind::Enum,
			Self::Interface => TokenKind::Interface,
			Self::Impl => TokenKind::Impl,
			Self::SelfLower => TokenKind::SelfLower,
			Self::Move => TokenKind::Move,
			Self::If => TokenKind::If,
			Self::Else => TokenKind::Else,
			Self::While => TokenKind::While,
			Self::For => TokenKind::For,
			Self::In => TokenKind::In,
			Self::Break => TokenKind::Break,
			Self::Continue => TokenKind::Continue,
			Self::Return => TokenKind::Return,
			Self::Match => TokenKind::Match,
			Self::True => TokenKind::True,
			Self::False => TokenKind::False,
			Self::Int(_) => TokenKind::Int,
			Self::Float(_) => TokenKind::Float,
			Self::Str => TokenKind::Str,
			Self::Underscore => TokenKind::Underscore,
			Self::Ident => TokenKind::Ident,
			Self::LParen => TokenKind::LParen,
			Self::RParen => TokenKind::RParen,
			Self::LBrace => TokenKind::LBrace,
			Self::RBrace => TokenKind::RBrace,
			Self::LBracket => TokenKind::LBracket,
			Self::RBracket => TokenKind::RBracket,
			Self::Comma => TokenKind::Comma,
			Self::ColonColon => TokenKind::ColonColon,
			Self::Colon => TokenKind::Colon,
			Self::Semi => TokenKind::Semi,
			Self::DotDot => TokenKind::DotDot,
			Self::Dot => TokenKind::Dot,
			Self::Arrow => TokenKind::Arrow,
			Self::FatArrow => TokenKind::FatArrow,
			Self::Question => TokenKind::Question,
			Self::Eq => TokenKind::Eq,
			Self::PlusEq => TokenKind::PlusEq,
			Self::MinusEq => TokenKind::MinusEq,
			Self::StarEq => TokenKind::StarEq,
			Self::SlashEq => TokenKind::SlashEq,
			Self::EqEq => TokenKind::EqEq,
			Self::BangEq => TokenKind::BangEq,
			Self::LtEq => TokenKind::LtEq,
			Self::Lt => TokenKind::Lt,
			Self::GtEq => TokenKind::GtEq,
			Self::Gt => TokenKind::Gt,
			Self::AndAnd => TokenKind::AndAnd,
			Self::OrOr => TokenKind::OrOr,
			Self::Bang => TokenKind::Bang,
			Self::Plus => TokenKind::Plus,
			Self::Minus => TokenKind::Minus,
			Self::Star => TokenKind::Star,
			Self::Slash => TokenKind::Slash,
			Self::Percent => TokenKind::Percent,
			Self::Eof => TokenKind::Eof,
			Self::Throws => TokenKind::Throws,
			Self::Pub => TokenKind::Pub,
			Self::Import => TokenKind::Import,
			Self::As => TokenKind::As,
		}
	}
}
