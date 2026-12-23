//! Built-in text USDA importer (USD/USDZ) for common mesh scenes.
//!
//! This is intentionally a focused subset: Xform/Mesh/Scope/Material/Shader
//! prims, translate/scale/orient/rotateXYZ xform ops, face-vertex meshes,
//! primvars:st / normals and UsdPreviewSurface with UsdUVTexture file inputs.
//! Binary USDC/USDZ crates, variants, time samples and other prim types are
//! reported as warnings or clear errors rather than silently accepted.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::scene3d_types::*;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Asset(String),
    Path(String),
    Num(f32),
    Newline,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Eq,
    Comma,
}

fn lex(input: &str) -> Vec<Tok> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\r' => i += 1,
            '\n' => {
                out.push(Tok::Newline);
                i += 1;
            }
            '#' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '{' => {
                out.push(Tok::LBrace);
                i += 1;
            }
            '}' => {
                out.push(Tok::RBrace);
                i += 1;
            }
            '[' => {
                out.push(Tok::LBracket);
                i += 1;
            }
            ']' => {
                out.push(Tok::RBracket);
                i += 1;
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            '=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '"' => {
                i += 1;
                let mut value = String::new();
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        i += 1;
                        value.push(chars[i]);
                    } else if ch == '"' {
                        i += 1;
                        break;
                    } else {
                        value.push(ch);
                    }
                    i += 1;
                }
                out.push(Tok::Str(value));
            }
            '@' => {
                i += 1;
                let mut value = String::new();
                while i < chars.len() && chars[i] != '@' {
                    value.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                out.push(Tok::Asset(value));
            }
            '<' => {
                i += 1;
                let mut value = String::new();
                while i < chars.len() && chars[i] != '>' {
                    value.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
                out.push(Tok::Path(value));
            }
            _ => {
                let numeric_start = c.is_ascii_digit()
                    || ((c == '-' || c == '+')
                        && i + 1 < chars.len()
                        && (chars[i + 1].is_ascii_digit() || chars[i + 1] == '.'))
                    || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit());
                if numeric_start {
                    let start = i;
                    i += 1;
                    while i < chars.len() {
                        let ch = chars[i];
                        if ch.is_ascii_alphanumeric() || ch == '.' {
                            i += 1;
                        } else if (ch == '+' || ch == '-')
                            && i > start
                            && matches!(chars[i - 1], 'e' | 'E')
                        {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    let text: String = chars[start..i].iter().collect();
                    match text.parse::<f32>() {
                        Ok(number) => out.push(Tok::Num(number)),
                        Err(_) => out.push(Tok::Ident(text)),
                    }
                } else {
                    let start = i;
                    while i < chars.len()
                        && !chars[i].is_whitespace()
                        && !matches!(
                            chars[i],
                            '{' | '}' | '[' | ']' | '(' | ')' | '=' | ',' | '#' | '"' | '@' | '<'
                        )
                    {
                        i += 1;
                    }
                    if i > start {
                        out.push(Tok::Ident(chars[start..i].iter().collect()));
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
    out
}

#[derive(Clone, Debug)]
enum UsdValue {
    Num(f32),
    Str(String),
    Asset(String),
    Path(String),
    Ident(String),
    List(Vec<UsdValue>),
    Tuple(Vec<UsdValue>),
    Dictionary,
}

#[derive(Clone, Debug)]
struct Prim {
    type_name: String,
    path: String,
    properties: HashMap<String, UsdValue>,
    children: Vec<Prim>,
}

struct Parser {
    tokens: Vec<Tok>,
    position: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.position)
    }

    fn next(&mut self) -> Option<Tok> {
        let token = self.tokens.get(self.position).cloned();
        if token.is_some() {
            self.position += 1;
        }
        token
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Some(Tok::Newline)) {
            self.position += 1;
        }
    }

    fn skip_balanced_parens(&mut self) -> Result<(), String> {
        let Some(Tok::LParen) = self.next() else {
            return Ok(());
        };
        let mut depth = 1i32;
        while let Some(token) = self.next() {
            match token {
                Tok::LParen => depth += 1,
                Tok::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err("unclosed USD metadata".to_owned())
    }

    fn skip_brace_block(&mut self) -> Result<(), String> {
        let mut depth = 0i32;
        while let Some(token) = self.next() {
            match token {
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    depth -= 1;
                    if depth <= 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err("unclosed USD block".to_owned())
    }

    fn parse_value(&mut self) -> Result<UsdValue, String> {
        self.skip_newlines();
        match self.next() {
            Some(Tok::Num(number)) => Ok(UsdValue::Num(number)),
            Some(Tok::Str(text)) => Ok(UsdValue::Str(text)),
            Some(Tok::Asset(text)) => Ok(UsdValue::Asset(text)),
            Some(Tok::Path(text)) => Ok(UsdValue::Path(text)),
            Some(Tok::Ident(text)) => Ok(UsdValue::Ident(text)),
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                loop {
                    self.skip_newlines();
                    if matches!(self.peek(), Some(Tok::RBracket)) {
                        self.next();
                        break;
                    }
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.next();
                        continue;
                    }
                    if self.peek().is_none() {
                        return Err("unclosed USD list".to_owned());
                    }
                    items.push(self.parse_value()?);
                }
                Ok(UsdValue::List(items))
            }
            Some(Tok::LParen) => {
                let mut items = Vec::new();
                loop {
                    self.skip_newlines();
                    if matches!(self.peek(), Some(Tok::RParen)) {
                        self.next();
                        break;
                    }
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.next();
                        continue;
                    }
                    if self.peek().is_none() {
                        return Err("unclosed USD tuple".to_owned());
                    }
                    items.push(self.parse_value()?);
                }
                Ok(UsdValue::Tuple(items))
            }
            Some(Tok::LBrace) => {
                self.position -= 1;
                self.skip_brace_block()?;
                Ok(UsdValue::Dictionary)
            }
            other => Err(format!("unexpected USD value token {other:?}")),
        }
    }

    fn parse_prim(&mut self, parent_path: &str) -> Result<Prim, String> {
        let type_name = match self.next() {
            Some(Tok::Ident(text)) => text,
            _ => return Err("USD prim is missing a type".to_owned()),
        };
        self.skip_newlines();
        let name = match self.next() {
            Some(Tok::Str(text)) | Some(Tok::Ident(text)) => text,
            _ => return Err("USD prim is missing a name".to_owned()),
        };
        self.skip_newlines();
        if matches!(self.peek(), Some(Tok::LParen)) {
            self.skip_balanced_parens()?;
        }
        self.skip_newlines();
        if !matches!(self.peek(), Some(Tok::LBrace)) {
            return Err(format!("USD prim '{name}' is missing '{{'"));
        }
        self.next();
        let path = if parent_path.is_empty() {
            format!("/{name}")
        } else {
            format!("{parent_path}/{name}")
        };
        let mut prim = Prim {
            type_name,
            path: path.clone(),
            properties: HashMap::new(),
            children: Vec::new(),
        };
        loop {
            self.skip_newlines();
            match self.peek() {
                None => return Err(format!("USD prim '{path}' is not closed")),
                Some(Tok::RBrace) => {
                    self.next();
                    break;
                }
                Some(Tok::Ident(word)) if matches!(word.as_str(), "def" | "over" | "class") => {
                    self.next();
                    let child = self.parse_prim(&path)?;
                    prim.children.push(child);
                }
                Some(Tok::Ident(word))
                    if matches!(
                        word.as_str(),
                        "variantSet" | "reorder" | "inherits" | "specializes"
                    ) =>
                {
                    self.next();
                    while let Some(token) = self.peek().cloned() {
                        self.next();
                        if matches!(token, Tok::LBrace) {
                            self.position -= 1;
                            self.skip_brace_block()?;
                            break;
                        }
                        if matches!(token, Tok::Newline | Tok::RBrace) {
                            if matches!(token, Tok::RBrace) {
                                self.position -= 1;
                            }
                            break;
                        }
                    }
                }
                _ => self.parse_statement(&mut prim)?,
            }
        }
        Ok(prim)
    }

    fn parse_statement(&mut self, prim: &mut Prim) -> Result<(), String> {
        let mut prefix = Vec::new();
        let mut has_value = false;
        loop {
            match self.peek() {
                None | Some(Tok::RBrace) => break,
                Some(Tok::Newline) => {
                    self.next();
                    if prefix.is_empty() {
                        continue;
                    }
                    break;
                }
                Some(Tok::Eq) => {
                    self.next();
                    has_value = true;
                    break;
                }
                Some(Tok::LParen) => {
                    self.skip_balanced_parens()?;
                }
                Some(Tok::LBracket) => {
                    while let Some(token) = self.next() {
                        if matches!(token, Tok::RBracket) {
                            break;
                        }
                    }
                }
                Some(Tok::LBrace) => {
                    self.skip_brace_block()?;
                    break;
                }
                Some(token) => {
                    prefix.push(token.clone());
                    self.next();
                }
            }
        }
        let name = prefix.iter().rev().find_map(|token| match token {
            Tok::Ident(text) => Some(text.clone()),
            _ => None,
        });
        if has_value {
            let value = self.parse_value()?;
            if matches!(self.peek(), Some(Tok::LParen)) {
                self.skip_balanced_parens()?;
            }
            loop {
                match self.peek() {
                    Some(Tok::Newline) => {
                        self.next();
                        break;
                    }
                    Some(Tok::RBrace) | None => break,
                    Some(Tok::LParen) => {
                        self.skip_balanced_parens()?;
                    }
                    Some(_) => {
                        self.next();
                    }
                }
            }
            if let Some(name) = name {
                prim.properties.insert(name, value);
            }
        }
        Ok(())
    }
}

fn parse_usda_text(text: &str) -> Result<Vec<Prim>, String> {
    let tokens = lex(text);
    let mut parser = Parser {
        tokens,
        position: 0,
    };
    parser.skip_newlines();
    if matches!(parser.peek(), Some(Tok::LParen)) {
        parser.skip_balanced_parens()?;
    }
    let mut prims = Vec::new();
    loop {
        parser.skip_newlines();
        match parser.peek() {
            None => break,
            Some(Tok::Ident(word)) if matches!(word.as_str(), "def" | "over" | "class") => {
                parser.next();
                prims.push(parser.parse_prim("")?);
            }
            Some(Tok::LParen) => parser.skip_balanced_parens()?,
            Some(_) => {
                parser.next();
            }
        }
    }
    Ok(prims)
}

fn as_number(value: &UsdValue) -> Option<f32> {
    match value {
        UsdValue::Num(number) => Some(*number),
        UsdValue::Ident(text) => text.parse::<f32>().ok(),
        _ => None,
    }
}

fn as_i32_list(value: &UsdValue) -> Vec<i32> {
    match value {
        UsdValue::List(items) | UsdValue::Tuple(items) => items
            .iter()
            .filter_map(|item| as_number(item).map(|number| number.round() as i32))
            .collect(),
        other => as_number(other)
            .map(|n| vec![n.round() as i32])
            .unwrap_or_default(),
    }
}

fn as_vec2(value: &UsdValue) -> Option<[f32; 2]> {
    let list = match value {
        UsdValue::Tuple(items) | UsdValue::List(items) => items,
        _ => return None,
    };
    if list.len() < 2 {
        return None;
    }
    Some([as_number(&list[0])?, as_number(&list[1])?])
}

fn as_vec3(value: &UsdValue) -> Option<[f32; 3]> {
    let list = match value {
        UsdValue::Tuple(items) | UsdValue::List(items) => items,
        _ => return None,
    };
    if list.len() < 3 {
        return None;
    }
    Some([
        as_number(&list[0])?,
        as_number(&list[1])?,
        as_number(&list[2])?,
    ])
}

fn as_vec2_list(value: &UsdValue) -> Vec<[f32; 2]> {
    match value {
        UsdValue::List(items) => items.iter().filter_map(as_vec2).collect(),
        _ => Vec::new(),
    }
}

fn as_vec3_list(value: &UsdValue) -> Vec<[f32; 3]> {
    match value {
        UsdValue::List(items) => items.iter().filter_map(as_vec3).collect(),
        _ => Vec::new(),
    }
}

fn as_string(value: &UsdValue) -> Option<&str> {
    match value {
        UsdValue::Str(text)
        | UsdValue::Asset(text)
        | UsdValue::Path(text)
        | UsdValue::Ident(text) => Some(text),
        _ => None,
    }
}

fn as_bool(value: &UsdValue) -> Option<bool> {
    match value {
        UsdValue::Num(number) => Some(*number != 0.0),
        UsdValue::Ident(text) => match text.as_str() {
            "true" | "True" | "1" => Some(true),
            "false" | "False" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn xform_op(name: &str, value: &UsdValue) -> Option<Mat4> {
    match name {
        "xformOp:translate" => {
            let t = as_vec3(value)?;
            Some(mat4_translate(t[0], t[1], t[2]))
        }
        "xformOp:scale" => {
            let s = as_vec3(value)?;
            Some(mat4_scale(s[0], s[1], s[2]))
        }
        "xformOp:orient" => {
            let list = match value {
                UsdValue::Tuple(items) | UsdValue::List(items) => items,
                _ => return None,
            };
            if list.len() < 4 {
                return None;
            }
            // USD quatf is (real, i, j, k); our matrix helper wants (x, y, z, w).
            let w = as_number(&list[0])?;
            let x = as_number(&list[1])?;
            let y = as_number(&list[2])?;
            let z = as_number(&list[3])?;
            Some(mat4_from_trs([0.0; 3], [x, y, z, w], [1.0; 3]))
        }
        "xformOp:rotateXYZ" | "xformOp:rotateYXZ" | "xformOp:rotateZXY" | "xformOp:rotateXZY"
        | "xformOp:rotateYZX" | "xformOp:rotateZYX" => {
            let r = as_vec3(value)?;
            Some(mat4_from_transform([0.0; 3], r, [1.0; 3]))
        }
        "xformOp:rotateX" => {
            let r = as_number(value)?;
            Some(mat4_from_transform([0.0; 3], [r, 0.0, 0.0], [1.0; 3]))
        }
        "xformOp:rotateY" => {
            let r = as_number(value)?;
            Some(mat4_from_transform([0.0; 3], [0.0, r, 0.0], [1.0; 3]))
        }
        "xformOp:rotateZ" => {
            let r = as_number(value)?;
            Some(mat4_from_transform([0.0; 3], [0.0, 0.0, r], [1.0; 3]))
        }
        _ => None,
    }
}

fn local_transform(prim: &Prim) -> Mat4 {
    let order: Option<Vec<String>> = prim.properties.get("xformOpOrder").and_then(|value| {
        if let UsdValue::List(items) = value {
            let names: Vec<String> = items
                .iter()
                .filter_map(|item| as_string(item).map(str::to_owned))
                .collect();
            (!names.is_empty()).then_some(names)
        } else {
            None
        }
    });
    if let Some(order) = order {
        let mut matrix = mat4_identity();
        for name in order {
            if let Some(value) = prim.properties.get(&name)
                && let Some(op) = xform_op(&name, value)
            {
                matrix = mat4_mul(matrix, op);
            }
        }
        return matrix;
    }
    let translation = prim
        .properties
        .get("xformOp:translate")
        .and_then(as_vec3)
        .unwrap_or([0.0; 3]);
    let scale = prim
        .properties
        .get("xformOp:scale")
        .and_then(as_vec3)
        .unwrap_or([1.0; 3]);
    if let Some(orient) = prim.properties.get("xformOp:orient") {
        if let UsdValue::Tuple(items) | UsdValue::List(items) = orient
            && items.len() >= 4
            && let (Some(w), Some(x), Some(y), Some(z)) = (
                as_number(&items[0]),
                as_number(&items[1]),
                as_number(&items[2]),
                as_number(&items[3]),
            )
        {
            return mat4_from_trs(translation, [x, y, z, w], scale);
        }
    }
    let rotation = prim
        .properties
        .get("xformOp:rotateXYZ")
        .and_then(as_vec3)
        .unwrap_or([0.0; 3]);
    mat4_from_transform(translation, rotation, scale)
}

struct UsdContext<'a> {
    base_dir: &'a Path,
    paths: HashMap<String, &'a Prim>,
    warnings: Vec<String>,
}

impl<'a> UsdContext<'a> {
    fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.iter().any(|existing| existing == &message) {
            self.warnings.push(message);
        }
    }

    fn texture(&mut self, path: &str) -> Option<Arc<CpuTexture>> {
        if path.is_empty() || path.starts_with('/') || path.contains("://") || path.contains('\\') {
            return None;
        }
        let candidate = self.base_dir.join(path);
        if !candidate.is_file() {
            self.warn(format!(
                "USD texture '{path}' was not found beside the model"
            ));
            return None;
        }
        let bytes = match std::fs::read(&candidate) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.warn(format!("USD texture '{path}' could not be read"));
                return None;
            }
        };
        match image::load_from_memory(&bytes) {
            Ok(decoded) => {
                let rgba = decoded.to_rgba8();
                let (width, height) = rgba.dimensions();
                Some(Arc::new(CpuTexture {
                    width,
                    height,
                    pixels: rgba.into_raw(),
                }))
            }
            Err(error) => {
                self.warn(format!(
                    "USD texture '{path}' could not be decoded: {error}"
                ));
                None
            }
        }
    }
}

fn find_shader<'a>(prim: &'a Prim, id: &str) -> Option<&'a Prim> {
    if prim.type_name == "Shader"
        && prim
            .properties
            .get("info:id")
            .and_then(as_string)
            .is_some_and(|value| value == id)
    {
        return Some(prim);
    }
    for child in &prim.children {
        if let Some(found) = find_shader(child, id) {
            return Some(found);
        }
    }
    None
}

