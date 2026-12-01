use crate::parser::components::imports::ImportParser;
use crate::parser::components::{CollectionParser, TypeParser};
use crate::parser::components::function::FunctionParser;
use crate::parser::engine::ParseContext;
use crate::parser::engine::recovery::{RecoveryMode, ITEM_RECOVERY, MEMBER_RECOVERY};
use crate::parser::frontend::ast::*;
use crate::parser::frontend::lexer::Token;

pub struct ItemParser;

impl ItemParser {
	/// `Item = ImportDecl | [ "pub" ] ( FnDecl | StructDecl | EnumDecl | InterfaceDecl ) | ImplBlock ;`
	pub fn parse(ctx: &mut ParseContext) -> ItemId {
		let start_pos = ctx.cursor.position();
		let start = ctx.cursor.span().start;

		if ctx.at(Token::Import) {
			return ImportParser::parse(ctx).unwrap_or_else(|()| {
				ctx.recover_from(start_pos, ITEM_RECOVERY, RecoveryMode::ConsumeSemicolon);
				let end = ctx.cursor.prev_span().end.max(start);
				ctx.ast.alloc_item(false, ItemKind::Error, Span::new(start, end))
			});
		}

		let is_pub = ctx.cursor.eat(Token::Pub);
		let res = match ctx.curr() {
			Token::Fn => FunctionParser::parse_fn_decl(ctx).map(|mut f| {
				f.is_pub = is_pub;
				let span = Span::new(start, f.span.end);
				ctx.ast.alloc_item(is_pub, ItemKind::Fn(f), span)
			}),
			Token::Struct => Self::parse_struct_decl(ctx).map(|s| {
				let span = Span::new(start, s.span.end);
				ctx.ast.alloc_item(is_pub, ItemKind::Struct(s), span)
			}),
			Token::Enum => Self::parse_enum_decl(ctx).map(|e| {
				let span = Span::new(start, e.span.end);
				ctx.ast.alloc_item(is_pub, ItemKind::Enum(e), span)
			}),
			Token::Interface => Self::parse_interface_decl(ctx).map(|t| {
				let span = Span::new(start, t.span.end);
				ctx.ast.alloc_item(is_pub, ItemKind::Interface(t), span)
			}),
			Token::Impl if !is_pub => Self::parse_impl_block(ctx).map(|i| {
				let span = i.span;
				ctx.ast.alloc_item(false, ItemKind::Impl(i), span)
			}),
			_ => {
				if is_pub {
					ctx.error_here(
						"expected `fn`, `struct`, `enum`, \
						or `interface` after `pub`"
					);
				} else {
					ctx.error_here(
						"expected top-level declaration (`import`, \
						`fn`, `struct`, `enum`, `interface`, or `impl`)",
					);
				}
				Err(())
			}
		};

		res.unwrap_or_else(|()| {
			ctx.recover_from(start_pos, ITEM_RECOVERY, RecoveryMode::Preserve);
			let end = ctx.cursor.prev_span().end.max(start);
			ctx.ast.alloc_item(false, ItemKind::Error, Span::new(start, end))
		})
	}

	/// `StructDecl = "struct" IDENT [ TypeParams ] "{" [ FieldList ] "}" ;`
	fn parse_struct_decl(ctx: &mut ParseContext) -> Result<StructDecl, ()> {
		let start = ctx.expect(Token::Struct, "expected `struct`")?.span.start;
		let (name, _) = ctx.expect_ident("expected struct name")?;
		let type_params = TypeParser::parse_type_params(ctx)?;

		ctx.expect(Token::LBrace, "expected `{` after struct name")?;

		let fields = CollectionParser::parse_delimited(
			ctx,
			Token::RBrace,
			"expected `}` after struct fields",
			Self::parse_field_def,
		)?;

		Ok(StructDecl {
			name,
			type_params,
			fields: fields.items,
			span: Span::new(start, fields.end),
		})
	}

	/// `FieldDef = IDENT ":" Type ;`
	fn parse_field_def(ctx: &mut ParseContext) -> Result<FieldDef, ()> {
		let (name, name_span) = ctx.expect_ident("expected field name")?;
		ctx.expect(Token::Colon, "expected `:` after field name")?;
		let type_ann = TypeParser::parse_type_ann(ctx)?;
		let span = name_span.merge(type_ann.span);

		Ok(FieldDef { name, type_ann, span })
	}

	/// `EnumDecl = "enum" IDENT [ TypeParams ] "{" [ VariantList ] "}" ;`
	fn parse_enum_decl(ctx: &mut ParseContext) -> Result<EnumDecl, ()> {
		let start = ctx.expect(Token::Enum, "expected `enum`")?.span.start;
		let (name, _) = ctx.expect_ident("expected enum name")?;
		let type_params = TypeParser::parse_type_params(ctx)?;

		ctx.expect(Token::LBrace, "expected `{` after enum name")?;

		let variants = CollectionParser::parse_delimited(
			ctx,
			Token::RBrace,
			"expected `}` after enum variants",
			Self::parse_variant_def,
		)?;

		Ok(EnumDecl {
			name,
			type_params,
			variants: variants.items,
			span: Span::new(start, variants.end),
		})
	}

