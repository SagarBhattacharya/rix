use crate::ast::Block;
use crate::lexer::Token;
use crate::parser::Parser;

impl<'src> Parser<'src> {
	pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
		let open = self.expect(Token::LBrace, "expected `{`")?;
		let tail_expr = if !self.at(Token::RBrace) {
			Some(Box::new(self.parse_expr()?))
		} else {
			None
		};
		let close = self.expect(Token::RBrace, "expected `}`")?;
		Ok(Block {
			stmts: Vec::new(),
			tail_expr,
			span: open.span.start..close.span.end,
		})
	}
}