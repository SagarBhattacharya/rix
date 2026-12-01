use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct LoaderConfig {
	pub std_root: Option<PathBuf>,
	pub package_root: Option<PathBuf>,
}

impl LoaderConfig {
	pub fn from_env() -> Self {
		let std_root = env::var_os("RIX_STD_PATH")
			.map(PathBuf::from)
			.or_else(|| Some(PathBuf::from("std")));

		let package_root = env::var_os("RIX_PACKAGE_PATH")
			.map(PathBuf::from);

		Self {
			std_root,
			package_root,
		}
	}
}