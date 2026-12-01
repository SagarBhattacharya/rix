use crate::diagnostics::ParseError;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::Span;
use crate::parser::frontend::lexer::Token;

pub enum Literal {
	Int(i64),
	Float(f64),
	Bool(bool),
	Str(String),
}

pub struct LiteralParser;

impl LiteralParser {
	/// Parses a literal, returning `None` when the current token is not one.
	///
	/// A malformed string consumes its token, emits a diagnostic, and returns
	/// `Err(())`.
	pub fn parse(
		ctx: &mut ParseContext,
	) -> Result<Option<(Literal, Span)>, ()> {
		let literal = match ctx.curr() {
			Token::Int(value) => Literal::Int(value),
			Token::Float(value) => Literal::Float(value),
			Token::True => Literal::Bool(true),
			Token::False => Literal::Bool(false),

			Token::Str => {
				let token = ctx.cursor.bump();
				let raw = ctx.cursor.slice(token.span);

				if !Self::is_terminated(raw) {
					ctx.diag.emit(ParseError::UnterminatedString {
						span: token.span,
					});
					return Err(());
				}

				return Ok(Some((
					Literal::Str(Self::unescape(&raw[1..raw.len() - 1])),
					token.span,
				)));
			}

			_ => return Ok(None),
		};

		let token = ctx.cursor.bump();
		Ok(Some((literal, token.span)))
	}

	/// Checks whether the final quote is an unescaped closing quote.
	pub fn is_terminated(raw: &str) -> bool {
		let Some(inner) = raw
			.strip_prefix('"')
			.and_then(|s| s.strip_suffix('"'))
		else {
			return false;
		};

		let trailing_backslashes = inner
			.as_bytes()
			.iter()
			.rev()
			.take_while(|&&byte| byte == b'\\')
			.count();

		trailing_backslashes % 2 == 0
	}

	pub fn unescape(s: &str) -> String {
		let mut out = String::with_capacity(s.len());
		let mut chars = s.chars();

		while let Some(c) = chars.next() {
			if c != '\\' {
				out.push(c);
				continue;
			}

			match chars.next() {
				Some('n') => out.push('\n'),
				Some('r') => out.push('\r'),
				Some('t') => out.push('\t'),
				Some('\\') => out.push('\\'),
				Some('"') => out.push('"'),
				Some('$') => out.push('$'),
				Some('0') => out.push('\0'),
				Some(other) => {
					out.push('\\');
					out.push(other);
				}
				None => out.push('\\'),
			}
		}

		out
	}
}