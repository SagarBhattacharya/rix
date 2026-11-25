use crate::ast::{
	EnumDecl, FieldDef, FnDecl, FnSig, ImplBlock, Item, ItemKind, Param, Program, StructDecl,
	TraitDecl, TypeAnn, VariantDef, VariantKind,
};
use crate::lexer::Token;
use crate::parser::Parser;

impl<'src> Parser<'src> {
	pub fn parse_program(&mut self) -> Program {
		let mut items = Vec::new();
		while !self.at(Token::Eof) {
			items.push(self.parse_item());
		}
		Program { items }
	}

	fn parse_item(&mut self) -> Item {
		let start = self.span().start;
		let res = match self.curr() {
			Token::Fn => self.parse_fn_decl().map(|f| Item {
				span: f.span.clone(),
				kind: ItemKind::Fn(f),
			}),
			Token::Struct => self.parse_struct_decl().map(|s| Item {
				span: s.span.clone(),
				kind: ItemKind::Struct(s),
			}),
			Token::Enum => self.parse_enum_decl().map(|e| Item {
				span: e.span.clone(),
				kind: ItemKind::Enum(e),
			}),
			Token::Trait => self.parse_trait_decl().map(|t| Item {
				span: t.span.clone(),
				kind: ItemKind::Trait(t),
			}),
			Token::Impl => self.parse_impl_block().map(|i| Item {
				span: i.span.clone(),
				kind: ItemKind::Impl(i),
			}),
			_ => {
				self.error_here("expected top-level declaration (`fn`, `struct`, `enum`, `trait`, or `impl`)");
				Err(())
			}
		};

		match res {
			Ok(item) => item,
			Err(()) => {
				self.synchronize();
				Item {
					kind: ItemKind::Error,
					span: start..self.prev_span().end.max(start),
				}
			}
		}
	}

	pub(crate) fn parse_type_ann(&mut self) -> Result<TypeAnn, ()> {
		let (name, name_span) = self.expect_ident("expected type name")?;
		if self.eat(Token::LBracket) {
			let (args, end) =
				self.parse_delimited(Token::RBracket, "expected `]` after type arguments", Self::parse_type_ann)?;
			Ok(TypeAnn {
				name,
				args,
				span: name_span.start..end,
			})
		} else {
			Ok(TypeAnn {
				name,
				args: Vec::new(),
				span: name_span,
			})
		}
	}

	fn parse_fn_decl(&mut self) -> Result<FnDecl, ()> {
		let start = self.expect(Token::Fn, "expected `fn`")?.span.start;
		let (name, _) = self.expect_ident("expected function name")?;
		self.expect(Token::LParen, "expected `(` after function name")?;
		let (params, _) =
			self.parse_delimited(Token::RParen, "expected `)` after parameters", Self::parse_param)?;

		let ret_type = if self.eat(Token::Arrow) {
			Some(self.parse_type_ann()?)
		} else {
			None
		};

		let body = self.parse_block()?;
		let end = body.span.end;
		Ok(FnDecl {
			name,
			params,
			ret_type,
			body,
			span: start..end,
		})
	}

	fn parse_param(&mut self) -> Result<Param, ()> {
		if self.at(Token::SelfLower) {
			let tok = self.bump();
			return Ok(Param::SelfParam { span: tok.span });
		}

		let (name, name_span) = self.expect_ident("expected parameter name")?;
		let (type_ann, end) = if self.eat(Token::Colon) {
			let ty = self.parse_type_ann()?;
			let end = ty.span.end;
			(Some(ty), end)
		} else {
			(None, name_span.end)
		};

		Ok(Param::Named {
			name,
			type_ann,
			span: name_span.start..end,
		})
	}

	fn parse_struct_decl(&mut self) -> Result<StructDecl, ()> {
		let start = self.expect(Token::Struct, "expected `struct`")?.span.start;
		let (name, _) = self.expect_ident("expected struct name")?;
		self.expect(Token::LBrace, "expected `{` after struct name")?;
		let (fields, end) =
			self.parse_delimited(Token::RBrace, "expected `}` after struct fields", Self::parse_field_def)?;

		Ok(StructDecl {
			name,
			fields,
			span: start..end,
		})
	}

	fn parse_field_def(&mut self) -> Result<FieldDef, ()> {
		let (name, name_span) = self.expect_ident("expected field name")?;
		self.expect(Token::Colon, "expected `:` after field name")?;
		let type_ann = self.parse_type_ann()?;
		let end = type_ann.span.end;
		Ok(FieldDef {
			name,
			type_ann,
			span: name_span.start..end,
		})
	}

	fn parse_enum_decl(&mut self) -> Result<EnumDecl, ()> {
		let start = self.expect(Token::Enum, "expected `enum`")?.span.start;
		let (name, _) = self.expect_ident("expected enum name")?;
		self.expect(Token::LBrace, "expected `{` after enum name")?;
		let (variants, end) =
			self.parse_delimited(Token::RBrace, "expected `}` after enum variants", Self::parse_variant_def)?;

		Ok(EnumDecl {
			name,
			variants,
			span: start..end,
		})
	}

