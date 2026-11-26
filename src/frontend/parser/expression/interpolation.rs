use crate::frontend::ast::{BinaryOp, Expr, ExprKind, Span};
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::shared::unescape_literal;

impl<'src> Parser<'src> {
	/// Parses `"..."` and desugars `$ident` / `${expr}` segments into `+` concatenations
	/// while preserving exact byte offsets for interpolated expressions and diagnostics.
	pub(crate) fn parse_string_expr(&mut self) -> Result<Expr, ()> {
		let lit_span = self.bump().span;
		let raw = self.slice(lit_span);
		if raw.len() < 2 || !raw.ends_with('"') {
			self.error_at("unclosed `${` in string interpolation", lit_span);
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
				flush_text_part(&mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = self.parse_interp_hole(inner, base, i, lit_span.end)?;
				parts.push(expr);
				i = next_i;
				chunk_start = i as u32;
				continue;
			}

			if bytes[i] == b'$' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
				flush_text_part(&mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = parse_interp_ident(inner, base, i);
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
			flush_text_part(&mut parts, &mut text_buf, base, chunk_start, bytes.len() as u32);
		}

		Ok(join_concat_parts(parts, lit_span))
	}

	fn parse_interp_hole(
		&mut self,
		inner: &str,
		base: u32,
		dollar_idx: usize,
		lit_end: u32,
	) -> Result<(Expr, usize), ()> {
		let expr_start = dollar_idx + 2;
		let Some(close_idx) = scan_interpolated_brace(inner.as_bytes(), expr_start) else {
			self.error_at(
				"unclosed `${` in string interpolation",
				Span::new(base + dollar_idx as u32, lit_end),
			);
			return Err(());
		};

		let expr_src = &inner[expr_start..close_idx];
		let mut sub_parser = Parser::with_offset(expr_src, base + expr_start as u32);
		let sub_expr = sub_parser.parse_expr();

		let has_errors = !sub_parser.errors.is_empty();
		self.errors.extend(sub_parser.errors);
		if has_errors {
			return Err(());
		}

		Ok((sub_expr?, close_idx + 1))
	}
}

fn flush_text_part(parts: &mut Vec<Expr>, buf: &mut String, base: u32, start: u32, end: u32) {
	if !buf.is_empty() || parts.is_empty() {
		parts.push(Expr {
			kind: ExprKind::Str(unescape_literal(buf)),
			span: Span::new(base + start, base + end),
		});
		buf.clear();
	}
}

fn parse_interp_ident(inner: &str, base: u32, dollar_idx: usize) -> (Expr, usize) {
	let bytes = inner.as_bytes();
	let id_start = dollar_idx + 1;
	let end = (id_start + 1..bytes.len())
		.find(|&idx| !is_ident_continue(bytes[idx]))
		.unwrap_or(bytes.len());

	let expr = Expr {
		kind: ExprKind::Ident(inner[id_start..end].to_string()),
		span: Span::new(base + dollar_idx as u32, base + end as u32),
	};
	(expr, end)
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

fn join_concat_parts(parts: Vec<Expr>, fallback_span: Span) -> Expr {
	parts
		.into_iter()
		.reduce(|acc, next| {
			let span = acc.span.merge(next.span);
			Expr {
				kind: ExprKind::Binary {
					lhs: Box::new(acc),
					op: BinaryOp::Add,
					rhs: Box::new(next),
				},
				span,
			}
		})
		.unwrap_or(Expr {
			kind: ExprKind::Str(String::new()),
			span: fallback_span,
		})
}

#[inline]
fn is_ident_start(b: u8) -> bool {
	b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
	b.is_ascii_alphanumeric() || b == b'_'
}