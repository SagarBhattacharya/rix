use crate::diagnostics::ParseError;
use crate::parser::engine::Parser;
use crate::parser::engine::recovery::{ITEM_RECOVERY, MEMBER_RECOVERY, RecoveryMode};
use crate::parser::engine::shared::Literal;
use crate::parser::frontend::ast::{
	EnumDecl, FieldDef, ImplBlock, ImportDecl, ImportItem, ImportKind, InterfaceDecl, ItemId,
	ItemKind, Program, Span, StructDecl, VariantDef, VariantKind,
};
use crate::parser::frontend::lexer::Token;

impl Parser<'_, '_> {
	/// `Program = { Item } EOF ;`
	pub fn parse_program(&mut self) -> Program {
		let mut items = Vec::new();
		while !self.at(Token::Eof) {
			items.push(self.parse_item());
		}
		Program { items }
	}

	/// `Item = ImportDecl | [ "pub" ] ( FnDecl | StructDecl | EnumDecl | InterfaceDecl ) | ImplBlock ;`
	fn parse_item(&mut self) -> ItemId {
		let start_pos = self.position();
		let start = self.span().start;

		if self.at(Token::Import) {
			return self.parse_import_decl().unwrap_or_else(|()| {
				self.recover_from(start_pos, ITEM_RECOVERY, RecoveryMode::ConsumeSemicolon);
				let end = self.prev_span().end.max(start);
				self.alloc_item(false, ItemKind::Error, Span::new(start, end))
			});
		}

		let is_pub = self.eat(Token::Pub);
		let res = match self.curr() {
			Token::Fn => self.parse_fn_decl().map(|mut f| {
				f.is_pub = is_pub;
				let span = Span::new(start, f.span.end);
				self.alloc_item(is_pub, ItemKind::Fn(f), span)
			}),
			Token::Struct => self.parse_struct_decl().map(|s| {
				let span = Span::new(start, s.span.end);
				self.alloc_item(is_pub, ItemKind::Struct(s), span)
			}),
			Token::Enum => self.parse_enum_decl().map(|e| {
				let span = Span::new(start, e.span.end);
				self.alloc_item(is_pub, ItemKind::Enum(e), span)
			}),
			Token::Interface => self.parse_interface_decl().map(|t| {
				let span = Span::new(start, t.span.end);
				self.alloc_item(is_pub, ItemKind::Interface(t), span)
			}),
			Token::Impl if !is_pub => self.parse_impl_block().map(|i| {
				let span = i.span;
				self.alloc_item(false, ItemKind::Impl(i), span)
			}),
			_ => {
				if is_pub {
					self.error_here("expected `fn`, `struct`, `enum`, or `interface` after `pub`");
				} else {
					self.error_here(
						"expected top-level declaration (`import`, `fn`, `struct`, `enum`, `interface`, or `impl`)",
					);
				}
				Err(())
			}
		};

		res.unwrap_or_else(|()| {
			self.recover_from(start_pos, ITEM_RECOVERY, RecoveryMode::Preserve);
			let end = self.prev_span().end.max(start);
			self.alloc_item(false, ItemKind::Error, Span::new(start, end))
		})
	}

	/// `ImportDecl = "import" ( STRING [ "as" IDENT ] | "{" ImportItemList "}" "from" STRING ) ";" ;`
	fn parse_import_decl(&mut self) -> Result<ItemId, ()> {
		let start = self.expect(Token::Import, "expected `import`")?.span;

		let (kind, path, path_span) = if self.eat(Token::LBrace) {
			let (items, _) = self.parse_delimited(
				Token::RBrace,
				"expected `}` after import items",
				Self::parse_import_item,
			)?;
			if !self.at(Token::Ident) || self.slice(self.span()) != "from" {
				self.error_here("expected `from` after `{ ... }` in import");
				return Err(());
			}
			self.bump();
			let (path, path_span) = self.parse_import_path()?;
			(ImportKind::Named(items), path, path_span)
		} else {
			let (path, path_span) = self.parse_import_path()?;
			let alias = if self.eat(Token::As) {
				Some(self.expect_ident("expected alias identifier after `as`")?.0)
			} else {
				let default_name = path.rsplit('/').next().unwrap_or(&path);
				if !default_name.is_empty() {
					self.intern(default_name);
				}
				None
			};
			(ImportKind::Module { alias }, path, path_span)
		};

		let semi = self.expect(Token::Semi, "expected `;` after import")?;
		let span = start.merge(semi.span);
		Ok(self.alloc_item(
			false,
			ItemKind::Import(ImportDecl {
				path,
				path_span,
				kind,
				span,
			}),
			span,
		))
	}

