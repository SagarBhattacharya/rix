use enumset::{EnumSet, enum_set};
use crate::frontend::lexer::TokenKind;

pub(crate) type TokenSet = EnumSet<TokenKind>;

pub(crate) const STMT_RECOVERY: TokenSet = enum_set!(
	TokenKind::Semi
		| TokenKind::RBrace
		| TokenKind::Var
		| TokenKind::Final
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
	TokenKind::Fn | 
	TokenKind::Struct | 
	TokenKind::Enum | 
	TokenKind::Interface | 
	TokenKind::Impl
);

pub(crate) const MEMBER_RECOVERY: TokenSet = enum_set!(
	TokenKind::Fn | 
	TokenKind::RBrace
);