	fn parse_variant_def(&mut self) -> Result<VariantDef, ()> {
		let (name, name_span) = self.expect_ident("expected variant name")?;

		if self.eat(Token::LParen) {
			let (types, end) =
				self.parse_delimited(Token::RParen, "expected `)` after variant types", Self::parse_type_ann)?;
			return Ok(VariantDef {
				name,
				kind: VariantKind::Tuple(types),
				span: name_span.start..end,
			});
		}

		if self.eat(Token::LBrace) {
			let (fields, end) =
				self.parse_delimited(Token::RBrace, "expected `}` after variant fields", Self::parse_field_def)?;
			return Ok(VariantDef {
				name,
				kind: VariantKind::Struct(fields),
				span: name_span.start..end,
			});
		}

		Ok(VariantDef {
			name,
			kind: VariantKind::Unit,
			span: name_span,
		})
	}

	fn parse_trait_decl(&mut self) -> Result<TraitDecl, ()> {
		let start = self.expect(Token::Trait, "expected `trait`")?.span.start;
		let (name, _) = self.expect_ident("expected trait name")?;
		self.expect(Token::LBrace, "expected `{` after trait name")?;

		let mut methods = Vec::new();
		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			methods.push(self.parse_fn_sig()?);
		}

		let close = self.expect(Token::RBrace, "expected `}` after trait methods")?;
		Ok(TraitDecl {
			name,
			methods,
			span: start..close.span.end,
		})
	}

	fn parse_fn_sig(&mut self) -> Result<FnSig, ()> {
		let start = self.expect(Token::Fn, "expected `fn` in trait")?.span.start;
		let (name, _) = self.expect_ident("expected method name")?;
		self.expect(Token::LParen, "expected `(` after method name")?;
		let (params, mut end) =
			self.parse_delimited(Token::RParen, "expected `)` after parameters", Self::parse_param)?;

		let ret_type = if self.eat(Token::Arrow) {
			let ty = self.parse_type_ann()?;
			end = ty.span.end;
			Some(ty)
		} else {
			None
		};

		if self.eat(Token::Semi) {
			end = self.prev_span().end;
		}

		Ok(FnSig {
			name,
			params,
			ret_type,
			span: start..end,
		})
	}

	fn parse_impl_block(&mut self) -> Result<ImplBlock, ()> {
		let start = self.expect(Token::Impl, "expected `impl`")?.span.start;
		let (trait_name, _) = self.expect_ident("expected trait name after `impl`")?;
		self.expect(Token::For, "expected `for` after trait name")?;
		let (target_type, _) = self.expect_ident("expected target type after `for`")?;
		self.expect(Token::LBrace, "expected `{` after impl header")?;

		let mut methods = Vec::new();
		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			methods.push(self.parse_fn_decl()?);
		}

		let close = self.expect(Token::RBrace, "expected `}` after impl methods")?;
		Ok(ImplBlock {
			trait_name,
			target_type,
			methods,
			span: start..close.span.end,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::parser::test_util::{assert_has_errors, assert_no_errors};

	#[test]
	fn parses_north_star_http_router_program() {
		let src = r#"
			enum Method {
					Get,
					Post,
			}

			struct Request {
					method: Method,
					path: Str,
			}

			struct Response {
					status: Int,
					body: Str,
			}

			trait Handler {
					fn handle(self, req: Request) -> Result;
			}

			struct HealthCheck {}

			impl Handler for HealthCheck {
					fn handle(self, req: Request) -> Result {
							match req.method {
									Method::Get => Ok(Response { status: 200, body: "healthy" }),
									Method::Post => Err("method not allowed"),
							}
					}
			}

			fn parse_method(raw: Str) -> Result {
					match raw {
							"GET" => Ok(Method::Get),
							"POST" => Ok(Method::Post),
							_ => Err("unknown method: $raw"),
					}
			}

			fn dispatch(handler, raw_method: Str, path: Str) -> Result {
					final method = parse_method(raw_method)?;
					var req: Request = Request { method: method, path: path };
					req.path = "/v1" + req.path;

					final res: Response = handler.handle(req)?;
					final formatted = "HTTP/1.1 ${res.status} OK\r\n\r\n${res.body}";
					Ok(formatted)
			}
		"#;

		let mut parser = Parser::from_source(src);
		let prog = parser.parse_program();
		assert_no_errors(&parser);
		assert_eq!(prog.items.len(), 8);
	}

	#[test]
	fn enforces_semicolons_and_recovers() {
		let src = r#"
			fn broken() {
					var x = 10
					final y: Int = 20;
			}
		"#;

		let mut parser = Parser::from_source(src);
		let prog = parser.parse_program();
		assert_has_errors(&parser);
		assert_eq!(prog.items.len(), 1);
	}
}