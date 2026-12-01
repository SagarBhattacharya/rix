use crate::parser::frontend::lexer::Token;

/// Tokens at which statement parsing can resume.
pub(crate) const STMT_RECOVERY: &[Token] = &[
	Token::Semi,
	Token::RBrace,
	Token::Var,
	Token::Final,
	Token::Pub,
	Token::Import,
	Token::Fn,
	Token::Struct,
	Token::Enum,
	Token::Interface,
	Token::Impl,
	Token::While,
	Token::For,
	Token::Return,
];

/// Tokens at which top-level item parsing can resume.
pub(crate) const ITEM_RECOVERY: &[Token] = &[
	Token::Pub,
	Token::Import,
	Token::Fn,
	Token::Struct,
	Token::Enum,
	Token::Interface,
	Token::Impl,
];

/// Tokens at which declaration-member parsing can resume.
pub(crate) const MEMBER_RECOVERY: &[Token] = &[
	Token::Pub,
	Token::Fn,
	Token::RBrace,
];

/// Tokens at which match-arm parsing can resume.
pub(crate) const MATCH_ARM_RECOVERY: &[Token] = &[
	Token::Comma,
	Token::RBrace,
];

/// Determines whether recovery consumes a synchronization token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecoveryMode {
	/// Leave the synchronization token for the enclosing parser.
	Preserve,

	/// Consume a semicolon if it is reached.
	ConsumeSemicolon,
}

/// Advances until a synchronization token or EOF is reached.
///
/// `ConsumeSemicolon` consumes the semicolon when encountered. All other
/// synchronization tokens remain available to the enclosing parser.
pub(crate) fn should_consume(token: Token, mode: RecoveryMode) -> bool {
	mode == RecoveryMode::ConsumeSemicolon && token == Token::Semi
}