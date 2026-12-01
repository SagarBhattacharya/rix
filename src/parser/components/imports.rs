use crate::diagnostics::ParseError;
use crate::parser::components::{CollectionParser, Literal, LiteralParser};
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{ImportDecl, ImportItem, ImportKind, ItemId, ItemKind, Span};
use crate::parser::frontend::lexer::Token;

pub struct ImportParser;

impl ImportParser {
	/// `ImportDecl = "import" ( STRING [ "as" IDENT ] | "{" ImportItemList "}" "from" STRING ) ";" ;`
	pub fn parse(ctx: &mut ParseContext) -> Result<ItemId, ()> {
		let start = ctx.expect(Token::Import, "expected `import`")?.span;

		let (kind, path, path_span) = if ctx.cursor.eat(Token::LBrace) {
			let imports = CollectionParser::parse_delimited(
				ctx,
				Token::RBrace,
				"expected `}` after import items",
				Self::parse_import_item,
			)?;

			if !ctx.at(Token::Ident) || ctx.curr_slice() != "from" {
				ctx.error_here("expected `from` after `{ ... }` in import");
				return Err(());
			}

			ctx.cursor.bump();
			let (path, path_span) = Self::parse_import_path(ctx)?;

			(ImportKind::Named(imports.items), path, path_span)
		} else {

			let (path, path_span) = Self::parse_import_path(ctx)?;
			let alias = if ctx.cursor.eat(Token::As) {
				Some(ctx.expect_ident("expected alias identifier after `as`")?.0)
			} else {
				let default_name = path.rsplit('/').next().unwrap_or(&path);
				if !default_name.is_empty() {
					ctx.intern(default_name);
				}
				None
			};

			(ImportKind::Module { alias }, path, path_span)
		};

		let semi = ctx.expect(Token::Semi, "expected `;` after import")?;
		let span = start.merge(semi.span);
		Ok(ctx.ast.alloc_item(
			false,
			ItemKind::Import(ImportDecl {
				path, path_span, kind, span,
			}),
			span,
		))
	}

	fn parse_import_item(ctx: &mut ParseContext) -> Result<ImportItem, ()> {
		let (name, name_span) = ctx.expect_ident("expected imported symbol name")?;

		let (alias, end) = if ctx.cursor.eat(Token::As) {
			let (alias_sym, alias_span) = ctx.expect_ident(
				"expected alias identifier after `as`"
			)?;
			(Some(alias_sym), alias_span.end)
		} else {
			(None, name_span.end)
		};

		Ok(ImportItem {
			name,
			alias,
			span: Span::new(name_span.start, end),
		})
	}

	fn parse_import_path(
		ctx: &mut ParseContext,
	) -> Result<(String, Span), ()> {
		if !ctx.at(Token::Str) {
			ctx.error_here("expected string literal module path");
			return Err(());
		}

		let Some((Literal::Str(path), span)) = LiteralParser::parse(ctx)? else {
			ctx.error_here("expected string literal module path");
			return Err(());
		};

		if path.ends_with(".rix") {
			ctx.diag.emit(ParseError::ExplicitRixExtension { span });
		}

		Ok((path, span))
	}
}