struct UsdMaterial {
    color: [f32; 3],
    alpha: f32,
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    double_sided: bool,
    base_texture: Option<Arc<CpuTexture>>,
    normal_texture: Option<Arc<CpuTexture>>,
    emissive_texture: Option<Arc<CpuTexture>>,
}

impl Default for UsdMaterial {
    fn default() -> Self {
        Self {
            color: [0.8; 3],
            alpha: 1.0,
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0; 3],
            double_sided: false,
            base_texture: None,
            normal_texture: None,
            emissive_texture: None,
        }
    }
}

fn texture_from_connection(
    ctx: &mut UsdContext<'_>,
    shader: &Prim,
    property: &str,
) -> Option<Arc<CpuTexture>> {
    let connect_key = format!("{property}.connect");
    let connect = shader
        .properties
        .get(&connect_key)
        .and_then(as_string)?
        .trim_start_matches('/');
    let path = format!("/{connect}");
    let texture_prim = *ctx.paths.get(&path)?;
    let file = texture_prim
        .properties
        .get("inputs:file")
        .and_then(as_string)?;
    ctx.texture(file)
}

fn resolve_material(ctx: &mut UsdContext<'_>, binding: Option<&str>) -> UsdMaterial {
    let mut material = UsdMaterial::default();
    let Some(binding) = binding else {
        return material;
    };
    let path = if binding.starts_with('/') {
        binding.to_owned()
    } else {
        format!("/{binding}")
    };
    let Some(prim) = ctx.paths.get(&path).copied() else {
        ctx.warn(format!("USD material binding '{binding}' was not found"));
        return material;
    };
    let Some(shader) = find_shader(prim, "UsdPreviewSurface") else {
        ctx.warn(format!(
            "USD material '{}' has no UsdPreviewSurface shader; using defaults",
            prim.path
        ));
        return material;
    };
    if let Some(value) = shader.properties.get("inputs:diffuseColor") {
        if let Some(color) = as_vec3(value) {
            material.color = color;
        } else if let Some(text) = as_string(value) {
            material.base_texture = ctx.texture(text);
        }
    }
    if material.base_texture.is_none() {
        material.base_texture = texture_from_connection(ctx, shader, "inputs:diffuseColor");
    }
    material.normal_texture = texture_from_connection(ctx, shader, "inputs:normal");
    material.emissive_texture = texture_from_connection(ctx, shader, "inputs:emissiveColor");
    if let Some(value) = shader.properties.get("inputs:emissiveColor")
        && let Some(color) = as_vec3(value)
    {
        material.emissive = color;
    }
    if let Some(value) = shader.properties.get("inputs:metallic").and_then(as_number) {
        material.metallic = value.clamp(0.0, 1.0);
    } else if shader.properties.contains_key("inputs:metallic.connect") {
        ctx.warn("USD metallic texture connections are not combined into an ORM texture; using scalar metallic");
    }
    if let Some(value) = shader
        .properties
        .get("inputs:roughness")
        .and_then(as_number)
    {
        material.roughness = value.clamp(0.01, 1.0);
    } else if shader.properties.contains_key("inputs:roughness.connect") {
        ctx.warn("USD roughness texture connections are not combined into an ORM texture; using scalar roughness");
    }
    if let Some(value) = shader.properties.get("inputs:opacity").and_then(as_number) {
        material.alpha = value.clamp(0.0, 1.0);
    }
    if let Some(value) = prim.properties.get("doubleSided").and_then(as_bool) {
        material.double_sided = value;
    }
    material
}

