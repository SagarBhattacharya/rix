#[cfg(test)]
mod tests;

use logos::{Lexer, Logos};

#[derive(Logos, Debug, Clone, Copy, PartialEq)]
#[logos(skip r"[ \t\r\n\f]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
#[logos(skip r"/\*([^*]|\*+[^*/])*\*+/")]
pub enum Token {
	// Keywords
	#[token("var")] Var,
	#[token("final")] Final,
	#[token("fn")] Fn,
	#[token("struct")] Struct,
	#[token("enum")] Enum,
	#[token("interface")] Interface,
	#[token("impl")] Impl,
	#[token("self")] SelfLower,
	#[token("move")] Move,
	#[token("if")] If,
	#[token("else")] Else,
	#[token("while")] While,
	#[token("for")] For,
	#[token("in")] In,
	#[token("break")] Break,
	#[token("continue")] Continue,
	#[token("return")] Return,
	#[token("match")] Match,

	// Literals & Identifiers
	#[token("true")] True,
	#[token("false")] False,
	#[regex(r"[0-9][0-9_]*", parse_int)] Int(i64),
	#[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*", parse_float)] Float(f64),
	#[token("\"", lex_string)] Str,
	#[token("_", priority = 3)] Underscore,
	#[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")] Ident,

	// Delimiters & Punctuation
	#[token("(")] LParen,
	#[token(")")] RParen,
	#[token("{")] LBrace,
	#[token("}")] RBrace,
	#[token("[")] LBracket,
	#[token("]")] RBracket,
	#[token(",")] Comma,
	#[token("::")] ColonColon,
	#[token(":")] Colon,
	#[token(";")] Semi,
	#[token("..")] DotDot,
	#[token(".")] Dot,
	#[token("->")] Arrow,
	#[token("=>")] FatArrow,
	#[token("?")] Question,

	// Operators
	#[token("=")] Eq,
	#[token("+=")] PlusEq,
	#[token("-=")] MinusEq,
	#[token("*=")] StarEq,
	#[token("/=")] SlashEq,
	#[token("==")] EqEq,
	#[token("!=")] BangEq,
	#[token("<=")] LtEq,
	#[token("<")] Lt,
	#[token(">=")] GtEq,
	#[token(">")] Gt,
	#[token("&&")] AndAnd,
	#[token("||")] OrOr,
	#[token("!")] Bang,
	#[token("+")] Plus,
	#[token("-")] Minus,
	#[token("*")] Star,
	#[token("/")] Slash,
	#[token("%")] Percent,

	Eof,
}

fn parse_int(lex: &mut Lexer<'_, Token>) -> Option<i64> {
	lex.slice().replace('_', "").parse().ok()
}

fn parse_float(lex: &mut Lexer<'_, Token>) -> Option<f64> {
	lex.slice().replace('_', "").parse().ok()
}

fn lex_string(lex: &mut Lexer<'_, Token>) -> bool {
	let bytes = lex.remainder().as_bytes();
	let mut iter = bytes.iter().enumerate();
	let mut depth = 0usize;

	while let Some((i, &b)) = iter.next() {
		match b {
			b'\\' => { iter.next(); }
			b'"' if depth == 0 => {
				lex.bump(i + 1);
				return true;
			}
			b'"' => while let Some((_, &c)) = iter.next() {
				if c == b'\\' { iter.next(); } else if c == b'"' { break; }
			},
			b'$' if bytes.get(i + 1) == Some(&b'{') => {
				depth += 1;
				iter.next();
			}
			b'{' if depth > 0 => depth += 1,
			b'}' if depth > 0 => depth -= 1,
			_ => {}
		}
	}

	lex.bump(bytes.len());
	true
}