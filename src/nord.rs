//! Syntax colours of nord.nvim, which bat's own Nord theme only resembles: its treesitter
//! groups mapped to the scopes of Sublime grammars.
use std::str::FromStr;
use syntect::highlighting::{Color, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings};

const FG: u32 = 0xd8dee9;
const WHITE: u32 = 0xeceff4;
const TEAL: u32 = 0x8fbcbb;
const CYAN: u32 = 0x88c0d0;
const BLUE: u32 = 0x81a1c1;
const GREY: u32 = 0x616e88;
const GREEN: u32 = 0xa3be8c;
const YELLOW: u32 = 0xebcb8b;
const PURPLE: u32 = 0xb48ead;

/// Scopes, colour, italic. The most specific scope wins.
const RULES: &[(&str, u32, bool)] = &[
    ("comment, punctuation.definition.comment", GREY, true),
    ("string, punctuation.definition.string", GREEN, false),
    ("constant.character.escape, string.regexp, string.regexp keyword.other", YELLOW, false),
    ("string.regexp punctuation.definition.string", CYAN, false),
    ("constant.numeric", PURPLE, false),
    ("constant.other.color", GREEN, false),
    ("constant.language, variable.language", BLUE, false),
    ("keyword, storage.modifier, storage.type", BLUE, true),
    ("keyword.operator, storage.type.function, storage.type.cs, keyword.declaration.function", BLUE, false),
    ("keyword.operator.word, keyword.operator.new, keyword.operator.logical.lua, keyword.operator.logical.python", BLUE, true),
    ("keyword.operator.type.annotation, keyword.operator.optional", WHITE, false),
    ("entity.name.function, support.function, variable.function", CYAN, false),
    ("entity.name.macro, support.macro", BLUE, false),
    ("entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.interface, entity.name.trait, entity.name.impl", TEAL, false),
    ("entity.other.inherited-class, support.type, support.class", TEAL, false),
    ("support.type.primitive, support.class.console", BLUE, false),
    ("new.expr support.class, new.expr entity.name.type", CYAN, false),
    ("variable.parameter", CYAN, false),
    ("variable.other, support.variable.property, entity.name.namespace, entity.name.module, support.type.property-name", FG, false),
    ("meta.mapping.key.json string, meta.mapping.key.json string punctuation.definition.string, string.unquoted.key.lua", FG, false),
    ("entity.name.table.toml, entity.name.tag.toml", FG, false),
    ("entity.name.tag, punctuation.definition.tag", BLUE, false),
    ("source.tsx entity.name.tag, source.jsx entity.name.tag", PURPLE, false),
    ("entity.name.tag.yaml, entity.other.attribute-name", TEAL, false),
    ("punctuation.section, punctuation.definition.parameters, punctuation.definition.typeparameters, punctuation.definition.generic, punctuation.definition.block, meta.brace", CYAN, false),
    ("punctuation.definition.table, punctuation.definition.inline-table, punctuation.definition.array, punctuation.definition.sequence", CYAN, false),
    ("punctuation.separator, punctuation.terminator, punctuation.accessor, source.css punctuation.definition.entity", WHITE, false),
    ("punctuation.definition.key-value.toml, punctuation.separator.key-value.lua, punctuation.separator.combinator.css, punctuation.definition.template-expression", BLUE, false),
    ("markup.heading, markup.quote", CYAN, false),
    ("markup.raw", TEAL, false),
    ("markup.underline.link", GREEN, false),
    ("markup.italic", FG, true),
];

pub fn theme() -> Theme {
    let color = |c: u32| Color { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8, a: 255 };
    let scopes = RULES
        .iter()
        .map(|&(scope, c, italic)| ThemeItem {
            scope: ScopeSelectors::from_str(scope).expect("valid scope"),
            style: StyleModifier {
                foreground: Some(color(c)),
                background: None,
                font_style: Some(if italic { FontStyle::ITALIC } else { FontStyle::empty() }),
            },
        })
        .collect();
    let settings = ThemeSettings { foreground: Some(color(FG)), background: Some(color(0x2e3440)), ..ThemeSettings::default() };
    Theme { name: Some("Nord".into()), author: None, settings, scopes }
}