fn build_usd_mesh(
    prim: &Prim,
    world: Mat4,
    ctx: &mut UsdContext<'_>,
    out: &mut Vec<CpuMesh>,
) -> Result<(), String> {
    let Some(points_value) = prim.properties.get("points") else {
        ctx.warn(format!("USD mesh '{}' has no points; skipped", prim.path));
        return Ok(());
    };
    let points = as_vec3_list(points_value);
    if points.is_empty() {
        ctx.warn(format!(
            "USD mesh '{}' has no readable points; skipped",
            prim.path
        ));
        return Ok(());
    }
    if prim.properties.contains_key("points.timeSamples") {
        ctx.warn(format!(
            "USD mesh '{}' uses time-sampled points; only the default point positions are imported",
            prim.path
        ));
    }
    if let Some(scheme) = prim.properties.get("subdivisionScheme").and_then(as_string)
        && scheme != "none"
    {
        ctx.warn(format!(
            "USD mesh '{}' uses subdivisionScheme '{scheme}'; the control cage is imported without subdivision",
            prim.path
        ));
    }
    let mut counts = prim
        .properties
        .get("faceVertexCounts")
        .map(as_i32_list)
        .unwrap_or_default();
    let mut indices = prim
        .properties
        .get("faceVertexIndices")
        .map(as_i32_list)
        .unwrap_or_default();
    if indices.is_empty() && points.len() % 3 == 0 {
        indices = (0..points.len() as i32).collect();
        counts = vec![3; points.len() / 3];
    }
    if indices.is_empty() || counts.is_empty() {
        ctx.warn(format!(
            "USD mesh '{}' has no faceVertexIndices/faceVertexCounts; skipped",
            prim.path
        ));
        return Ok(());
    }
    let corner_count: usize = counts.iter().map(|count| (*count).max(0) as usize).sum();
    let uvs = prim
        .properties
        .get("primvars:st")
        .map(as_vec2_list)
        .unwrap_or_default();
    let uv_indices = prim
        .properties
        .get("primvars:st:indices")
        .map(as_i32_list)
        .unwrap_or_default();
    let normals = prim
        .properties
        .get("normals")
        .or_else(|| prim.properties.get("primvars:normals"))
        .map(as_vec3_list)
        .unwrap_or_default();
    let normal_indices = prim
        .properties
        .get("primvars:normals:indices")
        .map(as_i32_list)
        .unwrap_or_default();
    let left_handed = prim
        .properties
        .get("orientation")
        .and_then(as_string)
        .is_some_and(|value| value.eq_ignore_ascii_case("leftHanded"));
    let uv_for_corner = |corner: usize, vertex: usize| -> [f32; 2] {
        if !uv_indices.is_empty() {
            return uv_indices
                .get(corner)
                .and_then(|index| uvs.get(*index as usize).copied())
                .unwrap_or([0.0, 0.0]);
        }
        if uvs.len() == corner_count {
            uvs.get(corner).copied().unwrap_or([0.0, 0.0])
        } else if uvs.len() == points.len() {
            uvs.get(vertex).copied().unwrap_or([0.0, 0.0])
        } else {
            [0.0, 0.0]
        }
    };
    let normal_for_corner = |corner: usize, vertex: usize| -> Option<[f32; 3]> {
        if normals.is_empty() {
            return None;
        }
        if !normal_indices.is_empty() {
            return normal_indices
                .get(corner)
                .and_then(|index| normals.get(*index as usize).copied());
        }
        if normals.len() == corner_count {
            normals.get(corner).copied()
        } else if normals.len() == points.len() {
            normals.get(vertex).copied()
        } else {
            None
        }
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut mesh_normals: Vec<[f32; 3]> = Vec::new();
    let mut mesh_uvs: Vec<[f32; 2]> = Vec::new();
    let mut mesh_indices: Vec<u32> = Vec::new();
    let mut corner_cursor = 0usize;
    for count in &counts {
        let count = (*count).max(0) as usize;
        if count < 3 || corner_cursor + count > indices.len() {
            corner_cursor += count;
            continue;
        }
        let face = &indices[corner_cursor..corner_cursor + count];
        for i in 1..count - 1 {
            let triangle = if left_handed {
                [face[0], face[i + 1], face[i]]
            } else {
                [face[0], face[i], face[i + 1]]
            };
            let triangle_corners = if left_handed {
                [corner_cursor, corner_cursor + i + 1, corner_cursor + i]
            } else {
                [corner_cursor, corner_cursor + i, corner_cursor + i + 1]
            };
            for (vertex, corner) in triangle.into_iter().zip(triangle_corners) {
                let vertex = vertex.max(0) as usize;
                let Some(point) = points.get(vertex) else {
                    continue;
                };
                mesh_indices.push(positions.len() as u32);
                positions.push(*point);
                mesh_uvs.push(uv_for_corner(corner, vertex));
                if let Some(normal) = normal_for_corner(corner, vertex) {
                    mesh_normals.push(normal);
                }
            }
        }
        corner_cursor += count;
    }
    if positions.is_empty() {
        ctx.warn(format!(
            "USD mesh '{}' produced no triangles; skipped",
            prim.path
        ));
        return Ok(());
    }
    if mesh_normals.len() != positions.len() {
        mesh_normals.clear();
    }
    let binding = prim
        .properties
        .get("material:binding")
        .and_then(as_string)
        .map(str::to_owned);
    let material = resolve_material(ctx, binding.as_deref());
    let mut mesh = CpuMesh::new(material.color, material.metallic, material.roughness, 0.0);
    mesh.color = material.color;
    mesh.alpha = material.alpha;
    mesh.metallic = material.metallic;
    mesh.roughness = material.roughness;
    mesh.emissive = material.emissive;
    mesh.emissive_strength = if material.emissive.iter().any(|value| *value > 0.0) {
        1.0
    } else {
        0.0
    };
    mesh.alpha_mode = if material.alpha < 1.0 {
        BlendMode3d::Blend
    } else {
        BlendMode3d::Opaque
    };
    mesh.double_sided = material.double_sided
        || prim
            .properties
            .get("doubleSided")
            .and_then(as_bool)
            .unwrap_or(false);
    mesh.base_texture = material.base_texture;
    mesh.normal_texture = material.normal_texture;
    mesh.emissive_texture = material.emissive_texture;
    mesh.add_mesh(world, &positions, &mesh_normals, &mesh_uvs, &mesh_indices);
    if !mesh.vertices.is_empty() {
        out.push(mesh);
    }
    Ok(())
}

fn collect_paths<'a>(prims: &'a [Prim], paths: &mut HashMap<String, &'a Prim>) {
    for prim in prims {
        paths.insert(prim.path.clone(), prim);
        collect_paths(&prim.children, paths);
    }
}

