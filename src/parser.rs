//! AHPL parser entry point (v2 cell form only).

use crate::ast::*;

pub fn parse(src: &str) -> Result<Program, String> {
    crate::syntax2::parse(src)
}
