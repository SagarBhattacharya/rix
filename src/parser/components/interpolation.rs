use crate::diagnostics::ParseError;
use crate::parser::components::expression::ExprParser;
use crate::parser::components::{Literal, LiteralParser};
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{BinaryOp, ExprId, ExprKind, Span};
use crate::parser::frontend::lexer::{scan_interpolation_brace, Token};

pub struct InterpolationParser;

impl InterpolationParser {
	/// Parses `"..."` and desugars `$ident` / `${expr}` segments into `+` concatenations
	/// while preserving exact byte offsets for interpolated expressions and diagnostics.
	pub fn parse(ctx: &mut ParseContext) -> Result<ExprId, ()> {
		let lit_span = ctx.cursor.bump().span;
		let raw = ctx.cursor.slice(lit_span);
		if !LiteralParser::is_terminated(raw) {
			ctx.diag.emit(ParseError::UnterminatedString {
				span: lit_span,
			});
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
				Self::flush_text_part(ctx, &mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = Self::parse_interp_hole(ctx, inner, base, i, lit_span.end)?;
				parts.push(expr);
				i = next_i;
				chunk_start = i as u32;
				continue;
			}

			if bytes[i] == b'$' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
				Self::flush_text_part(ctx, &mut parts, &mut text_buf, base, chunk_start, i as u32);
				let (expr, next_i) = Self::parse_interp_ident(ctx, inner, base, i);
				parts.push(expr);
				i = next_i;
				chunk_start = i as u32;
				continue;
			}

			let ch = inner[i..].chars().next().unwrap();
			text_buf.push(ch);
			i += ch.len_utf8();
		}

		Self::flush_text_part(
			ctx, 
			&mut parts, 
			&mut text_buf, 
			base, 
			chunk_start, 
			bytes.len() as u32
		);
		Ok(Self::join_concat_parts(ctx, parts, lit_span))
	}

	fn flush_text_part(
		ctx: &mut ParseContext,
		parts: &mut Vec<ExprId>,
		buf: &mut String,
		base: u32,
		start: u32,
		end: u32,
	) {
		if !buf.is_empty() || parts.is_empty() {
			let id = ctx.ast.alloc_expr(
				ExprKind::Str(LiteralParser::unescape(buf)),
				Span::new(base + start, base + end),
			);
			parts.push(id);
			buf.clear();
		}
	}

	fn parse_interp_hole(
		ctx: &mut ParseContext,
		inner: &str,
		base: u32,
		dollar_idx: usize,
		lit_end: u32,
	) -> Result<(ExprId, usize), ()> {
		let expr_start = dollar_idx + 2;
		let Some(close_idx) = scan_interpolation_brace(inner.as_bytes(), expr_start) else {
			ctx.diag.emit(ParseError::UnclosedInterpolation {
				span: Span::new(base + dollar_idx as u32, lit_end),
			});
			return Err(());
		};

		let expr_src = &inner[expr_start..close_idx];
		let mut sub_parser = ParseContext::with_offset(
			expr_src,
			base + expr_start as u32,
			ctx.ast,
			ctx.interner,
			ctx.diag,
		);

		let expr = ExprParser::parse(&mut sub_parser, true)?;
		if !sub_parser.at(Token::Eof) {
			sub_parser.diag
				.emit(ParseError::TrailingInterpolationTokens {
					span: sub_parser.cursor.span(),
				});
			return Err(());
		}

		Ok((expr, close_idx + 1))
	}

	fn parse_interp_ident(
		ctx: &mut ParseContext,
		inner: &str,
		base: u32,
		dollar_idx: usize
	) -> (ExprId, usize) {
		let bytes = inner.as_bytes();
		let id_start = dollar_idx + 1;
		let end = (id_start + 1..bytes.len())
			.find(|&idx| !is_ident_continue(bytes[idx]))
			.unwrap_or(bytes.len());

		let sym = ctx.intern(&inner[id_start..end]);
		let id = ctx.ast.alloc_expr(
			ExprKind::Ident(sym),
			Span::new(base + dollar_idx as u32, base + end as u32),
		);
		(id, end)
	}

	fn join_concat_parts(
		ctx: &mut ParseContext,
		parts: Vec<ExprId>,
		fallback_span: Span
	) -> ExprId {
		let mut iter = parts.into_iter();
		let Some(mut acc) = iter.next() else {
			return ctx.ast.alloc_expr(ExprKind::Str(String::new()), fallback_span);
		};

		for next in iter {
			let span = ctx.ast[acc].span.merge(ctx.ast[next].span);
			acc = ctx.ast.alloc_expr(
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

#[inline]
fn is_ident_start(b: u8) -> bool {
	b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
	b.is_ascii_alphanumeric() || b == b'_'
}