fn walk_usd(
    prim: &Prim,
    parent_world: Mat4,
    ctx: &mut UsdContext<'_>,
    skipped: &mut HashSet<String>,
    out: &mut Vec<CpuMesh>,
) -> Result<(), String> {
    let world = mat4_mul(parent_world, local_transform(prim));
    if prim.type_name == "Mesh" {
        build_usd_mesh(prim, world, ctx, out)?;
    } else if !matches!(
        prim.type_name.as_str(),
        "Xform" | "Scope" | "Material" | "Shader" | "NodeGraph"
    ) && skipped.insert(prim.type_name.clone())
    {
        ctx.warn(format!(
            "USD prim type '{}' is not converted (only Mesh/Xform/Scope/Material/Shader are imported)",
            prim.type_name
        ));
    }
    for child in &prim.children {
        walk_usd(child, world, ctx, skipped, out)?;
    }
    Ok(())
}

pub(crate) fn load_usd(path: &Path) -> Result<crate::scene3d_import::LoadedModel, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("cannot read USD {}: {error}", path.display()))?;
    if bytes.starts_with(b"PXR-USDC") {
        return Err(
            "binary USDC USD files are not supported by the built-in importer; export USDA text or GLB"
                .to_owned(),
        );
    }
    let text = String::from_utf8_lossy(&bytes);
    if !text.contains("#usda") {
        return Err(
            "USD file is not readable USDA text and is not a supported USDZ archive; export USDA or GLB"
                .to_owned(),
        );
    }
    let prims = parse_usda_text(&text)?;
    if prims.is_empty() {
        return Err("USDA file contains no prims".to_owned());
    }
    let mut paths = HashMap::new();
    collect_paths(&prims, &mut paths);
    let mut ctx = UsdContext {
        base_dir: path.parent().unwrap_or_else(|| Path::new(".")),
        paths,
        warnings: Vec::new(),
    };
    let mut meshes = Vec::new();
    let mut skipped = HashSet::new();
    for prim in &prims {
        walk_usd(prim, mat4_identity(), &mut ctx, &mut skipped, &mut meshes)?;
    }
    if meshes.is_empty() {
        return Err("USDA file produced no convertible mesh geometry".to_owned());
    }
    Ok(crate::scene3d_import::LoadedModel {
        meshes: Arc::new(meshes),
        warnings: ctx.warnings,
        has_animation: false,
    })
}

