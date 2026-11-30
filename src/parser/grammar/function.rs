use crate::parser::engine::Parser;
use crate::parser::frontend::ast::{FnDecl, FnSig, Param, Span, TypeAnn};
use crate::parser::frontend::lexer::Token;

impl<'src> Parser<'src, '_> {
	/// `FnDecl = [ "pub" ] "fn" IDENT [ TypeParams ] "(" [ ParamList ] ")" [ "->" Type ] [ "throws" Type ] Block ;`
	pub(crate) fn parse_fn_decl(&mut self) -> Result<FnDecl, ()> {
		let pub_span = self.eat(Token::Pub).then(|| self.prev_span());
		let fn_start = self.expect(Token::Fn, "expected `fn`")?.span;
		let start = pub_span.unwrap_or(fn_start);
		let (name, _) = self.expect_ident("expected function name")?;
		let type_params = self.parse_type_params()?;
		let (params, _) = self.parse_param_list("expected `(` after function name")?;
		let (ret_type, throws_type) = self.parse_ret_and_throws()?;
		let body = self.parse_block()?;
		let span = start.merge(body.span);

		Ok(FnDecl {
			is_pub: pub_span.is_some(),
			name,
			type_params,
			params,
			ret_type,
			throws_type,
			body,
			span,
		})
	}

	/// `FnSig = "fn" IDENT [ TypeParams ] "(" [ ParamList ] ")" [ "->" Type ] [ "throws" Type ] [ ";" ] ;`
	pub(crate) fn parse_fn_sig(&mut self) -> Result<FnSig, ()> {
		let start = self.expect(Token::Fn, "expected `fn` in interface")?.span;
		let (name, _) = self.expect_ident("expected method name")?;
		let type_params = self.parse_type_params()?;
		let (params, close_rparen) = self.parse_param_list("expected `(` after method name")?;
		let (ret_type, throws_type) = self.parse_ret_and_throws()?;

		let mut end = throws_type
			.as_ref()
			.or(ret_type.as_ref())
			.map_or(Span::new(start.start, close_rparen), |ty| ty.span);
		if self.eat(Token::Semi) {
			end = self.prev_span();
		}

		Ok(FnSig {
			name,
			type_params,
			params,
			ret_type,
			throws_type,
			span: start.merge(end),
		})
	}

	fn parse_ret_and_throws(&mut self) -> Result<(Option<TypeAnn>, Option<TypeAnn>), ()> {
		let ret_type = self
			.eat(Token::Arrow)
			.then(|| self.parse_type_ann())
			.transpose()?;
		let throws_type = self
			.eat(Token::Throws)
			.then(|| self.parse_type_ann())
			.transpose()?;
		Ok((ret_type, throws_type))
	}

	fn parse_param_list(&mut self, open_msg: &'static str) -> Result<(Vec<Param>, u32), ()> {
		self.expect(Token::LParen, open_msg)?;
		self.parse_delimited(
			Token::RParen,
			"expected `)` after parameters",
			Self::parse_param,
		)
	}

	/// `Param = "self" | IDENT [ ":" Type ] ;`
	fn parse_param(&mut self) -> Result<Param, ()> {
		if self.at(Token::SelfLower) {
			let tok = self.bump();
			return Ok(Param::SelfParam { span: tok.span });
		}

		let (name, name_span) = self.expect_ident("expected parameter name")?;
		let type_ann = self
			.eat(Token::Colon)
			.then(|| self.parse_type_ann())
			.transpose()?;
		let end = type_ann.as_ref().map_or(name_span.end, |ty| ty.span.end);

		Ok(Param::Named {
			name,
			type_ann,
			span: Span::new(name_span.start, end),
		})
	}
}
