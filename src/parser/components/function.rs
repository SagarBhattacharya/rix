use crate::parser::components::{CollectionParser, Delimited, TypeParser};
use crate::parser::components::control_flow::ControlParser;
use crate::parser::components::statement::StmtParser;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{FnDecl, FnSig, Param, Span, TypeAnn};
use crate::parser::frontend::lexer::Token;

pub struct FunctionParser;

impl FunctionParser {
	/// `FnDecl = [ "pub" ] "fn" IDENT [ TypeParams ] "(" [ ParamList ] ")" [ "->" Type ] [ "throws" Type ] Block ;`
	pub(crate) fn parse_fn_decl(
		ctx: &mut ParseContext
	) -> Result<FnDecl, ()> {
		let pub_span = ctx.cursor.eat(Token::Pub)
			.then(|| ctx.cursor.prev_span());

		let fn_start = ctx.expect(Token::Fn, "expected `fn`")?.span;
		let start = pub_span.unwrap_or(fn_start);

		let (name, _) = ctx.expect_ident("expected function name")?;
		let type_params = TypeParser::parse_type_params(ctx)?;
		let params = Self::parse_param_list(
			ctx,
			"expected `(` after function name"
		)?;
		
		let (ret_type, throws_type) = Self::parse_ret_and_throws(ctx)?;
		let body = StmtParser::parse_block(ctx)?;
		let span = start.merge(body.span);

		Ok(FnDecl {
			is_pub: pub_span.is_some(),
			name,
			type_params,
			params: params.items,
			ret_type,
			throws_type,
			body,
			span,
		})
	}

	/// `FnSig = "fn" IDENT [ TypeParams ] "(" [ ParamList ] ")" [ "->" Type ] [ "throws" Type ] [ ";" ] ;`
	pub(crate) fn parse_fn_sig(ctx: &mut ParseContext) -> Result<FnSig, ()> {
		let start = ctx.expect(Token::Fn, "expected `fn` in interface")?.span;
		let (name, _) = ctx.expect_ident("expected method name")?;
		let type_params = TypeParser::parse_type_params(ctx)?;

		let params = Self::parse_param_list(
			ctx,
			"expected `(` after method name"
		)?;
		let (ret_type, throws_type) = Self::parse_ret_and_throws(ctx)?;

		let mut end = throws_type
			.as_ref()
			.or(ret_type.as_ref())
			.map_or(Span::new(start.start, params.end), |ty| ty.span);

		if ctx.cursor.eat(Token::Semi) {
			end = ctx.cursor.prev_span();
		}

		Ok(FnSig {
			name,
			type_params,
			params: params.items,
			ret_type,
			throws_type,
			span: start.merge(end),
		})
	}

	fn parse_ret_and_throws(
		ctx: &mut ParseContext
	) -> Result<(Option<TypeAnn>, Option<TypeAnn>), ()> {
		let ret_type = ctx
			.cursor
			.eat(Token::Arrow)
			.then(|| TypeParser::parse_type_ann(ctx))
			.transpose()?;

		let throws_type = ctx
			.cursor
			.eat(Token::Throws)
			.then(|| TypeParser::parse_type_ann(ctx))
			.transpose()?;

		Ok((ret_type, throws_type))
	}

	fn parse_param_list(
		ctx: &mut ParseContext,
		open_msg: &'static str
	) -> Result<Delimited<Param>, ()> {
		ctx.expect(Token::LParen, open_msg)?;
		CollectionParser::parse_delimited(
			ctx,
			Token::RParen,
			"expected `)` after parameters",
			Self::parse_param,
		)
	}

	/// `Param = "self" | IDENT [ ":" Type ] ;`
	fn parse_param(ctx: &mut ParseContext) -> Result<Param, ()> {
		if ctx.at(Token::SelfLower) {
			let tok = ctx.cursor.bump();
			return Ok(Param::SelfParam { span: tok.span });
		}

		let (name, name_span) = ctx.expect_ident("expected parameter name")?;
		let type_ann = ctx
			.cursor
			.eat(Token::Colon)
			.then(|| TypeParser::parse_type_ann(ctx))
			.transpose()?;
		let end = type_ann.as_ref().map_or(name_span.end, |ty| ty.span.end);

		Ok(Param::Named {
			name,
			type_ann,
			span: Span::new(name_span.start, end),
		})
	}
}