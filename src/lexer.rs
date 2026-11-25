use logos::Logos;

#[derive(Logos, Debug, Clone, Copy, PartialEq)]
#[logos(skip r"[ \t\r\n\f]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
#[logos(skip r"/\*([^*]|\*+[^*/])*\*+/")]
pub enum Token {
	// --- Declarations & Keywords ---
	#[token("var")]
	Var,
	#[token("final")]
	Final,
	#[token("fn")]
	Fn,
	#[token("struct")]
	Struct,
	#[token("enum")]
	Enum,
	#[token("trait")]
	Trait,
	#[token("impl")]
	Impl,
	#[token("self")]
	SelfLower,
	#[token("move")]
	Move,

	// --- Control Flow ---
	#[token("if")]
	If,
	#[token("else")]
	Else,
	#[token("while")]
	While,
	#[token("for")]
	For,
	#[token("in")]
	In,
	#[token("break")]
	Break,
	#[token("continue")]
	Continue,
	#[token("return")]
	Return,
	#[token("match")]
	Match,

	// --- Literals & Identifiers ---
	#[token("true")]
	True,
	#[token("false")]
	False,

	#[regex(r"[0-9][0-9_]*", |lex| lex.slice().replace('_', "").parse::<i64>().ok())]
	Int(i64),

	#[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*", |lex| lex.slice().replace('_', "").parse::<f64>().ok())]
	Float(f64),

	// Captures full string literal including escapes and ${...} interpolation;
	// split interpolation segments in the parser via a sub-lexer on `${...}`.
	#[regex(r#""([^"\\]|\\.)*""#)]
	Str,

	// Exact match `#[token("_")]` automatically outranks `Ident` in Logos,
	// so standalone `_` is a wildcard while `_foo` remains an identifier.
	#[token("_", priority = 3)]
	Underscore,

	#[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")]
	Ident,

	// --- Delimiters & Punctuation ---
	#[token("(")]
	LParen,
	#[token(")")]
	RParen,
	#[token("{")]
	LBrace,
	#[token("}")]
	RBrace,
	#[token("[")]
	LBracket,
	#[token("]")]
	RBracket,
	#[token(",")]
	Comma,
	#[token("::")]
	ColonColon,
	#[token(":")]
	Colon,
	#[token(";")]
	Semi,
	#[token("..")]
	DotDot,
	#[token(".")]
	Dot,
	#[token("->")]
	Arrow,
	#[token("=>")]
	FatArrow,
	#[token("?")]
	Question,

	// --- Operators ---
	#[token("=")]
	Eq,
	#[token("+=")]
	PlusEq,
	#[token("-=")]
	MinusEq,
	#[token("*=")]
	StarEq,
	#[token("/=")]
	SlashEq,

	#[token("==")]
	EqEq,
	#[token("!=")]
	BangEq,
	#[token("<=")]
	LtEq,
	#[token("<")]
	Lt,
	#[token(">=")]
	GtEq,
	#[token(">")]
	Gt,

	#[token("&&")]
	AndAnd,
	#[token("||")]
	OrOr,
	#[token("!")]
	Bang,

	#[token("+")]
	Plus,
	#[token("-")]
	Minus,
	#[token("*")]
	Star,
	#[token("/")]
	Slash,
	#[token("%")]
	Percent,

	Eof,
}