use crate::frontend::lexer::TokenKind;
use enumset::{EnumSet, enum_set};

pub(crate) type TokenSet = EnumSet<TokenKind>;

pub(crate) const STMT_RECOVERY: TokenSet = enum_set!(
	TokenKind::Semi
		| TokenKind::RBrace
		| TokenKind::Var
		| TokenKind::Final
		| TokenKind::Pub
		| TokenKind::Import
		| TokenKind::Fn
		| TokenKind::Struct
		| TokenKind::Enum
		| TokenKind::Interface
		| TokenKind::Impl
		| TokenKind::While
		| TokenKind::For
		| TokenKind::Return
);

pub(crate) const ITEM_RECOVERY: TokenSet = enum_set!(
	TokenKind::Pub
		| TokenKind::Import
		| TokenKind::Fn
		| TokenKind::Struct
		| TokenKind::Enum
		| TokenKind::Interface
		| TokenKind::Impl
);

pub(crate) const MEMBER_RECOVERY: TokenSet =
	enum_set!(TokenKind::Pub | TokenKind::Fn | TokenKind::RBrace);