	/// `VariantDef = IDENT [ "(" [ TypeList ] ")" | "{" [ FieldList ] "}" ] ;`
	fn parse_variant_def(ctx: &mut ParseContext) -> Result<VariantDef, ()> {
		let (name, name_span) = ctx.expect_ident("expected variant name")?;

		if ctx.cursor.eat(Token::LParen) {
			let types = CollectionParser::parse_delimited(
				ctx,
				Token::RParen,
				"expected `)` after variant types",
				TypeParser::parse_type_ann
			)?;

			return Ok(VariantDef {
				name,
				kind: VariantKind::Tuple(types.items),
				span: Span::new(name_span.start, types.end),
			});
		}

		if ctx.cursor.eat(Token::LBrace) {
			let fields = CollectionParser::parse_delimited(
				ctx,
				Token::RBrace,
				"expected `}` after variant fields",
				Self::parse_field_def,
			)?;

			return Ok(VariantDef {
				name,
				kind: VariantKind::Struct(fields.items),
				span: Span::new(name_span.start, fields.end),
			});
		}

		Ok(VariantDef {
			name,
			kind: VariantKind::Unit,
			span: name_span,
		})
	}

	/// `InterfaceDecl = "interface" IDENT [ TypeParams ] "{" { FnSig } "}" ;`
	fn parse_interface_decl(ctx: &mut ParseContext) -> Result<InterfaceDecl, ()> {
		let start = ctx.expect(Token::Interface, "expected `interface`")?.span;
		let (name, _) = ctx.expect_ident("expected interface name")?;
		let type_params = TypeParser::parse_type_params(ctx)?;

		ctx.expect(Token::LBrace, "expected `{` after interface name")?;

		let (methods, close) = Self::parse_member_list(
			ctx,
			"expected `}` after interface methods",
			RecoveryMode::ConsumeSemicolon,
			FunctionParser::parse_fn_sig,
		)?;

		Ok(InterfaceDecl {
			name,
			type_params,
			methods,
			span: start.merge(close),
		})
	}

	/// `ImplBlock = "impl" [ TypeParams ] IDENT [ "for" IDENT ] [ "<" TypeList ">" ] "{" { FnDecl } "}" ;`
	fn parse_impl_block(ctx: &mut ParseContext) -> Result<ImplBlock, ()> {
		let start = ctx.expect(Token::Impl, "expected `impl`")?.span;
		let type_params = TypeParser::parse_type_params(ctx)?;
		let (first_name, _) = ctx.expect_ident(
			"expected type or interface name after `impl`"
		)?;

		let (iname, target, tt_args) = if ctx.cursor.eat(Token::For) {
			let (target, _) = ctx.expect_ident(
				"expected target type after `for`"
			)?;

			let tt_args = if ctx.at(Token::Lt) {
				TypeParser::parse_type_args(ctx)?.items
			} else {
				Vec::new()
			};

			(Some(first_name), target, tt_args)
		} else {
			let target_type_args = if ctx.at(Token::Lt) {
				TypeParser::parse_type_args(ctx)?.items
			} else {
				Vec::new()
			};

			(None, first_name, target_type_args)
		};

		ctx.expect(Token::LBrace, "expected `{` after impl header")?;

		let (methods, close) = Self::parse_member_list(
			ctx,
			"expected `}` after impl methods",
			RecoveryMode::Preserve,
			FunctionParser::parse_fn_decl,
		)?;

		Ok(ImplBlock {
			type_params,
			interface_name: iname,
			target_type: target,
			target_type_args: tt_args,
			methods,
			span: start.merge(close),
		})
	}

	fn parse_member_list<T, F>(
		ctx: &mut ParseContext,
		close_msg: &'static str,
		recovery_mode: RecoveryMode,
		mut parse_member: F,
	) -> Result<(Vec<T>, Span), ()>
	where
		F: FnMut(&mut ParseContext) -> Result<T, ()>,
	{
		let mut members = Vec::new();
		while !ctx.at(Token::RBrace) && !ctx.at(Token::Eof) {
			let member_pos = ctx.cursor.position();

			match parse_member(ctx) {
				Ok(m) => members.push(m),
				Err(()) => ctx.recover_from(
					member_pos,
					MEMBER_RECOVERY,
					recovery_mode
				),
			}
		}

		let close = ctx.expect(Token::RBrace, close_msg)?;
		Ok((members, close.span))
	}
}