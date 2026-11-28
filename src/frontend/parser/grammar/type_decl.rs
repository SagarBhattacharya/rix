use crate::frontend::ast::{
	EnumDecl, FieldDef, ImplBlock, InterfaceDecl, ItemId, ItemKind, Program, Span, StructDecl,
	VariantDef, VariantKind,
};
use crate::frontend::lexer::Token;
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::recovery::{ITEM_RECOVERY, MEMBER_RECOVERY};

impl Parser<'_, '_> {
	/// `Program = { Item } EOF ;`
	pub fn parse_program(&mut self) -> Program {
		let mut items = Vec::new();
		while !self.at(Token::Eof) {
			items.push(self.parse_item());
		}
		Program { items }
	}

	/// `Item = FnDecl | StructDecl | EnumDecl | InterfaceDecl | ImplBlock ;`
	fn parse_item(&mut self) -> ItemId {
		let start_pos = self.pos;
		let start = self.span().start;

		let res = match self.curr() {
			Token::Fn => self.parse_fn_decl().map(|f| {
				let span = f.span;
				self.alloc_item(ItemKind::Fn(f), span)
			}),
			Token::Struct => self.parse_struct_decl().map(|s| {
				let span = s.span;
				self.alloc_item(ItemKind::Struct(s), span)
			}),
			Token::Enum => self.parse_enum_decl().map(|e| {
				let span = e.span;
				self.alloc_item(ItemKind::Enum(e), span)
			}),
			Token::Interface => self.parse_interface_decl().map(|t| {
				let span = t.span;
				self.alloc_item(ItemKind::Interface(t), span)
			}),
			Token::Impl => self.parse_impl_block().map(|i| {
				let span = i.span;
				self.alloc_item(ItemKind::Impl(i), span)
			}),
			_ => {
				self.error_here(
					"expected top-level declaration (`fn`, `struct`, `enum`, `interface`, or `impl`)",
				);
				Err(())
			}
		};

		res.unwrap_or_else(|()| {
			self.recover_from(start_pos, ITEM_RECOVERY, false);
			let end = self.prev_span().end.max(start);
			self.alloc_item(ItemKind::Error, Span::new(start, end))
		})
	}

	/// `StructDecl = "struct" IDENT "{" [ FieldList ] "}" ;`
	fn parse_struct_decl(&mut self) -> Result<StructDecl, ()> {
		let start = self.expect(Token::Struct, "expected `struct`")?.span.start;
		let (name, _) = self.expect_ident("expected struct name")?;
		self.expect(Token::LBrace, "expected `{` after struct name")?;
		let (fields, end) = self.parse_delimited(
			Token::RBrace,
			"expected `}` after struct fields",
			Self::parse_field_def,
		)?;

		Ok(StructDecl {
			name,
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

	/// `EnumDecl = "enum" IDENT "{" [ VariantList ] "}" ;`
	fn parse_enum_decl(&mut self) -> Result<EnumDecl, ()> {
		let start = self.expect(Token::Enum, "expected `enum`")?.span.start;
		let (name, _) = self.expect_ident("expected enum name")?;
		self.expect(Token::LBrace, "expected `{` after enum name")?;
		let (variants, end) = self.parse_delimited(
			Token::RBrace,
			"expected `}` after enum variants",
			Self::parse_variant_def,
		)?;

		Ok(EnumDecl {
			name,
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

	/// `InterfaceDecl = "interface" IDENT "{" { FnSig } "}" ;`
	fn parse_interface_decl(&mut self) -> Result<InterfaceDecl, ()> {
		let start = self.expect(Token::Interface, "expected `interface`")?.span;
		let (name, _) = self.expect_ident("expected interface name")?;
		self.expect(Token::LBrace, "expected `{` after interface name")?;

		let (methods, close) = self.parse_member_list(
			true,
			"expected `}` after interface methods",
			Self::parse_fn_sig,
		)?;

		Ok(InterfaceDecl {
			name,
			methods,
			span: start.merge(close),
		})
	}

	/// `ImplBlock = "impl" IDENT [ "for" IDENT ] "{" { FnDecl } "}" ;`
	fn parse_impl_block(&mut self) -> Result<ImplBlock, ()> {
		let start = self.expect(Token::Impl, "expected `impl`")?.span;
		let (first_name, _) = self.expect_ident("expected type or interface name after `impl`")?;

		let (interface_name, target_type) = if self.eat(Token::For) {
			let (target, _) = self.expect_ident("expected target type after `for`")?;
			(Some(first_name), target)
		} else {
			(None, first_name)
		};

		self.expect(Token::LBrace, "expected `{` after impl header")?;

		let (methods, close) = self.parse_member_list(
			false,
			"expected `}` after impl methods",
			Self::parse_fn_decl,
		)?;

		Ok(ImplBlock {
			interface_name,
			target_type,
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
			let member_pos = self.pos;
			match parse_member(self) {
				Ok(m) => members.push(m),
				Err(()) => self.recover_from(member_pos, MEMBER_RECOVERY, consume_semi),
			}
		}
		let close = self.expect(Token::RBrace, close_msg)?;
		Ok((members, close.span))
	}
}