	fn parse_import_item(&mut self) -> Result<ImportItem, ()> {
		let (name, name_span) = self.expect_ident("expected imported symbol name")?;
		let (alias, end) = if self.eat(Token::As) {
			let (alias_sym, alias_span) = self.expect_ident("expected alias identifier after `as`")?;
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

	fn parse_import_path(&mut self) -> Result<(String, Span), ()> {
		if !self.at(Token::Str) {
			self.error_here("expected string literal module path");
			return Err(());
		}
		let Some((Literal::Str(path), span)) = self.try_parse_literal() else {
			unreachable!("checked Token::Str");
		};
		if path.ends_with(".rix") {
			self.diag.emit(ParseError::ExplicitRixExtension { span });
		}
		Ok((path, span))
	}

	/// `StructDecl = "struct" IDENT [ TypeParams ] "{" [ FieldList ] "}" ;`
	fn parse_struct_decl(&mut self) -> Result<StructDecl, ()> {
		let start = self.expect(Token::Struct, "expected `struct`")?.span.start;
		let (name, _) = self.expect_ident("expected struct name")?;
		let type_params = self.parse_type_params()?;
		self.expect(Token::LBrace, "expected `{` after struct name")?;
		let (fields, end) = self.parse_delimited(
			Token::RBrace,
			"expected `}` after struct fields",
			Self::parse_field_def,
		)?;

		Ok(StructDecl {
			name,
			type_params,
			fields,
			span: Span::new(start, end),
		})
	}

	/// `FieldDef = IDENT ":" Type ;`
	fn parse_field_def(&mut self) -> Result<FieldDef, ()> {
		let (name, name_span) = self.expect_ident("expected field name")?;
		self.expect(Token::Colon, "expected `:` after field name")?;
		let type_ann = self.parse_type_ann()?;
		let span = name_span.merge(type_ann.span);
		Ok(FieldDef {
			name,
			type_ann,
			span,
		})
	}

	/// `EnumDecl = "enum" IDENT [ TypeParams ] "{" [ VariantList ] "}" ;`
	fn parse_enum_decl(&mut self) -> Result<EnumDecl, ()> {
		let start = self.expect(Token::Enum, "expected `enum`")?.span.start;
		let (name, _) = self.expect_ident("expected enum name")?;
		let type_params = self.parse_type_params()?;
		self.expect(Token::LBrace, "expected `{` after enum name")?;
		let (variants, end) = self.parse_delimited(
			Token::RBrace,
			"expected `}` after enum variants",
			Self::parse_variant_def,
		)?;

		Ok(EnumDecl {
			name,
			type_params,
			variants,
			span: Span::new(start, end),
		})
	}

	/// `VariantDef = IDENT [ "(" [ TypeList ] ")" | "{" [ FieldList ] "}" ] ;`
	fn parse_variant_def(&mut self) -> Result<VariantDef, ()> {
		let (name, name_span) = self.expect_ident("expected variant name")?;

		if self.eat(Token::LParen) {
			let (types, end) = self.parse_delimited(
				Token::RParen,
				"expected `)` after variant types",
				Self::parse_type_ann,
			)?;
			return Ok(VariantDef {
				name,
				kind: VariantKind::Tuple(types),
				span: Span::new(name_span.start, end),
			});
		}

		if self.eat(Token::LBrace) {
			let (fields, end) = self.parse_delimited(
				Token::RBrace,
				"expected `}` after variant fields",
				Self::parse_field_def,
			)?;
			return Ok(VariantDef {
				name,
				kind: VariantKind::Struct(fields),
				span: Span::new(name_span.start, end),
			});
		}

		Ok(VariantDef {
			name,
			kind: VariantKind::Unit,
			span: name_span,
		})
	}

	/// `InterfaceDecl = "interface" IDENT [ TypeParams ] "{" { FnSig } "}" ;`
	fn parse_interface_decl(&mut self) -> Result<InterfaceDecl, ()> {
		let start = self.expect(Token::Interface, "expected `interface`")?.span;
		let (name, _) = self.expect_ident("expected interface name")?;
		let type_params = self.parse_type_params()?;
		self.expect(Token::LBrace, "expected `{` after interface name")?;

		let (methods, close) = self.parse_member_list(
			true,
			"expected `}` after interface methods",
			Self::parse_fn_sig,
		)?;

		Ok(InterfaceDecl {
			name,
			type_params,
			methods,
			span: start.merge(close),
		})
	}

	/// `ImplBlock = "impl" [ TypeParams ] IDENT [ "for" IDENT ] [ "<" TypeList ">" ] "{" { FnDecl } "}" ;`
	fn parse_impl_block(&mut self) -> Result<ImplBlock, ()> {
		let start = self.expect(Token::Impl, "expected `impl`")?.span;
		let type_params = self.parse_type_params()?;
		let (first_name, _) = self.expect_ident("expected type or interface name after `impl`")?;

		let (interface_name, target_type, target_type_args) = if self.eat(Token::For) {
			let (target, _) = self.expect_ident("expected target type after `for`")?;
			let target_type_args = if self.at(Token::Lt) {
				self.parse_type_args()?.0
			} else {
				Vec::new()
			};
			(Some(first_name), target, target_type_args)
		} else {
			let target_type_args = if self.at(Token::Lt) {
				self.parse_type_args()?.0
			} else {
				Vec::new()
			};
			(None, first_name, target_type_args)
		};

		self.expect(Token::LBrace, "expected `{` after impl header")?;

		let (methods, close) = self.parse_member_list(
			false,
			"expected `}` after impl methods",
			Self::parse_fn_decl,
		)?;

		Ok(ImplBlock {
			type_params,
			interface_name,
			target_type,
			target_type_args,
			methods,
			span: start.merge(close),
		})
	}

	fn parse_member_list<T, F>(
		&mut self,
		consume_semi: bool,
		close_msg: &'static str,
		mut parse_member: F,
	) -> Result<(Vec<T>, Span), ()>
	where
		F: FnMut(&mut Self) -> Result<T, ()>,
	{
		let mut members = Vec::new();
		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			let member_pos = self.position();
			match parse_member(self) {
				Ok(m) => members.push(m),
				Err(()) => self.recover_from(
					member_pos,
					MEMBER_RECOVERY,
					if consume_semi {
						RecoveryMode::ConsumeSemicolon
					} else {
						RecoveryMode::Preserve
					}
				),
			}
		}
		let close = self.expect(Token::RBrace, close_msg)?;
		Ok((members, close.span))
	}
}
