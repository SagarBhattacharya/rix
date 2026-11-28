use crate::errors::ParseError;
use crate::frontend::ast::{BinaryOp, ExprId, ExprKind, Span};
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::shared::unescape_literal;

impl Parser<'_, '_> {
	/// Parses `"..."` and desugars `$ident` / `${expr}` segments into `+` concatenations
	/// while preserving exact byte offsets for interpolated expressions and diagnostics.
	pub(crate) fn parse_string_expr(&mut self) -> Result<ExprId, ()> {
		let lit_span = self.bump().span;
		let raw = self.slice(lit_span);
		if raw.len() < 2 || !raw.ends_with('"') {
			self
				.diag
				.emit(ParseError::UnclosedInterpolation { span: lit_span });
			return Err(());
		}

		let inner = &raw[1..raw.len() - 1];
		let base = lit_span.start + 1;
		let bytes = inner.as_bytes();

		let mut parts = Vec::new();
		let mut text_buf = String::new();
		let mut chunk_start = 0u32;
		let mut i = 0usize;

		while i < bytes.len() {
			if bytes[i] == b'\\' && i + 1 < bytes.len() {
				let ch = inner[i + 1..].chars().next().unwrap();
				text_buf.push('\\');
				text_buf.push(ch);
				i += 1 + ch.len_utf8();
				continue;
			}

			if bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'{') {
				self.flush_text_part(&mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = self.parse_interp_hole(inner, base, i, lit_span.end)?;
				parts.push(expr);
				i = next_i;
				chunk_start = i as u32;
				continue;
			}

			if bytes[i] == b'$' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
				self.flush_text_part(&mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = self.parse_interp_ident(inner, base, i);
				parts.push(expr);
				i = next_i;
				chunk_start = i as u32;
				continue;
			}

			let ch = inner[i..].chars().next().unwrap();
			text_buf.push(ch);
			i += ch.len_utf8();
		}

		if !text_buf.is_empty() || parts.is_empty() {
			self.flush_text_part(
				&mut parts,
				&mut text_buf,
				base,
				chunk_start,
				bytes.len() as u32,
			);
		}

		Ok(self.join_concat_parts(parts, lit_span))
	}

	fn parse_interp_hole(
		&mut self,
		inner: &str,
		base: u32,
		dollar_idx: usize,
		lit_end: u32,
	) -> Result<(ExprId, usize), ()> {
		let expr_start = dollar_idx + 2;
		let Some(close_idx) = scan_interpolated_brace(inner.as_bytes(), expr_start) else {
			self.diag.emit(ParseError::UnclosedInterpolation {
				span: Span::new(base + dollar_idx as u32, lit_end),
			});
			return Err(());
		};

		let expr_src = &inner[expr_start..close_idx];
		let mut sub_parser =
			Parser::with_offset(expr_src, base + expr_start as u32, self.ast, self.diag);

		let expr = sub_parser.parse_expr()?;
		if !sub_parser.at(crate::frontend::lexer::Token::Eof) {
			sub_parser
				.diag
				.emit(ParseError::TrailingInterpolationTokens {
					span: sub_parser.span(),
				});
			return Err(());
		}

		Ok((expr, close_idx + 1))
	}

	fn flush_text_part(
		&mut self,
		parts: &mut Vec<ExprId>,
		buf: &mut String,
		base: u32,
		start: u32,
		end: u32,
	) {
		if !buf.is_empty() || parts.is_empty() {
			let id = self.alloc_expr(
				ExprKind::Str(unescape_literal(buf)),
				Span::new(base + start, base + end),
			);
			parts.push(id);
			buf.clear();
		}
	}

	fn parse_interp_ident(&mut self, inner: &str, base: u32, dollar_idx: usize) -> (ExprId, usize) {
		let bytes = inner.as_bytes();
		let id_start = dollar_idx + 1;
		let end = (id_start + 1..bytes.len())
			.find(|&idx| !is_ident_continue(bytes[idx]))
			.unwrap_or(bytes.len());

		let sym = self.intern(&inner[id_start..end]);
		let id = self.alloc_expr(
			ExprKind::Ident(sym),
			Span::new(base + dollar_idx as u32, base + end as u32),
		);
		(id, end)
	}

	fn join_concat_parts(&mut self, parts: Vec<ExprId>, fallback_span: Span) -> ExprId {
		let mut iter = parts.into_iter();
		let Some(mut acc) = iter.next() else {
			return self.alloc_expr(ExprKind::Str(String::new()), fallback_span);
		};

		for next in iter {
			let span = self.ast[acc].span.merge(self.ast[next].span);
			acc = self.alloc_expr(
				ExprKind::Binary {
					lhs: acc,
					op: BinaryOp::Add,
					rhs: next,
				},
				span,
			);
		}
		acc
	}
}

/// Finds the matching `}` for `${...}` starting at `start`, accounting for nested braces
/// and quoted sub-strings. Returns the byte index of `}` inside `bytes`.
fn scan_interpolated_brace(bytes: &[u8], start: usize) -> Option<usize> {
	let mut iter = bytes.iter().enumerate().skip(start);
	let mut depth = 1usize;

	while let Some((j, &b)) = iter.next() {
		match b {
			b'"' => {
				while let Some((_, &c)) = iter.next() {
					if c == b'\\' {
						iter.next();
					} else if c == b'"' {
						break;
					}
				}
			}
			b'{' => depth += 1,
			b'}' => {
				depth -= 1;
				if depth == 0 {
					return Some(j);
				}
			}
			_ => {}
		}
	}
	None
}

#[inline]
fn is_ident_start(b: u8) -> bool {
	b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
	b.is_ascii_alphanumeric() || b == b'_'
}
