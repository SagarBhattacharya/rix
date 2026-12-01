use crate::parser::engine::ParseContext;
use crate::parser::frontend::lexer::Token;

pub struct Delimited<T> {
	pub items: Vec<T>,
	pub end: u32,
}

impl<T> Delimited<T> {
	pub fn empty(end: u32) -> Delimited<T> {
		Delimited { items: Vec::new(), end }
	}
}

pub struct CollectionParser;

impl CollectionParser {
	/// Parses comma-separated items with optional trailing comma until `terminator`:
	/// `ItemList = [ Item { "," Item } [ "," ] ] terminator`
	pub fn parse_delimited<T, F>(
		ctx: &mut ParseContext,
		terminator: Token,
		close_msg: &'static str,
		mut parse_item: F,
	) -> Result<Delimited<T>, ()>
	where
		F: FnMut(&mut ParseContext) -> Result<T, ()>,
	{
		let mut items = Vec::new();
		while !ctx.at(terminator) {
			items.push(parse_item(ctx)?);
			if !ctx.cursor.eat(Token::Comma) {
				break;
			}
		}
		let close = ctx.expect(terminator, close_msg)?;
		Ok(Delimited { items, end: close.span.end })
	}
}