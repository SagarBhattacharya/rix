use crate::parser::frontend::ast::Span;
use crate::parser::frontend::lexer::Token;

/// A token together with its source location.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SpannedToken {
	pub kind: Token,
	pub span: Span,
}

/// Owns the token stream and tracks the current source position.
#[derive(Debug)]
pub(crate) struct Cursor<'src> {
	source: &'src str,
	base_offset: u32,
	tokens: Vec<SpannedToken>,
	position: usize,
}

impl<'src> Cursor<'src> {
	pub(crate) fn new(
		source: &'src str,
		base_offset: u32,
		tokens: Vec<SpannedToken>,
	) -> Self {
		debug_assert!(
			tokens.last().is_some_and(|token| token.kind == Token::Eof),
			"token stream must end with EOF"
		);

		Self {
			source,
			base_offset,
			tokens,
			position: 0,
		}
	}

	/// Returns the current token without consuming it.
	#[inline]
	pub(crate) fn current(&self) -> Token {
		self.tokens[self.position].kind
	}

	/// Returns a token at an offset from the current position.
	///
	/// `peek(0)` is the current token. Out-of-range lookahead returns EOF.
	#[inline]
	pub(crate) fn peek(&self, offset: usize) -> Token {
		self.tokens
			.get(self.position.saturating_add(offset))
			.or_else(|| self.tokens.last())
			.expect("token stream must contain EOF")
			.kind
	}

	#[inline]
	pub(crate) fn position(&self) -> usize {
		self.position
	}

	#[inline]
	pub(crate) fn token_count(&self) -> usize {
		self.tokens.len()
	}

	#[inline]
	pub(crate) fn span(&self) -> Span {
		self.tokens[self.position].span
	}

	#[inline]
	pub(crate) fn prev_span(&self) -> Span {
		if self.position > 0 {
			self.tokens[self.position - 1].span
		} else {
			Span::new(self.base_offset, self.base_offset)
		}
	}

	/// Returns the source text corresponding to an absolute source span.
	#[inline]
	pub(crate) fn slice(&self, span: Span) -> &'src str {
		let start = (span.start - self.base_offset) as usize;
		let end = (span.end - self.base_offset) as usize;
		&self.source[start..end]
	}

	/// Consumes and returns the current token.
	///
	/// EOF is stable and is never consumed.
	#[inline]
	pub(crate) fn bump(&mut self) -> SpannedToken {
		let token = self.tokens[self.position];
		if token.kind != Token::Eof {
			self.position += 1;
		}
		token
	}

	#[inline]
	pub(crate) fn eat(&mut self, expected: Token) -> bool {
		if self.current() == expected {
			self.bump();
			true
		} else {
			false
		}
	}
}