fn fnv_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn safe_entry_path(root: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') {
        return None;
    }
    if name
        .split('/')
        .any(|part| part.is_empty() || part == ".." || part == ".")
    {
        return None;
    }
    Some(root.join(name))
}

pub(crate) fn load_usdz(path: &Path) -> Result<crate::scene3d_import::LoadedModel, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("cannot read USDZ {}: {error}", path.display()))?;
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err("USDZ file is not a zip archive".to_owned());
    }
    let mut entries: Vec<(String, &[u8])> = Vec::new();
    let mut offset = 0usize;
    while offset + 30 <= bytes.len() {
        let signature = read_u32(&bytes, offset).unwrap_or(0);
        if signature != 0x0403_4b50 {
            break;
        }
        let flags = read_u16(&bytes, offset + 6).unwrap_or(0);
        let method = read_u16(&bytes, offset + 8).unwrap_or(0);
        let compressed_size = read_u32(&bytes, offset + 18).unwrap_or(0) as usize;
        let name_len = read_u16(&bytes, offset + 26).unwrap_or(0) as usize;
        let extra_len = read_u16(&bytes, offset + 28).unwrap_or(0) as usize;
        if offset + 30 + name_len + extra_len > bytes.len() {
            return Err("truncated USDZ entry header".to_owned());
        }
        if flags & 0x08 != 0 {
            return Err("USDZ uses zip data descriptors; re-export as stored USDZ".to_owned());
        }
        if method != 0 {
            return Err(
                "compressed USDZ entries are not supported; USDZ spec requires stored entries"
                    .to_owned(),
            );
        }
        let name =
            String::from_utf8_lossy(&bytes[offset + 30..offset + 30 + name_len]).into_owned();
        let data_start = offset + 30 + name_len + extra_len;
        let data_end = data_start.saturating_add(compressed_size);
        if data_end > bytes.len() {
            return Err("truncated USDZ entry data".to_owned());
        }
        entries.push((name, &bytes[data_start..data_end]));
        offset = data_end;
    }
    let has_usda = entries
        .iter()
        .any(|(name, _)| name.to_ascii_lowercase().ends_with(".usda"));
    if !has_usda {
        let has_usdc = entries
            .iter()
            .any(|(name, _)| name.to_ascii_lowercase().ends_with(".usdc"));
        if has_usdc {
            return Err(
                "USDZ contains a binary USDC crate layer; export the layer as USDA text or GLB"
                    .to_owned(),
            );
        }
        return Err("USDZ archive contains no .usda layer".to_owned());
    }
    let cache_dir = std::env::temp_dir()
        .join("or-scene3d-usdz-cache")
        .join(format!("{:016x}", fnv_hash(&bytes)));
    std::fs::create_dir_all(&cache_dir)
        .map_err(|error| format!("cannot create the USDZ cache directory: {error}"))?;
    for (name, data) in &entries {
        let Some(target) = safe_entry_path(&cache_dir, name) else {
            return Err(format!("USDZ entry '{name}' escapes the archive folder"));
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot extract USDZ entry: {error}"))?;
        }
        if !target.is_file() {
            std::fs::write(&target, data)
                .map_err(|error| format!("cannot extract USDZ entry: {error}"))?;
        }
    }
    let usda = entries
        .iter()
        .find(|(name, _)| name.to_ascii_lowercase().ends_with(".usda"))
        .map(|(name, _)| name.clone())
        .ok_or_else(|| "USDZ archive contains no .usda layer".to_owned())?;
    let Some(layer_path) = safe_entry_path(&cache_dir, &usda) else {
        return Err("USDZ layer path is invalid".to_owned());
    };
    load_usd(&layer_path)
}
